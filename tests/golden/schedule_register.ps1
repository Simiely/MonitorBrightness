$ErrorActionPreference = 'Stop'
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
$me = $env:USERNAME; if (-not $me) { $me = [Security.Principal.WindowsIdentity]::GetCurrent().Name }
$action = New-ScheduledTaskAction -Execute 'C:\MB\pythonw.exe' -Argument '--apply-schedule'
$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew -ExecutionTimeLimit (New-TimeSpan -Minutes 10)
$watched = @('MonitorBrightness_Day', 'MonitorBrightness_Night')
foreach ($t in @(Get-ScheduledTask -ErrorAction SilentlyContinue)) {
  $n = [string]$t.TaskName
  if (-not ($watched -contains $n)) { continue }
  if (-not (Test-CanTake $t)) { continue }
  Unregister-ScheduledTask -TaskName $n -Confirm:$false -ErrorAction SilentlyContinue
}
$triggers = @(
  (New-ScheduledTaskTrigger -Weekly -WeeksInterval 1 -DaysOfWeek Monday,Tuesday,Wednesday,Thursday,Friday -At '08:30')
  (New-ScheduledTaskTrigger -Daily -At '21:00')
)
$old = Get-ScheduledTask -TaskName 'MonitorBrightness_Schedule' -ErrorAction SilentlyContinue
if ($old -and -not (Test-CanTake $old)) {
  Write-Output 'REBUILT=SKIPPED_FOREIGN'
} elseif ($old) {
  try {
    Set-ScheduledTask -TaskName 'MonitorBrightness_Schedule' -Action $action -Trigger $triggers -Settings $settings -Description 'MonitorBrightness · 2 个时间段（到点切换亮度）' -ErrorAction Stop | Out-Null
    Write-Output 'REBUILT=UPDATED'
  } catch {
    Unregister-ScheduledTask -TaskName 'MonitorBrightness_Schedule' -Confirm:$false
    Register-ScheduledTask -TaskName 'MonitorBrightness_Schedule' -Action $action -Trigger $triggers -Settings $settings -Description 'MonitorBrightness · 2 个时间段（到点切换亮度）' | Out-Null
    Write-Output ('REBUILT=FALLBACK ' + $_.Exception.Message)
  }
} else {
  Register-ScheduledTask -TaskName 'MonitorBrightness_Schedule' -Action $action -Trigger $triggers -Settings $settings -Description 'MonitorBrightness · 2 个时间段（到点切换亮度）' | Out-Null
  Write-Output 'REBUILT=NEW'
}
$tLogon = New-ScheduledTaskTrigger -AtLogOn -User $me
$tLogon.Delay = 'PT30S'
$g = Get-ScheduledTask -TaskName 'MonitorBrightness_CatchUp' -ErrorAction SilentlyContinue
if ($g -and -not (Test-CanTake $g)) {
  Write-Output 'CATCHUP=SKIPPED_FOREIGN'
} else {
  try {
    if ($g) {
      Set-ScheduledTask -TaskName 'MonitorBrightness_CatchUp' -Action $action -Trigger $tLogon -Settings $settings -Description 'MonitorBrightness: 登录后按当前时间校准亮度（补上错过的切换点）' -ErrorAction Stop | Out-Null
    } else {
      Register-ScheduledTask -TaskName 'MonitorBrightness_CatchUp' -Action $action -Trigger $tLogon -Settings $settings -Description 'MonitorBrightness: 登录后按当前时间校准亮度（补上错过的切换点）' -ErrorAction Stop | Out-Null
    }
    Write-Output 'CATCHUP=OK'
  } catch { Write-Output ('CATCHUP=FAIL ' + $_.Exception.Message) }
}
$t = Get-ScheduledTask -TaskName 'MonitorBrightness_Schedule'
Write-Output ('StartWhenAvailable=' + $t.Settings.StartWhenAvailable)
Write-Output ('Triggers=' + $t.Triggers.Count)
$info = Get-ScheduledTaskInfo -TaskName 'MonitorBrightness_Schedule'
if ($info.LastRunTime.Year -lt 2000) { $lr = 'NEVER' } else { $lr = $info.LastRunTime.ToString('yyyy-MM-dd HH:mm') }
if ($info.NextRunTime) { $nx = $info.NextRunTime.ToString('yyyy-MM-dd HH:mm') } else { $nx = 'NONE' }
Write-Output ('TaskInfo=' + $lr + '|' + [int64]$info.LastTaskResult + '|' + $nx)
$g2 = Get-ScheduledTask -TaskName 'MonitorBrightness_CatchUp' -ErrorAction SilentlyContinue
if ($g2) { Write-Output ('CatchUpTask=' + $g2.State) } else { Write-Output 'CatchUpTask=MISSING' }
Write-Output 'REGISTER_OK'