//! Camada de orquestração da aplicação checkpoint:
//! Conecta Game Discovery → Save Discovery → Canonicalização → Persistência SQLite.

use anyhow::Result;
use checkpoint_backup::snapshot::sanitize_name;
use checkpoint_core::config::Config;
use checkpoint_core::models::{Game, Platform, SaveLocation};
use checkpoint_db::repositories::{GamesRepo, SaveLocationsRepo};
use checkpoint_discovery::{SaveDetector, SaveDiscoveryResult};
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

/// Sumário com métricas do resultado da orquestração.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DiscoverySyncReport {
    /// Quantidade de jogos processados
    pub games_processed: usize,
    /// Locais de save persistidos (idempotente)
    pub persisted_locations: Vec<SaveLocation>,
    /// Mensagens de conflito seguro de identidade
    pub conflicts: Vec<String>,
    /// Nomes de jogos não reconhecidos pela base
    pub unrecognized: Vec<String>,
}

/// Orquestra a descoberta e persistência idempotente de saves para uma lista de jogos:
///
/// 1. Consulta o detector para cada jogo;
/// 2. Propaga erros de descoberta quando críticos;
/// 3. Se `Found` ou `KnownNotFoundOnDisk`, persiste cada local individualmente usando `SaveLocationsRepo::upsert`;
/// 4. O `upsert` aplica normalização de caminhos e preserva o UUID existente no banco;
/// 5. Se `ConflictingGameIdentity`, bloqueia a persistência para evitar associação errônea e registra o conflito;
/// 6. Se ocorrer qualquer erro no SQLite, o erro é imediatamente propagado (sem engolir ou esconder com ok()).
pub fn discover_and_persist_saves<D: SaveDetector>(
    conn: &Connection,
    games: &[Game],
    detector: &D,
) -> Result<DiscoverySyncReport> {
    let loc_repo = SaveLocationsRepo::new(conn);
    let mut report = DiscoverySyncReport::default();

    for game in games {
        report.games_processed += 1;
        let discovery = detector.detect_save_locations(game)?;

        match discovery {
            SaveDiscoveryResult::Found(locs)
            | SaveDiscoveryResult::KnownNotFoundOnDisk {
                expected_locations: locs,
            } => {
                for loc in locs {
                    let persisted = loc_repo.upsert(&loc)?;
                    report.persisted_locations.push(persisted);
                }
            }
            SaveDiscoveryResult::ConflictingGameIdentity {
                game_name,
                platform,
                expected_platform_id,
                manifest_platform_id,
            } => {
                let msg = format!(
                    "Conflito de identidade para '{}' ({:?}): ID esperado '{}' difere do manifest '{}'",
                    game_name, platform, expected_platform_id, manifest_platform_id
                );
                tracing::warn!("{}", msg);
                report.conflicts.push(msg);
            }
            SaveDiscoveryResult::UnrecognizedGame => {
                report.unrecognized.push(game.name.clone());
            }
        }
    }

    Ok(report)
}

/// Valida um nome de jogo informado pelo usuário para exibição e uso como nome de pasta.
pub fn validate_game_name(raw_name: &str) -> Result<String> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        anyhow::bail!("O nome do jogo não pode ficar vazio.");
    }
    if trimmed.chars().count() > 120 {
        anyhow::bail!("O nome do jogo deve ter no máximo 120 caracteres.");
    }
    if trimmed.chars().any(|c| c.is_control()) {
        anyhow::bail!("O nome do jogo contém caracteres de controle inválidos.");
    }
    if trimmed == "." || trimmed == ".." {
        anyhow::bail!("Nome de jogo inválido.");
    }
    if trimmed
        .chars()
        .all(|c| "\\/:*?\"<>| .".contains(c))
    {
        anyhow::bail!("O nome do jogo deve conter letras ou números válidos.");
    }

    let base_upper = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_ascii_uppercase();
    const RESERVED_WINDOWS_NAMES: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVED_WINDOWS_NAMES.contains(&base_upper.as_str()) {
        anyhow::bail!(
            "O nome '{}' é reservado pelo sistema e não pode ser usado como pasta.",
            trimmed
        );
    }

    Ok(trimmed.to_string())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            if let Some(parent) = dst_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn merge_dir_contents(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            merge_dir_contents(&src_path, &dst_path)?;
        } else if !dst_path.exists() {
            if std::fs::rename(&src_path, &dst_path).is_err() {
                std::fs::copy(&src_path, &dst_path)?;
                let _ = std::fs::remove_file(&src_path);
            }
        } else {
            // Se já existe no destino, preserva a cópia mais recente
            let src_mtime = std::fs::metadata(&src_path).and_then(|m| m.modified()).ok();
            let dst_mtime = std::fs::metadata(&dst_path).and_then(|m| m.modified()).ok();
            let replace_dst = match (src_mtime, dst_mtime) {
                (Some(s), Some(d)) => s > d,
                _ => false,
            };
            if replace_dst {
                if std::fs::rename(&src_path, &dst_path).is_err() {
                    std::fs::copy(&src_path, &dst_path)?;
                    let _ = std::fs::remove_file(&src_path);
                }
            } else {
                let _ = std::fs::remove_file(&src_path);
            }
        }
    }
    Ok(())
}

