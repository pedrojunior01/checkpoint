//! Detector Genérico: heurística para jogos fora do Ludusavi Manifest.
//!
//! ## Estratégia (Seção 10 do MVP Spec):
//! **Preferir falsos negativos a falsos positivos.**
//!
//! Varre pastas de alta probabilidade de saves (`Documents`, `AppData/Local`,
//! `AppData/Roaming`) buscando por subpastas que contenham arquivos com extensões
//! típicas de save game (`.sav`, `.dat`, `.save`, `.sg*`, `.gam`, `.slot`).
//!
//! Só retorna entradas quando a evidência é **forte**:
//! - A pasta contém ≥ 2 arquivos de save, **ou**
//! - A pasta contém um arquivo de save com nome que sugere progresso (`save01`, `slot_1`, etc.)
//!
//! Jogos já detectados por Steam, GOG ou Emuladores NÃO são re-detectados
//! (o caller é responsável por deduplicar).

use anyhow::Result;
use checkpoint_core::models::{Confidence, Game, Platform, SaveLocation, SaveLocationType};
use std::path::{Path, PathBuf};
use tracing::{debug, info};
use uuid::Uuid;
use walkdir::WalkDir;

/// Extensões de arquivo que indicam save games com alta probabilidade.
const SAVE_EXTENSIONS: &[&str] = &[
    "sav", "save", "sl2", "sg", "sg0", "sg1", "sg2", "sg3", "slot", "gam", "savegame", "sfs", "dat",
];

/// Palavras-chave em nomes de pasta que indicam diretório de saves.
const SAVE_DIR_HINTS: &[&str] = &[
    "save",
    "saves",
    "savegame",
    "savegames",
    "savedgame",
    "savedgames",
    "slot",
    "slots",
    "progress",
    "checkpoint",
];

/// Número mínimo de arquivos de save em uma pasta para ser considerada candidata.
const MIN_SAVE_FILES: usize = 2;

/// Profundidade máxima de varredura dentro de cada pasta-raiz.
const MAX_SCAN_DEPTH: usize = 3;

/// Resultado de um jogo detectado pelo heuristic scanner.
pub struct GenericGameInfo {
    pub game: Game,
    pub save_locations: Vec<SaveLocation>,
}

#[derive(Default)]
pub struct GenericDetector {
    /// Pastas que já foram detectadas por outros detectors (para evitar duplicatas).
    known_install_paths: Vec<PathBuf>,
}

impl GenericDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cria o detector com caminhos de jogos já conhecidos (para evitar duplicatas).
    pub fn with_known_paths(known_install_paths: Vec<PathBuf>) -> Self {
        Self {
            known_install_paths,
        }
    }

    /// Detecta jogos genéricos retornando apenas `Game` (compatível com o orchestrator).
    pub async fn detect(&self) -> Result<Vec<Game>> {
        let infos = self.detect_with_locations().await?;
        Ok(infos.into_iter().map(|i| i.game).collect())
    }

    /// Detecta jogos genéricos com seus caminhos de save.
    pub async fn detect_with_locations(&self) -> Result<Vec<GenericGameInfo>> {
        let scan_roots = build_scan_roots();
        let mut results = Vec::new();
        let mut seen_paths: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();

        for root in &scan_roots {
            if !root.exists() {
                debug!(
                    "Generic: pasta de varredura '{}' não existe, pulando.",
                    root.display()
                );
                continue;
            }

            debug!("Generic: varrendo '{}'...", root.display());
            let candidates = find_save_candidates(root, MAX_SCAN_DEPTH);

            for candidate in candidates {
                // Evita duplicar a mesma pasta
                if seen_paths.contains(&candidate.path) {
                    continue;
                }

                // Evita re-detectar jogos já encontrados pelo Steam ou GOG
                if self.is_inside_known_install(&candidate.path) {
                    debug!(
                        "Generic: '{}' já coberto por outro detector, ignorando.",
                        candidate.path.display()
                    );
                    continue;
                }

                seen_paths.insert(candidate.path.clone());

                // Nome do jogo inferido pelo nome da pasta-pai da pasta de saves
                let game_name = infer_game_name(&candidate.path);
                if is_generic_non_game_name(&game_name) {
                    debug!(
                        "Generic: descartando candidato com nome genérico '{}' ({}).",
                        game_name,
                        candidate.path.display()
                    );
                    continue;
                }
                let confidence = candidate.confidence;

                debug!(
                    "Generic: candidato '{}' ({} arquivos de save, confiança: {:?})",
                    game_name, candidate.save_file_count, confidence
                );

                let game = Game::new(game_name, Platform::Generic, None, confidence);
                let game_id = game.id;

                let loc = SaveLocation {
                    id: Uuid::new_v4(),
                    game_id,
                    path: candidate.path.clone(),
                    location_type: if candidate.is_directory {
                        SaveLocationType::Directory
                    } else {
                        SaveLocationType::File
                    },
                };

                results.push(GenericGameInfo {
                    game,
                    save_locations: vec![loc],
                });
            }
        }

        info!(
            "Generic: {} candidato(s) de save detectado(s).",
            results.len()
        );
        Ok(results)
    }

    fn is_inside_known_install(&self, path: &Path) -> bool {
        self.known_install_paths
            .iter()
            .any(|known| path.starts_with(known))
    }
}

