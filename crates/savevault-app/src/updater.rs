//! Verificador e instalador de atualizações via GitHub Releases oficial do checkpoint.
//!
//! Segurança:
//! - Aceita exclusivamente URLs HTTPS sob `https://github.com/pedrojunior01/checkpoint/releases/`.
//! - Downloads de instalador exigem prefixo `/releases/download/`, extensão `.exe`,
//!   nome de arquivo sanitizado, assinatura mágica PE (`MZ`), gravação atômica via `.tmp`
//!   e verificação criptográfica **SHA-256 obrigatória** contra o asset `.exe.sha256` oficial.
//! - Cache local de 6h para verificações silenciosas (evita atingir o rate limit da API do GitHub).

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

pub const GITHUB_OWNER: &str = "pedrojunior01";
pub const GITHUB_REPO: &str = "checkpoint";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const OFFICIAL_RELEASES_PREFIX: &str = "https://github.com/pedrojunior01/checkpoint/releases/";
const OFFICIAL_DOWNLOAD_PREFIX: &str =
    "https://github.com/pedrojunior01/checkpoint/releases/download/";
const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/pedrojunior01/checkpoint/releases/latest";
const SILENT_CACHE_TTL_SECS: i64 = 6 * 3600;

/// Resultado da verificação de atualizações exibido na interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub installer_url: Option<String>,
    pub installer_name: Option<String>,
    #[serde(default)]
    pub installer_sha256_url: Option<String>,
    pub release_notes: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedUpdateCheck {
    checked_at_unix: i64,
    result: UpdateCheckResult,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseResponse {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseAsset {
    name: String,
    browser_download_url: String,
}

/// Representação SemVer simplificada com suporte a pré-releases (`-beta.1`, `-rc.2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Option<String>,
}

impl Ord for ParsedVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.prerelease, &other.prerelease) {
                // Versão estável é sempre mais nova que pré-release do mesmo major.minor.patch
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for ParsedVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut pa = a.split('.');
    let mut pb = b.split('.');
    loop {
        match (pa.next(), pb.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(sa), Some(sb)) => {
                let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => sa.to_ascii_lowercase().cmp(&sb.to_ascii_lowercase()),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Faz o parse de uma string de versão semver (`"v1.1.0-beta.1"`, `"1.2.3"`).
pub fn parse_semver(raw: &str) -> Option<ParsedVersion> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let without_build = trimmed.split('+').next()?;
    let (core, prerelease) = match without_build.split_once('-') {
        Some((c, pre)) if !pre.trim().is_empty() => (c, Some(pre.trim().to_string())),
        Some((c, _)) => (c, None),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(ParsedVersion {
        major,
        minor,
        patch,
        prerelease,
    })
}

/// Retorna `true` se `latest` for estritamente mais recente que `current` (respeitando SemVer 2.0).
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Valida que uma URL pertence estritamente às Releases oficiais do repositório no GitHub.
pub fn validate_official_release_url(url: &str, require_download_asset: bool) -> Result<()> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        || trimmed.contains("..")
        || trimmed.contains('@')
    {
        bail!("URL de atualização contém caracteres inválidos.");
    }

    let expected_prefix = if require_download_asset {
        OFFICIAL_DOWNLOAD_PREFIX
    } else {
        OFFICIAL_RELEASES_PREFIX
    };

    if !trimmed.starts_with(expected_prefix) {
        bail!(
            "URL bloqueada por segurança: apenas releases oficiais de {}/{} são permitidas.",
            GITHUB_OWNER,
            GITHUB_REPO
        );
    }

    if require_download_asset && !trimmed.to_ascii_lowercase().ends_with(".exe") {
        bail!("URL de instalador deve apontar para um executável .exe oficial.");
    }

    Ok(())
}

/// Valida uma URL oficial de arquivo `.sha256` pertencente à mesma Release no GitHub.
pub fn validate_official_sha256_url(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        || trimmed.contains("..")
        || trimmed.contains('@')
    {
        bail!("URL de checksum SHA-256 contém caracteres inválidos.");
    }
    if !trimmed.starts_with(OFFICIAL_DOWNLOAD_PREFIX)
        || !trimmed.to_ascii_lowercase().ends_with(".sha256")
    {
        bail!("URL de checksum deve apontar para um arquivo .sha256 oficial do repositório.");
    }
    Ok(())
}

/// Valida que o nome do arquivo do instalador é seguro e sem separadores de caminho.
pub fn validate_installer_filename(name: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.contains("..")
        || !trimmed.to_ascii_lowercase().ends_with(".exe")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        bail!("Nome de arquivo do instalador inválido: '{}'", name);
    }
    Ok(())
}

/// Extrai e valida o hash SHA-256 (64 caracteres hexadecimais) de um arquivo `.sha256`.
pub fn parse_sha256_file(content: &str) -> Result<String> {
    let token = content
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("Formato de checksum SHA-256 inválido.");
    }
    Ok(token)
}

