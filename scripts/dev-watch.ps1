# Fast feedback loop: re-check and re-test the desktop crate on every save. To run the browser use dev.ps1.
# Uses cargo-watch (installed: `cargo install cargo-watch`). Incremental builds only; no release flags.

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

if (-not (Get-Command cargo-watch -ErrorAction SilentlyContinue)) {
    Write-Host 'cargo-watch is not installed. Run: cargo install cargo-watch --locked'
    exit 1
}

cargo watch -c `
    -w apps/desktop/src -w crates/flux-mcp/src -w Cargo.toml `
    -x "check -p flux" `
    -x "test -p flux --bins"