/// Renomeia uma pasta de jogo (ex.: `<backup_root>/RaccoonGame` → `<backup_root>/Dumpster Gang`)
/// ou mescla seu conteúdo caso a pasta de destino já exista.
/// Lida corretamente com renomeações apenas de maiúsculas/minúsculas em sistemas case-insensitive (Windows).
pub fn rename_dir_or_merge(src: &Path, dst: &Path) -> std::io::Result<bool> {
    if !src.exists() || !src.is_dir() || src == dst {
        return Ok(false);
    }

    let same_parent = src.parent() == dst.parent();
    let case_only_change = match (
        src.file_name().and_then(|n| n.to_str()),
        dst.file_name().and_then(|n| n.to_str()),
    ) {
        (Some(s), Some(d)) => same_parent && s.eq_ignore_ascii_case(d) && s != d,
        _ => false,
    };

    if case_only_change {
        std::fs::rename(src, dst)?;
        return Ok(true);
    }

    if !dst.exists() {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if std::fs::rename(src, dst).is_err() {
            copy_dir_recursive(src, dst)?;
            let _ = std::fs::remove_dir_all(src);
        }
        return Ok(true);
    }

    merge_dir_contents(src, dst)?;
    let _ = std::fs::remove_dir_all(src);
    Ok(true)
}

pub fn rewrite_cloud_path_prefix(
    cloud_path: &str,
    old_safe: &str,
    new_safe: &str,
) -> Option<String> {
    let trimmed = cloud_path.trim_start_matches('/');
    let prefix_slash = format!("{}/", old_safe);
    if trimmed.len() >= prefix_slash.len()
        && trimmed[..prefix_slash.len()].eq_ignore_ascii_case(&prefix_slash)
    {
        Some(format!("{}/{}", new_safe, &trimmed[prefix_slash.len()..]))
    } else {
        None
    }
}

/// Atualiza entradas do manifesto remoto `savevault_manifest.json` após renomear um jogo.
pub fn update_cloud_manifest_for_rename(
    cloud_sync_path: &Path,
    old_name: &str,
    new_name: &str,
    old_safe: &str,
    new_safe: &str,
) -> Result<()> {
    let manifest_path = cloud_sync_path.join("savevault_manifest.json");
    if !manifest_path.exists() {
        return Ok(());
    }

    let content = std::fs::read_to_string(&manifest_path)?;
    let mut manifest: checkpoint_cloud::CloudCatalogManifest = serde_json::from_str(&content)?;
    let mut changed = false;

    for entry in &mut manifest.entries {
        let name_matches = entry.game_name.eq_ignore_ascii_case(old_name);
        let new_cloud_path = rewrite_cloud_path_prefix(&entry.cloud_path, old_safe, new_safe);
        if name_matches || new_cloud_path.is_some() {
            entry.game_name = new_name.to_string();
            if let Some(updated_cp) = new_cloud_path {
                entry.cloud_path = updated_cp;
            }
            changed = true;
        }
    }

    if changed {
        manifest.updated_at = chrono::Utc::now().to_rfc3339();
        let json = serde_json::to_string_pretty(&manifest)?;
        let tmp_path = manifest_path.with_extension(format!("tmp_{}", Uuid::new_v4().simple()));
        std::fs::write(&tmp_path, json)?;
        std::fs::rename(&tmp_path, &manifest_path)?;
    }

    Ok(())
}

