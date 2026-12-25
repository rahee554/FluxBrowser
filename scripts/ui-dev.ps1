<#
.SYNOPSIS  Vite dev server for the chrome UI with the mock backend (design-only, no native shell).
.EXAMPLE   powershell -File scripts\ui-dev.ps1
#>
param([switch]$Help)
if ($Help) { Get-Help $MyInvocation.MyCommand.Path -Full; exit 0 }
. "$PSScriptRoot\_common.ps1"
Test-Prereqs
Install-Ui
Step 'vite dev server (mock backend)'
Run 'npm' @('run', 'dev') (Join-Path $Root 'ui')
