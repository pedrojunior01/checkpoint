pub mod emulators;
pub mod generic;
pub mod gog;
pub mod ludusavi;
pub mod manifest;
pub mod save_detector;
pub mod steam;

pub use ludusavi::LudusaviSaveDetector;
pub use save_detector::{SaveDetector, SaveDiscoveryError, SaveDiscoveryResult};

use anyhow::Result;
use checkpoint_core::models::{Game, SaveLocation, SaveLocationType};
use uuid::Uuid;

/// Fallback seguro para jogos Steam quando o manifest não mapeou ou está indisponível.
/// Procura subpastas autênticas de save no diretório de instalação ou em `Steam/userdata`.
/// NUNCA retorna a pasta raiz de instalação (`steamapps\common\<Game>`) para evitar
/// monitorar DLLs e assets gigantes (ex: arquivos `.pak` de vários GB).
fn fallback_steam_save_paths(
    install_path: Option<&std::path::PathBuf>,
    app_id: Option<u64>,
) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    if let Some(install_path) = install_path {
        for sub in &[
            "saves",
            "save",
            "saved",
            "savegames",
            "SaveData",
            "savedgames",
        ] {
            let sub_p = install_path.join(sub);
            if sub_p.exists() {
                paths.push(sub_p);
                break;
            }
        }
    }
    if paths.is_empty() {
        if let Some(id) = app_id {
            let steam_root = std::env::var("ProgramFiles(x86)")
                .map(|p| std::path::PathBuf::from(p).join("Steam"))
                .unwrap_or_else(|_| std::path::PathBuf::from(r"C:\Program Files (x86)\Steam"));
            let userdata = steam_root.join("userdata");
            if userdata.exists() {
                if let Ok(entries) = std::fs::read_dir(&userdata) {
                    for e in entries.flatten() {
                        let save_folder = e.path().join(id.to_string());
                        if save_folder.exists() {
                            let remote_sub = save_folder.join("remote");
                            if remote_sub.exists() {
                                paths.push(remote_sub);
                            } else {
                                paths.push(save_folder);
                            }
                            break;
                        }
                    }
                }
            }
        }
    }
    paths
}

fn infer_location_type(path: &std::path::Path) -> SaveLocationType {
    if checkpoint_core::path::is_glob_pattern(&path.to_string_lossy()) {
        SaveLocationType::Glob
    } else if path.is_file() || path.extension().is_some() {
        SaveLocationType::File
    } else {
        SaveLocationType::Directory
    }
}