/// Atualiza `games.name` e os prefixos `backups.cloud_path` no SQLite dentro de uma transação atômica.
pub fn update_db_for_game_rename(
    conn: &Connection,
    game_id: Uuid,
    old_name: &str,
    new_name: &str,
) -> Result<()> {
    let old_safe = sanitize_name(old_name);
    let new_safe = sanitize_name(new_name);

    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE games SET name = ?1 WHERE id = ?2",
        params![new_name, game_id.to_string()],
    )?;

    if old_safe != new_safe {
        let mut updates: Vec<(String, String)> = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT b.id, b.cloud_path
                 FROM backups b
                 JOIN files f ON b.file_id = f.id
                 JOIN save_locations sl ON f.save_location_id = sl.id
                 WHERE sl.game_id = ?1 AND b.cloud_path IS NOT NULL",
            )?;
            let rows = stmt.query_map([game_id.to_string()], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for (bid, cp) in rows.flatten() {
                if let Some(updated_cp) = rewrite_cloud_path_prefix(&cp, &old_safe, &new_safe) {
                    updates.push((bid, updated_cp));
                }
            }
        }
        for (bid, updated_cp) in updates {
            tx.execute(
                "UPDATE backups SET cloud_path = ?1 WHERE id = ?2",
                params![updated_cp, bid],
            )?;
        }
    }

    tx.commit()?;
    Ok(())
}

fn rename_game_folders_on_disk(
    old_name: &str,
    new_name: &str,
    backup_root: Option<&Path>,
    cloud_sync_path: Option<&Path>,
) {
    let old_safe = sanitize_name(old_name);
    let new_safe = sanitize_name(new_name);
    if old_safe == new_safe {
        return;
    }

    if let Some(broot) = backup_root {
        if let Err(e) = rename_dir_or_merge(&broot.join(&old_safe), &broot.join(&new_safe)) {
            tracing::warn!(
                "Falha ao renomear pasta de backups locais '{}' → '{}': {}",
                old_safe,
                new_safe,
                e
            );
        }
    }

    if let Some(croot) = cloud_sync_path {
        if backup_root.map(|b| b != croot).unwrap_or(true) {
            if let Err(e) = rename_dir_or_merge(&croot.join(&old_safe), &croot.join(&new_safe)) {
                tracing::warn!(
                    "Falha ao renomear pasta de nuvem '{}' → '{}': {}",
                    old_safe,
                    new_safe,
                    e
                );
            }
        }
        if let Err(e) =
            update_cloud_manifest_for_rename(croot, old_name, new_name, &old_safe, &new_safe)
        {
            tracing::warn!("Falha ao atualizar manifesto de nuvem após renomeação: {}", e);
        }
    }
}

fn normalize_location_key(path: &Path) -> String {
    checkpoint_core::path::normalize_windows_path(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .trim()
        .to_ascii_lowercase()
}

/// Atualiza jogos genéricos legados que foram persistidos com codinomes conhecidos
/// (ex.: `PioneerGame` → `ARC Raiders`, `RaccoonGame` → `Dumpster Gang`),
/// preservando arquivos/backups e migrando pastas em disco.
pub fn upgrade_known_codenames_in_db(
    conn: &Connection,
    backup_root: Option<&Path>,
    cloud_sync_path: Option<&Path>,
) -> Result<()> {
    let games = GamesRepo::new(conn).list_all()?;
    for g in games {
        if g.platform != Platform::Generic {
            continue;
        }
        let Some(official_name) = checkpoint_discovery::generic::resolve_known_codename(&g.name)
        else {
            continue;
        };
        if g.name == official_name {
            continue;
        }

        let existing_target =
            GamesRepo::new(conn).find_by_name_and_platform(official_name, &Platform::Generic)?;
        match existing_target {
            None => {
                let old_name = g.name.clone();
                update_db_for_game_rename(conn, g.id, &old_name, official_name)?;
                rename_game_folders_on_disk(&old_name, official_name, backup_root, cloud_sync_path);
                tracing::info!(
                    "Codinome legado atualizado automaticamente: '{}' → '{}'",
                    old_name,
                    official_name
                );
            }
            Some(target) if target.id != g.id => {
                let old_name = g.name.clone();
                merge_duplicate_game_into_target(conn, g.id, target.id)?;
                let old_safe = sanitize_name(&old_name);
                let new_safe = sanitize_name(official_name);
                if old_safe != new_safe {
                    let mut updates: Vec<(String, String)> = Vec::new();
                    {
                        let mut stmt = conn.prepare(
                            "SELECT b.id, b.cloud_path
                             FROM backups b
                             JOIN files f ON b.file_id = f.id
                             JOIN save_locations sl ON f.save_location_id = sl.id
                             WHERE sl.game_id = ?1 AND b.cloud_path IS NOT NULL",
                        )?;
                        let rows = stmt.query_map([target.id.to_string()], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                        })?;
                        for (bid, cp) in rows.flatten() {
                            if let Some(updated_cp) =
                                rewrite_cloud_path_prefix(&cp, &old_safe, &new_safe)
                            {
                                updates.push((bid, updated_cp));
                            }
                        }
                    }
                    for (bid, updated_cp) in updates {
                        let _ = conn.execute(
                            "UPDATE backups SET cloud_path = ?1 WHERE id = ?2",
                            params![updated_cp, bid],
                        );
                    }
                }
                rename_game_folders_on_disk(&old_name, official_name, backup_root, cloud_sync_path);
                tracing::info!(
                    "Codinome legado mesclado ao jogo oficial: '{}' → '{}'",
                    old_name,
                    official_name
                );
            }
            _ => {}
        }
    }
    Ok(())
}

