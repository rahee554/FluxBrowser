<#
.SYNOPSIS  Release pipeline: ui build, cargo build --release, stage (dist\stage), portable zip and Inno Setup installer in dist\.
.PARAMETER SkipInstaller  Stage and portable zip only, no installer.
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
Step 'cargo build --release'; Run 'cargo' @('build', '--release', '-p', 'flux', '--bin', 'flux', '-p', 'flux-shell', '--lib')

$stage = Join-Path $dist 'stage'
Step "stage $ver -> $stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $stage 'ui') | Out-Null
Copy-Item (Join-Path $tgt 'release\flux.exe') (Join-Path $stage 'flux.exe')
# Previews and icons of PDF and SVG files. Only the installer can tell Windows about them, so not in the portable zip.
$shell = 'flux-shell.dll', 'file-pdf.ico', 'file-svg.ico'
Copy-Item (Join-Path $tgt 'release\flux_shell.dll') (Join-Path $stage $shell[0])
$shell[1..2] | ForEach-Object { Copy-Item (Join-Path $Root "assets\brand\$_") $stage }
Copy-Item (Join-Path $Root 'ui\dist') (Join-Path $stage 'ui\dist') -Recurse
Copy-Item (Join-Path $Root 'assets\brand\app-icon.ico') $stage
foreach ($l in 'MIT', 'APACHE') { Copy-Item (Join-Path $Root "LICENSE-$l") (Join-Path $stage "LICENSE-$l.txt") }
Write-Host ('flux.exe: {0:N1} MB' -f ((Get-Item (Join-Path $stage 'flux.exe')).Length / 1MB))

# The same files plus portable.txt, which makes Flux keep everything in a data folder beside itself.
$zip = Join-Path $dist "FluxBrowser-$ver-portable-x64.zip"
Step "portable -> $zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$z = [IO.Compression.ZipFile]::Open($zip, 'Create')
try {
    foreach ($f in Get-ChildItem $stage -Recurse -File | Where-Object { $_.Name -notin $shell }) {
        # Compress-Archive of PowerShell 5.1 writes backslashes, which are not folders everywhere.
        $rel = $f.FullName.Substring($stage.Length + 1).Replace('\', '/')
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, $f.FullName, "Flux Browser/$rel", 'Optimal')
    }
    $w = New-Object IO.StreamWriter ($z.CreateEntry('Flux Browser/portable.txt').Open())
    $w.Write("This file makes Flux portable: tabs, history, extensions and settings are kept in the data folder beside it.`r`nDelete this file and Flux uses your Windows account's folder instead.`r`n")
    $w.Dispose()
} finally { $z.Dispose() }

if ($SkipInstaller) { Write-Host "staged: $stage" -ForegroundColor Green; exit 0 }
if (-not $iscc) { Fail 'Inno Setup 6 not found. Install: winget install JRSoftware.InnoSetup (or use -SkipInstaller).' }
Step 'Inno Setup'
Run $iscc @("/DAppVersion=$ver", "/DStageDir=$stage", (Join-Path $Root 'installer\flux.iss'))
$out = Join-Path $dist "FluxBrowserSetup-$ver.exe"
if (-not (Test-Path $out)) { Fail "installer not produced at $out" }
Write-Host "installer: $out" -ForegroundColor Green
