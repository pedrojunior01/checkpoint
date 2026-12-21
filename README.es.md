# checkpoint

[![CI](https://github.com/pedrojunior01/checkpoint/actions/workflows/ci.yml/badge.svg)](https://github.com/pedrojunior01/checkpoint/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/pedrojunior01/checkpoint)](https://github.com/pedrojunior01/checkpoint/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) | [Português (Brasil)](README.pt-BR.md) | Español

Aplicación de escritorio para Windows de copia de seguridad automática y sincronización en la nube de partidas guardadas, escrita en Rust con interfaz Tauri v2.

![Interfaz de checkpoint](docs/assets/dashboard.png)

## Descripción general

`checkpoint` se ejecuta discretamente en la bandeja del sistema de Windows, detecta los juegos instalados y sus directorios de guardado, supervisa las escrituras en tiempo real y sincroniza copias versionadas con tu carpeta en la nube.

- **Detección multiplataforma:** Encuentra juegos de Steam, Epic Games, Xbox / Game Pass, GOG Galaxy, EA, Ubisoft y emuladores habituales mediante el manifiesto de Ludusavi (con caché local vía ETag/304 y un índice rápido para Windows), además de permitir añadir cualquier carpeta manualmente.
- **Monitoreo en tiempo real:** Supervisa los directorios de guardado mediante `ReadDirectoryChangesW` con debounce adaptativo, manejo de archivos bloqueados por el juego y filtrado de cachés temporales.
- **Preservación de subcarpetas y ranuras:** Mantiene intacta la estructura original de carpetas con múltiples ranuras (por ejemplo, `AutoSave-0\sav.dat`, `ManualSave-1\sav.dat`) sin sobrescribir ni aplanar archivos.
- **Instantáneas con deduplicación:** Utiliza hash BLAKE3 en streaming y mantiene dos niveles de restauración (`latest` y `daily`) en una base de datos SQLite local.
- **Restauración segura:** Crea automáticamente una copia de seguridad (*safety backup*) del guardado actual con marca de tiempo antes de restaurar una instantánea anterior mediante reemplazo atómico.
- **Nube organizada y recuperación en otro PC:** Sincroniza con Google Drive, OneDrive o cualquier carpeta personalizada bajo `<NombreDelJuego>/latest/...`, permitiéndote restaurar juegos completos en otro equipo directamente desde la pestaña Nube.
- **Lista negra y registros:** Los juegos quitados del monitoreo pueden gestionarse y reactivarse en Configuración, y los registros de ejecución se guardan en `%APPDATA%\checkpoint\logs\checkpoint.log` con rotación automática cada 5 MB.

## Descarga

Los binarios precompilados para Windows x64 están disponibles en la página de [Releases](https://github.com/pedrojunior01/checkpoint/releases/latest):

- `checkpoint-setup-v1.1.1.exe` — Instalador para Windows (Inno Setup, con opción de iniciar con Windows)
- `checkpoint-setup-v1.1.1.exe.sha256` — Suma de verificación SHA-256 del instalador
- `checkpoint-v1.1.1-windows-x64.zip` — Archivo portátil
- `checkpoint-v1.1.1-windows-x64.zip.sha256` — Suma de verificación SHA-256 de la versión portátil

### Requisitos

- Windows 10 (build 19041+) o Windows 11 x64
- WebView2 Runtime (preinstalado en Windows 10/11)

## Compilación desde el código fuente

Requiere Rust 1.75+ (toolchain MSVC recomendada en Windows).

```powershell
git clone https://github.com/pedrojunior01/checkpoint.git
cd checkpoint

# Ejecutar la aplicación de escritorio (feature predeterminada: desktop)
cargo run -p checkpoint-app

# Compilar binario release optimizado (target\release\checkpoint.exe)
cargo build -p checkpoint-app --release

# Ejecutar la suite de pruebas
cargo test --workspace
```

### Uso por CLI y modo headless

```powershell
checkpoint --version
checkpoint --help
checkpoint list
checkpoint add "Nombre del Juego" "C:\Ruta\A\Los\Guardados"
checkpoint restore list
checkpoint restore <id-de-instantanea>
```

Para compilar o ejecutar sin la interfaz gráfica de escritorio:

```powershell
cargo run -p checkpoint-app --no-default-features
cargo run -p checkpoint-app --bin scan_report
```

## Estructura del workspace

```text
checkpoint/
├── crates/
│   ├── checkpoint-core/       # Modelos de dominio, configuración, rutas de Windows y autostart
│   ├── checkpoint-db/         # SQLite integrado (modo WAL) y migraciones de esquema
│   ├── checkpoint-discovery/  # Detectores de tiendas/emuladores, caché Ludusavi y heurísticas
│   ├── checkpoint-monitor/    # Monitor de sistema de archivos, debounce y filtrado de ruido
│   ├── checkpoint-backup/     # Hash BLAKE3 en streaming, instantáneas y restauración segura
│   ├── checkpoint-cloud/      # Detección de carpetas en la nube y OAuth 2.0 (PKCE) para Drive/OneDrive
│   ├── checkpoint-sync/       # Cola asíncrona transaccional de sincronización con backoff
│   └── checkpoint-app/        # App de escritorio (Tauri v2), comandos IPC, CLI y scan_report
├── docs/                     # Arquitectura, esquema de base de datos, contrato IPC y guía de desarrollo
├── installer/                # Script de Inno Setup (checkpoint.iss)
└── scripts/                  # Script de empaquetado de release (package-release.ps1)
```

## Documentación

- [Arquitectura](docs/ARCHITECTURE.md)
- [Guía de crates](docs/CRATES_GUIDE.md)
- [Frontend e IPC](docs/FRONTEND_AND_IPC.md)
- [Esquema de base de datos](docs/DATABASE_SCHEMA.md)
- [Guía de desarrollo](docs/DEVELOPMENT_GUIDE.md)
- [Estado del proyecto](docs/PROJECT_STATUS.md)
- [Política de privacidad](docs/PRIVACY_POLICY.md)

## Contribución

Consulta [CONTRIBUTING.md](CONTRIBUTING.md) y [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## Licencia

MIT — consulta [LICENSE](LICENSE).