/// Mescla todas as `save_locations` de `source_game_id` para `target_game_id`,
/// preservando a localização que já possua arquivos/backups quando houver colisão de caminho.
fn merge_duplicate_game_into_target(
    conn: &Connection,
    source_game_id: Uuid,
    target_game_id: Uuid,
) -> Result<()> {
    let loc_repo = SaveLocationsRepo::new(conn);
    let source_locs = loc_repo.list_by_game(source_game_id)?;
    let target_locs = loc_repo.list_by_game(target_game_id)?;

    let mut target_by_path: HashMap<String, Uuid> = HashMap::new();
    for tloc in target_locs {
        target_by_path.insert(normalize_location_key(&tloc.path), tloc.id);
    }

    for sloc in source_locs {
        let key = normalize_location_key(&sloc.path);
        if let Some(&existing_target_loc_id) = target_by_path.get(&key) {
            let source_files: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM files WHERE save_location_id = ?1",
                    [sloc.id.to_string()],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let target_files: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM files WHERE save_location_id = ?1",
                    [existing_target_loc_id.to_string()],
                    |r| r.get(0),
                )
                .unwrap_or(0);

            if source_files > target_files {
                // Reatribui arquivos da localização mais antiga/rica para a localização destino
                conn.execute(
                    "DELETE FROM save_locations WHERE id = ?1",
                    [existing_target_loc_id.to_string()],
                )?;
                conn.execute(
                    "UPDATE save_locations SET game_id = ?1 WHERE id = ?2",
                    params![target_game_id.to_string(), sloc.id.to_string()],
                )?;
            } else {
                conn.execute(
                    "DELETE FROM save_locations WHERE id = ?1",
                    [sloc.id.to_string()],
                )?;
            }
        } else {
            conn.execute(
                "UPDATE save_locations SET game_id = ?1 WHERE id = ?2",
                params![target_game_id.to_string(), sloc.id.to_string()],
            )?;
        }
    }

    conn.execute(
        "DELETE FROM games WHERE id = ?1",
        [source_game_id.to_string()],
    )?;
    Ok(())
}

