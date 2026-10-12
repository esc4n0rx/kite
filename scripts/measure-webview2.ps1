param([string]$log, [string]$out)
function Sample($name) {
  $kite = Get-Process kite -ErrorAction SilentlyContinue | Select-Object -First 1
  if (-not $kite) { return }
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
  $ids = New-Object System.Collections.Generic.HashSet[int]; [void]$ids.Add($kite.Id)
  do { $n = $ids.Count; foreach ($p in $all) { if ($ids.Contains([int]$p.ParentProcessId)) { [void]$ids.Add([int]$p.ProcessId) } } } while ($ids.Count -ne $n)
  $procs = Get-Process -Id ([int[]]$ids) -ErrorAction SilentlyContinue
  $web = @($procs | Where-Object { $_.ProcessName -eq 'msedgewebview2' })
  $priv = [math]::Round((($procs | Measure-Object PrivateMemorySize64 -Sum).Sum) / 1MB)
  $ws = [math]::Round((($procs | Measure-Object WorkingSet64 -Sum).Sum) / 1MB)
  "$name | processos_total=$($procs.Count) webview2=$($web.Count) privado=${priv}MB workingset=${ws}MB" | Add-Content $out
}
Remove-Item $out -ErrorAction SilentlyContinue
$seen = 0
for ($i = 0; $i -lt 1500; $i++) {
  $marks = @(Select-String -Path $log -Pattern 'MARK:([\w-]+)' -AllMatches -ErrorAction SilentlyContinue | ForEach-Object { $_.Matches } | ForEach-Object { $_.Groups[1].Value })
  while ($seen -lt $marks.Count) {
    $m = $marks[$seen]; $seen++
    if ($m -eq 'DONE') { "DONE" | Add-Content $out; exit }
    Sample $m
  }
  Start-Sleep -Milliseconds 300
}
