# A/B reproduction of the AC7 trust-store reconnect scenario, once per binary.
# Step 1 (seed): approve the source manually so it lands in bmp-peers.json.
# Step 2 (reconnect): restart the hub with the SAME store, send NO approval.
# Expected per RUN-WINDOWS.txt step 5: the trusted device goes live unprompted.
#
#   pwsh e2e/run-ab.ps1 -Exe C:\path\bmp-cli.exe -Tag mine -Port 48111
#
# Needs no toolchain, no phone and no sound device: the hub runs with --record and
# the two reconnect.wav files are compared with e2e/analyze-wav.mjs.
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [Parameter(Mandatory = $true)][string]$Tag,
  [Parameter(Mandatory = $true)][int]$Port
)
$ErrorActionPreference = 'Continue'

$dir = Join-Path $PSScriptRoot "work-$Tag"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Set-Location $dir
Remove-Item "$dir\bmp-peers.json", "$dir\bmp-hub.key" -ErrorAction SilentlyContinue

Write-Output "################ BINARY: $Exe"
$vi = Get-Item $Exe
Write-Output "################ SIZE: $($vi.Length)  SHA256: $((Get-FileHash $Exe -Algorithm SHA256).Hash)"

function Invoke-Case {
  param(
    [string]$Name,
    [string]$HubArgs,
    [string[]]$SrcArgs,
    [int]$ApproveAfterSec,
    [int]$HubSeconds
  )

  Write-Output ''
  Write-Output "==================== $Tag/$Name ===================="

  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $Exe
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
  $src = Start-Process -FilePath $Exe -ArgumentList $SrcArgs -WorkingDirectory $dir -NoNewWindow -PassThru `
    -RedirectStandardOutput "$dir\$Name-source.log" -RedirectStandardError "$dir\$Name-source.err"

  if ($ApproveAfterSec -gt 0) {
    Start-Sleep -Seconds $ApproveAfterSec
    try { $hub.StandardInput.WriteLine('a 1'); $hub.StandardInput.Flush() } catch { Write-Output "stdin write failed: $_" }
  }

  # The hub blocks on redirected stdin, so it never exits on its own: let its
  # --seconds window finish, then quit it so we get its real exit code (hub --record
  # exits non-zero when the recording is silent, which is the verdict we want).
  $deadline = (Get-Date).AddSeconds($HubSeconds + 8)
  while (-not $hub.HasExited -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
  if (-not $hub.HasExited) {
    try { $hub.StandardInput.WriteLine('q'); $hub.StandardInput.Close() } catch { }
    $null = $hub.WaitForExit(15000)
  }
  $hubExited = $hub.HasExited
  $srcExited = $src.WaitForExit(40000)
  if (-not $hubExited) { Write-Output 'RESULT: hub would not quit; killing'; try { $hub.Kill() } catch { } }
  if (-not $srcExited) { Write-Output 'RESULT: source did not exit in time; killing'; try { $src.Kill() } catch { } }

  try { Write-Output "hub exit code: $($hub.ExitCode)" } catch { Write-Output 'hub exit code: unavailable' }
  Write-Output '--- hub stdout ---'
  Write-Output $outTask.Result
  Write-Output '--- hub stderr ---'
  Write-Output $errTask.Result
  Write-Output '--- source stdout ---'
  if (Test-Path "$dir\$Name-source.log") { Get-Content "$dir\$Name-source.log" | Out-String | Write-Output }
  Write-Output '--- source stderr ---'
  if (Test-Path "$dir\$Name-source.err") { Get-Content "$dir\$Name-source.err" | Out-String | Write-Output }
  try { Write-Output "source exit code: $($src.ExitCode)" } catch { Write-Output 'source exit code: unavailable' }
}

$srcCommon = @('source', '--hub', "127.0.0.1:$Port", '--hz', '440', '--identity', 'ab-source-1', '--name', 'ab-source')

Invoke-Case -Name 'seed' `
  -HubArgs "hub --port $Port --store bmp-peers.json --no-announce --record seed.wav --seconds 14 --stats-ms 2000" `
  -SrcArgs ($srcCommon + @('--ms', '6000')) -ApproveAfterSec 4 -HubSeconds 14

Invoke-Case -Name 'reconnect' `
  -HubArgs "hub --port $Port --store bmp-peers.json --no-announce --record reconnect.wav --seconds 12 --stats-ms 2000" `
  -SrcArgs ($srcCommon + @('--ms', '6000')) -ApproveAfterSec 0 -HubSeconds 12

Write-Output ''
Write-Output "==================== $Tag trust store ===================="
if (Test-Path "$dir\bmp-peers.json") { Get-Content "$dir\bmp-peers.json" | Out-String | Write-Output }
