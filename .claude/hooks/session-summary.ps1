# Stop: summarise files changed since the last stop so unverified work is visible. Non-blocking.
$ErrorActionPreference = 'Stop'
$log = Join-Path $PSScriptRoot '..\session-changes.log'
if (-not (Test-Path -LiteralPath $log)) { exit 0 }
try {
    $lines = @(Get-Content -LiteralPath $log -Encoding UTF8 | Where-Object { $_ })
    Move-Item -LiteralPath $log -Destination ($log + '.prev') -Force
} catch { exit 0 }
if ($lines.Count -eq 0) { exit 0 }

$files = $lines | ForEach-Object { ($_ -split "`t")[2] } | Sort-Object -Unique
$kinds = @()
if ($files -match '\.rs$')                 { $kinds += 'Rust (cargo test + clippy)' }
if ($files -match '[\\/]ui[\\/]src[\\/]')  { $kinds += 'UI (npm run build + live check)' }
if ($files -match '\.md$')                 { $kinds += 'docs' }
$msg = "{0} file(s) changed this turn: {1}. State verified vs unverified in the reply." -f $files.Count, ($kinds -join ', ')
@{ systemMessage = $msg } | ConvertTo-Json -Compress
exit 0