/// Calcula o hash SHA-256 em hexadecimal minúsculo de um slice de bytes.
pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn cache_file_path() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(appdata)
        .join("checkpoint")
        .join("update_check_cache.json")
}

fn load_fresh_cache(path: &Path) -> Option<UpdateCheckResult> {
    let raw = std::fs::read_to_string(path).ok()?;
    let cached: CachedUpdateCheck = serde_json::from_str(&raw).ok()?;
    let now = chrono::Utc::now().timestamp();
    if cached.result.current_version != CURRENT_VERSION {
        return None;
    }
    if now.saturating_sub(cached.checked_at_unix) <= SILENT_CACHE_TTL_SECS {
        Some(cached.result)
    } else {
        None
    }
}

fn save_cache(path: &Path, result: &UpdateCheckResult) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let payload = CachedUpdateCheck {
        checked_at_unix: chrono::Utc::now().timestamp(),
        result: result.clone(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&payload) {
        let _ = std::fs::write(path, json);
    }
}

/// Consulta a API pública do GitHub Releases para verificar se há versão mais recente.
/// Quando `force_refresh == false`, usa cache local de 6h para evitar rate limit.
pub async fn check_for_updates(force_refresh: bool) -> Result<UpdateCheckResult> {
    let cache_path = cache_file_path();
    if !force_refresh {
        if let Some(cached) = load_fresh_cache(&cache_path) {
            return Ok(cached);
        }
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("checkpoint/{}", CURRENT_VERSION))
        .build()
        .context("Falha ao criar cliente HTTP para verificação de atualizações")?;

    let resp = client
        .get(GITHUB_LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("Não foi possível conectar ao GitHub para verificar atualizações")?;

    let status = resp.status();
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        bail!("Limite de consultas da API do GitHub atingido. Tente novamente em alguns minutos ou clique em 'Ver no GitHub'.");
    }
    if !status.is_success() {
        bail!(
            "GitHub retornou status HTTP {} ao consultar releases.",
            status
        );
    }

    let release: GithubReleaseResponse = resp
        .json()
        .await
        .context("Falha ao interpretar resposta da API de Releases do GitHub")?;

    validate_official_release_url(&release.html_url, false)?;

    let latest_version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let update_available = is_newer_version(CURRENT_VERSION, &latest_version);

    // Localiza o instalador Inno Setup (`checkpoint-setup-*.exe` ou primeiro `.exe`)
    let installer_asset = release
        .assets
        .iter()
        .find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.starts_with("checkpoint-setup-") && lower.ends_with(".exe")
        })
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        });

    let (installer_url, installer_name, installer_sha256_url) = match installer_asset {
        Some(asset)
            if validate_official_release_url(&asset.browser_download_url, true).is_ok()
                && validate_installer_filename(&asset.name).is_ok() =>
        {
            let expected_sha_name = format!("{}.sha256", asset.name);
            let sha_url = release
                .assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(&expected_sha_name))
                .and_then(|a| {
                    validate_official_sha256_url(&a.browser_download_url)
                        .ok()
                        .map(|_| a.browser_download_url.clone())
                });

            (
                Some(asset.browser_download_url.clone()),
                Some(asset.name.clone()),
                sha_url,
            )
        }
        _ => (None, None, None),
    };

    let release_notes = release
        .body
        .unwrap_or_default()
        .trim()
        .chars()
        .take(2000)
        .collect();

    let result = UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version,
        update_available,
        release_url: release.html_url,
        installer_url,
        installer_name,
        installer_sha256_url,
        release_notes,
    };

    save_cache(&cache_path, &result);
    Ok(result)
}