/// Verifica se `raw_folder` (ex: `RaccoonGame`, `PioneerGame`) corresponde
/// a algum jogo oficialmente instalado no Steam/GOG (por nome, codinome conhecido,
/// pasta raiz de instalação, subpasta de projeto UE ou executável/uproject).
///
/// Retorna `Some(game)` somente quando há correspondência única e inequívoca.
pub fn match_installed_game_for_save_path<'a>(
    save_path: &std::path::Path,
    installed_games: &[(&'a Game, Option<&std::path::PathBuf>)],
) -> Option<&'a Game> {
    let raw_folder = generic::infer_raw_game_folder_name(save_path);
    if generic::is_generic_non_game_name(&raw_folder) {
        return None;
    }

    let raw_lower = raw_folder.trim().to_ascii_lowercase();
    if raw_lower.len() < 3 {
        return None;
    }

    // Subpastas estruturais genéricas que não identificam um jogo por si só dentro do install_path
    const IGNORED_INSTALL_SUBDIRS: &[&str] = &[
        "engine",
        "binaries",
        "content",
        "config",
        "saves",
        "save",
        "savegames",
        "saved",
        "data",
        "logs",
        "windows",
        "windowsnoeditor",
        "redist",
        "_commonredist",
        "directx",
        "dotnet",
        "vcredist",
        "plugins",
        "intermediate",
    ];
    if IGNORED_INSTALL_SUBDIRS.contains(&raw_lower.as_str()) {
        return None;
    }

    let codename_official = generic::resolve_known_codename(&raw_folder);
    let mut matched: Vec<&'a Game> = Vec::new();

    for &(game, install_path_opt) in installed_games {
        let mut is_match = false;

        // 1. Nome oficial traduzido por codinome coincide com o nome do jogo instalado
        if let Some(official) = codename_official {
            if game.name.eq_ignore_ascii_case(official) {
                is_match = true;
            }
        }

        // 2. Nome bruto da pasta de save coincide com o nome do jogo instalado
        if !is_match && game.name.eq_ignore_ascii_case(&raw_folder) {
            is_match = true;
        }

        // 3. Correlação física no diretório de instalação do jogo (ex.: UE <InstallDir>/<Codename>/)
        if !is_match {
            if let Some(install_path) = install_path_opt {
                if install_path.exists() {
                    if let Some(dir_name) = install_path.file_name().and_then(|n| n.to_str()) {
                        if dir_name.eq_ignore_ascii_case(&raw_folder) {
                            is_match = true;
                        }
                    }

                    if !is_match {
                        if let Ok(entries) = std::fs::read_dir(install_path) {
                            for entry in entries.flatten() {
                                let entry_name = entry.file_name();
                                let entry_str = entry_name.to_string_lossy();
                                let entry_path = entry.path();
                                if entry_path.is_dir() && entry_str.eq_ignore_ascii_case(&raw_folder)
                                {
                                    is_match = true;
                                    break;
                                }
                                if entry_path.is_file() {
                                    if let Some(ext) =
                                        entry_path.extension().and_then(|e| e.to_str())
                                    {
                                        if ext.eq_ignore_ascii_case("uproject")
                                            || ext.eq_ignore_ascii_case("exe")
                                        {
                                            if let Some(stem) =
                                                entry_path.file_stem().and_then(|s| s.to_str())
                                            {
                                                if stem.eq_ignore_ascii_case(&raw_folder) {
                                                    is_match = true;
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if is_match && !matched.iter().any(|g| g.id == game.id) {
            matched.push(game);
        }
    }

    if matched.len() == 1 {
        Some(matched[0])
    } else {
        None
    }
}

/// Resultado de uma operação de discovery.
#[derive(Debug)]
pub struct DiscoveryResult {
    pub games: Vec<Game>,
    /// Caminhos de save encontrados via Ludusavi Manifest, associados a cada jogo.
    pub save_locations: Vec<SaveLocation>,
}

/// Executa todos os detectors disponíveis e retorna os jogos e saves encontrados.
///
/// O `cache_dir` é usado para armazenar o manifest.yaml do Ludusavi.
/// Normalmente é `%APPDATA%\checkpoint\` (ou `%APPDATA%\SaveVault\`).
pub async fn run_all(cache_dir: &std::path::Path) -> Result<DiscoveryResult> {
    let mut games: Vec<Game> = Vec::new();
    let mut save_locations: Vec<SaveLocation> = Vec::new();
    let mut known_install_paths: Vec<std::path::PathBuf> = Vec::new();

    // ------------------------------------------------------------------
    // 1. Steam — com caminhos de instalação para resolução de saves
    // ------------------------------------------------------------------
    let steam_infos = match steam::SteamDetector::new().detect_with_paths().await {
        Ok(infos) => {
            tracing::info!("Steam: {} jogo(s) encontrado(s)", infos.len());
            for info in &infos {
                if let Some(ref p) = info.install_path {
                    known_install_paths.push(p.clone());
                }
            }
            infos
        }
        Err(e) => {
            tracing::warn!("Steam detector falhou: {}", e);
            vec![]
        }
    };

    // ------------------------------------------------------------------
    // 2. GOG Galaxy — via Registro do Windows ou fallback em pasta
    // ------------------------------------------------------------------
    let gog_infos = match gog::GogDetector::new().detect_with_paths().await {
        Ok(infos) => {
            tracing::info!("GOG: {} jogo(s) encontrado(s)", infos.len());
            for info in &infos {
                if let Some(ref p) = info.install_path {
                    known_install_paths.push(p.clone());
                }
            }
            infos
        }
        Err(e) => {
            tracing::warn!("GOG detector falhou: {}", e);
            vec![]
        }
    };

    // ------------------------------------------------------------------
    // 3. Emuladores (Dolphin, PCSX2, PPSSPP, RetroArch)
    // ------------------------------------------------------------------
    match emulators::EmulatorDetector::new().detect().await {
        Ok(mut found) => {
            tracing::info!("Emuladores: {} entrada(s) encontrada(s)", found.len());
            games.append(&mut found);
        }
        Err(e) => tracing::warn!("Emulator detector falhou: {}", e),
    }

    // ------------------------------------------------------------------
    // 4. Detector Genérico / Heurístico (jogos fora de lojas ou DRM-free)
    // ------------------------------------------------------------------
    let generic_detector = generic::GenericDetector::with_known_paths(known_install_paths);
    let generic_infos = match generic_detector.detect_with_locations().await {
        Ok(infos) => {
            tracing::info!("Generic: {} jogo(s)/pasta(s) encontrado(s)", infos.len());
            infos
        }
        Err(e) => {
            tracing::warn!("Generic detector falhou: {}", e);
            vec![]
        }
    };

    // ------------------------------------------------------------------
    // 5. Ludusavi Manifest — detecção e resolução de saves
    // ------------------------------------------------------------------
    match manifest::get_manifest_path(cache_dir).await {
        Ok(manifest_path) => {
            match manifest::ManifestDetector::load(&manifest_path) {
                Ok(detector) => {
                    // Resolução de saves para Steam
                    for info in &steam_infos {
                        let game = &info.game;
                        let app_id = game
                            .platform_id
                            .as_ref()
                            .and_then(|id| id.parse::<u64>().ok());
                        let ctx = manifest::PathContext::from_env(info.install_path.as_ref());

                        let mut paths = if let Some(id) = app_id {
                            detector.find_save_paths(id, &ctx)
                        } else {
                            detector.find_save_paths_by_title(&game.name, &ctx)
                        };

                        if paths.is_empty() {
                            paths = fallback_steam_save_paths(info.install_path.as_ref(), app_id);
                        }

                        for path in paths {
                            let location_type = infer_location_type(&path);

                            save_locations.push(SaveLocation {
                                id: Uuid::new_v4(),
                                game_id: game.id,
                                path,
                                location_type,
                            });
                        }

                        games.push(game.clone());
                    }

                    // Resolução de saves para GOG
                    for info in &gog_infos {
                        let game = &info.game;
                        let gog_id = game
                            .platform_id
                            .as_ref()
                            .and_then(|id| id.parse::<u64>().ok());
                        let ctx = manifest::PathContext::from_env(info.install_path.as_ref());

                        let mut paths = detector.find_save_paths_gog(gog_id, &game.name, &ctx);

                        // Se o manifest não encontrou, usa os saves locais detectados pelo registry/pasta do GOG
                        if paths.is_empty() {
                            for loc in &info.save_paths {
                                paths.push(loc.path.clone());
                            }
                        }

                        for path in paths {
                            let location_type = infer_location_type(&path);

                            save_locations.push(SaveLocation {
                                id: Uuid::new_v4(),
                                game_id: game.id,
                                path,
                                location_type,
                            });
                        }

                        games.push(game.clone());
                    }

                    // 5b. Varredura reversa pelo Ludusavi Manifest (Epic, Xbox, EA, Ubisoft, DRM-free)
                    let global_ctx = manifest::PathContext::from_env(None);
                    let mut reverse_added = 0usize;
                    for (manifest_game_name, steam_id, paths) in
                        detector.scan_existing_games(&global_ctx)
                    {
                        let already_covered = paths.iter().any(|p| {
                            let p_low = p.to_string_lossy().to_lowercase();
                            save_locations.iter().any(|existing| {
                                let ex_low = existing.path.to_string_lossy().to_lowercase();
                                ex_low.contains(&p_low) || p_low.contains(&ex_low)
                            })
                        });
                        if already_covered {
                            continue;
                        }

                        let game = Game::new(
                            manifest_game_name,
                            checkpoint_core::models::Platform::Generic,
                            steam_id.map(|id| id.to_string()),
                            checkpoint_core::models::Confidence::High,
                        );
                        let game_id = game.id;
                        for path in paths {
                            let location_type = infer_location_type(&path);
                            save_locations.push(SaveLocation {
                                id: Uuid::new_v4(),
                                game_id,
                                path,
                                location_type,
                            });
                        }
                        games.push(game);
                        reverse_added += 1;
                    }
                    if reverse_added > 0 {
                        tracing::info!(
                            "Varredura reversa (Ludusavi): {} jogo(s) extra(s) adicionado(s) (Epic/Xbox/DRM-free).",
                            reverse_added
                        );
                    }
                }
                Err(e) => {
                    tracing::warn!(
                        "Falha ao carregar manifest: {}. Saves serão detectados apenas localmente.",
                        e
                    );
                    for info in &steam_infos {
                        let app_id = info
                            .game
                            .platform_id
                            .as_ref()
                            .and_then(|id| id.parse::<u64>().ok());
                        for path in fallback_steam_save_paths(info.install_path.as_ref(), app_id) {
                            let location_type = infer_location_type(&path);
                            save_locations.push(SaveLocation {
                                id: Uuid::new_v4(),
                                game_id: info.game.id,
                                path,
                                location_type,
                            });
                        }
                        games.push(info.game.clone());
                    }
                    for info in &gog_infos {
                        save_locations.extend(info.save_paths.clone());
                        games.push(info.game.clone());
                    }
                }
            }
        }
        Err(e) => {
            tracing::warn!(
                "Manifest indisponível: {}. Saves serão detectados apenas localmente.",
                e
            );
            for info in &steam_infos {
                let app_id = info
                    .game
                    .platform_id
                    .as_ref()
                    .and_then(|id| id.parse::<u64>().ok());
                for path in fallback_steam_save_paths(info.install_path.as_ref(), app_id) {
                    let location_type = infer_location_type(&path);
                    save_locations.push(SaveLocation {
                        id: Uuid::new_v4(),
                        game_id: info.game.id,
                        path,
                        location_type,
                    });
                }
                games.push(info.game.clone());
            }
            for info in &gog_infos {
                save_locations.extend(info.save_paths.clone());
                games.push(info.game.clone());
            }
        }
    }

    // ------------------------------------------------------------------
    // 6. Adiciona jogos e locais do Detector Genérico (Com Deduplicação e Correlação Steam/GOG)
    // ------------------------------------------------------------------
    let installed_game_refs: Vec<(&Game, Option<&std::path::PathBuf>)> = steam_infos
        .iter()
        .map(|s| (&s.game, s.install_path.as_ref()))
        .chain(gog_infos.iter().map(|g| (&g.game, g.install_path.as_ref())))
        .collect();

    let mut generic_duplicates_skipped = 0usize;
    for mut info in generic_infos {
        let mut is_duplicate = false;
        for loc in &info.save_locations {
            for existing in &save_locations {
                let existing_str = existing.path.to_string_lossy().to_lowercase();
                let loc_str = loc.path.to_string_lossy().to_lowercase();
                if existing_str.contains(&loc_str) || loc_str.contains(&existing_str) {
                    is_duplicate = true;
                    break;
                }
            }
            if is_duplicate {
                break;
            }
        }

        if is_duplicate {
            generic_duplicates_skipped += 1;
            tracing::debug!(
                "Jogo genérico '{}' ignorado por sobrepor caminho de jogo oficial.",
                info.game.name
            );
            continue;
        }

        // Tenta correlacionar o save genérico (ex: AppData\Local\RaccoonGame\Saved\SaveGames)
        // com algum jogo instalado da Steam ou GOG (ex: steamapps\common\Dumpster Gang\RaccoonGame)
        let matched_official = info.save_locations.iter().find_map(|loc| {
            match_installed_game_for_save_path(&loc.path, &installed_game_refs)
        });

        if let Some(official_game) = matched_official {
            tracing::info!(
                "Generic '{}' associado automaticamente ao jogo oficial '{}' ({:?}).",
                info.game.name,
                official_game.name,
                official_game.platform
            );
            for loc in &mut info.save_locations {
                loc.game_id = official_game.id;
            }
            save_locations.extend(info.save_locations);
        } else {
            save_locations.extend(info.save_locations);
            games.push(info.game);
        }
    }
    if generic_duplicates_skipped > 0 {
        tracing::info!(
            "Generic: {} entrada(s) duplicada(s) ignorada(s) por já estarem cobertas por jogos oficiais.",
            generic_duplicates_skipped
        );
    }

    tracing::info!(
        "Discovery concluído: {} jogo(s), {} caminho(s) de save detectado(s).",
        games.len(),
        save_locations.len()
    );

    Ok(DiscoveryResult {
        games,
        save_locations,
    })
}

/// Conecta os jogos encontrados pelo Game Discovery ao Save Discovery,
/// retornando todos os locais de save descobertos pelo detector fornecido.
pub fn discover_saves_for_games<D: SaveDetector>(
    games: &[Game],
    detector: &D,
) -> Vec<checkpoint_core::models::SaveLocation> {
    let mut all_locations = Vec::new();
    for game in games {
        match detector.detect_save_locations(game) {
            Ok(result) => {
                all_locations.extend(result.into_locations());
            }
            Err(e) => {
                tracing::warn!("Erro ao descobrir saves para '{}': {}", game.name, e);
            }
        }
    }
    all_locations
}

#[cfg(test)]
mod tests;