/// Persiste o resultado do discovery no SQLite de forma idempotente,
/// atualizando codinomes conhecidos e respeitando renomeações manuais do usuário.
pub fn persist_discovery_result(
    conn: &Connection,
    result: &checkpoint_discovery::DiscoveryResult,
    backup_root: Option<&Path>,
    cloud_sync_path: Option<&Path>,
) -> Result<(usize, usize)> {
    // 1. Atualiza codinomes legados persistidos no banco (ex: PioneerGame -> ARC Raiders, RaccoonGame -> Dumpster Gang)
    let _ = upgrade_known_codenames_in_db(conn, backup_root, cloud_sync_path);

    let games_repo = GamesRepo::new(conn);
    let locations_repo = SaveLocationsRepo::new(conn);

    // Índice de caminhos de save já existentes no banco para detectar:
    // - jogos renomeados manualmente pelo usuário (não duplicar!),
    // - jogos genéricos com codinome que agora foram correlacionados a Steam/GOG.
    let mut existing_locs_by_path: HashMap<String, (Uuid, Uuid)> = HashMap::new();
    if let Ok(all_locs) = locations_repo.list_all() {
        for l in all_locs {
            existing_locs_by_path.insert(normalize_location_key(&l.path), (l.id, l.game_id));
        }
    }

    let mut locs_by_discovered_game: HashMap<Uuid, Vec<&SaveLocation>> = HashMap::new();
    for loc in &result.save_locations {
        locs_by_discovered_game
            .entry(loc.game_id)
            .or_default()
            .push(loc);
    }

    let mut real_ids = HashMap::new();
    for game in &result.games {
        let mut existing_opt = None;

        if let Some(ref platform_id) = game.platform_id {
            if let Ok(Some(existing)) = games_repo.find_by_platform_id(&game.platform, platform_id)
            {
                existing_opt = Some(existing);
            }
        }

        if existing_opt.is_none() {
            if let Ok(Some(existing)) =
                games_repo.find_by_name_and_platform(&game.name, &game.platform)
            {
                existing_opt = Some(existing);
            }
        }

        // Verifica se alguma save_location deste jogo já existe no banco sob outro jogo
        if existing_opt.is_none() {
            if let Some(game_locs) = locs_by_discovered_game.get(&game.id) {
                if let Some(&(_, existing_game_id)) = game_locs
                    .iter()
                    .find_map(|l| existing_locs_by_path.get(&normalize_location_key(&l.path)))
                {
                    if let Ok(Some(existing_by_path)) = games_repo.find_by_id(existing_game_id) {
                        // Se o registro antigo era Generic com nome bruto/codinome e o novo é Steam/GOG oficial,
                        // atualiza o nome e plataforma preservando arquivos e backups existentes.
                        let is_unmodified_generic = existing_by_path.platform == Platform::Generic
                            && game.platform != Platform::Generic
                            && game_locs.iter().any(|l| {
                                let raw_folder =
                                    checkpoint_discovery::generic::infer_raw_game_folder_name(
                                        &l.path,
                                    );
                                existing_by_path.name.eq_ignore_ascii_case(&raw_folder)
                                    || existing_by_path.name.eq_ignore_ascii_case(&game.name)
                                    || checkpoint_discovery::generic::resolve_known_codename(
                                        &existing_by_path.name,
                                    )
                                    .is_some()
                            });

                        if is_unmodified_generic {
                            let old_name = existing_by_path.name.clone();
                            let platform_str = match game.platform {
                                Platform::Steam => "steam",
                                Platform::Gog => "gog",
                                Platform::Dolphin => "dolphin",
                                Platform::Pcsx2 => "pcsx2",
                                Platform::Ppsspp => "ppsspp",
                                Platform::RetroArch => "retroarch",
                                Platform::Generic => "generic",
                            };
                            let _ = conn.execute(
                                "UPDATE games SET platform = ?1, platform_id = ?2 WHERE id = ?3",
                                params![
                                    platform_str,
                                    game.platform_id,
                                    existing_by_path.id.to_string()
                                ],
                            );
                            if old_name != game.name
                                && games_repo
                                    .find_by_name_and_platform(&game.name, &game.platform)
                                    .ok()
                                    .flatten()
                                    .is_none()
                                && update_db_for_game_rename(
                                    conn,
                                    existing_by_path.id,
                                    &old_name,
                                    &game.name,
                                )
                                .is_ok()
                            {
                                rename_game_folders_on_disk(
                                    &old_name,
                                    &game.name,
                                    backup_root,
                                    cloud_sync_path,
                                );
                            }
                            existing_opt = games_repo.find_by_id(existing_by_path.id).ok().flatten();
                        } else {
                            // Respeita o nome já cadastrado (ex.: renomeado manualmente pelo usuário)
                            existing_opt = Some(existing_by_path);
                        }
                    }
                }
            }
        }

        let real_id = match existing_opt {
            Some(existing) => existing.id,
            None => {
                games_repo.insert(game)?;
                game.id
            }
        };

        real_ids.insert(game.id, real_id);
    }

    let ignored_paths: HashSet<String> = {
        let mut set = HashSet::new();
        if let Ok(mut stmt) = conn.prepare("SELECT path FROM ignored_locations") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for p in rows.flatten() {
                    set.insert(p.trim().to_ascii_lowercase());
                }
            }
        }
        set
    };

    let mut new_locations = 0usize;
    for loc in &result.save_locations {
        let norm_loc_path = loc.path.to_string_lossy().trim().to_ascii_lowercase();
        if ignored_paths.contains(&norm_loc_path) {
            tracing::debug!(
                "Ignorando save location explicitamente excluído pelo usuário: {:?}",
                loc.path
            );
            continue;
        }

        if let Some(&real_id) = real_ids.get(&loc.game_id) {
            let loc_key = normalize_location_key(&loc.path);
            if let Some(&(_, owner_game_id)) = existing_locs_by_path.get(&loc_key) {
                if owner_game_id != real_id {
                    // Caminho já monitorado por outro jogo (ex.: renomeado pelo usuário); não duplicar.
                    continue;
                }
            }

            let mut loc_to_insert = loc.clone();
            loc_to_insert.game_id = real_id;
            if let Ok(saved) = locations_repo.upsert(&loc_to_insert) {
                existing_locs_by_path.insert(loc_key, (saved.id, saved.game_id));
                new_locations += 1;
            }
        }
    }

    // Limpa jogos que ficaram sem nenhuma save_location cadastrada
    let _ = conn.execute(
        "DELETE FROM games WHERE id NOT IN (SELECT DISTINCT game_id FROM save_locations)",
        [],
    );

    Ok((result.games.len(), new_locations))
}

