use super::resolver::{resolve_paths, PathContext};
use super::types::GameEntry;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tracing::{debug, info};

/// Cache JSON compacto contendo apenas jogos com regras de save para Windows,
/// acelerando o carregamento de ~7,5s (YAML 17MB) para ~0,1s.
#[derive(Serialize, Deserialize)]
struct FastManifestCache {
    source_size_bytes: u64,
    steam_index: HashMap<u64, String>,
    gog_index: HashMap<u64, String>,
    games: HashMap<String, GameEntry>,
}

/// Detector de saves via Ludusavi Manifest.
pub struct ManifestDetector {
    /// Índice: steam_app_id → nome do jogo no manifest.
    steam_index: HashMap<u64, String>,
    /// Índice: gog_id → nome do jogo no manifest.
    gog_index: HashMap<u64, String>,
    /// Jogos do manifest, indexados pelo nome.
    games: HashMap<String, GameEntry>,
}

impl ManifestDetector {
    /// Carrega e indexa o manifest a partir do cache JSON rápido (se válido) ou do YAML no disco.
    pub fn load(manifest_path: &Path) -> Result<Self> {
        let source_size_bytes = std::fs::metadata(manifest_path)?.len();
        let fast_cache_path = manifest_path.with_extension("win_index.json");

        // 1. Tenta carregar do índice JSON compacto (Windows-only) se o tamanho do YAML não mudou
        if fast_cache_path.exists() {
            if let Ok(json_str) = std::fs::read_to_string(&fast_cache_path) {
                if let Ok(cached) = serde_json::from_str::<FastManifestCache>(&json_str) {
                    if cached.source_size_bytes == source_size_bytes {
                        info!(
                            "Manifest carregado do índice rápido: {} jogos Windows ({} Steam, {} GOG).",
                            cached.games.len(),
                            cached.steam_index.len(),
                            cached.gog_index.len()
                        );
                        return Ok(Self {
                            steam_index: cached.steam_index,
                            gog_index: cached.gog_index,
                            games: cached.games,
                        });
                    }
                }
            }
        }

        let size_mb = source_size_bytes as f64 / 1_048_576.0;
        info!(
            "Carregando manifest YAML ({:.1} MB) e gerando índice rápido...",
            size_mb
        );

        let content = std::fs::read_to_string(manifest_path)?;

        // Parsear primeiro como mapa de Values para ter fallback por jogo
        let raw: HashMap<String, serde_yaml_ng::Value> = serde_yaml_ng::from_str(&content)?;

        let mut games: HashMap<String, GameEntry> = HashMap::new();
        let mut steam_index: HashMap<u64, String> = HashMap::new();
        let mut gog_index: HashMap<u64, String> = HashMap::new();
        let mut skipped = 0usize;

        for (name, value) in raw {
            match serde_yaml_ng::from_value::<GameEntry>(value) {
                Ok(mut entry) => {
                    // Filtra apenas regras de save aplicáveis ao Windows para manter o índice enxuto e rápido
                    entry
                        .files
                        .retain(|_, fe| fe.has_save_tag() && fe.is_applicable_windows());
                    if entry.files.is_empty() {
                        continue;
                    }
                    // Indexar pelo Steam AppID se disponível
                    if let Some(steam_id) = entry.steam.as_ref().and_then(|s| s.id) {
                        steam_index.insert(steam_id, name.clone());
                    }
                    // Indexar pelo GOG ID se disponível
                    if let Some(gog_id) = entry.gog.as_ref().and_then(|g| g.id) {
                        gog_index.insert(gog_id, name.clone());
                    }
                    games.insert(name, entry);
                }
                Err(_) => {
                    skipped += 1;
                    debug!("Entrada ignorada no manifest: {}", name);
                }
            }
        }

        info!(
            "Manifest carregado: {} jogos Windows indexados ({} Steam, {} GOG, {} ignorados).",
            games.len(),
            steam_index.len(),
            gog_index.len(),
            skipped
        );

        // Salva índice rápido para inicializações futuras (< 0,2s)
        let fast_cache = FastManifestCache {
            source_size_bytes,
            steam_index,
            gog_index,
            games,
        };
        if let Ok(serialized) = serde_json::to_string(&fast_cache) {
            let _ = std::fs::write(&fast_cache_path, serialized);
        }

        Ok(Self {
            steam_index: fast_cache.steam_index,
            gog_index: fast_cache.gog_index,
            games: fast_cache.games,
        })
    }

    /// Retorna os caminhos de save para um jogo Steam, resolvendo placeholders.
    pub fn find_save_paths(&self, steam_app_id: u64, ctx: &PathContext) -> Vec<PathBuf> {
        let game_name = match self.steam_index.get(&steam_app_id) {
            Some(n) => n,
            None => return vec![],
        };

        let entry = match self.games.get(game_name) {
            Some(e) => e,
            None => return vec![],
        };

        let mut paths = Vec::new();

        for (template, file_entry) in &entry.files {
            if !file_entry.has_save_tag() {
                continue;
            }
            if !file_entry.is_applicable_windows_steam() {
                continue;
            }
            let resolved_list = resolve_paths(template, ctx);
            for resolved in resolved_list {
                debug!("[{}] {} → {}", game_name, template, resolved.display());
                paths.push(resolved);
            }
        }

        if !paths.is_empty() {
            info!(
                "Manifest: {} caminho(s) de save para '{}' (AppID {}).",
                paths.len(),
                game_name,
                steam_app_id
            );
        }

        paths
    }

