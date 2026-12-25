# Sums working set (MB) of a process and all descendants (by ParentProcessId). Prints JSON.
param([int]$RootPid)
$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, WorkingSetSize
$ids = New-Object 'System.Collections.Generic.HashSet[int]'
[void]$ids.Add($RootPid)
do {
  $n = $ids.Count
  foreach ($p in $all) { if ($ids.Contains([int]$p.ParentProcessId)) { [void]$ids.Add([int]$p.ProcessId) } }
} while ($ids.Count -ne $n)
$sum = 0
foreach ($p in $all) { if ($ids.Contains([int]$p.ProcessId)) { $sum += [double]$p.WorkingSetSize } }
@{ mb = [math]::Round($sum / 1MB, 1); procs = $ids.Count } | ConvertTo-Json -Compress
