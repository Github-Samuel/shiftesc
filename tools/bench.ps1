param([string]$Name, [int]$Seconds = 60, [string]$Label)
function Get-Tree([string]$n) {
  $all = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name,KernelModeTime,UserModeTime
  $roots = @($all | Where-Object { $_.Name -eq $n })
  $ids = New-Object System.Collections.Generic.HashSet[uint32]
  $queue = New-Object System.Collections.Queue
  foreach ($r in $roots) { $queue.Enqueue($r.ProcessId) }
  while ($queue.Count) { $p = $queue.Dequeue(); if ($ids.Add($p)) { $all | Where-Object { $_.ParentProcessId -eq $p } | ForEach-Object { $queue.Enqueue($_.ProcessId) } } }
  $all | Where-Object { $ids.Contains($_.ProcessId) }
}
function Cpu($procs) { ($procs | ForEach-Object { [double]$_.KernelModeTime + [double]$_.UserModeTime } | Measure-Object -Sum).Sum / 1e7 }
$a = Get-Tree $Name; $t0 = Get-Date; $c0 = Cpu $a
$mem = @()
$end = $t0.AddSeconds($Seconds)
while ((Get-Date) -lt $end) {
  Start-Sleep -Seconds 10
  $ids = (Get-Tree $Name).ProcessId
  $perf = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess,WorkingSetPrivate | Where-Object { $ids -contains $_.IDProcess }
  $mem += ($perf | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB
}
$b = Get-Tree $Name; $t1 = Get-Date; $c1 = Cpu $b
$secs = ($t1 - $t0).TotalSeconds
[pscustomobject]@{ label = $Label; procs = @($b).Count; names = (($b.Name | Sort-Object -Unique) -join ','); seconds = [math]::Round($secs,1); cpuSeconds = [math]::Round($c1-$c0,3); pctOfOneCore = [math]::Round(100*($c1-$c0)/$secs,2); privateMB = [math]::Round(($mem | Measure-Object -Average).Average,1) } | ConvertTo-Json -Compress
