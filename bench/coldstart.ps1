# Launches a browser we own, measures ms until MainWindowHandle appears, optionally holds and samples
# idle process-tree memory, then kills ONLY the process tree we started. Prints JSON.
param([string]$Exe, [string]$ArgLine = '', [string]$EnvPairs = '', [int]$HoldMs = 0, [int]$TimeoutMs = 30000)
foreach ($kv in ($EnvPairs -split ';' | Where-Object { $_ })) {
  $i = $kv.IndexOf('='); Set-Item -Path ("Env:" + $kv.Substring(0, $i)) -Value $kv.Substring($i + 1)
}
$sw = [Diagnostics.Stopwatch]::StartNew()
$p = if ($ArgLine) { Start-Process -FilePath $Exe -ArgumentList $ArgLine -PassThru } else { Start-Process -FilePath $Exe -PassThru }
$ms = $null
try {
  while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
    $p.Refresh()
    if ($p.HasExited) { break }
    if ($p.MainWindowHandle -ne [IntPtr]::Zero) { $ms = $sw.ElapsedMilliseconds; break }
    Start-Sleep -Milliseconds 5
  }
  $mem = $null
  if ($ms -ne $null -and $HoldMs -gt 0) {
    Start-Sleep -Milliseconds $HoldMs
    $mem = (& "$PSScriptRoot\proctree.ps1" -RootPid $p.Id) | ConvertFrom-Json
  }
} finally {
  if (-not $p.HasExited -or $true) { & taskkill /PID $p.Id /T /F 2>&1 | Out-Null }
}
@{ pid = $p.Id; windowMs = $ms; idleMb = $mem.mb; idleProcs = $mem.procs } | ConvertTo-Json -Compress
