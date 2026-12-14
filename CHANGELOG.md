# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2026-12-14

### Added

- PDF and image compression from the Windows 11 top-level right-click menu (signed sparse MSIX, with a legacy **Show more options** fallback) and from Linux file managers (DMS, Dolphin, Nautilus).
- Target presets (500 KB, 1 MB, 2 MB) plus custom byte targets.
- Document/photo policy with automatic detection and manual override.
- PDF compression tiers 0 and 1, plus optional Ghostscript tier 2 when `gs` is available.
- `bic` CLI (`compress`, `merge`, `probe`) with a frozen JSON report contract (`schema: 1`).
- Slint GUI (`bic-gui`) with compact progress, custom-target window, drag-and-drop, and request-file handling for shell integrations.
- DMS launcher, bar widget, and daemon integration, plus Dolphin service menu and Nautilus extension.
- Windows installer (`BuiltInCompress-setup-<version>.exe`) that ships `bic-gui.exe`, `bic.exe`, `bic-win-shell.dll`, the signed sparse MSIX, registration scripts, and third-party notices.
- Arch Linux split packaging (`built-in-compress`, `built-in-compress-nautilus`) and `bic-shrink-setup` for per-user DMS/plugin registration.

### Known limitations

- **Video/audio.** Video and audio compression (M4) is not in 1.0.
- **ARM64.** Windows and Linux packaging ship x64 only; ARM64 is not built or packaged.
- **Self-signed publisher.** The Windows installer is signed with a self-signed certificate. SmartScreen may warn, and installation trusts the pinned publisher in `LocalMachine\TrustedPeople` only after explicit consent.
- **Per-account menu.** The Windows sparse-package menu is registered for the installing user account only. Machine-wide provisioning (`Add-AppxProvisionedPackage`) is out of scope for 1.0.
- **Ghostscript sandbox.** PDF tier 2 invokes Ghostscript with `-dSAFER`, null stdio, private temp files, and a 120 s timeout, but there is no OS job-object sandbox. This is a documented limitation, not a security guarantee.
- **MSVC unsupported.** The supported Windows build toolchain is the pinned `stable-x86_64-pc-windows-gnu` + MinGW path; MSVC/`rc.exe` is not supported in 1.0.
- **PFX loss means no in-place updates.** Losing the release signing PFX breaks MSIX in-place upgrades; recovery is uninstall + reinstall with the new publisher identity (rotation is not an in-place update).
- **Defender false positives.** Signing every binary with one identity mitigates false positives; if a detection occurs, the release notes carry the detection name and submission id.
- **Build hygiene.** Release builds should be warning-clean; unused dependencies / dead code found during release prep are cleared rather than shipped as warnings.
- **Explorer restart on install.** The installer restarts Explorer once so the menu is visible immediately; open File Explorer windows close.
- **Config kept on uninstall.** `%APPDATA%\BuiltInCompress\config.toml` is intentionally left behind on uninstall.
