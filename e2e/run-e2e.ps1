# Three-process end-to-end on Windows with one bmp-cli.exe (no toolchain, no phone).
# Run A: hub + source, consent granted with "a 1"  -> expect a non-silent recording.
# Run C: same trust store, same source identity, NO consent -> expect it to go live anyway.
# Run B: fresh trust store, NO consent -> expect silence and a non-zero exit.
param(
  [string]$Exe = (Join-Path (Split-Path $PSScriptRoot -Parent) 'target\release\bmp-cli.exe'),
  [string]$Dir = (Join-Path $PSScriptRoot 'work')
)
$ErrorActionPreference = 'Continue'

if (-not (Test-Path $Exe)) {
  Write-Output "no such exe: $Exe"
  Write-Output 'pass -Exe <path> (a CI artifact or a local cargo build), or build with:'
  Write-Output '  cargo build --release -p bmp-cli'
  exit 2
}
New-Item -ItemType Directory -Force -Path $Dir | Out-Null
Set-Location $Dir

function Invoke-Case {
  param(
    [string]$Name,
    [string]$HubArgs,
    [string[]]$SrcArgs,
    [int]$ApproveAfterSec,
    [int]$HubSeconds
  )

  Write-Output ''
  Write-Output "==================== $Name ===================="

  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $exe
  $psi.Arguments = $HubArgs
  $psi.WorkingDirectory = $dir
  $psi.UseShellExecute = $false
  $psi.RedirectStandardInput = $true
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $hub = [System.Diagnostics.Process]::Start($psi)
  $outTask = $hub.StandardOutput.ReadToEndAsync()
  $errTask = $hub.StandardError.ReadToEndAsync()

  Start-Sleep -Seconds 2
  $src = Start-Process -FilePath $exe -ArgumentList $SrcArgs -WorkingDirectory $dir -NoNewWindow -PassThru `
    -RedirectStandardOutput "$dir\$Name-source.log" -RedirectStandardError "$dir\$Name-source.err"

  if ($ApproveAfterSec -gt 0) {
    Start-Sleep -Seconds $ApproveAfterSec
    try { $hub.StandardInput.WriteLine('a 1'); $hub.StandardInput.Flush() } catch { Write-Output "stdin write failed: $_" }
    Start-Sleep -Seconds 2
    try { $hub.StandardInput.WriteLine('a 1'); $hub.StandardInput.Flush() } catch { }
  }

  $hubExited = $hub.WaitForExit(($HubSeconds + 30) * 1000)
  $srcExited = $src.WaitForExit(30000)
  if (-not $hubExited) { Write-Output 'hub did not exit in time; killing'; try { $hub.Kill() } catch { } }
  if (-not $srcExited) { Write-Output 'source did not exit in time; killing'; try { $src.Kill() } catch { } }

  Write-Output '--- hub stdout ---'
  Write-Output $outTask.Result
  Write-Output '--- hub stderr ---'
  Write-Output $errTask.Result
  try { Write-Output "hub exit code: $($hub.ExitCode)" } catch { Write-Output 'hub exit code: unavailable' }
  Write-Output '--- source stdout ---'
  if (Test-Path "$dir\$Name-source.log") { Get-Content "$dir\$Name-source.log" | Out-String | Write-Output }
  Write-Output '--- source stderr ---'
  if (Test-Path "$dir\$Name-source.err") { Get-Content "$dir\$Name-source.err" | Out-String | Write-Output }
  try { Write-Output "source exit code: $($src.ExitCode)" } catch { Write-Output 'source exit code: unavailable' }
}

Remove-Item "$dir\bmp-peers.json", "$dir\bmp-hub.key" -ErrorAction SilentlyContinue

Invoke-Case -Name 'A-approved' `
  -HubArgs 'hub --port 48099 --store bmp-peers.json --no-announce --record hub-approved.wav --seconds 18 --stats-ms 2000' `
  -SrcArgs @('source', '--hub', '127.0.0.1:48099', '--hz', '440', '--ms', '9000', '--identity', 'e2e-source-1', '--name', 'e2e-source') `
  -ApproveAfterSec 4 -HubSeconds 18

Invoke-Case -Name 'C-reconnect' `
  -HubArgs 'hub --port 48099 --store bmp-peers.json --no-announce --record hub-reconnect.wav --seconds 12 --stats-ms 2000' `
  -SrcArgs @('source', '--hub', '127.0.0.1:48099', '--hz', '440', '--ms', '6000', '--identity', 'e2e-source-1', '--name', 'e2e-source') `
  -ApproveAfterSec 0 -HubSeconds 12

Invoke-Case -Name 'B-noapproval' `
  -HubArgs 'hub --port 48099 --store bmp-peers-negative.json --no-announce --record hub-noapproval.wav --seconds 8 --stats-ms 2000' `
  -SrcArgs @('source', '--hub', '127.0.0.1:48099', '--hz', '440', '--ms', '6000', '--identity', 'e2e-source-1', '--name', 'e2e-source') `
  -ApproveAfterSec 0 -HubSeconds 8

Write-Output ''
Write-Output '==================== files ===================='
Get-ChildItem $dir | Select-Object Name, Length | Format-Table -AutoSize | Out-String | Write-Output
Write-Output '==================== trust store ===================='
if (Test-Path "$dir\bmp-peers.json") { Get-Content "$dir\bmp-peers.json" | Out-String | Write-Output }
