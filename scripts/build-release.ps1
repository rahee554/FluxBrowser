<#
.SYNOPSIS  Release pipeline: ui build, cargo build --release, stage (dist\stage), Inno Setup installer -> dist\FluxBrowserSetup-x.y.z.exe.
.PARAMETER SkipInstaller  Stage only (dist\stage), no installer.
.NOTES     Needs Inno Setup 6 (ISCC.exe on PATH or in Program Files). winget install JRSoftware.InnoSetup
#>
param([switch]$SkipInstaller, [switch]$Help)
if ($Help) { Get-Help $MyInvocation.MyCommand.Path -Full; exit 0 }
. "$PSScriptRoot\_common.ps1"
Test-Prereqs
Install-Ui

$ver = ((Select-String -Path (Join-Path $Root 'apps\desktop\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value)
$dist = Join-Path $Root 'dist'
$tgt = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }

$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
    foreach ($p in "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") {
        if (Test-Path $p) { $iscc = $p; break }
    }
}

Step 'ui build'; Run 'npm' @('run', 'build') (Join-Path $Root 'ui')
Step 'cargo build --release'; Run 'cargo' @('build', '--release', '-p', 'flux', '--bin', 'flux')

$stage = Join-Path $dist 'stage'
Step "stage $ver -> $stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $stage 'ui') | Out-Null
Copy-Item (Join-Path $tgt 'release\flux.exe') (Join-Path $stage 'flux.exe')
Copy-Item (Join-Path $Root 'ui\dist') (Join-Path $stage 'ui\dist') -Recurse
Copy-Item (Join-Path $Root 'assets\brand\app-icon.ico') $stage
Write-Host ('flux.exe: {0:N1} MB' -f ((Get-Item (Join-Path $stage 'flux.exe')).Length / 1MB))
if ($SkipInstaller) { Write-Host "staged: $stage" -ForegroundColor Green; exit 0 }
if (-not $iscc) { Fail 'Inno Setup 6 not found. Install: winget install JRSoftware.InnoSetup (or use -SkipInstaller).' }
Step 'Inno Setup'
Run $iscc @("/DAppVersion=$ver", "/DStageDir=$stage", (Join-Path $Root 'installer\flux.iss'))
$out = Join-Path $dist "FluxBrowserSetup-$ver.exe"
if (-not (Test-Path $out)) { Fail "installer not produced at $out" }
Write-Host "installer: $out" -ForegroundColor Green
