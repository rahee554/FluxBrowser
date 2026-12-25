---
name: installer-and-release
description: Building and validating Flux releases - versioning, Inno Setup installer per edition, WebView2 prerequisite, signing status, upgrade and uninstall behaviour, release checks. Use when touching installer/, scripts/build-release.ps1, versions, or preparing a release.
---

# Installer and release

**Purpose.** Repeatable, safe releases that never destroy user data.

**When to use.** Version bumps, installer changes, release builds, update design.

**Required context.** `installer/flux.iss`, `scripts/build-release.ps1` (reads version from
`apps/desktop/Cargo.toml`; ISCC at `C:\Program Files (x86)\Inno Setup 6\ISCC.exe`), docs/RELEASE.md,
docs/INSTALLER.md (planned), docs/AUTO_UPDATE.md (planned).

**Workflow.**
1. Bump the version in `apps/desktop/Cargo.toml` (and `crates/flux-mcp` if shipped), update CHANGELOG.md.
2. `scripts\check.ps1` must pass.
3. `scripts\build-release.ps1` → `dist\FluxBrowserSetup-<ver>.exe` (one installer, one program).
4. Validate on a clean Windows user/VM: install, launch, upgrade over the previous version, uninstall
   (data kept unless the user ticks delete), WebView2-missing path.

**Constraints.** Per-user install, no admin. Uninstall/upgrade never delete `%LOCALAPPDATA%\FluxBrowser` without an
explicit user choice. Not production-ready until code-signed and clean-machine tested. Signing material never
enters the repo. Do not publish anything without approval.

**Verification.** Record installer size, SHA-256, test machine, and each validation step result in
docs/RELEASE.md.

**Related.** docs/RELEASE.md · docs/INSTALLER.md (planned) · docs/AUTO_UPDATE.md (planned)