/// Executa a varredura completa de todos os launchers e heurísticas,
/// persistindo os jogos e locais de save no banco de dados de forma idempotente.
///
/// Esta função é resiliente: mesmo que o download do manifest do Ludusavi falhe
/// (sem internet na primeira execução), os jogos instalados ainda serão detectados
/// via Steam, GOG e detector genérico.
pub async fn run_full_discovery(
    db_conn: &std::sync::Arc<tokio::sync::Mutex<rusqlite::Connection>>,
    config_dir: &std::path::Path,
) -> Result<(usize, usize)> {
    let config_path = config_dir.join("config.toml");
    let cfg = Config::load(&config_path).unwrap_or_default();
    let backup_root = Some(cfg.paths.backup_dir.as_path());
    let cloud_sync_path = cfg.cloud.local_sync_path.as_deref();
    run_full_discovery_with_paths(db_conn, config_dir, backup_root, cloud_sync_path).await
}

/// Versão explícita de `run_full_discovery` que recebe `backup_root` e `cloud_sync_path`
/// para migrar pastas físicas automaticamente quando codinomes forem resolvidos.
pub async fn run_full_discovery_with_paths(
    db_conn: &std::sync::Arc<tokio::sync::Mutex<rusqlite::Connection>>,
    config_dir: &std::path::Path,
    backup_root: Option<&Path>,
    cloud_sync_path: Option<&Path>,
) -> Result<(usize, usize)> {
    tracing::info!("Iniciando varredura e discovery de jogos...");

    // Garante que o diretório de config (usado para cache do manifest) existe
    let _ = std::fs::create_dir_all(config_dir);

    let result = match checkpoint_discovery::run_all(config_dir).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(
                "run_all retornou erro inesperado: {}. Discovery parcial indisponível.",
                e
            );
            checkpoint_discovery::DiscoveryResult {
                games: vec![],
                save_locations: vec![],
            }
        }
    };

    let conn = db_conn.lock().await;
    let (games_count, new_locations) =
        persist_discovery_result(&conn, &result, backup_root, cloud_sync_path)?;

    tracing::info!(
        "checkpoint — Discovery concluído: {} jogo(s) catalogado(s), {} caminho(s) de save registrado(s).",
        games_count,
        new_locations
    );

    Ok((games_count, new_locations))
}

#[cfg(test)]
mod tests {
    use super::*;
    use checkpoint_core::models::{
        Backup, Confidence, FileEntry, SaveLocationType, SyncStatus,
    };
    use checkpoint_db::repositories::{BackupsRepo, FilesRepo};
    use checkpoint_db::Database;
    use chrono::Utc;
    use tempfile::tempdir;

