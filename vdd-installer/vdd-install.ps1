#Requires -Version 5.1
<#
.SYNOPSIS
  MonitorBrightness 的离线 MTT VDD 安装/配置 helper。

.DESCRIPTION
  只做三件事：校验离线包、安装/修复 Root\MttVDD 设备、写无 BOM 的 vdd_settings.xml。
  安装前先查注册表；已存在设备实例时跳过 devcon（幂等）。
  不联网、不改 Sunshine 配置、不删除用户已有配置。

.PARAMETER PackagePath
  VDD.Control.*.zip 路径。省略时在脚本旁、上级、vendor 目录查找。

.PARAMETER ConfigureOnly
  只写配置，不安装驱动。

.PARAMETER Force
  已有实例也重新安装（修复场景）。
#>
param(
    [string]$PackagePath = "",
    [string]$ConfigPath = "C:\VirtualDisplayDriver\vdd_settings.xml",
    [string]$Resolutions = "1920x1080@60,2560x1440@60,3840x2160@60,2560x1600@60",
    [switch]$ConfigureOnly,
    [switch]$Force,
    [switch]$SelfTest
)

$ErrorActionPreference = "Stop"
$script:LogDir = Join-Path $env:ProgramData "MonitorBrightness"
$null = New-Item -ItemType Directory -Force -Path $script:LogDir
$script:Log = Join-Path $script:LogDir "vdd-install.log"
$script:Result = [ordered]@{
    ok = $false
    installed = $false
    skipped = $false
    configured = $false
    config_path = $ConfigPath
    device_instances = @()
    package_path = $PackagePath
    message = ""
}

function Write-Result([bool]$ok, [string]$message, [int]$code = 1) {
    $script:Result.ok = $ok
    $script:Result.message = $message
    try {
        $json = $script:Result | ConvertTo-Json -Compress
        [IO.File]::WriteAllText(
            (Join-Path $script:LogDir "vdd-result.json"),
            $json,
            (New-Object Text.UTF8Encoding($false)))
        Write-Output $json
    } catch {}
    exit $code
}

function Assert-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $p = New-Object Security.Principal.WindowsPrincipal($id)
    if (-not $p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        Write-Result $false "需要管理员权限：请通过 UAC 重新运行" 5
    }
}

function Get-VddInstances {
    $root = "HKLM:\SYSTEM\CurrentControlSet\Enum\ROOT\DISPLAY"
    if (-not (Test-Path $root)) { return @() }
    $out = @()
    foreach ($key in Get-ChildItem $root -ErrorAction SilentlyContinue) {
        try {
            $p = Get-ItemProperty $key.PSPath -ErrorAction Stop
            $hw = @($p.HardwareID)
            if ($hw -match "MttVDD") {
                $flags = [int]($p.ConfigFlags)
                $status = if ($flags -eq 0) { "OK" }
                          elseif ($flags -band 0x8) { "Removed" }
                          else { "ConfigFlags=$flags" }
                $out += [pscustomobject]@{
                    InstanceId = "ROOT\DISPLAY\" + $key.PSChildName
                    ConfigFlags = $flags
                    Status = $status
                }
            }
        } catch {}
    }
    return $out
}

function Find-Package {
    if ($PackagePath -and (Test-Path -LiteralPath $PackagePath)) {
        return (Resolve-Path -LiteralPath $PackagePath).Path
    }
    $candidates = @(
        $PSScriptRoot,
        (Split-Path $PSScriptRoot -Parent),
        (Join-Path (Split-Path $PSScriptRoot -Parent) "vendor"),
        (Join-Path (Split-Path $PSScriptRoot -Parent) "vdd")
    ) | Where-Object { $_ -and (Test-Path $_) }
    foreach ($dir in $candidates) {
        $hit = Get-ChildItem -LiteralPath $dir -Filter "VDD.Control.*.zip" -File |
            Sort-Object {
                if ($_.Name -match "VDD\.Control\.(\d+(?:\.\d+)*)\.zip") {
                    [version]$Matches[1]
                } else { [version]"0.0" }
            } -Descending | Select-Object -First 1
        if ($hit) { return $hit.FullName }
    }
    return ""
}

