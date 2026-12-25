---
name: debugging-and-diagnostics
description: Diagnosing Flux bugs from evidence - app log, startup timeline, WebView2 process failures, crash codes, automation audit log, process tree. Use when the app misbehaves (blank window, flicker, failed install, crash) before changing any code.
---

# Debugging and diagnostics

**Purpose.** Find the cause from evidence instead of guessing.

**When to use.** Any runtime bug; before a fix is proposed.

**Evidence sources.**
- App log: `%LOCALAPPDATA%\FluxBrowser\logs\flux.log`. `RUST_LOG=info` (dev.ps1 sets
  it). Startup timeline lines start with `startup:`.
- Chrome crash: `chrome ProcessFailed: kind=… reason=… exit_code=…`; kind 0 = browser process exited
  (takes the chrome view with it), exit 0xC0000005 = access violation inside WebView2.
- Page crash: toast "A page process crashed" (`Ev::Crashed`).
- Extensions: `ext synced <profile>: [...]` lines; install errors as toasts.
- Agent control (when switched on): `logs\automation.log`.
- Processes: `scripts\proc-tree.ps1 -RootPid <pid>`; machine: `scripts\machine-info.ps1`.

**Workflow.**
1. Get the exact symptom and the time; read the log around it.
2. Correlate with what changed (git diff since the last good run; installed extensions; settings).
3. Form one hypothesis; find the code path (`path:line`); confirm with a log line or a minimal repro.
4. If evidence is missing, add a targeted log line first (no secrets), rerun, then fix.

**Constraints.** Do not kill processes you did not start. Do not delete user data (`%LOCALAPPDATA%\FluxBrowser`) to
"fix" a bug without the user's approval.

**Verification.** The symptom is gone in the running app and the log no longer shows the failure line.

**Related.** docs/DIAGNOSTICS.md (planned) · docs/LOGGING.md (planned) · docs/TROUBLESHOOTING.md (planned)
