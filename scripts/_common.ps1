# Shared helpers, dot-sourced by the other scripts. PowerShell 5.1 compatible.
$ErrorActionPreference = 'Stop'
$script:Root = Split-Path -Parent $PSScriptRoot

function Fail([string]$msg) { Write-Host "ERROR: $msg" -ForegroundColor Red; exit 1 }
function Step([string]$msg) { Write-Host "==> $msg" -ForegroundColor Cyan }

# Run a native command; abort the script on non-zero exit.
function Run([string]$exe, [string[]]$arguments, [string]$dir = $script:Root) {
    Push-Location $dir
    try {
        & $exe @arguments
        if ($LASTEXITCODE -ne 0) { Fail "'$exe $($arguments -join ' ')' failed (exit $LASTEXITCODE)" }
    } finally { Pop-Location }
}

# A shared Rust folder on this computer (RUST_SHARED_ROOT, else Z:\RUST) takes all build output, with sccache.
# Without one, and in CI, cargo builds into target\ as usual. An existing .cargo\config.toml is never changed.
function Use-SharedRust {
    $shared = if ($env:RUST_SHARED_ROOT) { $env:RUST_SHARED_ROOT } else { 'Z:\RUST' }
    # Not Join-Path: it stops on a drive that is not there.
    if ($env:CI -or -not (Test-Path "$shared\builds")) { return }
    $config = Join-Path $script:Root '.cargo\config.toml'
    $s = $shared.TrimEnd('\', '/') -replace '\\', '/'
    if (-not (Test-Path $config)) {
        $lines = @('# This machine only (ignored by git, written by scripts\setup.ps1): every cargo run, the editor''s too, builds here.',
            '[build]', "target-dir = `"$s/builds/flux`"")
        if (Test-Path "$s/tools/bin/sccache.exe") {
            $lines += "rustc-wrapper = `"$s/tools/bin/sccache.exe`"", '[env]', "SCCACHE_DIR = `"$s/cache/sccache`""
        }
        New-Item -ItemType Directory -Force (Split-Path $config) | Out-Null
        [IO.File]::WriteAllLines($config, $lines)   # no BOM: cargo refuses one
        Write-Host "cargo builds into $s/builds/flux"
    }
    # The scripts look for flux.exe there. A config changed by hand stays in charge.
    if (-not $env:CARGO_TARGET_DIR -and (Select-String -Path $config -SimpleMatch "`"$s/builds/flux`"" -Quiet)) { $env:CARGO_TARGET_DIR = "$s/builds/flux" }
}

function Test-Prereqs {
    foreach ($t in 'rustc', 'cargo', 'node', 'npm') {
        if (-not (Get-Command $t -ErrorAction SilentlyContinue)) {
            Fail "'$t' not found on PATH. Install Rust (https://rustup.rs) and Node.js >= 20 (https://nodejs.org)."
        }
    }
    $major = [int](((node --version) -replace '^v', '').Split('.')[0])
    if ($major -lt 20) { Fail "Node >= 20 required (found $(node --version))." }
    $pv = $null
    foreach ($k in 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}') {
        if (-not $pv -and (Test-Path $k)) { $pv = (Get-ItemProperty $k).pv }
    }
    if (-not $pv) { Fail 'WebView2 runtime not found. Install it: https://go.microsoft.com/fwlink/p/?LinkId=2124703' }
    Write-Host "prereqs ok: $(rustc --version); node $(node --version); WebView2 $pv"
}

# Run npm ci in ui only when package-lock.json is newer than the last install.
function Install-Ui {
    $ui = Join-Path $script:Root 'ui'
    $stamp = Join-Path $ui 'node_modules\.package-lock.json'
    if (-not (Test-Path $stamp) -or (Get-Item (Join-Path $ui 'package-lock.json')).LastWriteTime -gt (Get-Item $stamp).LastWriteTime) {
        # npm ci deletes node_modules first, and fails half way when an editor has one of its files open.
        if (Test-Path (Join-Path $ui 'node_modules')) { Step 'npm install (ui)'; Run 'npm' @('install', '--no-save') $ui }
        else { Step 'npm ci (ui)'; Run 'npm' @('ci') $ui }
        if (Test-Path $stamp) { (Get-Item $stamp).LastWriteTime = Get-Date }
    }
}

Use-SharedRust
