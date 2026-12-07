use anyhow::Result;
use std::path::{Path, PathBuf};
use tracing::{info, warn};

const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";

/// Número de dias antes de revalidar o manifest em cache.
const CACHE_MAX_AGE_DAYS: u64 = 7;

/// Retorna o caminho para o manifest, baixando se necessário.
pub async fn get_manifest_path(cache_dir: &Path) -> Result<PathBuf> {
    let manifest_path = cache_dir.join("manifest.yaml");

    if manifest_path.exists() {
        let age_secs = std::fs::metadata(&manifest_path)?
            .modified()
            .ok()
            .and_then(|m| std::time::SystemTime::now().duration_since(m).ok())
            .map(|d| d.as_secs())
            .unwrap_or(u64::MAX);

        if age_secs < CACHE_MAX_AGE_DAYS * 86_400 {
            info!(
                "Manifest em cache ({} dia(s) de idade). Usando versão local.",
                age_secs / 86_400
            );
            return Ok(manifest_path);
        }
        info!("Manifest em cache expirado. Atualizando...");
    } else {
        info!("Manifest não encontrado em cache. Baixando pela primeira vez...");
    }

    match download_manifest(&manifest_path).await {
        Ok(_) => {
            info!("Manifest baixado com sucesso.");
            Ok(manifest_path)
        }
        Err(e) => {
            warn!("Falha ao baixar manifest: {}.", e);
            if manifest_path.exists() {
                warn!("Usando versão em cache anterior.");
                Ok(manifest_path)
            } else {
                Err(e)
            }
        }
    }
}

async fn download_manifest(dest: &Path) -> Result<()> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .connect_timeout(std::time::Duration::from_secs(8))
        .build()?;

    let etag_path = dest.with_extension("etag");
    let mut req = client.get(MANIFEST_URL);
    if dest.exists() {
        if let Ok(etag) = std::fs::read_to_string(&etag_path) {
            let trimmed = etag.trim();
            if !trimmed.is_empty() {
                req = req.header(reqwest::header::IF_NONE_MATCH, trimmed);
            }
        }
    }

    info!("Conectando a {}...", MANIFEST_URL);
    let response = req.send().await?;

    if response.status() == reqwest::StatusCode::NOT_MODIFIED && dest.exists() {
        info!("Manifest inalterado no servidor (HTTP 304). Mantendo cache local.");
        // Atualiza mtime para estender a validade do cache
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(dest) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
        return Ok(());
    }

    let new_etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let bytes = response.error_for_status()?.bytes().await?;

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    std::fs::write(dest, &bytes)?;
    if let Some(etag) = new_etag {
        let _ = std::fs::write(&etag_path, etag);
    }
    info!(
        "Manifest salvo ({:.1} MB).",
        bytes.len() as f64 / 1_048_576.0
    );
    Ok(())
}