    #[test]
    fn upgrade_known_codenames_renames_legacy_db_and_backup_folders() {
        let dir = tempdir().unwrap();
        let backup_root = dir.path().join("backups");
        let cloud_root = dir.path().join("cloud");
        let db = Database::open_in_memory().unwrap();

        let legacy_game = Game::new("RaccoonGame", Platform::Generic, None, Confidence::Medium);
        GamesRepo::new(&db.conn).insert(&legacy_game).unwrap();

        let save_dir = dir.path().join("RaccoonGame").join("Saved").join("SaveGames");
        let loc = SaveLocation::new(legacy_game.id, &save_dir, SaveLocationType::Directory);
        SaveLocationsRepo::new(&db.conn).insert(&loc).unwrap();

        let file = FileEntry {
            id: Uuid::new_v4(),
            save_location_id: loc.id,
            path: save_dir.join("slot1.sav"),
            hash: "abc".into(),
            size_bytes: 12,
            modified_at: Utc::now(),
        };
        FilesRepo::new(&db.conn).upsert(&file).unwrap();

        let backup = Backup {
            id: Uuid::new_v4(),
            file_id: file.id,
            version: 1,
            cloud_path: Some("RaccoonGame/latest/slot1.sav".into()),
            drive_file_id: Some("RaccoonGame/latest/slot1.sav".into()),
            content_hash: None,
            sync_status: SyncStatus::Synced,
            created_at: Utc::now(),
        };
        BackupsRepo::new(&db.conn).insert(&backup).unwrap();

        std::fs::create_dir_all(backup_root.join("RaccoonGame").join("latest")).unwrap();
        std::fs::write(
            backup_root.join("RaccoonGame").join("latest").join("slot1.sav"),
            b"save",
        )
        .unwrap();
        std::fs::create_dir_all(cloud_root.join("RaccoonGame").join("latest")).unwrap();
        std::fs::write(
            cloud_root.join("RaccoonGame").join("latest").join("slot1.sav"),
            b"save",
        )
        .unwrap();

        upgrade_known_codenames_in_db(&db.conn, Some(&backup_root), Some(&cloud_root)).unwrap();

        let updated_game = GamesRepo::new(&db.conn)
            .find_by_id(legacy_game.id)
            .unwrap()
            .unwrap();
        assert_eq!(updated_game.name, "Dumpster Gang");

        assert!(!backup_root.join("RaccoonGame").exists());
        assert!(backup_root
            .join("Dumpster Gang")
            .join("latest")
            .join("slot1.sav")
            .exists());
        assert!(!cloud_root.join("RaccoonGame").exists());
        assert!(cloud_root
            .join("Dumpster Gang")
            .join("latest")
            .join("slot1.sav")
            .exists());

        let updated_backup = BackupsRepo::new(&db.conn)
            .find_by_id(backup.id)
            .unwrap()
            .unwrap();
        assert_eq!(
            updated_backup.cloud_path.as_deref(),
            Some("Dumpster Gang/latest/slot1.sav")
        );
    }

    #[test]
    fn persist_discovery_preserves_manual_user_rename_across_rescans() {
        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();

        let custom_game = Game::new("Meu Nome Custom", Platform::Generic, None, Confidence::High);
        GamesRepo::new(&db.conn).insert(&custom_game).unwrap();

        let save_dir = dir.path().join("WeirdProject").join("Saved").join("SaveGames");
        let loc = SaveLocation::new(custom_game.id, &save_dir, SaveLocationType::Directory);
        SaveLocationsRepo::new(&db.conn).insert(&loc).unwrap();

        // Novo scan descobre o mesmo caminho como "WeirdProject"
        let rediscovered = Game::new("WeirdProject", Platform::Generic, None, Confidence::Medium);
        let rediscovered_loc = SaveLocation::new(
            rediscovered.id,
            &save_dir,
            SaveLocationType::Directory,
        );
        let result = checkpoint_discovery::DiscoveryResult {
            games: vec![rediscovered],
            save_locations: vec![rediscovered_loc],
        };

        persist_discovery_result(&db.conn, &result, None, None).unwrap();

        let all_games = GamesRepo::new(&db.conn).list_all().unwrap();
        assert_eq!(all_games.len(), 1);
        assert_eq!(all_games[0].name, "Meu Nome Custom");
    }

    #[test]
    fn validate_game_name_rejects_invalid_and_reserved_names() {
        assert!(validate_game_name("").is_err());
        assert!(validate_game_name("   ").is_err());
        assert!(validate_game_name("...").is_err());
        assert!(validate_game_name("???").is_err());
        assert!(validate_game_name("CON").is_err());
        assert!(validate_game_name("nul").is_err());
        assert_eq!(validate_game_name("  Dumpster Gang  ").unwrap(), "Dumpster Gang");
    }
}
