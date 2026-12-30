$ErrorActionPreference = 'Stop'
$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -ExecutionTimeLimit (New-TimeSpan -Minutes 10)
$meExe = 'C:\MB\pythonw.exe'
$meScript = 'C:\MB\monitor_brightness.py'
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
$keep = @('MonitorBrightness_Snapshot_a1b2c3d4', 'MonitorBrightness_Snapshot_a1b2c3d5')
$watched = @('MonitorBrightness_Snapshot', 'MonitorBrightness_Day', 'MonitorBrightness_Night')
foreach ($t in @(Get-ScheduledTask -ErrorAction SilentlyContinue)) {
  $n = [string]$t.TaskName
  if (-not ($n -like 'MonitorBrightness_Snapshot_*' -or $watched -contains $n)) { continue }
  if (-not (Is-Mine $t)) { continue }
  if ($keep -contains $n) { continue }
  Unregister-ScheduledTask -TaskName $n -Confirm:$false -ErrorAction SilentlyContinue
  Write-Output ('PRUNED=' + $n)
}
$a0 = New-ScheduledTaskAction -Execute 'C:\MB\pythonw.exe' -Argument '"C:\MB\monitor_brightness.py" --apply-snapshot-schedule a1b2c3d4'
$t0 = New-ScheduledTaskTrigger -Daily -At '22:00'
$old0 = Get-ScheduledTask -TaskName 'MonitorBrightness_Snapshot_a1b2c3d4' -ErrorAction SilentlyContinue
if ($old0) {
  Set-ScheduledTask -TaskName 'MonitorBrightness_Snapshot_a1b2c3d4' -Action $a0 -Trigger $t0 -Settings $settings -ErrorAction Stop | Out-Null
} else {
  Register-ScheduledTask -TaskName 'MonitorBrightness_Snapshot_a1b2c3d4' -Action $a0 -Trigger $t0 -Settings $settings -Description 'MonitorBrightness 布局：夜间布局' | Out-Null
}
$a1 = New-ScheduledTaskAction -Execute 'C:\MB\pythonw.exe' -Argument '"C:\MB\monitor_brightness.py" --apply-snapshot-schedule a1b2c3d5'
$t1 = New-ScheduledTaskTrigger -Weekly -WeeksInterval 1 -DaysOfWeek Monday,Tuesday,Wednesday,Thursday,Friday -At '07:30'
$old1 = Get-ScheduledTask -TaskName 'MonitorBrightness_Snapshot_a1b2c3d5' -ErrorAction SilentlyContinue
if ($old1) {
  Set-ScheduledTask -TaskName 'MonitorBrightness_Snapshot_a1b2c3d5' -Action $a1 -Trigger $t1 -Settings $settings -ErrorAction Stop | Out-Null
} else {
  Register-ScheduledTask -TaskName 'MonitorBrightness_Snapshot_a1b2c3d5' -Action $a1 -Trigger $t1 -Settings $settings -Description 'MonitorBrightness 布局：夜间布局' | Out-Null
}
$sca = New-ScheduledTaskAction -Execute 'C:\MB\pythonw.exe' -Argument '"C:\MB\monitor_brightness.py" --ensure-snapshot-schedule'
$sct = New-ScheduledTaskTrigger -Daily -At '03:10'
$scold = Get-ScheduledTask -TaskName 'MonitorBrightness_SelfCheck' -ErrorAction SilentlyContinue
if ($scold) {
  Set-ScheduledTask -TaskName 'MonitorBrightness_SelfCheck' -Action $sca -Trigger $sct -Settings $settings -ErrorAction SilentlyContinue | Out-Null
} else {
  Register-ScheduledTask -TaskName 'MonitorBrightness_SelfCheck' -Action $sca -Trigger $sct -Settings $settings -Description 'MonitorBrightness 每日对账：把计划任务与配置对齐' -ErrorAction SilentlyContinue | Out-Null
}
$n = @(Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object { $_.TaskName -like 'MonitorBrightness_Snapshot_*' }).Count
Write-Output ('TASKS=' + $n)
Write-Output 'REGISTER_OK'