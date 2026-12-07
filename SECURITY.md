# Security Policy

## Supported Versions

Security updates are applied to the following versions of **checkpoint**:

| Version | Supported |
| :--- | :--- |
| `1.1.x` (beta / next) | Yes |
| `1.0.x` | Yes |
| `< 1.0.0` | No |

## Security Model & Scope

- **Integrity vs. Encryption:** Local snapshots and cloud copies are stored as readable files (so users can inspect and recover them manually in Google Drive / OneDrive). Integrity and deduplication are enforced via **BLAKE3** hashes — saves are **not** encrypted at rest.
- **OAuth & Credentials:** Google Drive and OneDrive OAuth flows use **PKCE S256 (RFC 7636)** and store refresh tokens in the Windows Credential Manager (`keyring`). Local `.env` files are never packaged into installers or releases.
- **Desktop & Local API Hardening:** The desktop app enforces a restricted Tauri CSP, does not start the local HTTP DEV-UI server (`127.0.0.1:4040`) by default (`CHECKPOINT_DEV_UI=1` opt-in), and enforces exact `Origin`/`Host` validation plus a per-session `X-Checkpoint-Token` header on all `POST` endpoints.
- **Auto-Updater:** Downloads are restricted strictly to `https://github.com/pedrojunior01/checkpoint/releases/download/*.exe`, validated for Windows PE headers (`MZ`), and verified against the release's official `.exe.sha256` checksum before execution.
- **Dependency Auditing:** CI runs `cargo-audit` (RustSec) on every push and pull request, alongside weekly Dependabot updates.

## Reporting a Vulnerability

If you discover a security vulnerability in **checkpoint**, please do not open a public issue.

1. Submit a private report via [GitHub Security Advisories](https://github.com/pedrojunior01/checkpoint/security/advisories/new) for `pedrojunior01/checkpoint`.
2. Include:
   - Affected version and operating system.
   - Vulnerability class (e.g. path traversal, updater integrity bypass, IPC abuse, credential exposure).
   - Reproduction steps or minimal Proof of Concept (PoC).
   - Expected vs. actual behavior and impact.

### Response Process

- Acknowledgement within 48 hours.
- Investigation and remediation timeline shared privately in the advisory.
- Patched release published with credit in the release notes (unless anonymity is requested).