function Get-InfPath([string]$root) {
    $arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "ARM64" } else { "x86" }
    $preferred = Join-Path $root "SignedDrivers\$arch\VDD\MttVDD.inf"
    if (Test-Path -LiteralPath $preferred) { return $preferred }
    $hit = Get-ChildItem -LiteralPath $root -Recurse -Filter "MttVDD.inf" -File |
        Where-Object { $_.FullName -notmatch "Audio|VAD" } |
        Sort-Object FullName | Select-Object -First 1
    if ($hit) { return $hit.FullName }
    return ""
}

function Test-DisplayInf([string]$inf) {
    $bytes = [IO.File]::ReadAllBytes($inf)
    $text = if ($bytes.Length -ge 2 -and $bytes[0] -eq 0xFF -and $bytes[1] -eq 0xFE) {
        [Text.Encoding]::Unicode.GetString($bytes)
    } else {
        [Text.Encoding]::UTF8.GetString($bytes)
    }
    return [bool]($text -match "(?im)^\s*Class\s*=\s*Display\s*$")
}

function Write-VddConfig {
    $dir = Split-Path -Parent $ConfigPath
    $null = New-Item -ItemType Directory -Force -Path $dir
    if ((Test-Path -LiteralPath $ConfigPath) -and -not $Force) {
        $bytes = [IO.File]::ReadAllBytes($ConfigPath)
        if (-not ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF)) {
            return $false
        }
        # 带 BOM：内容保留，只去 BOM 重写
        $text = [Text.Encoding]::UTF8.GetString($bytes, 3, $bytes.Length - 3)
        [IO.File]::WriteAllText($ConfigPath, $text, (New-Object Text.UTF8Encoding($false)))
        return $true
    }

    $items = @()
    foreach ($item in ($Resolutions -split ",")) {
        $s = $item.Trim()
        if (-not $s) { continue }
        $parts = $s -split "@"
        $wh = $parts[0] -split "x"
        if ($wh.Count -ne 2) { continue }
        $hz = if ($parts.Count -ge 2) { [int]$parts[1] } else { 60 }
        $items += "        <resolution><width>$($wh[0])</width><height>$($wh[1])</height><refresh_rate>$hz</refresh_rate></resolution>"
    }
    if (-not $items) { $items = @("        <resolution><width>1920</width><height>1080</height><refresh_rate>60</refresh_rate></resolution>") }
    $joined = $items -join [Environment]::NewLine
    $xml = @"
<?xml version="1.0" encoding="utf-8"?>
<vdd_settings>
    <monitors><count>1</count></monitors>
    <gpu><friendlyname>default</friendlyname></gpu>
    <global><g_refresh_rate>60</g_refresh_rate></global>
    <resolutions>
$joined
    </resolutions>
</vdd_settings>
"@
    [IO.File]::WriteAllText($ConfigPath, $xml, (New-Object Text.UTF8Encoding($false)))
    return $true
}

function Restore-PhysicalLayout {
    $exe = Join-Path $env:SystemRoot "System32\DisplaySwitch.exe"
    if (-not (Test-Path -LiteralPath $exe)) { return }
    for ($i = 0; $i -lt 3; $i++) {
        try {
            Start-Process -FilePath $exe -ArgumentList "/extend" -Wait -WindowStyle Hidden
        } catch {}
        Start-Sleep -Milliseconds 800
    }
}

if ($SelfTest) {
    $ConfigPath = Join-Path $env:TEMP ("vdd-selftest-" + [guid]::NewGuid() + ".xml")
    $Force = $true
    $null = Write-VddConfig
    $bytes = [IO.File]::ReadAllBytes($ConfigPath)
    $hasBom = ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF)
    $text = [Text.Encoding]::UTF8.GetString($bytes)
    $ok = (-not $hasBom) -and ($text -match "<resolution>")
    Remove-Item -LiteralPath $ConfigPath -Force -ErrorAction SilentlyContinue
    Write-Output ("SELFTEST " + $(if ($ok) { "OK" } else { "FAIL" }))
    exit $(if ($ok) { 0 } else { 1 })
}

