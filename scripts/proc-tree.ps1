# Usage: proc-tree.ps1 -RootPid <pid>   -> JSON {n, ws_mb, cpu_s} summed over root + all descendants.
param([Parameter(Mandatory)][int]$RootPid)
$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
$ids = New-Object System.Collections.Generic.List[int]
$ids.Add($RootPid)
for ($i = 0; $i -lt $ids.Count; $i++) {
    foreach ($p in $all) { if ($p.ParentProcessId -eq $ids[$i] -and -not $ids.Contains([int]$p.ProcessId)) { $ids.Add([int]$p.ProcessId) } }
}
$ws = 0.0; $cpu = 0.0; $n = 0
foreach ($id in $ids) {
    $p = Get-Process -Id $id -ErrorAction SilentlyContinue
    if ($p) { $ws += $p.WorkingSet64; $cpu += [double]$p.CPU; $n++ }
}
@{ n = $n; ws_mb = [math]::Round($ws / 1MB, 1); cpu_s = [math]::Round($cpu, 3) } | ConvertTo-Json -Compress
