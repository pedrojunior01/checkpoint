# Privacy Policy

**checkpoint** is a local-first, open-source Windows desktop application for backing up and synchronizing game save files.

## No Telemetry or Developer Servers

- **checkpoint** does **not** collect telemetry, usage analytics, crash reports, advertising identifiers, or personal information.
- The maintainer operates **no backend servers** and never receives your game save files, file paths, or account credentials.

## Local Data Storage

All application state is stored strictly on your local Windows machine:

- Configuration, database (`checkpoint.db`), cover cache, and rotating diagnostic logs (`checkpoint.log`) are stored under `%APPDATA%\checkpoint\`.
- Local versioned save snapshots are stored in your configured local backup directory.
- Optional OAuth refresh tokens (if you choose to connect Google Drive or Microsoft OneDrive via OAuth) are stored locally in the Windows Credential Manager (`keyring`), never in plain text files.

## Outbound Network Connections

**checkpoint** only connects to external third-party public endpoints for explicit application features:

1. **GitHub Releases API (`api.github.com` / `github.com/pedrojunior01/checkpoint/releases/`):** Used to check for new versions (cached locally for 6 hours) and download official updates when explicitly approved by the user, with mandatory SHA-256 verification.
2. **Ludusavi Game Save Manifest (`raw.githubusercontent.com`):** Downloaded and cached locally (with `ETag` / `304`) to identify known save file locations for installed games.
3. **Steam Store Search & CDN (`store.steampowered.com`, `*.steamstatic.com`, `*.akamaihd.net`):** Used optionally to display official game cover artwork in the desktop interface.
4. **User-Configured Cloud Storage (Optional):** Only if you explicitly enable and authorize Google Drive or Microsoft OneDrive sync, **checkpoint** uploads/downloads your encrypted-in-transit (HTTPS) save backups directly between your PC and your own cloud account.

## Contact

For privacy or security questions, open a discussion or private advisory on [github.com/pedrojunior01/checkpoint](https://github.com/pedrojunior01/checkpoint).
