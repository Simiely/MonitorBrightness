$ErrorActionPreference = 'SilentlyContinue'
$meExe = 'C:\MB\pythonw.exe'
$meScript = 'C:\MB\schedule.py'
$meExeL = $meExe.ToLower()
$scL = $meScript.ToLower()
function Is-Mine($t) {
  if (-not $t) { return $false }
  $a = @($t.Actions)[0]
  if (-not $a) { return $false }
  $ex = ([string]$a.Execute) -replace '"', ''
  if ($ex.Trim().ToLower() -ne $meExeL) { return $false }
  if ($scL -and -not ([string]$a.Arguments).ToLower().Contains($scL)) { return $false }
  return $true
}
function Test-CanTake($t) {
  if (-not $t) { return $true }
  if (Is-Mine $t) { return $true }
  $a = @($t.Actions)[0]
  if (-not $a) { return $true }
  $ex = ([string]$a.Execute) -replace '"', ''
  if (-not $ex) { return $true }
  return -not (Test-Path -LiteralPath $ex)
}
$watched = @('MonitorBrightness_Schedule', 'MonitorBrightness_CatchUp', 'MonitorBrightness_Day', 'MonitorBrightness_Night')
foreach ($t in @(Get-ScheduledTask -ErrorAction SilentlyContinue)) {
  $n = [string]$t.TaskName
  if (-not ($watched -contains $n)) { continue }
  if (-not (Test-CanTake $t)) { continue }
  Unregister-ScheduledTask -TaskName $n -Confirm:$false -ErrorAction SilentlyContinue
}
Write-Output 'UNREGISTER_OK'