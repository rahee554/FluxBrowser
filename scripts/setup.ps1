<#
.SYNOPSIS  Check prerequisites and fetch dependencies (npm ci in ui, cargo fetch), use the shared Rust folder if there is one. Idempotent.
.EXAMPLE   powershell -File scripts\setup.ps1
#>
param([switch]$Help)
if ($Help) { Get-Help $MyInvocation.MyCommand.Path -Full; exit 0 }
. "$PSScriptRoot\_common.ps1"
Test-Prereqs
Install-Ui
Step 'cargo fetch'
Run 'cargo' @('fetch', '--locked')
Write-Host 'setup complete' -ForegroundColor Green
