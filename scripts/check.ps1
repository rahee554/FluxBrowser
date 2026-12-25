<#
.SYNOPSIS  Quality gate: fmt, clippy -D warnings, cargo test, svelte-check, ui build. Non-zero exit on failure.
.PARAMETER E2E  Also run the ignored e2e tests, MCP end to end included (need a desktop session + WebView2).
#>
param([switch]$E2E, [switch]$Help)
if ($Help) { Get-Help $MyInvocation.MyCommand.Path -Full; exit 0 }
. "$PSScriptRoot\_common.ps1"
Test-Prereqs
Install-Ui
Step 'cargo fmt --check'; Run 'cargo' @('fmt', '--all', '--', '--check')
Step 'cargo clippy';      Run 'cargo' @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings')
Step 'cargo test';        Run 'cargo' @('test', '--workspace')
Step 'svelte-check';      Run 'npm' @('run', 'check') (Join-Path $Root 'ui')
Step 'ui build';          Run 'npm' @('run', 'build') (Join-Path $Root 'ui')
if ($E2E) {
    Step 'e2e';           Run 'cargo' @('test', '-p', 'flux', '--test', 'e2e', '--', '--ignored', '--nocapture')
    Step 'e2e cache';     Run 'cargo' @('test', '-p', 'flux', '--test', 'e2e_cache', '--', '--ignored', '--nocapture')
    Step 'e2e mcp';       Run 'cargo' @('test', '-p', 'flux', '--test', 'e2e_mcp', '--', '--ignored', '--nocapture')
}
Write-Host 'all checks passed' -ForegroundColor Green