// ---------------------------------------------------------------------------
// Candidate: pasta candidata a conter saves de um jogo
// ---------------------------------------------------------------------------

struct SaveCandidate {
    path: PathBuf,
    save_file_count: usize,
    confidence: Confidence,
    is_directory: bool,
}

// ---------------------------------------------------------------------------
// Lógica principal de varredura
// ---------------------------------------------------------------------------

/// Constrói a lista de pastas raiz para varredura baseada em variáveis de ambiente.
fn build_scan_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();

    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let localappdata = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let userprofile = std::env::var("USERPROFILE").unwrap_or_default();

    // AppData/Roaming — localização mais comum para saves no Windows
    if !appdata.is_empty() {
        roots.push(PathBuf::from(&appdata));
    }

    // AppData/Local — usado por vários jogos indie e Unity
    if !localappdata.is_empty() {
        roots.push(PathBuf::from(&localappdata));
    }

    // AppData/LocalLow — usado por centenas de jogos feitos em Unity (ex: Subnautica, Cult of the Lamb, Valheim)
    if !userprofile.is_empty() {
        let locallow = PathBuf::from(&userprofile).join("AppData").join("LocalLow");
        if locallow.exists() {
            roots.push(locallow);
        }

        // Documents (incluindo redirecionamentos do OneDrive comuns no Windows PT-BR e EN)
        let doc_candidates = [
            PathBuf::from(&userprofile).join("Documents"),
            PathBuf::from(&userprofile)
                .join("OneDrive")
                .join("Documents"),
            PathBuf::from(&userprofile)
                .join("OneDrive")
                .join("Documentos"),
            PathBuf::from(&userprofile).join("Saved Games"),
            PathBuf::from(&userprofile).join("Jogos Salvos"),
            PathBuf::from(&userprofile).join("My Games"),
        ];

        for d in doc_candidates {
            if d.exists() && !roots.contains(&d) {
                roots.push(d);
            }
        }
    }

    roots
}

/// Varre uma pasta raiz recursivamente até `max_depth` e retorna candidatas.
fn find_save_candidates(root: &Path, max_depth: usize) -> Vec<SaveCandidate> {
    let mut candidates = Vec::new();

    for entry in WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_dir())
    {
        let path = entry.path();

        // Ignora a própria raiz
        if path == root {
            continue;
        }

        // Descarta pastas de sistema ou temporárias conhecidas
        if should_skip_dir(path, root) {
            continue;
        }

        // Pontuação baseada no nome da pasta
        let name_score = score_dir_name(path);

        // Conta arquivos de save dentro desta pasta (sem entrar em subpastas)
        let (save_count, has_hint_name) = count_save_files_in_dir(path);

        // Critérios de elegibilidade:
        // 1. Pasta tem nome que sugere saves (saves/, savegames/) + pelo menos 1 arquivo
        // 2. Pasta tem ≥ MIN_SAVE_FILES arquivos de save
        // 3. Tem ≥ 1 arquivo com nome que sugere slot/save + extensão válida
        let qualifies = (name_score > 0 && save_count >= 1)
            || save_count >= MIN_SAVE_FILES
            || (has_hint_name && save_count >= 1);

        if !qualifies {
            continue;
        }

        let confidence = if name_score > 0 && save_count >= MIN_SAVE_FILES {
            Confidence::High
        } else if name_score > 0 || save_count >= MIN_SAVE_FILES {
            Confidence::Medium
        } else {
            Confidence::Low
        };

        candidates.push(SaveCandidate {
            path: path.to_path_buf(),
            save_file_count: save_count,
            confidence,
            is_directory: true,
        });
    }

    candidates
}