/// Baixa o instalador oficial da Release para `%TEMP%\checkpoint_update\`,
/// valida assinatura PE (`MZ`) e checksum **SHA-256 obrigatório** contra `.exe.sha256`
/// e inicia o instalador do Inno Setup.
pub async fn download_and_launch_installer(
    installer_url: &str,
    installer_name: &str,
    installer_sha256_url: Option<&str>,
) -> Result<PathBuf> {
    validate_official_release_url(installer_url, true)?;
    validate_installer_filename(installer_name)?;

    let sha_url = installer_sha256_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "A release não fornece o arquivo oficial .exe.sha256. Por segurança, a instalação automática exige verificação SHA-256 — baixe manualmente pelo botão 'Ver no GitHub'."
            )
        })?;
    validate_official_sha256_url(sha_url)?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("checkpoint/{}", CURRENT_VERSION))
        .build()
        .context("Falha ao criar cliente HTTP para download do instalador")?;

    // Baixa e valida o checksum SHA-256 oficial ANTES de executar qualquer binário
    let sha_resp = client
        .get(sha_url)
        .send()
        .await
        .context("Falha de rede ao baixar checksum SHA-256 do instalador")?;
    if !sha_resp.status().is_success() {
        bail!(
            "Não foi possível baixar o checksum SHA-256 oficial (HTTP {}).",
            sha_resp.status()
        );
    }
    let sha_text = sha_resp
        .text()
        .await
        .context("Falha ao ler conteúdo do checksum SHA-256")?;
    let expected_sha256 = parse_sha256_file(&sha_text)?;

    tracing::info!(
        "Baixando instalador oficial do checkpoint: {}",
        installer_url
    );

    let resp = client
        .get(installer_url)
        .send()
        .await
        .context("Falha de rede ao baixar o instalador")?;

    if !resp.status().is_success() {
        bail!(
            "Download do instalador falhou com status HTTP {}.",
            resp.status()
        );
    }

    let bytes = resp
        .bytes()
        .await
        .context("Falha ao ler os bytes do instalador")?;

    // Verificação básica de integridade: tamanho mínimo e assinatura PE Windows ("MZ")
    if bytes.len() < 100 * 1024 || bytes.get(0..2) != Some(b"MZ") {
        bail!("Arquivo baixado não parece ser um instalador Windows (.exe) válido.");
    }

    // Verificação criptográfica SHA-256 obrigatória
    let actual_sha256 = compute_sha256_hex(&bytes);
    if actual_sha256 != expected_sha256 {
        bail!(
            "Verificação de integridade SHA-256 falhou! Esperado: {}, obtido: {}. A atualização foi abortada por segurança.",
            expected_sha256,
            actual_sha256
        );
    }
    tracing::info!(
        "Integridade SHA-256 do instalador verificada com sucesso: {}",
        actual_sha256
    );

    let update_dir = std::env::temp_dir().join("checkpoint_update");
    tokio::fs::create_dir_all(&update_dir).await?;

    let final_path = update_dir.join(installer_name);
    let tmp_path = update_dir.join(format!(
        "{}.tmp_{}",
        installer_name,
        Uuid::new_v4().simple()
    ));

    if let Err(e) = tokio::fs::write(&tmp_path, &bytes).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e).context("Falha ao gravar instalador temporário");
    }

    if let Err(e) = tokio::fs::rename(&tmp_path, &final_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e).context("Falha ao finalizar arquivo do instalador");
    }

    tracing::info!(
        "Instalador baixado ({} bytes) em {}. Iniciando...",
        bytes.len(),
        final_path.display()
    );

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new(&final_path)
            .spawn()
            .with_context(|| format!("Falha ao executar instalador '{}'", final_path.display()))?;
    }

    Ok(final_path)
}

