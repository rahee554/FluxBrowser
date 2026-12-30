<#
.SYNOPSIS  Run Flux: debug build of flux.exe plus the UI watcher. Reload the chrome UI after a rebuild.
.PARAMETER Debug       Verbose app log (RUST_LOG=debug instead of info).
.PARAMETER Automation  Start with Developer Mode and AI Agent Control on (FLUX_AUTOMATION=1), in a profile of its own:
                       -DataDir, or target\agent-profile.
.PARAMETER DataDir     Set FLUX_DATA_DIR (separate profile/data location).
.PARAMETER Fixtures    Also start fixture-server on 127.0.0.1:8787.
#>
param([switch]$Debug, [switch]$Automation, [string]$DataDir, [switch]$Fixtures, [switch]$Help)
if ($Help) { Get-Help $MyInvocation.MyCommand.Path -Full; exit 0 }
. "$PSScriptRoot\_common.ps1"
Test-Prereqs
Install-Ui
$ui = Join-Path $Root 'ui'
$tgt = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
if ($Automation -and -not $DataDir) { $DataDir = Join-Path $Root 'target\agent-profile' }
Step 'ui build (initial)'; Run 'npm' @('run', 'build') $ui
Step 'cargo build (debug)'; Run 'cargo' @('build', '-p', 'flux', '--bins')
$saved = @{}
foreach ($n in 'FLUX_UI_DIR', 'FLUX_DATA_DIR', 'FLUX_AUTOMATION', 'RUST_LOG') { $saved[$n] = [Environment]::GetEnvironmentVariable($n) }
$kids = @()
$app = $null
try {
    $env:FLUX_UI_DIR = Join-Path $ui 'dist'
    $env:RUST_LOG = if ($Debug) { 'debug' } else { 'info' }
    if ($DataDir) { $env:FLUX_DATA_DIR = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($DataDir) }
    if ($Automation) { $env:FLUX_AUTOMATION = '1' }
    Step 'ui watch'
    $kids += Start-Process cmd -ArgumentList '/c', 'npm run build -- --watch' -WorkingDirectory $ui -WindowStyle Hidden -PassThru
    if ($Fixtures) {
        Step 'fixture-server :8787'
        $kids += Start-Process (Join-Path $tgt 'debug\fixture-server.exe') -WindowStyle Hidden -RedirectStandardOutput (Join-Path $env:TEMP 'flux-fixture.log') -PassThru
    }
    Step 'run flux.exe (close the window or Ctrl+C to stop)'
    $app = Start-Process (Join-Path $tgt 'debug\flux.exe') -PassThru
    $app.WaitForExit()
} finally {
    foreach ($k in @($kids) + @($app)) {
        if ($k -and -not $k.HasExited) { & taskkill /PID $k.Id /T /F | Out-Null }
    }
    foreach ($n in $saved.Keys) { [Environment]::SetEnvironmentVariable($n, $saved[$n]) }
}