/// Conta arquivos de save na pasta (sem recursão) e verifica nomes sugestivos.
/// Retorna `(contagem, tem_nome_sugestivo)`.
fn count_save_files_in_dir(dir: &Path) -> (usize, bool) {
    let read_dir = match std::fs::read_dir(dir) {
        Ok(d) => d,
        Err(_) => return (0, false),
    };

    let mut count = 0usize;
    let mut has_hint = false;

    for entry in read_dir.filter_map(|e| e.ok()) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let file_name_lower = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();

        // Pastas que contêm executáveis, DLLs ou código-fonte são diretórios de software/dev, não de saves
        if matches!(
            ext.as_str(),
            "exe" | "dll" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "map" | "py" | "rs"
        ) || file_name_lower == "package.json"
            || file_name_lower == "cargo.toml"
            || file_name_lower == "pyproject.toml"
        {
            return (0, false);
        }

        // Ignora arquivos .dat típicos de runtimes Chromium/Electron/Windows (ex: icudtl.dat)
        if file_name_lower == "icudtl.dat" || file_name_lower.starts_with("ntuser") {
            continue;
        }

        if SAVE_EXTENSIONS.contains(&ext.as_str()) {
            // Verifica se o nome do arquivo sugere um slot de save
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();

            let file_has_save_hint = stem.contains("save")
                || stem.contains("slot")
                || stem.contains("quicksave")
                || stem.contains("autosave")
                || stem.contains("profile")
                || stem.contains("progress")
                || stem
                    .chars()
                    .last()
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false);

            // Extensão `.dat` é muito genérica fora de pastas de save; exige hint no nome do arquivo ou pasta
            if ext == "dat" && !file_has_save_hint && score_dir_name(dir) == 0 {
                continue;
            }

            count += 1;

            if file_has_save_hint {
                has_hint = true;
            }
        }
    }

    (count, has_hint)
}

/// Pontuação do nome do diretório: quantos hints de save o nome contém.
fn score_dir_name(path: &Path) -> usize {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();

    SAVE_DIR_HINTS
        .iter()
        .filter(|hint| name.contains(*hint))
        .count()
}

/// Decide se um diretório ou algum ancestral deve ser pulado na varredura.
fn should_skip_dir(path: &Path, root: &Path) -> bool {
    let relative = path.strip_prefix(root).unwrap_or(path);

    let skip_list = [
        "microsoft",
        "windows",
        "system32",
        "syswow64",
        "temp",
        "tmp",
        "cache",
        "log",
        "logs",
        "crash",
        "crashdumps",
        "nvidia",
        "amd",
        "intel",
        "discord",
        "slack",
        "teams",
        "zoom",
        "chrome",
        "firefox",
        "edge",
        "opera",
        "vivaldi",
        "spotify",
        "steam",
        "steamapps",
        "gog galaxy",
        "epic games",
        "origin",
        "ea",
        "ubisoft",
        "blizzard",
        "battlenet",
        "rockstar",
        "2k games",
        ".git",
        "node_modules",
        "target",
        "debug",
        "release",
        "assembly",
        "icloud",
        "dropbox",
        "onedrive",
        "utorrent",
        "bittorrent",
        "telegram",
        "obs-studio",
        "obs",
        "comfy",
        "wtablet",
        "whatsapp",
        "postman",
        "vlc",
        "docker",
        "google",
        "drivefs",
        "savevault",
        "checkpoint",
        "ebwebview",
        "webview2",
        "electron",
        "cursor",
        "code",
        "programs",
        "packages",
        "antigravity",
        "winget",
        "mozilla",
        "bravesoftware",
        "adobe",
        "jetbrains",
        "python",
        "pip",
        "npm",
        "npm-cache",
        "pnpm",
        "yarn",
        "cargo",
        "rustup",
        "vscode",
        "embody",
        "razer",
        "logitech",
        "corsair",
        "steelseries",
        "overwolf",
    ];

    for comp in relative.components() {
        let name = comp.as_os_str().to_string_lossy().to_lowercase();
        if skip_list.iter().any(|s| name == *s || name.contains(s)) {
            return true;
        }
    }
    false
}