    /// Retorna os caminhos de save para um jogo GOG, resolvendo placeholders.
    pub fn find_save_paths_gog(
        &self,
        gog_id: Option<u64>,
        title: &str,
        ctx: &PathContext,
    ) -> Vec<PathBuf> {
        // Tenta achar por GOG ID primeiro
        let game_entry = gog_id
            .and_then(|id| self.gog_index.get(&id))
            .and_then(|name| self.games.get(name))
            .or_else(|| self.find_entry_by_title(title));

        let entry = match game_entry {
            Some(e) => e,
            None => return vec![],
        };

        let mut paths = Vec::new();

        for (template, file_entry) in &entry.files {
            if !file_entry.has_save_tag() {
                continue;
            }
            if !file_entry.is_applicable_windows_gog() && !file_entry.is_applicable_windows() {
                continue;
            }
            let resolved_list = resolve_paths(template, ctx);
            for resolved in resolved_list {
                debug!("[GOG: {}] {} → {}", title, template, resolved.display());
                paths.push(resolved);
            }
        }

        if !paths.is_empty() {
            info!(
                "Manifest: {} caminho(s) de save para GOG '{}'.",
                paths.len(),
                title
            );
        }

        paths
    }

    /// Busca saves no manifest pelo título do jogo (para jogos genéricos ou sem AppID).
    pub fn find_save_paths_by_title(&self, title: &str, ctx: &PathContext) -> Vec<PathBuf> {
        let entry = match self.find_entry_by_title(title) {
            Some(e) => e,
            None => return vec![],
        };

        let mut paths = Vec::new();

        for (template, file_entry) in &entry.files {
            if !file_entry.has_save_tag() || !file_entry.is_applicable_windows() {
                continue;
            }
            let resolved_list = resolve_paths(template, ctx);
            for resolved in resolved_list {
                paths.push(resolved);
            }
        }

        paths
    }

    fn find_entry_by_title(&self, query: &str) -> Option<&GameEntry> {
        if let Some(e) = self.games.get(query) {
            return Some(e);
        }
        self.games.iter().find_map(|(name, entry)| {
            if name.eq_ignore_ascii_case(query) {
                Some(entry)
            } else {
                None
            }
        })
    }

    /// Varredura reversa (estilo Ludusavi): percorre jogos conhecidos no manifest
    /// cujos caminhos de save NÃO dependem da pasta de instalação (`<root>`/`<base>`)
    /// e verifica quais existem fisicamente no disco.
    ///
    /// Detecta automaticamente jogos da Epic Games, Xbox/Game Pass, EA App, Ubisoft,
    /// DRM-free e jogos já desinstalados com saves preservados, com altíssima precisão.
    pub fn scan_existing_games(
        &self,
        ctx: &PathContext,
    ) -> Vec<(String, Option<u64>, Vec<PathBuf>)> {
        let protected_roots: Vec<String> = vec![
            ctx.appdata.to_lowercase(),
            ctx.local_appdata.to_lowercase(),
            format!("{}\\appdata\\locallow", ctx.home.to_lowercase()),
            ctx.documents.to_lowercase(),
            ctx.home.to_lowercase(),
            format!("{}\\saved games", ctx.home.to_lowercase()),
            format!("{}\\my games", ctx.documents.to_lowercase()),
        ];

        let mut found = Vec::new();

        for (game_name, entry) in &self.games {
            let mut valid_paths: Vec<PathBuf> = Vec::new();

            for (template, file_entry) in &entry.files {
                if !file_entry.has_save_tag() || !file_entry.is_applicable_windows() {
                    continue;
                }
                // Ignora regras que dependem de pasta de instalação ou curingas genéricos demais
                if template.contains("<root>")
                    || template.contains("<base>")
                    || template.contains("<storeUserId>")
                    || template.contains('*')
                {
                    continue;
                }

                for resolved in resolve_paths(template, ctx) {
                    let norm = resolved
                        .to_string_lossy()
                        .trim_end_matches('\\')
                        .to_lowercase();
                    if protected_roots.contains(&norm) {
                        continue;
                    }
                    if !resolved.exists() {
                        continue;
                    }
                    // Se for diretório, exige que tenha ao menos 1 arquivo/subpasta dentro
                    if resolved.is_dir() {
                        let has_content = std::fs::read_dir(&resolved)
                            .ok()
                            .and_then(|mut it| it.next())
                            .is_some();
                        if !has_content {
                            continue;
                        }
                    }
                    if !valid_paths.contains(&resolved) {
                        valid_paths.push(resolved);
                    }
                }
            }

            if !valid_paths.is_empty() {
                let steam_id = entry.steam.as_ref().and_then(|s| s.id);
                found.push((game_name.clone(), steam_id, valid_paths));
            }
        }

        info!(
            "Manifest (varredura reversa): {} jogo(s) com saves existentes detectado(s) no disco.",
            found.len()
        );
        found
    }

    /// Retorna o número de jogos com Steam AppID indexados.
    pub fn indexed_count(&self) -> usize {
        self.steam_index.len()
    }
}
