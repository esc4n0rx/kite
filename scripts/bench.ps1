<#
  Benchmark do Kite (T06): roda o executável compilado com a feature `bench` e mede, para os
  cenários de docs/PERFORMANCE.md, a memória e os processos do app + msedgewebview2.exe filhos,
  além do tempo até a janela aparecer e até a UI estar pintada.

  Build:   npm run tauri build -- --no-bundle --features bench
  Uso:     powershell -File scripts/bench.ps1 -Exe src-tauri/target/release/kite.exe [-Scenario bench] [-WebviewArgs "--flag"]

  Escreve em $OutDir (padrão: pasta temporária): run.log (MARK/RESULT do app) e mem.txt (amostras).
  Os dados do app vão para um diretório temporário (KITE_DATA_DIR): nada toca nos dados reais.
  Feche outras instâncias do Kite antes: o medidor soma o primeiro `kite.exe` que encontrar.
#>
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [string]$Scenario = "bench",
  [string]$OutDir = (Join-Path ([System.IO.Path]::GetTempPath()) ("kite-bench-" + (Get-Date -Format "yyyyMMdd-HHmmss"))),
  [int]$TimeoutSeconds = 240,
  # Flags extras do WebView2 para experimentos (KITE_WEBVIEW_ARGS), ex.: "--process-per-site".
  [string]$WebviewArgs = ""
)

$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $OutDir | Out-Null
$log = Join-Path $OutDir "run.log"
$mem = Join-Path $OutDir "mem.txt"
$data = Join-Path $OutDir "data"
Remove-Item $log, $mem -ErrorAction SilentlyContinue

if (Get-Process kite -ErrorAction SilentlyContinue) {
  throw "Já existe um kite.exe rodando: feche antes de medir."
}

$env:KITE_SELFTEST = $Scenario
$env:KITE_SELFTEST_LOG = $log
$env:KITE_DATA_DIR = $data
$env:KITE_WEBVIEW_ARGS = $WebviewArgs

$sampler = Join-Path $PSScriptRoot "measure-webview2.ps1"
$job = Start-Job -ScriptBlock {
  param($script, $log, $mem)
  & powershell -NoProfile -File $script -log $log -out $mem
} -ArgumentList $sampler, $log, $mem

$clock = [System.Diagnostics.Stopwatch]::StartNew()
$process = Start-Process -FilePath $Exe -PassThru
$windowMs = $null
while (-not $process.HasExited -and $clock.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
  $process.Refresh()
  if ($null -eq $windowMs -and $process.MainWindowHandle -ne 0) { $windowMs = $clock.ElapsedMilliseconds }
  Start-Sleep -Milliseconds 20
}
if (-not $process.HasExited) { $process.Kill(); Write-Warning "Tempo esgotado: processo encerrado." }
Start-Sleep -Seconds 2
Stop-Job $job -ErrorAction SilentlyContinue
Remove-Job $job -Force -ErrorAction SilentlyContinue

$size = [math]::Round((Get-Item $Exe).Length / 1MB, 2)
"== Kite bench ($Scenario) =="
"executável: $Exe ($size MB)"
"flags extras: [$WebviewArgs]"
"janela visível em: $windowMs ms (processo -> primeira janela)"
"-- app (RESULT) --"
if (Test-Path $log) { Get-Content $log | Where-Object { $_ -like "RESULT:*" } }
"-- memória (processo + WebView2 filhos) --"
if (Test-Path $mem) { Get-Content $mem }
"saída em: $OutDir"
