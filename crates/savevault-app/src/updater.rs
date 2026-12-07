//! Verificador e instalador de atualizações via GitHub Releases oficial do checkpoint.
//!
//! Segurança:
//! - Aceita exclusivamente URLs HTTPS sob `https://github.com/pedrojunior01/checkpoint/releases/`.
//! - Downloads de instalador exigem prefixo `/releases/download/`, extensão `.exe`,
//!   nome de arquivo sanitizado, assinatura mágica PE (`MZ`) e gravação atômica via `.tmp`.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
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

/// Resultado da verificação de atualizações exibido na interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub installer_url: Option<String>,
    pub installer_name: Option<String>,
    pub release_notes: String,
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

/// Faz o parse de uma string de versão semver simples (`"v1.0.2"`, `"1.2.3-rc1"`) em `(major, minor, patch)`.
pub fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Retorna `true` se `latest` for estritamente mais recente que `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver_tuple(current), parse_semver_tuple(latest)) {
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

/// Consulta a API pública do GitHub Releases para verificar se há versão mais recente.
pub async fn check_for_updates() -> Result<UpdateCheckResult> {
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

    if !resp.status().is_success() {
        bail!(
            "GitHub retornou status HTTP {} ao consultar releases.",
            resp.status()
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

    let (installer_url, installer_name) = match installer_asset {
        Some(asset)
            if validate_official_release_url(&asset.browser_download_url, true).is_ok()
                && validate_installer_filename(&asset.name).is_ok() =>
        {
            (
                Some(asset.browser_download_url.clone()),
                Some(asset.name.clone()),
            )
        }
        _ => (None, None),
    };

    let release_notes = release
        .body
        .unwrap_or_default()
        .trim()
        .chars()
        .take(2000)
        .collect();

    Ok(UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version,
        update_available,
        release_url: release.html_url,
        installer_url,
        installer_name,
        release_notes,
    })
}

/// Baixa o instalador oficial da Release para `%TEMP%\checkpoint_update\` com verificação PE (`MZ`)
/// e inicia o instalador do Inno Setup.
pub async fn download_and_launch_installer(
    installer_url: &str,
    installer_name: &str,
) -> Result<PathBuf> {
    validate_official_release_url(installer_url, true)?;
    validate_installer_filename(installer_name)?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("checkpoint/{}", CURRENT_VERSION))
        .build()
        .context("Falha ao criar cliente HTTP para download do instalador")?;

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
    fn semver_comparison_works() {
        assert!(is_newer_version("1.0.1", "1.0.2"));
        assert!(is_newer_version("1.0.1", "v1.0.10"));
        assert!(is_newer_version("1.0.1", "1.1.0"));
        assert!(is_newer_version("1.0.1", "2.0.0"));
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
        assert!(validate_official_release_url(
            "https://github.com/pedrojunior01/checkpoint/releases/tag/v1.0.2",
            true
        )
        .is_err());
    }

    #[test]
    fn installer_filename_validation_blocks_traversal() {
        assert!(validate_installer_filename("checkpoint-setup-v1.0.2.exe").is_ok());
        assert!(validate_installer_filename("../evil.exe").is_err());
        assert!(validate_installer_filename(r"sub\evil.exe").is_err());
        assert!(validate_installer_filename("script.ps1").is_err());
        assert!(validate_installer_filename("file with spaces.exe").is_err());
    }
}
