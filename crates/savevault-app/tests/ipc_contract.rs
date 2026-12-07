//! Testes automatizados de contrato entre o Frontend (`ui/frontend/app.js` / `index.html`)
//! e o Backend Tauri IPC (`src/ui/tauri_app.rs`).
//!
//! Garante que:
//! 1. Todo comando `invoke("...")` chamado pelo frontend existe em `tauri::generate_handler![...]`;
//! 2. O HTML não reintroduz handlers inline (`onclick=` / `onerror=`) incompatíveis com a CSP.

use std::collections::BTreeSet;
use std::path::Path;

fn extract_registered_ipc_commands(tauri_app_src: &str) -> BTreeSet<String> {
    let marker = "tauri::generate_handler![";
    let start = tauri_app_src
        .find(marker)
        .expect("Bloco tauri::generate_handler![ não encontrado em tauri_app.rs")
        + marker.len();
    let end = tauri_app_src[start..]
        .find(']')
        .expect("Fechamento ']' de generate_handler! não encontrado")
        + start;

    tauri_app_src[start..end]
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.starts_with("//"))
        .map(|s| s.to_string())
        .collect()
}

fn extract_invoked_commands_from_js(app_js_src: &str) -> BTreeSet<String> {
    let mut invoked = BTreeSet::new();
    let bytes = app_js_src.as_bytes();
    let needle = b"invoke(";

    let mut i = 0;
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                let quote = bytes[j];
                j += 1;
                let start = j;
                while j < bytes.len() && bytes[j] != quote {
                    j += 1;
                }
                if j < bytes.len() && j > start {
                    if let Ok(cmd) = std::str::from_utf8(&bytes[start..j]) {
                        if !cmd.is_empty() {
                            invoked.insert(cmd.to_string());
                        }
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }

    invoked
}

#[test]
fn frontend_invoked_commands_exist_in_tauri_handler() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tauri_src = std::fs::read_to_string(manifest_dir.join("src/ui/tauri_app.rs"))
        .expect("Falha ao ler src/ui/tauri_app.rs");
    let app_js = std::fs::read_to_string(manifest_dir.join("ui/frontend/app.js"))
        .expect("Falha ao ler ui/frontend/app.js");

    let registered = extract_registered_ipc_commands(&tauri_src);
    let invoked = extract_invoked_commands_from_js(&app_js);

    assert!(
        registered.len() >= 35,
        "Esperado >= 35 comandos IPC registrados em generate_handler!, encontrados {}",
        registered.len()
    );
    assert!(
        !invoked.is_empty(),
        "Nenhum comando invoke(...) encontrado em app.js"
    );

    let missing: Vec<&String> = invoked
        .iter()
        .filter(|cmd| !registered.contains(*cmd))
        .collect();

    assert!(
        missing.is_empty(),
        "Comandos chamados em app.js via invoke() mas NÃO registrados em tauri_app.rs: {:?}",
        missing
    );
}

#[test]
fn frontend_html_and_js_have_no_inline_csp_event_handlers() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let index_html = std::fs::read_to_string(manifest_dir.join("ui/frontend/index.html"))
        .expect("Falha ao ler ui/frontend/index.html");
    let lower = index_html.to_ascii_lowercase();

    assert!(
        !lower.contains("onclick="),
        "index.html não deve conter onclick= inline (incompatível com CSP script-src 'self')"
    );
    assert!(
        !lower.contains("onerror="),
        "index.html não deve conter onerror= inline (incompatível com CSP script-src 'self')"
    );
}