try {
    Assert-Admin
    Start-Transcript -Path $script:Log -Append | Out-Null

    $pkg = Find-Package
    if (-not $pkg) {
        Write-Result $false "未找到离线 VDD 包：请把 VDD.Control.25.7.23.zip 放在程序目录或 vdd 子目录" 2
    }
    $script:Result.package_path = $pkg
    $expectedSize = 71225903
    $expectedSha = "a701f2272e9fcf382849b24f913c6dd07597b3b1116525f2e90182f019609154"
    $actual = Get-FileHash -LiteralPath $pkg -Algorithm SHA256
    if ((Get-Item -LiteralPath $pkg).Length -ne $expectedSize -or $actual.Hash.ToLower() -ne $expectedSha) {
        Write-Result $false "VDD 包校验失败：大小或 SHA256 不符" 2
    }

    $configChanged = Write-VddConfig
    $script:Result.configured = $configChanged
    if ($ConfigureOnly) {
        Write-Result $true "配置已写入（未安装驱动）" 0
    }

    $instances = @(Get-VddInstances)
    $okInstances = @($instances | Where-Object { $_.Status -eq "OK" })
    $script:Result.device_instances = @($instances | ForEach-Object { $_.InstanceId })
    if ($okInstances.Count -gt 0 -and -not $Force -and -not $configChanged) {
        $script:Result.installed = $true
        $script:Result.skipped = $true
        Write-Result $true "已检测到 MTT VDD，跳过安装" 0
    }

    $work = Join-Path $env:ProgramData "MonitorBrightness\vdd"
    if (Test-Path -LiteralPath $work) {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
    $null = New-Item -ItemType Directory -Force -Path $work
    # 只解驱动/devcon，跳过 171MB 的 VDD Control.exe
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($pkg)
    try {
        foreach ($entry in $zip.Entries) {
            if ($entry.FullName -notmatch "^(SignedDrivers/|Dependencies/devcon\.exe$|Dependencies/vdd_settings\.xml$)") {
                continue
            }
            $dest = Join-Path $work $entry.FullName
            $dir = Split-Path -Parent $dest
            if (-not (Test-Path -LiteralPath $dir)) {
                $null = New-Item -ItemType Directory -Force -Path $dir
            }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dest, $true)
        }
    } finally {
        $zip.Dispose()
    }

    $inf = Get-InfPath $work
    if (-not $inf -or -not (Test-DisplayInf $inf)) {
        Write-Result $false "VDD 包里没有可用的 Display 类 MttVDD.inf" 2
    }
    $devcon = Get-ChildItem -LiteralPath $work -Recurse -Filter "devcon.exe" -File |
        Select-Object -First 1
    if (-not $devcon) {
        Write-Result $false "VDD 包里缺少 devcon.exe" 2
    }

    # 多实例/禁用实例：能修则修。只有"有 OK 实例且配置没改"才在上面跳过；
    # 到这里要么没有 OK 实例、要么 Force、要么配置变过，需要重建。
    $keep = $null
    if (-not $Force -and -not $configChanged -and $okInstances.Count -gt 0) {
        $keep = $okInstances | Sort-Object InstanceId | Select-Object -First 1
    }
    foreach ($inst in $instances) {
        if ($keep -and $inst.InstanceId -eq $keep.InstanceId) { continue }
        & pnputil.exe /remove-device $inst.InstanceId 2>&1 | Out-Null
    }

    $output = & $devcon.FullName install $inf "Root\MttVDD" 2>&1
    $code = $LASTEXITCODE
    $output | ForEach-Object { Write-Host $_ }
    if ($code -ne 0 -and $code -ne 1) {
        Write-Result $false "devcon 安装失败（exit=$code）" 2
    }

    Restore-PhysicalLayout
    $instances = @(Get-VddInstances)
    $script:Result.installed = $instances.Count -gt 0
    $script:Result.device_instances = @($instances | ForEach-Object { $_.InstanceId })
    if (-not $script:Result.installed) {
        Write-Result $false "devcon 返回成功但注册表里没有 MttVDD 实例" 2
    }
    Write-Result $true "VDD 安装完成" 0
} catch {
    try { Write-Host $_.Exception.ToString() } catch {}
    Write-Result $false ("安装异常：" + $_.Exception.Message) 1
} finally {
    try { Stop-Transcript | Out-Null } catch {}
}