/// Subpastas estruturais que NÃO devem virar o nome do jogo (o detector sobe um nível
/// para buscar o nome da pasta-pai real do jogo, preservando a pasta de save original).
const STRUCTURAL_SUBDIRS: &[&str] = &[
    "saved",
    "data",
    "runtime",
    "config",
    "configs",
    "local",
    "user",
    "users",
    "userdata",
    "profile",
    "profiles",
    "common",
    "shared",
    "engine",
    "content",
    "binaries",
    "win64",
    "win32",
    "windows",
    "windowsnoeditor",
    "defaultcompany",
    "steam",
    "epic",
    "gog",
    "remote",
];

/// Nomes genéricos de raízes do Windows ou categorias que nunca representam um jogo real.
pub fn is_generic_non_game_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "" | "appdata"
            | "local"
            | "locallow"
            | "roaming"
            | "documents"
            | "documentos"
            | "saved games"
            | "jogos salvos"
            | "my games"
            | "users"
            | "user"
            | "public"
            | "programdata"
            | "data"
            | "runtime"
            | "saved"
            | "saves"
            | "savegames"
            | "common"
            | "shared"
            | "config"
            | "jogo desconhecido"
    )
}

/// Traduz codinomes conhecidos de projetos Unreal Engine / abreviações de estúdio
/// para o nome comercial oficial do jogo.
pub fn resolve_known_codename(raw_name: &str) -> Option<&'static str> {
    let lower = raw_name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "pioneergame" | "pioneer" => Some("ARC Raiders"),
        "raccoongame" | "raccoon" => Some("Dumpster Gang"),
        "discovery" => Some("THE FINALS"),
        "kofxv" | "kof xv" => Some("THE KING OF FIGHTERS XV"),
        "rsdragonwilds" | "dragonwilds" => Some("RuneScape: Dragonwilds"),
        "mortalshell2" => Some("Mortal Shell II"),
        "mortalshell" => Some("Mortal Shell"),
        "spacemarine2" => Some("Warhammer 40,000: Space Marine 2"),
        "armoredcore6" | "armoredcorevi" => Some("ARMORED CORE VI FIRES OF RUBICON"),
        "eldenring" => Some("ELDEN RING"),
        "streetfighter6" | "sf6" => Some("Street Fighter 6"),
        "aion2" => Some("AION 2"),
        _ => None,
    }
}

/// Extrai o nome bruto da pasta-raiz do jogo a partir de um caminho de save,
/// subindo por subpastas estruturais (ex: `Saved/SaveGames`) e slots numéricos,
/// sem aplicar tradução de codinome.
pub fn infer_raw_game_folder_name(save_path: &Path) -> String {
    let mut current = save_path;

    loop {
        let name = current
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        let lower = name.to_ascii_lowercase();
        let is_numeric = !name.is_empty() && name.chars().all(|c| c.is_ascii_digit());
        let has_save_hint = SAVE_DIR_HINTS.iter().any(|h| lower.contains(h));
        let is_structural = STRUCTURAL_SUBDIRS.contains(&lower.as_str());

        // Se o nome da pasta é puramente numérico (slot), hint de save ou subpasta estrutural (ex: Data, Saved), sobe um nível
        if is_numeric || has_save_hint || is_structural {
            match current.parent() {
                Some(p) if p != current => {
                    current = p;
                    continue;
                }
                _ => break,
            }
        }

        if !name.is_empty() {
            return name;
        }

        break;
    }

    save_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Jogo Desconhecido")
        .to_string()
}

/// Infere o nome de um jogo pelo nome da pasta-pai da pasta de saves.
///
/// Ex: `Documents/The Witcher 3/saves/` → "The Witcher 3"
/// Ex: `AppData/Local/MeuJogo/Data/` → "MeuJogo" (sem bloquear a pasta de save `Data`)
/// Ex: `AppData/Local/PioneerGame/Saved/SaveGames/` → "ARC Raiders"
pub fn infer_game_name(save_path: &Path) -> String {
    let raw = infer_raw_game_folder_name(save_path);
    resolve_known_codename(&raw).unwrap_or(&raw).to_string()
}

