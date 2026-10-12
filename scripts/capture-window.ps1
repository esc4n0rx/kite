<#
  Captura a janela do Kite com PrintWindow (não precisa estar em primeiro plano nem visível por
  cima de outras janelas). Uso: powershell -File scripts/capture-window.ps1 -Out arquivo.png
#>
param([Parameter(Mandatory = $true)][string]$Out)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class PW {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  public struct R { public int L, T, Rt, B; }
}
"@
[PW]::SetProcessDPIAware() | Out-Null
$p = Get-Process kite | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { throw "kite não está rodando" }
$r = New-Object PW+R; [PW]::GetWindowRect($p.MainWindowHandle, [ref]$r) | Out-Null
$bmp = New-Object System.Drawing.Bitmap ($r.Rt - $r.L), ($r.B - $r.T)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$ok = [PW]::PrintWindow($p.MainWindowHandle, $hdc, 2)  # 2 = PW_RENDERFULLCONTENT
$g.ReleaseHdc($hdc); $g.Dispose()
$bmp.Save($Out)
"PrintWindow=$ok  $($bmp.Width)x$($bmp.Height)"
