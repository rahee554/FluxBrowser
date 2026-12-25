# OD-004 Code signing and automatic updates

Status: PROPOSED · Date: 2026-12-05 · Blocks: any public release; gaps G-4, G-5

## Problem
No signing step exists (`installer/flux.iss`, `scripts/build-release.ps1`) and no updater exists. Unsigned
releases trigger SmartScreen and cannot be safely auto-updated.

## Options
| Option | Cost | Notes |
|---|---|---|
| Azure Trusted Signing | low monthly fee, needs identity validation | Good SmartScreen reputation path |
| OV/EV certificate (HSM/token) | yearly fee | EV gives faster reputation |
| Unsigned "preview" only | none | Not acceptable for auto-update |

AI recommendation, not approved - updater design (ADR after approval): app checks a signed JSON manifest per channel
(stable/beta/dev) over HTTPS; downloads installer in background; verifies Ed25519 signature of the manifest
and Authenticode of the installer; runs Inno Setup silently on exit; keeps previous version until the new one
starts once (rollback). WebView2 runtime security updates stay with Microsoft Evergreen and are reported, not
managed. Hosting: AI suggests GitHub Releases (free); owner choice.

## Owner decisions needed
Certificate provider and holder; channels; hosting; whether signing keys live in CI secrets or offline.
Signing material never enters the repo.

## Owner decision
(blank)