/// Abre a página oficial da Release no navegador padrão do sistema.
pub fn open_release_page(url: &str) -> Result<()> {
    validate_official_release_url(url, false)?;

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg(url)
            .spawn()
            .context("Falha ao abrir página de release no navegador")?;
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = url;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_stable_and_prerelease() {
        assert!(is_newer_version("1.0.1", "1.0.2"));
        assert!(is_newer_version("1.0.1", "v1.0.10"));
        assert!(is_newer_version("1.0.1", "1.1.0"));
        assert!(is_newer_version("1.0.1", "2.0.0"));
        assert!(is_newer_version("1.0.1", "1.1.0-beta.1"));

        // Estável é estritamente mais nova que pré-release da mesma versão
        assert!(is_newer_version("1.1.0-beta.1", "1.1.0"));
        assert!(!is_newer_version("1.1.0", "1.1.0-beta.1"));
        assert!(is_newer_version("1.1.0-beta.1", "1.1.0-beta.2"));
        assert!(is_newer_version("1.1.0-beta.2", "1.1.0-beta.10"));
        assert!(is_newer_version("1.1.0-alpha.1", "1.1.0-beta.1"));
        assert!(!is_newer_version("1.1.0-beta.1", "1.1.0-beta.1"));

        assert!(!is_newer_version("1.0.1", "1.0.1"));
        assert!(!is_newer_version("1.0.1", "v1.0.1"));
        assert!(!is_newer_version("1.0.1", "1.0.0"));
        assert!(!is_newer_version("1.0.1", "0.9.9"));
        assert!(!is_newer_version("1.0.1", "invalido"));
    }

    #[test]
    fn official_release_url_validation_blocks_spoofing() {
        assert!(validate_official_release_url(
            "https://github.com/pedrojunior01/checkpoint/releases/tag/v1.0.2",
            false
        )
        .is_ok());
        assert!(validate_official_release_url(
            "https://github.com/pedrojunior01/checkpoint/releases/download/v1.0.2/checkpoint-setup-v1.0.2.exe",
            true
        )
        .is_ok());
        assert!(validate_official_sha256_url(
            "https://github.com/pedrojunior01/checkpoint/releases/download/v1.1.0/checkpoint-setup-v1.1.0.exe.sha256"
        )
        .is_ok());

        // URLs maliciosas ou de outros repositórios devem falhar
        assert!(validate_official_release_url(
            "https://github.com.evil.com/pedrojunior01/checkpoint/releases/download/v1.0.2/a.exe",
            true
        )
        .is_err());
        assert!(validate_official_release_url(
            "http://github.com/pedrojunior01/checkpoint/releases/download/v1.0.2/a.exe",
            true
        )
        .is_err());
        assert!(validate_official_release_url(
            "https://github.com/outro/checkpoint/releases/download/v1.0.2/a.exe",
            true
        )
        .is_err());
        assert!(validate_official_release_url(
            "https://github.com/pedrojunior01/checkpoint/releases/download/v1.0.2/archive.zip",
            true
        )
        .is_err());
        assert!(validate_official_sha256_url(
            "https://github.com/pedrojunior01/checkpoint/releases/download/v1.1.0/checkpoint.exe"
        )
        .is_err());
    }

    #[test]
    fn sha256_parse_and_compute_match() {
        let data = b"checkpoint-installer-test-payload";
        let hash = compute_sha256_hex(data);
        assert_eq!(hash.len(), 64);

        let file_content = format!("{}  checkpoint-setup-v1.1.0.exe\n", hash.to_uppercase());
        assert_eq!(parse_sha256_file(&file_content).unwrap(), hash);
        assert!(parse_sha256_file("nao-e-um-hash").is_err());
        assert!(parse_sha256_file("").is_err());
    }

    #[test]
    fn installer_filename_validation_blocks_traversal() {
        assert!(validate_installer_filename("checkpoint-setup-v1.0.2.exe").is_ok());
        assert!(validate_installer_filename("../evil.exe").is_err());
        assert!(validate_installer_filename(r"sub\evil.exe").is_err());
        assert!(validate_installer_filename("script.ps1").is_err());
        assert!(validate_installer_filename("file with spaces.exe").is_err());
    }

    #[tokio::test]
    async fn download_rejects_missing_sha256_url() {
        let url =
            "https://github.com/pedrojunior01/checkpoint/releases/download/v1.1.0/checkpoint-setup-v1.1.0.exe";
        let err = download_and_launch_installer(url, "checkpoint-setup-v1.1.0.exe", None)
            .await
            .expect_err("Instalação sem .exe.sha256 deve ser recusada por segurança");
        assert!(
            err.to_string().contains("SHA-256"),
            "Mensagem de erro deve citar SHA-256: {}",
            err
        );

        let err_empty =
            download_and_launch_installer(url, "checkpoint-setup-v1.1.0.exe", Some("   "))
                .await
                .expect_err("URL vazia de SHA-256 também deve ser recusada");
        assert!(err_empty.to_string().contains("SHA-256"));
    }
}
