# Code Signing Policy

This policy describes how official Windows binaries and installers for **checkpoint** are built and digitally signed.

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

## Scope of Signed Artifacts

Only official release artifacts built directly from this public repository (`https://github.com/pedrojunior01/checkpoint`) via GitHub Actions (`.github/workflows/release.yml`) are submitted for code signing:

- `checkpoint.exe` (main desktop and CLI executable)
- `checkpoint-setup-v*.exe` (official Windows Inno Setup installer)

Local developer builds, forks, pull-request previews, and test artifacts are never signed with the production certificate.

## Build and Release Process

1. All releases are built automatically on Microsoft-hosted GitHub Actions Windows runners (`windows-latest`) from tagged commits (`v*`) on the `main` branch.
2. Every commit and release is validated by `.github/workflows/ci.yml` (`rustfmt`, `clippy -D warnings`, full workspace test suite, `cargo-audit` against RustSec, and clean-machine packaging smoke tests).
3. Official release artifacts are submitted to SignPath via automated CI integration and require explicit approval before the certificate is applied.
4. SHA-256 checksums (`*.sha256`) are generated and published alongside every official installer and portable archive on GitHub Releases, and the built-in updater enforces mandatory SHA-256 verification before launching any update.

## Team Roles

- **Committers and Reviewers:** Pedro Junior ([@pedrojunior01](https://github.com/pedrojunior01))
- **Signing Approvers:** Pedro Junior ([@pedrojunior01](https://github.com/pedrojunior01))

All maintainers with repository commit rights or SignPath approval privileges enforce Two-Factor Authentication (2FA) on both GitHub and SignPath.

## Privacy and Security

**checkpoint** is 100% open source under the MIT License, contains no proprietary or closed-source components, and does not collect telemetry, analytics, or personal data. For full details on network requests and local storage, see [PRIVACY_POLICY.md](PRIVACY_POLICY.md) and [SECURITY.md](../SECURITY.md).
