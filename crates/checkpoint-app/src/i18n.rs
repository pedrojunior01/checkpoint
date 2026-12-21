//! Módulo de internacionalização (i18n) do backend.
//!
//! Suporta Português (Brasil) [`Language::PtBr`], English [`Language::En`] e
//! Español [`Language::Es`] para o menu da bandeja do sistema (System Tray),
//! tooltip e notificações nativas do Windows Toast.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    PtBr = 0,
    En = 1,
    Es = 2,
}

static CURRENT_LANGUAGE: AtomicU8 = AtomicU8::new(Language::PtBr as u8);

impl Language {
    /// Converte um código de idioma ("pt-BR", "pt", "en", "en-US", "es", "es-ES", etc.)
    /// em uma variante de [`Language`], usando `PtBr` como fallback seguro.
    pub fn from_code(code: &str) -> Self {
        let normalized = code.trim().to_ascii_lowercase();
        if normalized.starts_with("en") {
            Self::En
        } else if normalized.starts_with("es") {
            Self::Es
        } else {
            Self::PtBr
        }
    }

    /// Retorna o código canônico salvo em `config.toml` e usado no frontend.
    pub fn code(self) -> &'static str {
        match self {
            Self::PtBr => "pt-BR",
            Self::En => "en",
            Self::Es => "es",
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::En,
            2 => Self::Es,
            _ => Self::PtBr,
        }
    }
}

/// Normaliza qualquer código de idioma para um dos valores canônicos ("pt-BR", "en", "es").
pub fn normalize_language_code(code: &str) -> &'static str {
    Language::from_code(code).code()
}

/// Define o idioma ativo do backend a partir do código.
pub fn set_language(code: &str) -> Language {
    let lang = Language::from_code(code);
    CURRENT_LANGUAGE.store(lang as u8, Ordering::SeqCst);
    lang
}

/// Retorna o idioma ativo do backend.
pub fn current_language() -> Language {
    Language::from_u8(CURRENT_LANGUAGE.load(Ordering::Relaxed))
}

// ── Textos da Bandeja do Sistema (System Tray) ───────────────────────────────

pub struct TrayStrings {
    pub show: &'static str,
    pub hide: &'static str,
    pub reconcile: &'static str,
    pub quit: &'static str,
    pub tooltip: &'static str,
}

pub fn tray_strings(lang: Language) -> TrayStrings {
    match lang {
        Language::PtBr => TrayStrings {
            show: "Abrir checkpoint",
            hide: "Ocultar",
            reconcile: "Reconciliar Agora",
            quit: "Sair do checkpoint",
            tooltip: "checkpoint — Proteção de Saves",
        },
        Language::En => TrayStrings {
            show: "Open checkpoint",
            hide: "Hide",
            reconcile: "Reconcile Now",
            quit: "Quit checkpoint",
            tooltip: "checkpoint — Save Protection",
        },
        Language::Es => TrayStrings {
            show: "Abrir checkpoint",
            hide: "Ocultar",
            reconcile: "Reconciliar ahora",
            quit: "Salir de checkpoint",
            tooltip: "checkpoint — Protección de guardados",
        },
    }
}

// ── Textos de Notificações Toast do Windows ──────────────────────────────────

pub fn toast_save_protected(game_name: &str, version: u32) -> (&'static str, String) {
    match current_language() {
        Language::PtBr => (
            "checkpoint — Save Protegido",
            format!(
                "O save de '{}' foi protegido com sucesso (v{}).",
                game_name, version
            ),
        ),
        Language::En => (
            "checkpoint — Save Protected",
            format!(
                "Save for '{}' protected successfully (v{}).",
                game_name, version
            ),
        ),
        Language::Es => (
            "checkpoint — Guardado protegido",
            format!(
                "El guardado de '{}' se protegió correctamente (v{}).",
                game_name, version
            ),
        ),
    }
}

pub fn toast_cloud_synced(
    game_name: &str,
    version: u32,
    provider_label: &str,
) -> (&'static str, String) {
    match current_language() {
        Language::PtBr => (
            "checkpoint — Sincronização Concluída",
            format!(
                "Backup de '{}' (v{}) sincronizado na nuvem via {}.",
                game_name, version, provider_label
            ),
        ),
        Language::En => (
            "checkpoint — Sync Completed",
            format!(
                "Backup of '{}' (v{}) synced to the cloud via {}.",
                game_name, version, provider_label
            ),
        ),
        Language::Es => (
            "checkpoint — Sincronización completada",
            format!(
                "Copia de seguridad de '{}' (v{}) sincronizada en la nube mediante {}.",
                game_name, version, provider_label
            ),
        ),
    }
}

pub fn toast_restore_success(game_name: &str, version: u32) -> (&'static str, String) {
    match current_language() {
        Language::PtBr => (
            "checkpoint — Restauração Concluída",
            format!(
                "O save de '{}' foi restaurado para a versão v{}.",
                game_name, version
            ),
        ),
        Language::En => (
            "checkpoint — Restore Completed",
            format!(
                "The save for '{}' was restored to version v{}.",
                game_name, version
            ),
        ),
        Language::Es => (
            "checkpoint — Restauración completada",
            format!(
                "El guardado de '{}' se restauró a la versión v{}.",
                game_name, version
            ),
        ),
    }
}

pub fn toast_conflict_detected(game_name: &str, detail: &str) -> (&'static str, String) {
    match current_language() {
        Language::PtBr => (
            "checkpoint — Conflito Multi-PC Detectado",
            format!(
                "O save de '{}' divergiu entre dispositivos. {}",
                game_name, detail
            ),
        ),
        Language::En => (
            "checkpoint — Multi-PC Conflict Detected",
            format!(
                "The save for '{}' diverged across devices. {}",
                game_name, detail
            ),
        ),
        Language::Es => (
            "checkpoint — Conflicto Multi-PC detectado",
            format!(
                "El guardado de '{}' divergió entre dispositivos. {}",
                game_name, detail
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_code_normalization() {
        assert_eq!(Language::from_code("pt-BR"), Language::PtBr);
        assert_eq!(Language::from_code("pt"), Language::PtBr);
        assert_eq!(Language::from_code("en"), Language::En);
        assert_eq!(Language::from_code("en-US"), Language::En);
        assert_eq!(Language::from_code("es"), Language::Es);
        assert_eq!(Language::from_code("es-ES"), Language::Es);
        assert_eq!(Language::from_code("unknown"), Language::PtBr);
    }

    #[test]
    fn test_tray_strings_for_all_languages() {
        for lang in [Language::PtBr, Language::En, Language::Es] {
            let s = tray_strings(lang);
            assert!(!s.show.is_empty());
            assert!(!s.hide.is_empty());
            assert!(!s.reconcile.is_empty());
            assert!(!s.quit.is_empty());
            assert!(!s.tooltip.is_empty());
        }
    }
}