// ---------------------------------------------------------------------------
// Testes
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[tokio::test]
    async fn generic_detector_returns_ok_always() {
        let detector = GenericDetector::new();
        let result = detector.detect().await;
        assert!(result.is_ok());
    }

    #[test]
    fn score_dir_name_returns_zero_for_unrelated_dirs() {
        assert_eq!(score_dir_name(Path::new("/some/path/textures")), 0);
        assert_eq!(score_dir_name(Path::new("/some/path/audio")), 0);
    }

    #[test]
    fn score_dir_name_returns_nonzero_for_save_dirs() {
        assert!(score_dir_name(Path::new("/game/saves")) > 0);
        assert!(score_dir_name(Path::new("/game/savegames")) > 0);
        assert!(score_dir_name(Path::new("/game/SaveGames")) > 0);
    }

    #[test]
    fn should_skip_dir_returns_true_for_system_dirs() {
        let root = Path::new(r"C:\Users\foo\AppData");
        assert!(should_skip_dir(
            Path::new(r"C:\Users\foo\AppData\Roaming\Microsoft"),
            root
        ));
        assert!(should_skip_dir(
            Path::new(r"C:\Users\foo\AppData\Local\Discord"),
            root
        ));
        assert!(should_skip_dir(
            Path::new(r"C:\Users\foo\AppData\Steam\steamapps"),
            root
        ));
    }

    #[test]
    fn should_skip_dir_returns_false_for_game_dirs() {
        let root = Path::new(r"C:\Users\foo");
        assert!(!should_skip_dir(
            Path::new(r"C:\Users\foo\Documents\The Witcher 3"),
            root
        ));
        assert!(!should_skip_dir(
            Path::new(r"C:\Users\foo\AppData\Roaming\Hollow Knight"),
            root
        ));
    }

    #[test]
    fn count_save_files_finds_sav_and_dat_files() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("save01.sav"), b"data").unwrap();
        fs::write(dir.path().join("save02.sav"), b"data").unwrap();
        fs::write(dir.path().join("config.ini"), b"settings").unwrap();

        let (count, has_hint) = count_save_files_in_dir(dir.path());
        assert_eq!(count, 2);
        assert!(has_hint);
    }

    #[test]
    fn count_save_files_ignores_non_save_extensions() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("texture.png"), b"data").unwrap();
        fs::write(dir.path().join("shader.glsl"), b"data").unwrap();

        let (count, _) = count_save_files_in_dir(dir.path());
        assert_eq!(count, 0);
    }

    #[test]
    fn infer_game_name_strips_save_folder_name() {
        let path = PathBuf::from(r"C:\Users\foo\Documents\Hollow Knight\saves");
        assert_eq!(infer_game_name(&path), "Hollow Knight");
    }

    #[test]
    fn infer_game_name_skips_numeric_slot_and_save_dir() {
        let path = PathBuf::from(r"C:\Users\foo\AppData\Roaming\10tons\DYSMANTLE\save\0");
        assert_eq!(infer_game_name(&path), "DYSMANTLE");
    }

    #[test]
    fn infer_game_name_returns_folder_when_no_parent() {
        let path = PathBuf::from("saves");
        // Não entra em pânico mesmo sem pasta pai
        let name = infer_game_name(&path);
        assert!(!name.is_empty());
    }

    #[test]
    fn find_save_candidates_detects_saves_dir() {
        let root = tempdir().unwrap();
        let game_dir = root.path().join("Hollow Knight");
        let saves_dir = game_dir.join("saves");
        fs::create_dir_all(&saves_dir).unwrap();

        // Cria arquivos de save suficientes para atender ao critério
        for i in 0..3 {
            fs::write(saves_dir.join(format!("save{}.sav", i)), b"data").unwrap();
        }

        let candidates = find_save_candidates(root.path(), 4);
        assert!(
            candidates.iter().any(|c| c.path == saves_dir),
            "Expected saves dir to be detected, candidates: {:?}",
            candidates.iter().map(|c| &c.path).collect::<Vec<_>>()
        );
    }

    #[test]
    fn find_save_candidates_skips_system_dirs() {
        let root = tempdir().unwrap();
        let ms_dir = root.path().join("Microsoft").join("saves");
        fs::create_dir_all(&ms_dir).unwrap();
        fs::write(ms_dir.join("save.sav"), b"data").unwrap();
        fs::write(ms_dir.join("save2.sav"), b"data").unwrap();

        let candidates = find_save_candidates(root.path(), 4);
        assert!(
            !candidates.iter().any(|c| c.path == ms_dir),
            "Microsoft dir should be skipped"
        );
    }

    #[test]
    fn generic_detector_skips_known_install_paths() {
        let root = tempdir().unwrap();
        let game_dir = root.path().join("MyGame").join("saves");
        std::fs::create_dir_all(&game_dir).unwrap();
        for i in 0..3 {
            fs::write(game_dir.join(format!("slot{}.sav", i)), b"data").unwrap();
        }

        let detector = GenericDetector::with_known_paths(vec![root.path().to_path_buf()]);
        let candidates = find_save_candidates(root.path(), 4);
        let filtered: Vec<_> = candidates
            .into_iter()
            .filter(|c| !detector.is_inside_known_install(&c.path))
            .collect();

        assert!(filtered.is_empty(), "Known install paths should be skipped");
    }

    #[test]
    fn find_save_candidates_skips_programs_and_dev_dirs() {
        let root = tempdir().unwrap();

        // 1. Pasta AppData\Local\Programs com app Electron (icudtl.dat + .exe)
        let ide_dir = root.path().join("Programs").join("Antigravity IDE");
        fs::create_dir_all(&ide_dir).unwrap();
        fs::write(ide_dir.join("icudtl.dat"), b"icu").unwrap();
        fs::write(ide_dir.join("app.exe"), b"exe").unwrap();

        // 2. Pasta genérica contendo arquivos JS/TS e package.json com .dat
        let js_dir = root.path().join("SomeTool").join("data");
        fs::create_dir_all(&js_dir).unwrap();
        fs::write(js_dir.join("package.json"), b"{}").unwrap();
        fs::write(js_dir.join("index.js"), b"console.log(1)").unwrap();
        fs::write(js_dir.join("save1.dat"), b"x").unwrap();
        fs::write(js_dir.join("save2.dat"), b"y").unwrap();

        // 3. Pasta genérica com .dat genéricos sem hint de save
        let random_dir = root.path().join("RandomApp").join("store");
        fs::create_dir_all(&random_dir).unwrap();
        fs::write(random_dir.join("metadata.dat"), b"x").unwrap();
        fs::write(random_dir.join("index.dat"), b"y").unwrap();

        let candidates = find_save_candidates(root.path(), 4);
        assert!(
            candidates.is_empty(),
            "Pastas de programas/dev/dat genéricos não devem ser detectadas como jogos: {:?}",
            candidates.iter().map(|c| &c.path).collect::<Vec<_>>()
        );
    }

    #[test]
    fn infer_game_name_resolves_codenames_and_climbs_structural_dirs() {
        // Codinomes Unreal Engine traduzidos para nome oficial
        assert_eq!(
            infer_game_name(Path::new(
                r"C:\Users\Pedro\AppData\Local\PioneerGame\Saved\SaveGames"
            )),
            "ARC Raiders"
        );
        assert_eq!(
            infer_game_name(Path::new(
                r"C:\Users\Pedro\AppData\Local\RaccoonGame\Saved\SaveGames"
            )),
            "Dumpster Gang"
        );
        assert_eq!(
            infer_game_name(Path::new(
                r"C:\Users\Pedro\AppData\Local\Discovery\Saved\SaveGames"
            )),
            "THE FINALS"
        );

        // Subpasta estrutural `Data` sobe para o nome real do jogo (sem perder a pasta de save)
        assert_eq!(
            infer_game_name(Path::new(r"C:\Users\Pedro\AppData\Local\MeuJogo\Data")),
            "MeuJogo"
        );

        // Pasta solta `AppData\Local\Runtime` ou `AppData\Local\Data` cai em nome genérico de raiz
        let bad1 = infer_game_name(Path::new(r"C:\Users\Pedro\AppData\Local\Runtime"));
        assert!(is_generic_non_game_name(&bad1));

        let bad2 = infer_game_name(Path::new(r"C:\Users\Pedro\AppData\Local\Data"));
        assert!(is_generic_non_game_name(&bad2));
    }
}
