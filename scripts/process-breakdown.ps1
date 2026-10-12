<#
  Detalha a memória por processo do Kite (T06): lista cada processo do app e do WebView2 com o seu
  tipo (browser, gpu, network, renderer...) e a memória privada.

  Uso: powershell -File scripts/process-breakdown.ps1 -Exe src-tauri/target/release/kite.exe [-WaitSeconds 12]
  O exe precisa ter sido compilado com a feature `bench` (KITE_SELFTEST). Os dados vão para uma
  pasta temporária.
#>
param([Parameter(Mandatory = $true)][string]$Exe, [int]$WaitSeconds = 12)

$Exe = (Resolve-Path $Exe).Path
if (Get-Process kite -ErrorAction SilentlyContinue) { throw "Já existe um kite.exe rodando: feche antes." }
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("kite-breakdown-" + (Get-Date -Format "HHmmss"))
$env:KITE_SELFTEST = "bench"
$env:KITE_SELFTEST_LOG = Join-Path $tmp "run.log"
$env:KITE_DATA_DIR = Join-Path $tmp "data"
New-Item -ItemType Directory -Force $tmp | Out-Null
$app = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds $WaitSeconds

$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine
$ids = New-Object System.Collections.Generic.HashSet[int]; [void]$ids.Add($app.Id)
do { $n = $ids.Count; foreach ($p in $all) { if ($ids.Contains([int]$p.ParentProcessId)) { [void]$ids.Add([int]$p.ProcessId) } } } while ($ids.Count -ne $n)

$rows = foreach ($p in $all | Where-Object { $ids.Contains([int]$_.ProcessId) }) {
  $proc = Get-Process -Id $p.ProcessId -ErrorAction SilentlyContinue
  if (-not $proc) { continue }
  $type = if ($p.Name -eq "kite.exe") { "kite (app)" }
          elseif ($p.CommandLine -match "--type=([\w-]+)") { $Matches[1] }
          else { "browser (WebView2)" }
  [pscustomobject]@{ Tipo = $type; PID = $p.ProcessId; PrivadoMB = [math]::Round($proc.PrivateMemorySize64 / 1MB, 1); WorkingSetMB = [math]::Round($proc.WorkingSet64 / 1MB, 1) }
}
$rows | Sort-Object PrivadoMB -Descending | Format-Table -AutoSize
"Total privado: {0} MB em {1} processos" -f [math]::Round(($rows | Measure-Object PrivadoMB -Sum).Sum), $rows.Count
"-- por tipo --"
$rows | Group-Object Tipo | ForEach-Object { [pscustomobject]@{ Tipo = $_.Name; Processos = $_.Count; PrivadoMB = [math]::Round(($_.Group | Measure-Object PrivadoMB -Sum).Sum, 1) } } | Sort-Object PrivadoMB -Descending | Format-Table -AutoSize
Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
