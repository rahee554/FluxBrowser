<#
.SYNOPSIS  Build ui + native binaries (debug by default).
.PARAMETER Release    Optimized build (cargo build --release).
.PARAMETER Installer  Run the full release pipeline (build-release.ps1) and produce dist\FluxBrowserSetup-<ver>.exe.
#>
param([switch]$Release, [switch]$Installer, [switch]$Help)
if ($Help) { Get-Help $MyInvocation.MyCommand.Path -Full; exit 0 }
. "$PSScriptRoot\_common.ps1"
if ($Installer) { & "$PSScriptRoot\build-release.ps1"; exit $LASTEXITCODE }
Test-Prereqs
Install-Ui
Step 'ui build'; Run 'npm' @('run', 'build') (Join-Path $Root 'ui')
$a = @('build', '-p', 'flux')
if ($Release) { $a += '--release' }
Step ('cargo ' + ($a -join ' ')); Run 'cargo' $a
Write-Host 'build complete' -ForegroundColor Green
