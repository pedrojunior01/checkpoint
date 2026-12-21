const { invoke } = window.__TAURI__.core;
const i18n = window.checkpointI18n;
const t = (key, params) => i18n.t(key, params);

// ── Utilitários ───────────────────────────────────────────────────────────────

function escapeHtml(value) {
    return String(value ?? "")
        .replace(/&/g, "&amp;")
        .replace(/</g, "&lt;")
        .replace(/>/g, "&gt;")
        .replace(/"/g, "&quot;")
        .replace(/'/g, "&#39;");
}

// Delegação global segura (compatível com CSP script-src 'self', sem onclick/onerror inline)
document.addEventListener("click", (event) => {
    const actionEl = event.target.closest("[data-action]");
    if (!actionEl) return;

    const action = actionEl.dataset.action;
    switch (action) {
        case "trigger-scan":
            window.triggerScanGames?.();
            break;
        case "open-add-game":
            if (typeof window.openAddGameModal === "function") {
                window.openAddGameModal();
            } else {
                document.getElementById("btn-open-add-game")?.click();
            }
            break;
        case "delete-game":
            event.stopPropagation();
            window.confirmDeleteGame?.(actionEl.dataset.locId || "", actionEl.dataset.gameName || "");
            break;
        case "open-game-details":
            window.openGameDetails?.(actionEl.dataset.locId || "");
            break;
        case "restore-snapshot":
            window.handleRestoreSnapshot?.(
                actionEl.dataset.snapshotId || "",
                actionEl.dataset.gameName || "",
                Number(actionEl.dataset.version || 0),
                actionEl.dataset.targetType || null
            );
            break;
        case "quick-enable-onedrive":
            window.quickEnableOneDrive?.(actionEl.dataset.folderPath || "");
            break;
        case "activate-cloud-provider":
            window.activateCloudProvider?.(
                actionEl.dataset.provider || "local_folder",
                actionEl.dataset.folderPath || ""
            );
            break;
        case "disable-cloud":
            window.disableCloudSync?.();
            break;
        case "open-cloud-folder": {
            const p = actionEl.dataset.folderPath || "";
            if (p) {
                invoke("open_path_in_explorer", { path: p }).catch((e) =>
                    showToast(t("toast.open_folder_error", { err: e }), "error")
                );
            }
            break;
        }
        case "open-logs":
            invoke("open_logs_folder").catch((e) =>
                showToast(t("toast.open_logs_error", { err: e }), "error")
            );
            break;
        case "unignore-location": {
            const ignoredId = actionEl.dataset.ignoredId || "";
            if (ignoredId) {
                invoke("unignore_location", { id: ignoredId })
                    .then(() => {
                        showToast(t("toast.unignore_success"), "success");
                        loadIgnoredLocations();
                    })
                    .catch((e) => showToast(t("toast.unignore_error", { err: e }), "error"));
            }
            break;
        }
        case "refresh-cloud-games":
            loadCloudCatalog();
            break;
        case "restore-from-cloud": {
            const gName = actionEl.dataset.gameName || "";
            if (gName) {
                window.handleRestoreGameFromCloud?.(gName, actionEl);
            }
            break;
        }
        case "atividade-load-more":
            atividadeVisibleLimit += 40;
            renderAtividadeList();
            break;
        case "open-cloud-modal":
            window.openCloudModal?.();
            break;
        case "select-cloud-folder":
            window.selectCloudFolder?.(actionEl.dataset.provider || "", actionEl.dataset.folderPath || "");
            break;
        case "pick-folder": {
            const targetId = actionEl.dataset.targetInput || "";
            const dialogTitle = actionEl.dataset.dialogTitle || t("common.select_folder");
            const inputEl = targetId ? document.getElementById(targetId) : null;
            const initialPath = inputEl?.value?.trim() || null;
            invoke("pick_folder", { title: dialogTitle, initialPath })
                .then((selected) => {
                    if (selected && inputEl) {
                        inputEl.value = selected;
                        // Se estiver adicionando jogo e o nome estiver vazio, sugere o nome da pasta
                        if (targetId === "add-game-path") {
                            const nameInput = document.getElementById("add-game-name");
                            if (nameInput && !nameInput.value.trim()) {
                                const folderName = selected.replace(/[\\/]+$/, "").split(/[\\/]/).pop();
                                if (folderName) nameInput.value = folderName;
                            }
                        }
                    }
                })
                .catch((err) => showToast(t("toast.pick_folder_error", { err }), "error"));
            break;
        }
    }
});

document.addEventListener(
    "error",
    (event) => {
        const img = event.target;
        if (img && img.tagName === "IMG" && img.dataset.coverFallback === "1") {
            window.handleCoverError?.(
                img,
                img.dataset.appId || "",
                img.dataset.gameName || "",
                img.dataset.initials || "?",
                img.dataset.gradClass || "grad-0"
            );
        }
    },
    true
);

function timeAgo(isoString) {
    if (!isoString) return "—";
    const now = new Date();
    const then = new Date(isoString);
    const diff = Math.floor((now - then) / 1000);
    if (diff < 60) return t("common.just_now");
    if (diff < 3600) return t("common.minutes_ago", { n: Math.floor(diff / 60) });
    if (diff < 86400) return t("common.hours_ago", { n: Math.floor(diff / 3600) });
    return then.toLocaleDateString(i18n.getLocale(), { day: "2-digit", month: "short" });
}

function formatHour(isoString) {
    if (!isoString) return "—";
    const d = new Date(isoString);
    const today = new Date();
    const locale = i18n.getLocale();
    const prefix = d.toDateString() === today.toDateString() ? t("common.today") : d.toLocaleDateString(locale, { day: "2-digit", month: "short" });
    return `${prefix}, ${d.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })}`;
}

function formatBytes(bytes) {
    if (!bytes || bytes === 0) return "0 B";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1048576) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1048576).toFixed(1)} MB`;
}

// ── Notificações Flutuantes (Toast) ──────────────────────────────────────────

function showToast(message, type = "info") {
    const container = document.getElementById("toast-container");
    if (!container) return;
    const toast = document.createElement("div");
    toast.className = `toast ${type}`;
    const icon = type === "success" ? "✓" : type === "error" ? "✕" : "ℹ";
    const iconSpan = document.createElement("span");
    iconSpan.style.fontWeight = "700";
    iconSpan.style.fontSize = "14px";
    iconSpan.textContent = icon;
    const msgSpan = document.createElement("span");
    msgSpan.style.flex = "1";
    msgSpan.textContent = String(message ?? "");
    toast.append(iconSpan, msgSpan);
    container.appendChild(toast);
    setTimeout(() => {
        toast.style.opacity = "0";
        toast.style.transform = "translateY(10px)";
        toast.style.transition = "all 0.3s ease";
        setTimeout(() => toast.remove(), 300);
    }, 4000);
}

// ── Diálogo Moderno de Confirmação In-App ─────────────────────────────────────

function showConfirmDialog(title, message, options = {}) {
    return new Promise((resolve) => {
        const modal = document.getElementById("modal-confirm");
        const titleEl = document.getElementById("modal-confirm-title");
        const msgEl = document.getElementById("modal-confirm-message");
        const okBtn = document.getElementById("modal-confirm-ok");
        const cancelBtn = document.getElementById("modal-confirm-cancel");
        const closeBtn = document.getElementById("modal-confirm-close");
        if (!modal) {
            resolve(window.confirm(`${title}\n\n${message}`));
            return;
        }
        titleEl.textContent = title;
        msgEl.textContent = message;
        okBtn.textContent = options.confirmLabel || t("common.confirm");
        cancelBtn.textContent = options.cancelLabel || t("common.cancel");
        okBtn.className = options.danger ? "btn-danger" : "btn-primary";
        modal.classList.remove("hidden");

        const cleanup = () => {
            modal.classList.add("hidden");
            okBtn.removeEventListener("click", onOk);
            cancelBtn.removeEventListener("click", onCancel);
            closeBtn?.removeEventListener("click", onCancel);
            document.removeEventListener("keydown", onKeyDown);
        };
        const onOk = () => { cleanup(); resolve(true); };
        const onCancel = () => { cleanup(); resolve(false); };
        const onKeyDown = (e) => {
            if (e.key === "Escape") onCancel();
        };

        okBtn.addEventListener("click", onOk);
        cancelBtn.addEventListener("click", onCancel);
        closeBtn?.addEventListener("click", onCancel);
        document.addEventListener("keydown", onKeyDown);
    });
}

// ── Tema Escuro / Claro (Dark Mode) ──────────────────────────────────────────

function initTheme() {
    const saved = localStorage.getItem("checkpoint_theme");
    const isDark = saved !== "light";
    setTheme(isDark);
}

function setTheme(dark) {
    const sunIcon = document.getElementById("theme-icon-sun");
    const moonIcon = document.getElementById("theme-icon-moon");
    const themeLabel = document.getElementById("theme-toggle-label");
    if (dark) {
        document.body.classList.add("dark");
        if (sunIcon) sunIcon.style.display = "block";
        if (moonIcon) moonIcon.style.display = "none";
        if (themeLabel) themeLabel.textContent = t("nav.theme_light");
        localStorage.setItem("checkpoint_theme", "dark");
    } else {
        document.body.classList.remove("dark");
        if (sunIcon) sunIcon.style.display = "none";
        if (moonIcon) moonIcon.style.display = "block";
        if (themeLabel) themeLabel.textContent = t("nav.theme_dark");
        localStorage.setItem("checkpoint_theme", "light");
    }
}

document.getElementById("btn-theme-toggle")?.addEventListener("click", () => {
    const isDark = document.body.classList.contains("dark");
    setTheme(!isDark);
});

// ── Central de Ajuda & Guia Rápido ───────────────────────────────────────────

document.getElementById("btn-open-help")?.addEventListener("click", () => {
    document.getElementById("modal-help")?.classList.remove("hidden");
});
document.getElementById("btn-close-help")?.addEventListener("click", () => {
    document.getElementById("modal-help")?.classList.add("hidden");
});
document.getElementById("btn-help-close")?.addEventListener("click", () => {
    document.getElementById("modal-help")?.classList.add("hidden");
});

// ── Controles da Janela (Nativos via IPC) ──────────────────────────────────────

const btnTitleMin = document.getElementById("titlebar-minimize");
const btnTitleMax = document.getElementById("titlebar-maximize");
const btnTitleClose = document.getElementById("titlebar-close");

[btnTitleMin, btnTitleMax, btnTitleClose].forEach(btn => {
    if (!btn) return;
    btn.addEventListener("pointerdown", (e) => e.stopPropagation());
    btn.addEventListener("mousedown", (e) => e.stopPropagation());
    btn.addEventListener("click", (e) => e.stopPropagation());
});

btnTitleMin?.addEventListener("click", () => {
    invoke("window_minimize").catch(console.error);
});
btnTitleMax?.addEventListener("click", () => {
    invoke("window_toggle_maximize").catch(console.error);
});
btnTitleClose?.addEventListener("click", () => {
    invoke("window_close").catch(console.error);
});

// Duplo clique na barra de título para maximizar/restaurar
document.querySelector(".titlebar-drag-spacer")?.addEventListener("dblclick", () => {
    invoke("window_toggle_maximize").catch(console.error);
});
document.querySelector(".titlebar-brand")?.addEventListener("dblclick", () => {
    invoke("window_toggle_maximize").catch(console.error);
});

// ── Navegação de Abas ─────────────────────────────────────────────────────────

const tabs = {
    "nav-inicio":       "tab-inicio",
    "nav-jogos":        "tab-jogos",
    "nav-atividade":    "tab-atividade",
    "nav-nuvem":        "tab-nuvem",
    "nav-config":       "tab-config",
};

function showTab(navId) {
    Object.values(tabs).forEach(tabId => {
        const el = document.getElementById(tabId);
        if (el) el.classList.add("hidden");
    });
    Object.keys(tabs).forEach(id => {
        const el = document.getElementById(id);
        if (el) el.classList.remove("active");
    });
    const tabId = tabs[navId];
    const tab = document.getElementById(tabId);
    if (tab) tab.classList.remove("hidden");
    const nav = document.getElementById(navId);
    if (nav) nav.classList.add("active");
}

Object.keys(tabs).forEach(navId => {
    document.getElementById(navId)?.addEventListener("click", (e) => {
        e.preventDefault();
        showTab(navId);
        if (navId === "nav-jogos") loadJogos();
        if (navId === "nav-atividade") loadAtividade();
        if (navId === "nav-nuvem") loadNuvem();
        if (navId === "nav-config") loadConfig();
    });
});

document.getElementById("link-ver-todos")?.addEventListener("click", (e) => {
    e.preventDefault();
    showTab("nav-jogos");
    loadJogos();
});

// ── Aba: Início ───────────────────────────────────────────────────────────────

// Ícones vetoriais SVG oficiais dos provedores de nuvem
function getGoogleDriveIcon(size = 18) {
    const height = Math.round(size * 78 / 87.3);
    return `<svg style="width:${size}px;height:${height}px;flex-shrink:0;vertical-align:middle;" viewBox="0 0 87.3 78" fill="none" xmlns="http://www.w3.org/2000/svg">
        <path d="m6.6 66.85 3.85 6.65c.8 1.4 1.95 2.5 3.3 3.3l13.75-23.8h-27.5c0 1.55.4 3.1 1.2 4.5z" fill="#0066da"/>
        <path d="m43.65 25-13.75-23.8c-1.35.8-2.5 1.9-3.3 3.3l-25.4 44a9.06 9.06 0 0 0 -1.2 4.5h27.5z" fill="#00ac47"/>
        <path d="m73.55 76.8c1.35-.8 2.5-1.9 3.3-3.3l1.6-2.75 7.65-13.25c.8-1.4 1.2-2.95 1.2-4.5h-27.502l5.852 11.5z" fill="#ea4335"/>
        <path d="m43.65 25 13.75-23.8c-1.35-.8-2.9-1.2-4.5-1.2h-18.5c-1.6 0-3.15.45-4.5 1.2z" fill="#00832d"/>
        <path d="m59.8 53h-32.3l-13.75 23.8c1.35.8 2.9 1.2 4.5 1.2h50.8c1.6 0 3.15-.45 4.5-1.2z" fill="#2684fc"/>
        <path d="m73.4 26.5-12.7-22c-.8-1.4-1.95-2.5-3.3-3.3l-13.75 23.8 16.15 28h27.45c0-1.55-.4-3.1-1.2-4.5z" fill="#ffba00"/>
    </svg>`;
}

function getOneDriveIcon(size = 20) {
    const height = Math.round(size * 18 / 24);
    return `<svg style="width:${size}px;height:${height}px;flex-shrink:0;vertical-align:middle;" viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
        <path d="M10.15 17.5H4.25A3.25 3.25 0 0 1 1 14.25a3.25 3.25 0 0 1 2.94-3.23A4.5 4.5 0 0 1 12.63 9.4a4.48 4.48 0 0 1 2.27 1.58A5 5 0 0 0 10.15 17.5z" fill="#0364B8"/>
        <path d="M18.5 17.5h-8.35a5 5 0 0 1 4.75-6.52c.6 0 1.18.1 1.72.3A4.25 4.25 0 0 1 18.5 9a4.25 4.25 0 0 1 4.25 4.25A4.25 4.25 0 0 1 18.5 17.5z" fill="#1490DF"/>
        <path d="M18.5 17.5h-8.35a4.98 4.98 0 0 1 2.68-4.42 4.24 4.24 0 0 1 2.07-.58 4.25 4.25 0 0 1 3.6 2 4.25 4.25 0 0 1 0 3z" fill="#28A8EA"/>
    </svg>`;
}

function getCloudWarnIcon(size = 18) {
    return `<svg style="width:${size}px;height:${size}px;flex-shrink:0;vertical-align:middle;color:#d97706;" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><path d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>`;
}

function identifyCloudProvider(providerType, path = "", name = "") {
    const p = (providerType || "").toLowerCase();
    const s = (path || "").toLowerCase();
    const n = (name || "").toLowerCase();

    // 1. OneDrive verificado primeiro para evitar falso-positivo com substring "drive"
    const isOneDrive = (p === "onedrive") || n.includes("onedrive") || s.includes("onedrive");
    if (isOneDrive) {
        return "onedrive";
    }

    // 2. Google Drive
    const isGDrive = (p === "google_drive")
        || n.includes("google")
        || n.includes("drive")
        || s.includes("google")
        || s.includes("meu drive")
        || s.includes("my drive")
        || s.startsWith("g:")
        || s.startsWith("h:");
    if (isGDrive) {
        return "google_drive";
    }

    if (p === "local_folder" || s.length > 0) {
        return "local_folder";
    }
    return "none";
}

// Resolução de imagem de capa quando a URL estática falha (404 ou erro de rede)
window.handleCoverError = async function(img, appId, gameName, initials, gradClass) {
    if (!img.dataset.retried) {
        img.dataset.retried = "1";
        try {
            const resolvedUrl = await invoke("resolve_game_cover", { 
                appId: appId || null, 
                gameName: gameName || null 
            });
            if (resolvedUrl && resolvedUrl !== img.src) {
                img.src = resolvedUrl;
                return;
            }
        } catch (_) {}
    }
    const isSmall = img.classList.contains("game-cover-art-sm");
    const avatar = document.createElement("div");
    avatar.className = `game-avatar ${gradClass}`;
    if (isSmall) {
        avatar.style.width = "38px";
        avatar.style.height = "38px";
    } else {
        avatar.style.width = "44px";
        avatar.style.height = "44px";
        avatar.style.fontSize = "14px";
    }
    avatar.textContent = initials;
    img.replaceWith(avatar);
};

async function updateCloudBadge() {
    try {
        const cloudCfg = await invoke("get_cloud_config");
        cachedCloudConfig = cloudCfg;
        const badgeEl = document.getElementById("cloud-status-badge");
        const iconEl = document.getElementById("cloud-badge-icon");
        const textEl = document.getElementById("cloud-badge-text");
        if (!badgeEl) return;

        badgeEl.classList.remove("cloud-badge-onedrive", "cloud-badge-gdrive", "cloud-badge-warning");

        const identified = identifyCloudProvider(cloudCfg.provider, cloudCfg.local_sync_path);

        if (cloudCfg.enabled) {
            if (identified === "google_drive") {
                if (iconEl) iconEl.innerHTML = getGoogleDriveIcon(17);
                if (textEl) textEl.textContent = "Google Drive";
                badgeEl.classList.add("cloud-badge-gdrive");
                badgeEl.title = t("cloud.badge_title_gdrive", { path: cloudCfg.local_sync_path });
            } else if (identified === "onedrive") {
                if (iconEl) iconEl.innerHTML = getOneDriveIcon(19);
                if (textEl) textEl.textContent = "OneDrive";
                badgeEl.classList.add("cloud-badge-onedrive");
                badgeEl.title = t("cloud.badge_title_onedrive", { path: cloudCfg.local_sync_path });
            } else {
                if (iconEl) iconEl.innerHTML = `<svg style="width:16px;height:16px;flex-shrink:0;vertical-align:middle;" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><path d="M3 7v10a2 2 0 002 2h14a2 2 0 002-2V9a2 2 0 00-2-2h-6l-2-2H5a2 2 0 00-2 2z"/></svg>`;
                if (textEl) textEl.textContent = t("cloud.badge_local");
                badgeEl.title = t("cloud.badge_title_local", { path: cloudCfg.local_sync_path });
            }
        } else {
            if (iconEl) iconEl.innerHTML = getCloudWarnIcon(17);
            if (textEl) textEl.textContent = t("cloud.badge_inactive");
            badgeEl.classList.add("cloud-badge-warning");
            badgeEl.title = t("cloud.badge_title_inactive");
        }
    } catch (e) {
        console.error("Erro ao atualizar badge de nuvem:", e);
    }
}

document.getElementById("cloud-status-badge")?.addEventListener("click", () => {
    showTab("nav-nuvem");
    loadNuvem();
});

async function loadInicio() {
    let latestLocBackup = null;
    try {
        const locs = await invoke("get_locations");
        cachedLocations = locs;
        latestLocBackup = locs.find(l => l.last_backup_time)?.last_backup_time;

        // Jogos recentes: prioriza jogos que possuem histórico de backup ou arquivos monitorados
        const comAtividade = locs.filter(l => l.last_backup_time || (l.monitored_files_count > 0));
        renderJogosRecentes((comAtividade.length > 0 ? comAtividade : locs).slice(0, 6));
    } catch (e) {
        console.error("Erro ao carregar jogos recentes:", e);
    }

    await updateCloudBadge();

    try {
        const data = await invoke("get_dashboard_status");

        const elGames = document.getElementById("kpi-games");
        const elSaves = document.getElementById("kpi-saves");
        const elSavesLabel = document.getElementById("kpi-saves-label");
        const elTime = document.getElementById("kpi-time");
        const totalGames = data.save_locations_count ?? 0;
        const totalFiles = data.snapshots_count ?? 0;
        const pendingSync = data.sync_pending_count ?? 0;

        if (elGames) elGames.textContent = totalGames;
        if (elSaves) elSaves.textContent = totalFiles;
        if (elSavesLabel) {
            elSavesLabel.textContent = pendingSync > 0
                ? t("home.kpi_files_pending", { count: pendingSync })
                : t("home.kpi_files");
        }
        if (elTime) {
            if (data.last_reconciliation_time) {
                elTime.textContent = formatHour(data.last_reconciliation_time);
            } else if (latestLocBackup) {
                elTime.textContent = timeAgo(latestLocBackup);
            } else {
                elTime.textContent = "—";
            }
        }

        const bannerTitle = document.getElementById("status-title");
        const bannerText = document.getElementById("status-text");
        const bannerIcon = document.getElementById("status-icon-circle");
        const cloudEnabled = Boolean(cachedCloudConfig?.enabled);
        const cloudId = identifyCloudProvider(cachedCloudConfig?.provider, cachedCloudConfig?.local_sync_path);
        const cloudLabel = cloudId === "google_drive" ? "Google Drive"
                         : cloudId === "onedrive" ? "Microsoft OneDrive"
                         : t("home.cloud_fallback");

        if (bannerIcon) {
            bannerIcon.classList.remove("status-warn", "status-syncing", "status-idle");
        }

        if (totalGames === 0) {
            if (bannerTitle) bannerTitle.textContent = t("home.status_no_games_title");
            if (bannerText) bannerText.textContent = t("home.status_no_games_text");
            if (bannerIcon) bannerIcon.classList.add("status-idle");
        } else if (!cloudEnabled) {
            if (bannerTitle) bannerTitle.textContent = t("home.status_local_title");
            if (bannerText) bannerText.textContent = t("home.status_local_text");
            if (bannerIcon) bannerIcon.classList.add("status-warn");
        } else if (pendingSync > 0) {
            if (bannerTitle) bannerTitle.textContent = t("home.status_syncing_title");
            if (bannerText) bannerText.textContent = t("home.status_syncing_text", { count: pendingSync, cloud: cloudLabel });
            if (bannerIcon) bannerIcon.classList.add("status-syncing");
        } else {
            if (bannerTitle) bannerTitle.textContent = t("home.status_all_ok_title");
            if (bannerText) bannerText.textContent = t("home.status_all_ok_text", { cloud: cloudLabel });
        }
    } catch (e) {
        console.error("Erro ao carregar dashboard:", e);
    }
}

function renderJogosRecentes(locations) {
    const container = document.getElementById("jogos-recentes-list");
    if (!container) return;
    if (!locations || locations.length === 0) {
        container.innerHTML = `
        <div style="text-align:center;padding:26px 16px;background:rgba(255,255,255,0.02);border:1px dashed var(--border-color, #334155);border-radius:12px;">
            <div style="font-size:28px;margin-bottom:8px;">🎮</div>
            <h3 style="font-size:15px;font-weight:600;margin-bottom:6px;color:var(--text-primary, #f1f5f9);">${escapeHtml(t("home.empty_title"))}</h3>
            <p style="font-size:13px;color:#94a3b8;max-width:440px;margin:0 auto 16px auto;">${escapeHtml(t("home.empty_desc"))}</p>
            <div style="display:flex;justify-content:center;gap:10px;flex-wrap:wrap;">
                <button data-action="trigger-scan" class="btn-primary" style="display:inline-flex;align-items:center;gap:8px;padding:8px 18px;font-size:13px;">
                    <svg width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><path d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                    <span>${escapeHtml(t("home.btn_scan_now"))}</span>
                </button>
                <button data-action="open-add-game" class="btn-secondary" style="display:inline-flex;align-items:center;gap:6px;padding:8px 14px;font-size:13px;">
                    <span>${escapeHtml(t("home.btn_add_manual"))}</span>
                </button>
            </div>
        </div>`;
        return;
    }
    // Jogos encontrados — reseta o contador de auto-refresh
    window._discoveryAutoRefreshCount = 0;

    container.innerHTML = locations.map((loc, i) => {

        const rawName = loc.game_name || t("common.game");
        const initials = rawName.substring(0, 2).toUpperCase();
        const gradClass = `grad-${i % 6}`;
        const appId = (loc.cover_url?.match(/\/apps\/(\d+)\//)?.[1]) || "";
        const avatarHtml = loc.cover_url
            ? `<img src="${escapeHtml(loc.cover_url)}" class="game-cover-art game-cover-art-sm" data-cover-fallback="1" data-app-id="${escapeHtml(appId)}" data-game-name="${escapeHtml(rawName)}" data-initials="${escapeHtml(initials)}" data-grad-class="${gradClass}" alt="${escapeHtml(rawName)}" />`
            : `<div class="game-avatar ${gradClass}" data-loc-id="${escapeHtml(loc.id)}" style="width:40px;height:40px;">${escapeHtml(initials)}</div>`;

        const timeSubtext = loc.last_backup_time ? t("home.backup_time_ago", { time: timeAgo(loc.last_backup_time) }) : (loc.platform || "PC");
        const countLabel = (loc.save_slots_count > 0 && loc.save_slots_count < (loc.monitored_files_count ?? 0))
            ? t("count.slots", { slots: Number(loc.save_slots_count) })
            : t("count.files", { files: Number(loc.monitored_files_count ?? 0) });
        const sizeLabel = loc.total_size_bytes > 0 ? ` · ${loc.total_size_formatted}` : "";
        const statusBadge = loc.last_backup_time
            ? `<span class="badge-synced" title="${escapeHtml(t("home.last_backup_title", { time: loc.last_backup_time }))}">${escapeHtml(t("common.protected"))}</span>`
            : `<span class="badge-synced">${escapeHtml(t("common.active"))}</span>`;

        return `
        <div class="game-item game-card-clickable" data-action="open-game-details" data-loc-id="${escapeHtml(loc.id)}">
            ${avatarHtml}
            <div class="game-info">
                <p class="game-name">${escapeHtml(rawName)}</p>
                <p class="game-subtext">${escapeHtml(countLabel)}${escapeHtml(sizeLabel)} · ${escapeHtml(timeSubtext)}</p>
            </div>
            ${statusBadge}
        </div>`;
    }).join("");

    // Resolução dinâmica em segundo plano para jogos que ainda não possuem URL estática
    locations.forEach((loc, i) => {
        if (!loc.cover_url && loc.game_name) {
            const initials = (loc.game_name || "?").substring(0, 2).toUpperCase();
            const gradClass = `grad-${i % 6}`;
            const safeGameName = (loc.game_name || "").replace(/'/g, "\\'");
            invoke("resolve_game_cover", { appId: null, gameName: loc.game_name }).then(url => {
                if (url) {
                    loc.cover_url = url;
                    const avatarEl = container.querySelector(`.game-avatar[data-loc-id="${loc.id}"]`);
                    if (avatarEl) {
                        const img = document.createElement("img");
                        img.src = url;
                        img.className = "game-cover-art game-cover-art-sm";
                        img.style.width = "38px";
                        img.style.height = "38px";
                        img.alt = loc.game_name;
                        img.onerror = () => window.handleCoverError(img, "", safeGameName, initials, gradClass);
                        avatarEl.replaceWith(img);
                    }
                }
            }).catch(() => {});
        }
    });
}

// ── Aba: Jogos ────────────────────────────────────────────────────────────────

let cachedLocations = [];

async function loadJogos() {
    const container = document.getElementById("jogos-list");
    if (!container) return;
    container.innerHTML = `<p style="font-size:13px;color:#94a3b8;">${escapeHtml(t("games.loading"))}</p>`;
    try {
        cachedLocations = await invoke("get_locations");
        const query = document.getElementById("jogos-search-input")?.value?.trim() || "";
        renderJogosList(query);
    } catch (e) {
        container.innerHTML = `<p style="font-size:13px;color:#ef4444;">${escapeHtml(t("games.error_loading", { err: e }))}</p>`;
    }
}

function renderJogosList(query = "") {
    const container = document.getElementById("jogos-list");
    if (!container) return;

    const lowerQuery = query.toLowerCase();
    const filtered = cachedLocations.filter(loc => {
        const name = (loc.game_name || "").toLowerCase();
        const path = (loc.path || "").toLowerCase();
        return name.includes(lowerQuery) || path.includes(lowerQuery);
    });

    if (filtered.length === 0) {
        if (query) {
            container.innerHTML = `<p style="font-size:13px;color:#94a3b8;padding:12px 0;">${escapeHtml(t("games.no_results", { query }))}</p>`;
        } else {
            container.innerHTML = `
            <div style="text-align:center;padding:36px 16px;background:rgba(255,255,255,0.03);border:1px dashed #cbd5e1;border-radius:12px;margin-top:8px;">
                <p style="font-size:14px;font-weight:600;color:#64748b;margin-bottom:6px;">${escapeHtml(t("games.empty_title"))}</p>
                <p style="font-size:12.5px;color:#94a3b8;margin-bottom:16px;">${escapeHtml(t("games.empty_desc"))}</p>
                <div style="display:inline-flex;gap:10px;">
                    <button data-action="trigger-scan" class="btn-primary" style="display:inline-flex;align-items:center;gap:6px;font-size:13px;padding:8px 14px;">
                        <svg width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><path d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                        <span>${escapeHtml(t("games.btn_scan_installed"))}</span>
                    </button>
                    <button data-action="open-add-game" class="btn-secondary" style="font-size:13px;padding:8px 14px;">
                        ${escapeHtml(t("games.btn_add_folder"))}
                    </button>
                </div>
            </div>`;
        }
        return;
    }

    container.innerHTML = filtered.map((loc, i) => {
        const rawName = loc.game_name || t("common.unknown_game");
        const initials = rawName.substring(0, 2).toUpperCase();
        const gradClass = `grad-${i % 6}`;
        const appId = (loc.cover_url?.match(/\/apps\/(\d+)\//)?.[1]) || "";
        const avatarHtml = loc.cover_url
            ? `<img src="${escapeHtml(loc.cover_url)}" class="game-cover-art" data-cover-fallback="1" data-app-id="${escapeHtml(appId)}" data-game-name="${escapeHtml(rawName)}" data-initials="${escapeHtml(initials)}" data-grad-class="${gradClass}" alt="${escapeHtml(rawName)}" />`
            : `<div class="game-avatar ${gradClass}" data-loc-id="${escapeHtml(loc.id)}" style="width:44px;height:44px;font-size:14px;">${escapeHtml(initials)}</div>`;

        const countLabel = (loc.save_slots_count > 0 && loc.save_slots_count < (loc.monitored_files_count ?? 0))
            ? t("count.slots_files", { slots: Number(loc.save_slots_count), files: Number(loc.monitored_files_count ?? 0) })
            : t("count.files", { files: Number(loc.monitored_files_count ?? 0) });
        const sizeLabel = loc.total_size_bytes > 0 ? ` · ${loc.total_size_formatted}` : "";

        return `
        <div class="content-card game-card-clickable" style="display:flex;align-items:center;gap:14px;margin-bottom:10px;padding:14px;" data-action="open-game-details" data-loc-id="${escapeHtml(loc.id)}">
            ${avatarHtml}
            <div class="game-info">
                <p class="game-name" style="font-size:14px;">${escapeHtml(rawName)}</p>
                <p class="game-subtext game-path-text">${escapeHtml(loc.path || "")}</p>
                <p class="game-subtext">${escapeHtml(countLabel)}${escapeHtml(sizeLabel)} · ${escapeHtml(loc.platform || t("common.generic_platform"))}${loc.last_backup_time ? ` · ${escapeHtml(t("home.backup_time_ago", { time: timeAgo(loc.last_backup_time) }))}` : ""}</p>
            </div>
            <div style="display:flex;align-items:center;gap:8px;">
                <span class="badge-synced">${escapeHtml(t("common.monitored"))}</span>
                <button class="btn-secondary" style="padding:5px 8px;font-size:12px;color:#ef4444;border-color:rgba(239,68,68,0.25);display:inline-flex;align-items:center;" title="${escapeHtml(t("games.remove_title"))}" data-action="delete-game" data-loc-id="${escapeHtml(loc.id)}" data-game-name="${escapeHtml(rawName)}">
                    <svg width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><path d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                </button>
            </div>
        </div>`;
    }).join("");

    // Resolução dinâmica em segundo plano para jogos da lista geral
    filtered.forEach((loc, i) => {
        if (!loc.cover_url && loc.game_name) {
            const initials = (loc.game_name || "?").substring(0, 2).toUpperCase();
            const gradClass = `grad-${i % 6}`;
            const safeGameName = (loc.game_name || "").replace(/'/g, "\\'");
            invoke("resolve_game_cover", { appId: null, gameName: loc.game_name }).then(url => {
                if (url) {
                    loc.cover_url = url;
                    const avatarEl = container.querySelector(`.game-avatar[data-loc-id="${loc.id}"]`);
                    if (avatarEl) {
                        const img = document.createElement("img");
                        img.src = url;
                        img.className = "game-cover-art";
                        img.alt = loc.game_name;
                        img.onerror = () => window.handleCoverError(img, "", safeGameName, initials, gradClass);
                        avatarEl.replaceWith(img);
                    }
                }
            }).catch(() => {});
        }
    });
}

// Filtro em tempo real no campo de busca
document.getElementById("jogos-search-input")?.addEventListener("input", (e) => {
    renderJogosList(e.target.value.trim());
});

window.openAddGameModal = function() {
    const nameInput = document.getElementById("add-game-name");
    const pathInput = document.getElementById("add-game-path");
    if (nameInput) nameInput.value = "";
    if (pathInput) pathInput.value = "";
    document.getElementById("modal-add-game")?.classList.remove("hidden");
    if (nameInput) nameInput.focus();
};

window.triggerScanGames = async function() {
    const buttons = [
        document.getElementById("btn-scan-games"),
        document.getElementById("btn-scan-games-recentes"),
    ].filter(Boolean);

    const savedState = buttons.map(b => ({ btn: b, html: b.innerHTML }));
    buttons.forEach(b => {
        b.disabled = true;
        b.innerHTML = `<span style="width:13px;height:13px;border:2px solid currentColor;border-top-color:transparent;border-radius:50%;display:inline-block;animation:spin 0.8s linear infinite;"></span><span>${escapeHtml(t("games.btn_scanning"))}</span>`;
    });

    showToast(t("toast.scan_started"), "info");
    try {
        const res = await invoke("scan_games");
        showToast(t("toast.scan_done", { games: res.games_count, locations: res.locations_count }), "success");
        await loadJogos();
        await loadInicio();
    } catch (err) {
        showToast(t("toast.scan_error", { err }), "error");
    } finally {
        savedState.forEach(s => {
            s.btn.disabled = false;
            s.btn.innerHTML = s.html;
        });
    }
};

document.getElementById("btn-scan-games")?.addEventListener("click", () => {
    window.triggerScanGames();
});
document.getElementById("btn-scan-games-recentes")?.addEventListener("click", () => {
    window.triggerScanGames();
});

document.getElementById("btn-clean-games")?.addEventListener("click", async () => {
    const btn = document.getElementById("btn-clean-games");
    const originalHtml = btn ? btn.innerHTML : "";
    if (btn) {
        btn.disabled = true;
        btn.innerHTML = `<span style="width:13px;height:13px;border:2px solid currentColor;border-top-color:transparent;border-radius:50%;display:inline-block;animation:spin 0.8s linear infinite;"></span><span>${escapeHtml(t("games.btn_cleaning"))}</span>`;
    }
    try {
        const res = await invoke("clean_unrecognized_games");
        if (res.locations_removed > 0 || res.games_removed > 0) {
            showToast(t("toast.clean_done", { games: res.games_removed, locations: res.locations_removed }), "success");
        } else {
            showToast(t("toast.clean_empty"), "info");
        }
        await loadJogos();
        await loadInicio();
    } catch (err) {
        showToast(t("toast.clean_error", { err }), "error");
    } finally {
        if (btn) {
            btn.disabled = false;
            btn.innerHTML = originalHtml;
        }
    }
});


// ── Modal: Detalhes do Jogo ──────────────────────────────────────────────────

window.openGameDetails = function(locationId) {
    const loc = cachedLocations.find(l => String(l.id) === String(locationId));
    if (!loc) return;

    const modal = document.getElementById("modal-game-details");
    const titleEl = document.getElementById("modal-details-title");
    const pathEl = document.getElementById("modal-details-path");
    const filesEl = document.getElementById("modal-details-files");
    const diskEl = document.getElementById("modal-details-disk");
    const backupEl = document.getElementById("modal-details-backup");
    const openBtn = document.getElementById("btn-details-open-folder");

    if (titleEl) titleEl.textContent = loc.game_name || t("modal.details_default_title");

    // Controle de renomeação inline do jogo
    const renameRow = document.getElementById("details-rename-row");
    const renameInput = document.getElementById("details-rename-input");
    const renameToggleBtn = document.getElementById("btn-details-rename-toggle");
    const renameSaveBtn = document.getElementById("btn-details-rename-save");
    const renameCancelBtn = document.getElementById("btn-details-rename-cancel");
    if (renameRow) renameRow.classList.add("hidden");
    if (renameInput) renameInput.value = loc.game_name || "";
    if (renameToggleBtn) {
        renameToggleBtn.onclick = () => {
            if (!renameRow) return;
            renameRow.classList.toggle("hidden");
            if (!renameRow.classList.contains("hidden") && renameInput) {
                renameInput.value = titleEl?.textContent || loc.game_name || "";
                renameInput.focus();
                renameInput.select();
            }
        };
    }
    if (renameCancelBtn) {
        renameCancelBtn.onclick = () => renameRow?.classList.add("hidden");
    }
    if (renameSaveBtn) {
        renameSaveBtn.onclick = async () => {
            const newName = (renameInput?.value || "").trim();
            if (!newName) {
                showToast(t("toast.rename_invalid"), "error");
                return;
            }
            const oldName = titleEl?.textContent || loc.game_name || "";
            if (newName === oldName) {
                renameRow?.classList.add("hidden");
                return;
            }
            const confirmed = await showConfirmDialog(
                t("dialog.rename_title"),
                t("dialog.rename_msg", { oldName, newName }),
                { confirmLabel: t("common.rename") }
            );
            if (!confirmed) return;
            renameSaveBtn.disabled = true;
            try {
                const updated = await invoke("rename_game", {
                    locationId: String(loc.id),
                    newName
                });
                if (titleEl) titleEl.textContent = updated;
                renameRow?.classList.add("hidden");
                showToast(t("toast.rename_success", { name: updated }), "success");
                await loadJogos();
                await loadInicio();
            } catch (err) {
                showToast(t("toast.rename_error", { err }), "error");
            } finally {
                renameSaveBtn.disabled = false;
            }
        };
    }
    if (pathEl) pathEl.textContent = loc.path || "—";
    if (filesEl) filesEl.textContent = t("count.files", { files: loc.monitored_files_count ?? 0 });
    if (backupEl) backupEl.textContent = loc.last_backup_time ? timeAgo(loc.last_backup_time) : t("common.none");
    if (diskEl) {
        diskEl.textContent = loc.exists_on_disk ? t("modal.details_disk_ok") : t("modal.details_disk_missing");
        diskEl.style.color = loc.exists_on_disk ? "#10b981" : "#ef4444";
    }

    if (openBtn) {
        openBtn.onclick = () => {
            invoke("open_folder", { path: loc.path }).catch(err => {
                showToast(t("toast.open_folder_error", { err }), "error");
            });
        };
    }

    const backupNowBtn = document.getElementById("btn-details-backup-now");
    if (backupNowBtn) {
        backupNowBtn.disabled = false;
        backupNowBtn.textContent = t("modal.details_btn_backup_now");
        backupNowBtn.onclick = async () => {
            backupNowBtn.disabled = true;
            backupNowBtn.textContent = t("modal.details_btn_backing_up");
            try {
                const msg = await invoke("backup_game_now", { locationId: loc.id });
                showToast(msg, "success");
                await loadJogos();
                await loadInicio();
                if (backupEl) backupEl.textContent = t("common.just_now");
            } catch (err) {
                showToast(t("toast.backup_error", { err }), "error");
            } finally {
                backupNowBtn.disabled = false;
                backupNowBtn.textContent = t("modal.details_btn_backup_now");
            }
        };
    }

    const deleteBtn = document.getElementById("btn-details-delete-game");
    if (deleteBtn) {
        deleteBtn.onclick = () => {
            window.confirmDeleteGame(loc.id, loc.game_name);
        };
    }

    const btnRestoreLatest = document.getElementById("btn-details-restore-latest");
    const btnRestoreDaily = document.getElementById("btn-details-restore-daily");
    if (btnRestoreLatest) {
        btnRestoreLatest.onclick = () => window.handleRestoreGame(loc.id, loc.game_name, "latest");
    }
    if (btnRestoreDaily) {
        btnRestoreDaily.onclick = () => window.handleRestoreGame(loc.id, loc.game_name, "daily");
    }

    modal?.classList.remove("hidden");
};

window.handleRestoreGame = async function(locationId, gameName, targetType) {
    const isDaily = targetType === "daily";
    const typeLabel = isDaily ? t("dialog.restore_game_daily_label") : t("dialog.restore_game_latest_label");
    const typeDesc = isDaily
        ? t("dialog.restore_game_daily_desc")
        : t("dialog.restore_game_latest_desc");

    const confirmed = await showConfirmDialog(
        t("dialog.restore_game_title", { label: typeLabel }),
        t("dialog.restore_game_msg", { desc: typeDesc, game: gameName })
    );
    if (!confirmed) return;

    try {
        const result = await invoke("restore_game_saves", { locationId: String(locationId), targetType });
        if (result.success) {
            showToast(t("toast.restore_game_success", { game: gameName, label: typeLabel }), "success");
            document.getElementById("modal-game-details")?.classList.add("hidden");
            await loadInicio();
            await loadJogos();
            await loadAtividade();
        } else {
            showToast(t("toast.restore_failed", { err: result.error || t("common.unknown_error") }), "error");
        }
    } catch (e) {
        showToast(t("toast.restore_error", { err: e }), "error");
    }
};

window.confirmDeleteGame = async function(locationId, gameName) {
    const displayName = gameName || t("common.game");
    let preview = null;
    try {
        preview = await invoke("get_location_removal_preview", { locationId: String(locationId) });
    } catch (_) {
        preview = null;
    }

    let diskLine = t("dialog.delete_game_disk_default");
    if (preview) {
        if (!preview.will_delete_local_backups) {
            diskLine = t("dialog.delete_game_disk_keep", { count: preview.other_locations_count });
        } else if (preview.local_backup_bytes > 0) {
            diskLine = t("dialog.delete_game_disk_delete", { size: formatBytes(preview.local_backup_bytes) });
        } else {
            diskLine = t("dialog.delete_game_disk_none");
        }
    }

    const confirmed = await showConfirmDialog(
        t("dialog.delete_game_title"),
        t("dialog.delete_game_msg", { game: displayName, diskLine }),
        { confirmLabel: t("dialog.delete_game_confirm"), danger: true }
    );
    if (!confirmed) {
        return;
    }
    try {
        const freedBytes = await invoke("remove_game_location", { locationId: String(locationId) });
        const freedMsg = freedBytes > 0 ? t("toast.delete_game_freed", { size: formatBytes(freedBytes) }) : "";
        showToast(t("toast.delete_game_success", { game: displayName, freed: freedMsg }), "success");
        document.getElementById("modal-game-details")?.classList.add("hidden");
        await loadJogos();
        await loadInicio();
        await loadAtividade();
    } catch (err) {
        showToast(t("toast.delete_game_error", { err }), "error");
    }
};

document.getElementById("btn-close-details")?.addEventListener("click", () => {
    document.getElementById("modal-game-details")?.classList.add("hidden");
});
document.getElementById("btn-details-close")?.addEventListener("click", () => {
    document.getElementById("modal-game-details")?.classList.add("hidden");
});

// ── Modal: Adicionar Jogo Manualmente ────────────────────────────────────────

document.getElementById("btn-open-add-game")?.addEventListener("click", () => {
    const nameInput = document.getElementById("add-game-name");
    const pathInput = document.getElementById("add-game-path");
    if (nameInput) nameInput.value = "";
    if (pathInput) pathInput.value = "";
    document.getElementById("modal-add-game")?.classList.remove("hidden");
    nameInput?.focus();
});

document.getElementById("btn-close-add-game")?.addEventListener("click", () => {
    document.getElementById("modal-add-game")?.classList.add("hidden");
});
document.getElementById("btn-cancel-add-game")?.addEventListener("click", () => {
    document.getElementById("modal-add-game")?.classList.add("hidden");
});

document.getElementById("btn-submit-add-game")?.addEventListener("click", async () => {
    const name = document.getElementById("add-game-name")?.value?.trim();
    const path = document.getElementById("add-game-path")?.value?.trim();

    if (!name || !path) {
        showToast(t("toast.add_game_validation"), "error");
        return;
    }

    const btn = document.getElementById("btn-submit-add-game");
    if (btn) {
        btn.textContent = t("modal.add_game_submitting");
        btn.disabled = true;
    }

    try {
        await invoke("add_game", { name, path });
        showToast(t("toast.add_game_success", { name }), "success");
        document.getElementById("modal-add-game")?.classList.add("hidden");
        loadJogos();
    } catch (e) {
        showToast(t("toast.add_game_error", { err: e }), "error");
    } finally {
        if (btn) {
            btn.textContent = t("modal.add_game_submit");
            btn.disabled = false;
        }
    }
});

// ── Aba: Atividade ────────────────────────────────────────────────────────────

let cachedSnapshots = [];
let atividadeVisibleLimit = 40;

async function loadAtividade() {
    const container = document.getElementById("atividade-list");
    if (!container) return;
    container.innerHTML = `<p style="font-size:13px;color:#94a3b8;">${escapeHtml(t("activity.loading"))}</p>`;
    try {
        cachedSnapshots = await invoke("get_snapshots");
        populateAtividadeGameFilter();
        renderAtividadeList();
    } catch (e) {
        container.innerHTML = `<p style="font-size:13px;color:#ef4444;">${escapeHtml(t("activity.error", { err: e }))}</p>`;
    }
}

function populateAtividadeGameFilter() {
    const filterSelect = document.getElementById("atividade-game-filter");
    if (!filterSelect) return;

    const currentVal = filterSelect.value;
    const uniqueGames = [...new Set(cachedSnapshots.map(s => s.game_name).filter(Boolean))].sort();

    filterSelect.innerHTML = `<option value="">${escapeHtml(t("activity.all_games_count", { count: cachedSnapshots.length }))}</option>` +
        uniqueGames.map(g => `<option value="${escapeHtml(g)}">${escapeHtml(g)}</option>`).join("");

    if (uniqueGames.includes(currentVal)) {
        filterSelect.value = currentVal;
    }
}

function isAuxiliarySaveFile(fileName) {
    const lower = (fileName || "").toLowerCase();
    return lower.endsWith(".png")
        || lower.endsWith(".jpg")
        || lower.endsWith(".jpeg")
        || lower.endsWith(".webp")
        || lower.endsWith(".vdf")
        || lower.endsWith("metadata.9.json")
        || lower.endsWith("enabledmods.json");
}

function formatCompactSaveLabel(rawFile) {
    if (!rawFile) return "";
    // Remove prefixo longo de SteamID64 (17 dígitos) para leitura mais limpa (mantido completo no tooltip)
    return rawFile.replace(/^\d{15,20}[\\/]/, "");
}

function formatDateGroupLabel(isoString) {
    if (!isoString) return t("common.earlier");
    const d = new Date(isoString);
    if (Number.isNaN(d.getTime())) return t("common.earlier");
    const today = new Date();
    const yesterday = new Date();
    yesterday.setDate(today.getDate() - 1);

    if (d.toDateString() === today.toDateString()) return t("common.today");
    if (d.toDateString() === yesterday.toDateString()) return t("common.yesterday");
    return d.toLocaleDateString(i18n.getLocale(), { day: "2-digit", month: "short", year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
}

function formatShortTime(isoString) {
    if (!isoString) return "";
    const d = new Date(isoString);
    if (Number.isNaN(d.getTime())) return "";
    return d.toLocaleTimeString(i18n.getLocale(), { hour: "2-digit", minute: "2-digit" });
}

function renderAtividadeList() {
    const container = document.getElementById("atividade-list");
    if (!container) return;

    const filterVal = document.getElementById("atividade-game-filter")?.value || "";
    const searchQuery = (document.getElementById("atividade-search-input")?.value || "").trim().toLowerCase();
    const onlySaves = Boolean(document.getElementById("atividade-only-saves")?.checked);

    let filtered = filterVal
        ? cachedSnapshots.filter(s => s.game_name === filterVal)
        : cachedSnapshots;

    const totalBeforeAux = filtered.length;
    if (onlySaves) {
        const primaryOnly = filtered.filter(s => !isAuxiliarySaveFile(s.file_name));
        if (primaryOnly.length > 0) {
            filtered = primaryOnly;
        }
    }

    if (searchQuery) {
        filtered = filtered.filter(s =>
            (s.game_name || "").toLowerCase().includes(searchQuery)
            || (s.file_name || "").toLowerCase().includes(searchQuery)
        );
    }

    const subtitleEl = document.getElementById("atividade-count-subtitle");
    if (subtitleEl) {
        const hiddenAux = onlySaves ? Math.max(0, totalBeforeAux - filtered.length) : 0;
        subtitleEl.textContent = hiddenAux > 0 && !searchQuery
            ? t("activity.subtitle_filtered", { shown: filtered.length, hidden: hiddenAux })
            : t("activity.subtitle_count", { count: filtered.length });
    }

    if (!filtered || filtered.length === 0) {
        container.innerHTML = `<p style="font-size:13px;color:#94a3b8;padding:12px 0;">${escapeHtml(t("activity.empty"))}</p>`;
        return;
    }

    const visibleItems = filtered.slice(0, atividadeVisibleLimit);

    // Agrupa por dia preservando a ordem cronológica decrescente
    const groups = [];
    const groupMap = new Map();
    for (const s of visibleItems) {
        const label = formatDateGroupLabel(s.created_at);
        if (!groupMap.has(label)) {
            const arr = [];
            groupMap.set(label, arr);
            groups.push({ label, items: arr });
        }
        groupMap.get(label).push(s);
    }

    const groupsHtml = groups.map(group => {
        const rowsHtml = group.items.map(s => {
            const rawName = s.game_name || t("common.save_file");
            const fullFile = s.file_name || s.short_hash || "";
            const compactFile = formatCompactSaveLabel(fullFile);
            const ver = Number(s.version ?? 0);
            const sizeText = s.size_formatted || formatBytes(s.size_bytes);
            const hourText = formatShortTime(s.created_at) || timeAgo(s.created_at);

            return `
            <div class="activity-row">
                <div class="activity-row-main">
                    <span class="activity-dot" title="${escapeHtml(t("activity.backup_ok_title"))}"></span>
                    <span class="activity-game-name">${escapeHtml(rawName)}</span>
                    <span class="activity-file-path" title="${escapeHtml(fullFile)}">${escapeHtml(compactFile)}</span>
                </div>
                <div class="activity-row-meta">
                    <span class="activity-ver-pill">v${ver}</span>
                    <span class="activity-meta-text">${escapeHtml(sizeText)}</span>
                    <span class="activity-meta-text" title="${escapeHtml(timeAgo(s.created_at))}">${escapeHtml(hourText)}</span>
                    <button
                        data-action="restore-snapshot"
                        data-snapshot-id="${escapeHtml(s.id)}"
                        data-game-name="${escapeHtml(rawName)}"
                        data-version="${ver}"
                        data-target-type=""
                        class="btn-restore activity-restore-btn" title="${escapeHtml(t("activity.restore_version_title", { version: ver }))}">
                        ${escapeHtml(t("common.restore"))}
                    </button>
                </div>
            </div>`;
        }).join("");

        return `
        <div>
            <div class="activity-date-label">${escapeHtml(group.label)}</div>
            <div class="activity-group-card">${rowsHtml}</div>
        </div>`;
    }).join("");

    const remaining = filtered.length - visibleItems.length;
    const loadMoreHtml = remaining > 0
        ? `<div style="display:flex;justify-content:center;padding:4px 0 8px;">
            <button type="button" class="btn-secondary" data-action="atividade-load-more" style="font-size:12px;padding:6px 14px;">
                ${escapeHtml(t("activity.load_more", { count: remaining }))}
            </button>
           </div>`
        : "";

    container.innerHTML = groupsHtml + loadMoreHtml;
}

document.getElementById("atividade-game-filter")?.addEventListener("change", () => {
    atividadeVisibleLimit = 40;
    renderAtividadeList();
});
document.getElementById("atividade-only-saves")?.addEventListener("change", () => {
    atividadeVisibleLimit = 40;
    renderAtividadeList();
});
document.getElementById("atividade-search-input")?.addEventListener("input", () => {
    atividadeVisibleLimit = 40;
    renderAtividadeList();
});

window.handleRestoreSnapshot = async function(id, gameName, version, targetType = null) {
    const isDaily = targetType === "daily";
    const isLatest = targetType === "latest";
    const typeLabel = isDaily
        ? t("dialog.restore_snapshot_daily")
        : isLatest
            ? t("dialog.restore_snapshot_latest")
            : t("dialog.restore_snapshot_version", { version });
    const confirmed = await showConfirmDialog(
        t("dialog.restore_snapshot_title", { label: typeLabel }),
        t("dialog.restore_snapshot_msg", { label: typeLabel, game: gameName })
    );
    if (!confirmed) return;

    try {
        const result = await invoke("restore_snapshot", { snapshotId: id, targetType: targetType || null });
        if (result.success) {
            showToast(t("toast.restore_snapshot_success", { label: typeLabel }), "success");
            loadAtividade();
        } else {
            showToast(t("toast.restore_failed", { err: result.error || t("common.unknown_error") }), "error");
        }
    } catch (e) {
        showToast(t("toast.restore_error", { err: e }), "error");
    }
};

// ── Aba: Nuvem ────────────────────────────────────────────────────────────────

let cachedCloudConfig = null;

async function loadNuvem() {
    const container = document.getElementById("nuvem-info");
    if (!container) return;
    try {
        cachedCloudConfig = await invoke("get_cloud_config");
        const prov = cachedCloudConfig.provider;
        const localPath = cachedCloudConfig.local_sync_path || "";
        const identified = identifyCloudProvider(prov, localPath);
        const detected = cachedCloudConfig.detected_folders || [];

        const provName = identified === "onedrive" ? "Microsoft OneDrive" :
                         identified === "google_drive" ? "Google Drive" :
                         prov === "local_folder" ? t("cloud.provider_local") : t("cloud.provider_none");

        const isConnected = cachedCloudConfig.enabled;
        const iconBg = isConnected
            ? (identified === "onedrive" ? "rgba(0,120,212,0.14)" : identified === "google_drive" ? "rgba(52,168,83,0.14)" : "rgba(99,102,241,0.14)")
            : "rgba(100,116,139,0.14)";
        const iconHtml = identified === "google_drive" ? getGoogleDriveIcon(26)
                       : identified === "onedrive" ? getOneDriveIcon(28)
                       : "📁";

        const gdriveDetected = detected.find(
            f => (f.provider_type === "google_drive") || (f.name || "").toLowerCase().includes("google")
        );
        const gdriveFolder = gdriveDetected ? (gdriveDetected.savevault_folder || gdriveDetected.sync_folder) : "";

        const oneDriveDetected = detected.find(
            f => (f.provider_type === "onedrive") || (f.name || "").toLowerCase().includes("onedrive")
        );
        const oneDriveFolder = oneDriveDetected ? (oneDriveDetected.savevault_folder || oneDriveDetected.sync_folder) : "";

        const isGdriveActive = isConnected && identified === "google_drive";
        const isOneDriveActive = isConnected && identified === "onedrive";
        const isCustomActive = isConnected && !isGdriveActive && !isOneDriveActive;

        const gdriveCard = `
            <div class="content-card" style="padding:14px 16px;display:flex;align-items:center;justify-content:space-between;gap:12px;${isGdriveActive ? "border-color:#10b981;" : ""}">
                <div style="display:flex;align-items:center;gap:12px;min-width:0;">
                    <div style="width:40px;height:40px;border-radius:10px;background:rgba(52,168,83,0.12);display:flex;align-items:center;justify-content:center;flex-shrink:0;">
                        ${getGoogleDriveIcon(24)}
                    </div>
                    <div style="min-width:0;">
                        <div style="display:flex;align-items:center;gap:8px;">
                            <p style="font-size:14px;font-weight:600;" class="game-name">Google Drive</p>
                            ${isGdriveActive ? `<span class="badge-synced">${escapeHtml(t("common.active"))}</span>` : ""}
                        </div>
                        <p class="game-subtext" style="font-size:12px;margin-top:2px;word-break:break-all;">
                            ${gdriveFolder
                                ? escapeHtml(t("cloud.detected", { path: gdriveFolder })).replace(escapeHtml(gdriveFolder), `<span style="font-family:ui-monospace, monospace;">${escapeHtml(gdriveFolder)}</span>`)
                                : escapeHtml(t("cloud.gdrive_not_detected"))}
                        </p>
                    </div>
                </div>
                <div style="display:flex;align-items:center;gap:8px;flex-shrink:0;">
                    ${gdriveFolder
                        ? (isGdriveActive
                            ? `<button type="button" class="btn-secondary" style="font-size:12px;" data-action="open-cloud-folder" data-folder-path="${escapeHtml(localPath || gdriveFolder)}">${escapeHtml(t("common.open_folder"))}</button>`
                            : `<button type="button" class="btn-primary" style="font-size:12px;padding:6px 14px;" data-action="activate-cloud-provider" data-provider="google_drive" data-folder-path="${escapeHtml(gdriveFolder)}">${escapeHtml(t("cloud.btn_use_gdrive"))}</button>`)
                        : `<button type="button" class="btn-secondary" style="font-size:12px;" data-action="open-cloud-modal">${escapeHtml(t("cloud.btn_select_folder"))}</button>`}
                </div>
            </div>`;

        const oneDriveCard = `
            <div class="content-card" style="padding:14px 16px;display:flex;align-items:center;justify-content:space-between;gap:12px;${isOneDriveActive ? "border-color:#10b981;" : ""}">
                <div style="display:flex;align-items:center;gap:12px;min-width:0;">
                    <div style="width:40px;height:40px;border-radius:10px;background:rgba(0,120,212,0.12);display:flex;align-items:center;justify-content:center;flex-shrink:0;">
                        ${getOneDriveIcon(26)}
                    </div>
                    <div style="min-width:0;">
                        <div style="display:flex;align-items:center;gap:8px;">
                            <p style="font-size:14px;font-weight:600;" class="game-name">Microsoft OneDrive</p>
                            ${isOneDriveActive ? `<span class="badge-synced">${escapeHtml(t("common.active"))}</span>` : ""}
                        </div>
                        <p class="game-subtext" style="font-size:12px;margin-top:2px;word-break:break-all;">
                            ${oneDriveFolder
                                ? escapeHtml(t("cloud.detected", { path: oneDriveFolder })).replace(escapeHtml(oneDriveFolder), `<span style="font-family:ui-monospace, monospace;">${escapeHtml(oneDriveFolder)}</span>`)
                                : escapeHtml(t("cloud.onedrive_not_detected"))}
                        </p>
                    </div>
                </div>
                <div style="display:flex;align-items:center;gap:8px;flex-shrink:0;">
                    ${oneDriveFolder
                        ? (isOneDriveActive
                            ? `<button type="button" class="btn-secondary" style="font-size:12px;" data-action="open-cloud-folder" data-folder-path="${escapeHtml(localPath || oneDriveFolder)}">${escapeHtml(t("common.open_folder"))}</button>`
                            : `<button type="button" class="btn-primary" style="font-size:12px;padding:6px 14px;" data-action="activate-cloud-provider" data-provider="onedrive" data-folder-path="${escapeHtml(oneDriveFolder)}">${escapeHtml(t("cloud.btn_use_onedrive"))}</button>`)
                        : `<button type="button" class="btn-secondary" style="font-size:12px;" data-action="open-cloud-modal">${escapeHtml(t("cloud.btn_select_folder"))}</button>`}
                </div>
            </div>`;

        const customCard = `
            <div class="content-card" style="padding:14px 16px;display:flex;align-items:center;justify-content:space-between;gap:12px;${isCustomActive ? "border-color:#10b981;" : ""}">
                <div style="display:flex;align-items:center;gap:12px;min-width:0;">
                    <div style="width:40px;height:40px;border-radius:10px;background:rgba(100,116,139,0.12);display:flex;align-items:center;justify-content:center;flex-shrink:0;font-size:18px;">
                        📁
                    </div>
                    <div style="min-width:0;">
                        <div style="display:flex;align-items:center;gap:8px;">
                            <p style="font-size:14px;font-weight:600;" class="game-name">${escapeHtml(t("cloud.custom_title"))}</p>
                            ${isCustomActive ? `<span class="badge-synced">${escapeHtml(t("common.active"))}</span>` : ""}
                        </div>
                        <p class="game-subtext" style="font-size:12px;margin-top:2px;word-break:break-all;">
                            ${isCustomActive && localPath
                                ? escapeHtml(t("cloud.active_at", { path: localPath })).replace(escapeHtml(localPath), `<span style="font-family:ui-monospace, monospace;">${escapeHtml(localPath)}</span>`)
                                : escapeHtml(t("cloud.custom_desc"))}
                        </p>
                    </div>
                </div>
                <div style="display:flex;align-items:center;gap:8px;flex-shrink:0;">
                    <button type="button" class="btn-secondary" style="font-size:12px;" data-action="open-cloud-modal">${escapeHtml(t("cloud.btn_choose_folder"))}</button>
                </div>
            </div>`;

        container.innerHTML = `
            <div class="content-card" style="display:flex;flex-direction:column;gap:14px;margin-bottom:16px;">
                <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;">
                    <div style="display:flex;align-items:center;gap:12px;">
                        <div style="width:42px;height:42px;border-radius:10px;background:${iconBg};display:flex;align-items:center;justify-content:center;">${iconHtml}</div>
                        <div>
                            <p style="font-size:14px;font-weight:600;" class="game-name">${escapeHtml(provName)}</p>
                            <p style="font-size:12px;color:${isConnected ? "#10b981" : "#f59e0b"};font-weight:500;">
                                ${isConnected ? escapeHtml(t("cloud.status_active")) : escapeHtml(t("cloud.status_inactive"))}
                            </p>
                        </div>
                    </div>
                    <div style="display:flex;align-items:center;gap:8px;">
                        ${isConnected && localPath ? `<button type="button" data-action="open-cloud-folder" data-folder-path="${escapeHtml(localPath)}" class="btn-secondary" style="font-size:12px;">${escapeHtml(t("common.open_explorer"))}</button>` : ""}
                        ${isConnected ? `<button type="button" data-action="disable-cloud" class="btn-secondary" style="font-size:12px;color:#ef4444;border-color:rgba(239,68,68,0.3);">${escapeHtml(t("common.disable"))}</button>` : ""}
                    </div>
                </div>
                <div class="cloud-details-footer" style="font-size:12.5px;padding-top:12px;line-height:1.7;">
                    <p>📂 ${escapeHtml(t("cloud.active_dir"))} <strong style="font-family:ui-monospace, monospace;font-size:12px;">${escapeHtml(isConnected && localPath ? localPath : t("cloud.no_active_folder"))}</strong></p>
                </div>
            </div>
            <h3 style="font-size:13px;font-weight:600;color:#94a3b8;text-transform:uppercase;letter-spacing:0.04em;margin:4px 0 10px 2px;">${escapeHtml(t("cloud.choose_provider"))}</h3>
            <div style="display:flex;flex-direction:column;gap:10px;margin-bottom:20px;">
                ${gdriveCard}
                ${oneDriveCard}
                ${customCard}
            </div>
            <div style="display:flex;align-items:center;justify-content:space-between;margin:4px 0 10px 2px;">
                <h3 style="font-size:13px;font-weight:600;color:#94a3b8;text-transform:uppercase;letter-spacing:0.04em;">${escapeHtml(t("cloud.catalog_title"))}</h3>
                <button type="button" class="btn-secondary" style="font-size:11.5px;padding:4px 10px;" data-action="refresh-cloud-games">${escapeHtml(t("cloud.btn_refresh_catalog"))}</button>
            </div>
            <div id="cloud-catalog-list" style="display:flex;flex-direction:column;gap:8px;">
                <p style="font-size:12.5px;color:#94a3b8;">${escapeHtml(t("cloud.catalog_loading"))}</p>
            </div>`;
        loadCloudCatalog();
    } catch (e) {
        container.innerHTML = `<p style="font-size:13px;color:#ef4444;">${escapeHtml(t("cloud.error_status", { err: e }))}</p>`;
    }
}

async function loadCloudCatalog() {
    const listEl = document.getElementById("cloud-catalog-list");
    if (!listEl) return;
    try {
        const games = await invoke("list_cloud_games");
        if (!games || games.length === 0) {
            listEl.innerHTML = `<div class="content-card" style="padding:14px 16px;"><p style="font-size:12.5px;color:#94a3b8;">${escapeHtml(t("cloud.catalog_empty"))}</p></div>`;
            return;
        }
        listEl.innerHTML = games.map(g => `
            <div class="content-card" style="padding:14px 16px;display:flex;align-items:center;justify-content:space-between;gap:12px;">
                <div style="min-width:0;">
                    <p style="font-size:14px;font-weight:600;" class="game-name">${escapeHtml(g.game_name)}</p>
                    <p class="game-subtext" style="font-size:12px;margin-top:2px;">${escapeHtml(t("cloud.catalog_item_meta", { count: Number(g.files_count ?? 0), time: timeAgo(g.latest_backup_at) }))}</p>
                    <p class="game-subtext" style="font-size:11px;font-family:ui-monospace, monospace;margin-top:2px;word-break:break-all;">${escapeHtml(t("cloud.catalog_dest", { path: g.target_path }))}</p>
                </div>
                <button type="button" class="btn-primary" style="font-size:12px;padding:7px 14px;flex-shrink:0;" data-action="restore-from-cloud" data-game-name="${escapeHtml(g.game_name)}">
                    ${escapeHtml(t("cloud.btn_restore_from_cloud"))}
                </button>
            </div>
        `).join("");
    } catch (e) {
        listEl.innerHTML = `<p style="font-size:12.5px;color:#ef4444;">${escapeHtml(t("cloud.error_catalog", { err: e }))}</p>`;
    }
}

window.handleRestoreGameFromCloud = async function(gameName, btnEl) {
    const confirmed = await showConfirmDialog(
        t("dialog.restore_cloud_title", { game: gameName }),
        t("dialog.restore_cloud_msg", { game: gameName })
    );
    if (!confirmed) return;

    const origText = btnEl ? btnEl.textContent : "";
    if (btnEl) {
        btnEl.disabled = true;
        btnEl.textContent = t("common.restoring");
    }
    try {
        const res = await invoke("restore_game_from_cloud", { gameName });
        if (res.files_failed === 0) {
            showToast(t("toast.cloud_restore_success", { game: res.game_name, restored: res.files_restored }), "success");
        } else {
            showToast(t("toast.cloud_restore_partial", { game: res.game_name, restored: res.files_restored, failed: res.files_failed }), "error");
        }
        await loadInicio();
        await loadJogos();
    } catch (e) {
        showToast(t("toast.cloud_restore_error", { err: e }), "error");
    } finally {
        if (btnEl) {
            btnEl.disabled = false;
            btnEl.textContent = origText || t("cloud.btn_restore_from_cloud");
        }
    }
};

window.activateCloudProvider = async function(provider, folderPath) {
    try {
        await invoke("update_cloud_config", {
            provider,
            localSyncPath: folderPath,
            enabled: true,
        });
        const label = provider === "google_drive" ? "Google Drive" : provider === "onedrive" ? "Microsoft OneDrive" : t("cloud.provider_custom");
        showToast(t("toast.cloud_provider_enabled", { label }), "success");
        await loadNuvem();
        await updateCloudBadge();
        await loadInicio();
    } catch (e) {
        showToast(t("toast.cloud_provider_error", { err: e }), "error");
    }
};

window.disableCloudSync = async function() {
    const confirmed = await showConfirmDialog(
        t("dialog.disable_cloud_title"),
        t("dialog.disable_cloud_msg")
    );
    if (!confirmed) return;
    try {
        await invoke("update_cloud_config", {
            provider: "none",
            localSyncPath: null,
            enabled: false,
        });
        showToast(t("toast.cloud_disabled"), "info");
        await loadNuvem();
        await updateCloudBadge();
    } catch (e) {
        showToast(t("toast.cloud_disable_error", { err: e }), "error");
    }
};

window.quickEnableOneDrive = async function(folderPath) {
    return window.activateCloudProvider("onedrive", folderPath);
};

window.openCloudModal = function() {
    const modal = document.getElementById("modal-cloud-config");
    const listEl = document.getElementById("cloud-detected-list");
    const customInput = document.getElementById("cloud-custom-path");

    if (customInput && cachedCloudConfig) {
        customInput.value = cachedCloudConfig.local_sync_path || "";
    }

    if (listEl && cachedCloudConfig) {
        const folders = cachedCloudConfig.detected_folders || [];
        if (folders.length === 0) {
            listEl.innerHTML = `<p style="font-size:12px;color:#94a3b8;">${escapeHtml(t("modal.cloud_detected_empty"))}</p>`;
        } else {
            listEl.innerHTML = folders.map(f => {
                const targetFolder = f.savevault_folder || f.sync_folder || f.path || "";
                const provType = f.provider_type || f.provider || "";
                const identified = identifyCloudProvider(provType, targetFolder, f.name);
                const icon = identified === "onedrive" ? getOneDriveIcon(22) 
                           : identified === "google_drive" ? getGoogleDriveIcon(20) 
                           : "📁";
                return `
                <div class="content-card" style="padding:10px 14px;display:flex;align-items:center;justify-content:space-between;cursor:pointer;" data-action="select-cloud-folder" data-provider="${escapeHtml(provType || identified)}" data-folder-path="${escapeHtml(targetFolder)}">
                    <div style="display:flex;align-items:center;gap:12px;">
                        <span style="display:flex;align-items:center;justify-content:center;width:24px;height:24px;">${icon}</span>
                        <div>
                            <p style="font-weight:600;font-size:13px;" class="game-name">${escapeHtml(f.name || t("cloud.badge_default"))}</p>
                            <p class="game-subtext" style="font-size:11.5px;font-family:ui-monospace, monospace;">${escapeHtml(targetFolder)}</p>
                        </div>
                    </div>
                    <button type="button" class="btn-secondary" style="font-size:11px;padding:4px 10px;">${escapeHtml(t("common.use_this"))}</button>
                </div>
            `;
            }).join("");
        }
    }

    modal?.classList.remove("hidden");
};

window.selectCloudFolder = function(provider, path) {
    const customInput = document.getElementById("cloud-custom-path");
    if (customInput) customInput.value = path;
};

document.getElementById("btn-open-cloud-config")?.addEventListener("click", () => {
    window.openCloudModal();
});
document.getElementById("btn-close-cloud")?.addEventListener("click", () => {
    document.getElementById("modal-cloud-config")?.classList.add("hidden");
});
document.getElementById("btn-cancel-cloud")?.addEventListener("click", () => {
    document.getElementById("modal-cloud-config")?.classList.add("hidden");
});

document.getElementById("btn-save-cloud")?.addEventListener("click", async () => {
    const customPath = document.getElementById("cloud-custom-path")?.value?.trim() || "";
    const btn = document.getElementById("btn-save-cloud");
    if (btn) {
        btn.textContent = t("common.saving");
        btn.disabled = true;
    }

    try {
        let provider = "none";
        if (customPath) {
            if (customPath.toLowerCase().includes("onedrive")) {
                provider = "onedrive";
            } else if (customPath.toLowerCase().includes("google")) {
                provider = "google_drive";
            } else {
                provider = "local_folder";
            }
        }
        const enabled = Boolean(customPath);
        await invoke("update_cloud_config", {
            provider,
            localSyncPath: customPath || null,
            enabled,
        });
        showToast(t("toast.cloud_saved"), "success");
        document.getElementById("modal-cloud-config")?.classList.add("hidden");
        await loadNuvem();
        await updateCloudBadge();
    } catch (e) {
        showToast(t("toast.cloud_save_error", { err: e }), "error");
    } finally {
        if (btn) {
            btn.textContent = t("modal.cloud_btn_save");
            btn.disabled = false;
        }
    }
});

// ── Aba: Configurações ────────────────────────────────────────────────────────

async function loadConfig() {
    try {
        const cfg = await invoke("get_config");

        const elBackupDir = document.getElementById("cfg-backup-dir");
        const elCloudSync = document.getElementById("cfg-cloud-sync-path");
        const elDbPath = document.getElementById("cfg-database-path");
        const elMaxVersions = document.getElementById("cfg-max-versions");
        const elReconcile = document.getElementById("cfg-reconcile-interval");
        const elDebounce = document.getElementById("cfg-debounce-ms");
        const elLogLevel = document.getElementById("cfg-log-level");
        const elAutostart = document.getElementById("cfg-autostart");
        const elLanguage = document.getElementById("cfg-language");

        if (elBackupDir) elBackupDir.value = cfg.backup_dir || "";
        if (elCloudSync) elCloudSync.value = cfg.cloud_sync_path || "";
        if (elDbPath) elDbPath.value = cfg.database_path || "";
        if (elMaxVersions) elMaxVersions.value = String(cfg.max_versions || 10);
        if (elReconcile) elReconcile.value = String(cfg.reconciliation_interval_secs || 30);
        if (elDebounce) elDebounce.value = String(cfg.debounce_ms || 2000);
        if (elLogLevel) elLogLevel.value = cfg.log_level || "info";
        if (elAutostart) elAutostart.checked = Boolean(cfg.autostart);
        if (elLanguage) {
            const lang = i18n.normalizeLanguage(cfg.language || i18n.getLanguage());
            elLanguage.value = lang;
            if (lang !== i18n.getLanguage()) {
                applyLanguageChange(lang, false);
            }
        }
    } catch (e) {
        console.error("Erro ao carregar configurações:", e);
    }
    loadIgnoredLocations();
}

function applyLanguageChange(langCode, notifyToast = true) {
    const lang = i18n.setLanguage(langCode);
    const isDark = document.body.classList.contains("dark");
    const themeLabel = document.getElementById("theme-toggle-label");
    if (themeLabel) {
        themeLabel.textContent = isDark ? t("nav.theme_light") : t("nav.theme_dark");
    }
    updateCloudBadge();
    loadInicio();
    if (!document.getElementById("tab-jogos")?.classList.contains("hidden")) {
        renderJogosList(document.getElementById("jogos-search-input")?.value?.trim() || "");
    }
    if (!document.getElementById("tab-atividade")?.classList.contains("hidden")) {
        populateAtividadeGameFilter();
        renderAtividadeList();
    }
    if (!document.getElementById("tab-nuvem")?.classList.contains("hidden")) {
        loadNuvem();
    }
    if (!document.getElementById("tab-config")?.classList.contains("hidden")) {
        loadIgnoredLocations();
    }
    if (latestUpdateInfo) {
        renderUpdateStatus(latestUpdateInfo);
    } else {
        initAppVersion();
    }
    if (notifyToast) {
        showToast(t("toast.language_changed"), "success");
    }
    return lang;
}

document.getElementById("cfg-language")?.addEventListener("change", async (e) => {
    const selectedLang = e.target.value;
    const applied = applyLanguageChange(selectedLang, true);
    try {
        await invoke("set_language", { language: applied });
    } catch (err) {
        console.error("Failed to persist language:", err);
    }
});

async function loadIgnoredLocations() {
    const container = document.getElementById("ignored-locations-list");
    if (!container) return;
    try {
        const items = await invoke("get_ignored_locations");
        if (!items || items.length === 0) {
            container.innerHTML = `<p style="font-size:12px;color:#94a3b8;">${escapeHtml(t("settings.blacklist_empty"))}</p>`;
            return;
        }
        container.innerHTML = items.map(item => `
            <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;padding:8px 10px;border-radius:8px;background:rgba(148,163,184,0.08);">
                <div style="min-width:0;">
                    <p style="font-size:13px;font-weight:600;" class="game-name">${escapeHtml(item.game_name)}</p>
                    <p style="font-size:11px;font-family:ui-monospace, monospace;color:#94a3b8;word-break:break-all;">${escapeHtml(item.path)}</p>
                </div>
                <button type="button" class="btn-secondary" style="font-size:11.5px;padding:4px 10px;flex-shrink:0;" data-action="unignore-location" data-ignored-id="${escapeHtml(item.id)}">
                    ${escapeHtml(t("common.unlock"))}
                </button>
            </div>
        `).join("");
    } catch (e) {
        container.innerHTML = `<p style="font-size:12px;color:#ef4444;">${escapeHtml(t("settings.blacklist_error", { err: e }))}</p>`;
    }
}

// Botão Salvar Configurações
document.getElementById("btn-save-config")?.addEventListener("click", async () => {
    const btn = document.getElementById("btn-save-config");
    if (btn) {
        btn.textContent = t("common.saving");
        btn.disabled = true;
    }

    try {
        const backupDir = document.getElementById("cfg-backup-dir")?.value?.trim() || "";
        const cloudSyncPath = document.getElementById("cfg-cloud-sync-path")?.value?.trim() || null;
        const maxVersions = parseInt(document.getElementById("cfg-max-versions")?.value, 10) || 10;
        const reconciliationInterval = parseInt(document.getElementById("cfg-reconcile-interval")?.value, 10) || 30;
        const debounceMs = parseInt(document.getElementById("cfg-debounce-ms")?.value, 10) || 2000;
        const logLevel = document.getElementById("cfg-log-level")?.value || "info";
        const databasePath = document.getElementById("cfg-database-path")?.value || "";
        const autostart = Boolean(document.getElementById("cfg-autostart")?.checked);
        const language = document.getElementById("cfg-language")?.value || i18n.getLanguage();

        const payload = {
            max_versions: maxVersions,
            debounce_ms: debounceMs,
            reconciliation_interval_secs: reconciliationInterval,
            log_level: logLevel,
            backup_dir: backupDir,
            database_path: databasePath,
            autostart,
            cloud_sync_path: cloudSyncPath,
            language,
        };

        await invoke("save_config", { newCfg: payload });
        showToast(t("toast.config_saved"), "success");
        await loadConfig();
        await loadNuvem();
        await updateCloudBadge();
    } catch (e) {
        showToast(t("toast.config_save_error", { err: e }), "error");
    } finally {
        if (btn) {
            btn.textContent = t("settings.btn_save");
            btn.disabled = false;
        }
    }
});

// Botão Abrir Pasta de Backups no Explorer
document.getElementById("btn-open-backup-dir")?.addEventListener("click", () => {
    const path = document.getElementById("cfg-backup-dir")?.value;
    if (path) {
        invoke("open_path_in_explorer", { path }).catch(err => showToast(t("toast.generic_error", { err }), "error"));
    }
});

// Botão Abrir Pasta de Nuvem no Explorer
document.getElementById("btn-open-cloud-sync-dir")?.addEventListener("click", () => {
    const path = document.getElementById("cfg-cloud-sync-path")?.value;
    if (path) {
        invoke("open_path_in_explorer", { path }).catch(err => showToast(t("toast.generic_error", { err }), "error"));
    }
});

// Botão Abrir Pasta do Banco no Explorer
document.getElementById("btn-open-db-dir")?.addEventListener("click", () => {
    const path = document.getElementById("cfg-database-path")?.value;
    if (path) {
        invoke("open_path_in_explorer", { path }).catch(err => showToast(t("toast.generic_error", { err }), "error"));
    }
});

// Botão Manutenção: Otimizar Banco SQLite
document.getElementById("btn-optimize-db")?.addEventListener("click", async () => {
    const btn = document.getElementById("btn-optimize-db");
    if (btn) {
        btn.textContent = t("settings.btn_optimizing");
        btn.disabled = true;
    }
    try {
        const res = await invoke("optimize_database");
        showToast(t("toast.optimize_success", { count: res.purged_sync_items, size: res.db_size_formatted }), "success");
    } catch (e) {
        showToast(t("toast.optimize_error", { err: e }), "error");
    } finally {
        if (btn) {
            btn.textContent = t("settings.btn_optimize_db");
            btn.disabled = false;
        }
    }
});

// Botão Manutenção: Exportar Backups em ZIP
document.getElementById("btn-export-zip")?.addEventListener("click", async () => {
    const btn = document.getElementById("btn-export-zip");
    if (btn) {
        btn.textContent = t("settings.btn_exporting");
        btn.disabled = true;
    }
    try {
        const res = await invoke("export_backup_zip");
        showToast(t("toast.export_success", { size: res.file_size_formatted }), "success");
    } catch (e) {
        showToast(t("toast.export_error", { err: e }), "error");
    } finally {
        if (btn) {
            btn.textContent = t("settings.btn_export_zip");
            btn.disabled = false;
        }
    }
});

// ── Botão Sincronizar Agora ──────────────────────────────────────────────────

document.getElementById("btn-reconcile")?.addEventListener("click", async () => {
    const btn = document.getElementById("btn-reconcile");
    if (btn) {
        btn.textContent = t("home.btn_syncing");
        btn.disabled = true;
    }
    try {
        const result = await invoke("trigger_reconcile");
        showToast(t("toast.reconcile_done", { result }), "success");
        loadInicio();
    } catch (e) {
        showToast(t("toast.reconcile_error", { err: e }), "error");
    } finally {
        if (btn) {
            btn.textContent = t("home.btn_sync_now");
            btn.disabled = false;
        }
    }
});

// ── Verificação e Instalação de Atualizações (GitHub Releases) ───────────────

let latestUpdateInfo = null;
const DEFAULT_RELEASES_URL = "https://github.com/pedrojunior01/checkpoint/releases/latest";

async function initAppVersion() {
    const versionEl = document.getElementById("app-current-version");
    try {
        const ver = await invoke("get_app_version");
        if (versionEl) versionEl.textContent = `v${ver}`;
    } catch {
        if (versionEl) versionEl.textContent = "—";
    }
}

function renderUpdateStatus(info) {
    const statusText = document.getElementById("update-status-text");
    const panel = document.getElementById("update-available-panel");
    const titleEl = document.getElementById("update-available-title");
    const notesEl = document.getElementById("update-release-notes");
    const installBtn = document.getElementById("btn-install-update");
    const navBadge = document.getElementById("nav-config-update-badge");

    if (info.update_available) {
        if (statusText) {
            statusText.textContent = t("settings.update_available_status", {
                current: info.current_version,
                latest: info.latest_version,
            });
        }
        if (titleEl) {
            titleEl.textContent = t("settings.update_available_title_ver", {
                latest: info.latest_version,
            });
        }
        if (notesEl) {
            if (info.release_notes && info.release_notes.trim()) {
                notesEl.textContent = info.release_notes.trim();
                notesEl.classList.remove("hidden");
            } else {
                notesEl.classList.add("hidden");
            }
        }
        if (installBtn) {
            const canAutoInstall = Boolean(info.installer_url && info.installer_name && info.installer_sha256_url);
            installBtn.textContent = canAutoInstall
                ? t("settings.btn_download_install_ver", { latest: info.latest_version })
                : t("settings.btn_open_github_download");
        }
        panel?.classList.remove("hidden");
        navBadge?.classList.remove("hidden");
    } else {
        if (statusText) {
            statusText.textContent = t("settings.up_to_date_status", {
                current: info.current_version,
            });
        }
        panel?.classList.add("hidden");
        navBadge?.classList.add("hidden");
    }
}

async function runUpdateCheck(silent = false) {
    const checkBtn = document.getElementById("btn-check-updates");

    if (!silent && checkBtn) {
        checkBtn.disabled = true;
        checkBtn.textContent = t("settings.btn_checking_updates");
    }

    try {
        const info = await invoke("check_for_updates", { forceRefresh: !silent });
        latestUpdateInfo = info;
        renderUpdateStatus(info);

        if (info.update_available) {
            if (!silent) {
                showToast(t("toast.update_available", { latest: info.latest_version }), "info");
            }
        } else {
            if (!silent) {
                showToast(t("toast.update_latest", { current: info.current_version }), "success");
            }
        }
    } catch (e) {
        if (!silent) {
            showToast(t("toast.update_check_error", { err: e }), "error");
        }
    } finally {
        if (!silent && checkBtn) {
            checkBtn.disabled = false;
            checkBtn.textContent = t("settings.btn_check_updates");
        }
    }
}

document.getElementById("btn-check-updates")?.addEventListener("click", () => {
    runUpdateCheck(false);
});

document.getElementById("btn-open-releases-github")?.addEventListener("click", () => {
    const url = latestUpdateInfo?.release_url || DEFAULT_RELEASES_URL;
    invoke("open_release_url", { url }).catch((e) =>
        showToast(t("toast.open_github_error", { err: e }), "error")
    );
});

document.getElementById("btn-install-update")?.addEventListener("click", async () => {
    if (!latestUpdateInfo) return;
    if (!latestUpdateInfo.installer_url || !latestUpdateInfo.installer_name || !latestUpdateInfo.installer_sha256_url) {
        invoke("open_release_url", {
            url: latestUpdateInfo.release_url || DEFAULT_RELEASES_URL
        }).catch((e) => showToast(t("toast.open_release_error", { err: e }), "error"));
        return;
    }

    const confirmed = await showConfirmDialog(
        t("dialog.update_title", { version: latestUpdateInfo.latest_version }),
        t("dialog.update_msg", { name: latestUpdateInfo.installer_name }),
        { confirmLabel: t("settings.btn_download_install") }
    );
    if (!confirmed) return;

    const btn = document.getElementById("btn-install-update");
    if (btn) {
        btn.disabled = true;
        btn.textContent = t("settings.btn_downloading_installer");
    }
    try {
        await invoke("install_update", {
            installerUrl: latestUpdateInfo.installer_url,
            installerName: latestUpdateInfo.installer_name,
            installerSha256Url: latestUpdateInfo.installer_sha256_url || null
        });
        showToast(t("toast.update_started"), "success");
    } catch (e) {
        showToast(t("toast.update_install_error", { err: e }), "error");
        if (btn) {
            btn.disabled = false;
            btn.textContent = t("settings.btn_download_install_ver", { latest: latestUpdateInfo.latest_version });
        }
    }
});

// ── Inicialização ────────────────────────────────────────────────────────────

document.addEventListener("DOMContentLoaded", async () => {
    i18n.applyTranslations(document);
    initTheme();
    initAppVersion();
    try {
        const cfg = await invoke("get_config");
        if (cfg?.language) {
            i18n.setLanguage(cfg.language);
            initTheme();
        }
    } catch (_) {}
    showTab("nav-inicio");
    loadInicio();
    setTimeout(() => runUpdateCheck(true), 3000);
    setInterval(() => {
        const activeTab = document.querySelector(".nav-item.active")?.id;
        if (activeTab === "nav-inicio") {
            loadInicio();
        } else if (activeTab === "nav-atividade") {
            loadAtividade();
        }
    }, 10000);
});
