# -*- coding: utf-8 -*-
"""在线更新（v2.16.0）：读清单 → 比版本 → 下载校验 → 解压 → 换文件脚本。

零依赖：只用 urllib / zipfile / hashlib / subprocess，不引入 requests。

分工（为什么这么切）：
- 清单只放"最新版是哪个、包在哪、多大、sha256 多少"，**不放安装历史**；
  服务端不维护任何状态（与"程序不记账"的架构红线一致）。
- 本模块不做"待安装"记账：下载到哪个目录、换没换成功，看文件系统本身。
- 真正替换 exe 与 _internal 的是 PowerShell 脚本：Windows 上正在运行的
  exe 不能被覆盖，必须等本进程退出后才能换，只能交给外部进程。
"""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request
import zipfile

# 清单：app-releases 仓库只托管这一个文件，安装包本体指向源仓库 Release 资产。
MANIFEST_URL = ("https://raw.githubusercontent.com/Simiely/app-releases/"
                "main/monitor-brightness/latest.json")
# 手动下载兜底入口（更新失败时给用户看的）
RELEASES_URL = "https://github.com/Simiely/MonitorBrightness/releases"
PLATFORM = "windows-x86_64"
EXE_NAME = "MonitorBrightness.exe"
MAX_ZIP_BYTES = 200 * 1024 * 1024      # 防御：清单被改成离谱大小时不下载
_CHUNK = 64 * 1024


class UpdateError(Exception):
    """可预期的更新失败；文案直接给用户看（不暴露栈）。"""


class UpdateCancelled(UpdateError):
    """用户点了取消。"""


# ============================================================
# 一、版本比较与清单解析（纯函数，全部可单测）
# ============================================================
def version_parts(text):
    """'v2.16.1' → (2, 16, 1)；不认识的写法返回 None。

    只认纯数字分段：带 -beta/rc 的版本不参与自动更新比较，
    宁可说"已是最新"也不要给用户装一个我们没测过的包。
    """
    m = re.match(r"^[vV]?(\d+(?:\.\d+)*)$", str(text or "").strip())
    if not m:
        return None
    return tuple(int(x) for x in m.group(1).split("."))


def is_newer(remote, local):
    """远程版本是否比本地新。按数字分段比（2.9 < 2.10），任何一侧解析失败都返回 False。"""
    a, b = version_parts(remote), version_parts(local)
    if not a or not b:
        return False
    width = max(len(a), len(b))
    return a + (0,) * (width - len(a)) > b + (0,) * (width - len(b))


def human_size(n):
    """字节数 → '15.3 MB'（确认框与进度窗共用）。"""
    n = float(n or 0)
    if n >= 1024 * 1024:
        return "%.1f MB" % (n / (1024 * 1024))
    if n >= 1024:
        return "%.0f KB" % (n / 1024)
    return "%d B" % int(n)


def _norm_sha(text):
    """'sha256:AB..' / 'AB..' → 小写 64 位十六进制；不合法返回空串。"""
    s = str(text or "").strip().lower()
    if s.startswith("sha256:"):
        s = s[len("sha256:"):]
    return s if re.fullmatch(r"[0-9a-f]{64}", s) else ""


def _pick_asset(data, platform):
    """schema 2 取 platforms[platform]；旧清单退回 assets[0]。"""
    platforms = data.get("platforms")
    if isinstance(platforms, dict) and isinstance(platforms.get(platform), dict):
        return platforms[platform]
    assets = data.get("assets")
    if isinstance(assets, list) and assets and isinstance(assets[0], dict):
        return assets[0]
    return None


def parse_manifest(data, platform=PLATFORM):
    """校验清单并抽出下载所需字段。

    只认 https 直链：清单文件本身走 https，资产再降级到 http 的话
    sha256 就成了唯一防线，没必要留这种口子。
    """
    if not isinstance(data, dict):
        raise UpdateError("更新清单格式不对（不是 JSON 对象）")
    try:
        schema = int(data.get("schema") or 1)
    except (TypeError, ValueError):
        schema = 1
    if schema > 2:
        raise UpdateError("更新清单版本过新（schema %s），请手动下载" % schema)
    version = str(data.get("version") or "").strip()
    if not version_parts(version):
        raise UpdateError("更新清单缺少可识别的版本号")
    asset = _pick_asset(data, platform)
    if asset is None:
        raise UpdateError("更新清单里没有 %s 的下载地址" % platform)
    url = str(asset.get("url") or asset.get("browser_download_url") or "").strip()
    if not url.startswith("https://"):
        raise UpdateError("下载地址不是 https，已拒绝")
    try:
        size = int(asset.get("size") or 0)
    except (TypeError, ValueError):
        size = 0
    if size <= 0 or size > MAX_ZIP_BYTES:
        raise UpdateError("更新包大小异常：%s 字节" % asset.get("size"))
    sha = _norm_sha(asset.get("sha256") or asset.get("digest"))
    if not sha:
        raise UpdateError("更新清单缺少合法的 sha256，无法校验")
    return {"version": version, "notes": str(data.get("notes") or ""),
            "pub_date": str(data.get("pub_date") or ""), "url": url,
            "size": size, "sha256": sha}


# ============================================================
# 二、网络：清单与安装包
# ============================================================
def _open(url, timeout):
    """唯一的网络出口（测试 patch 这里，不碰真实网络）。"""
    req = urllib.request.Request(
        url, headers={"User-Agent": "MonitorBrightness-updater",
                      "Cache-Control": "no-cache"})
    return urllib.request.urlopen(req, timeout=timeout)


def fetch_manifest(url=MANIFEST_URL, timeout=15):
    """拉清单。`?t=` 绕开 CDN 缓存（实测缓存 300s，刚发的版本会看不到）。"""
    sep = "&" if "?" in url else "?"
    target = "%s%st=%d" % (url, sep, int(time.time()))
    try:
        with _open(target, timeout) as resp:
            raw = resp.read(256 * 1024)
    except Exception as e:
        raise UpdateError("连不上更新服务器：%s" % e) from e
    try:
        data = json.loads(raw.decode("utf-8"))
    except Exception as e:
        raise UpdateError("更新清单不是合法 JSON：%s" % e) from e
    return parse_manifest(data)


def download(info, dest, progress=None, cancelled=None, timeout=30):
    """边下边算 sha256，下完按清单校验大小与摘要。

    `progress(done, total)` 在后台线程调用，实现方只许写共享变量，
    不许碰 Tk（界面靠主线程轮询取进度）。
    """
    total = int(info.get("size") or 0)
    try:
        resp = _open(info["url"], timeout)
    except Exception as e:
        raise UpdateError("下载失败：%s" % e) from e
    digest, done = hashlib.sha256(), 0
    try:
        with resp, open(dest, "wb") as out:
            while True:
                if cancelled is not None and cancelled():
                    raise UpdateCancelled("已取消下载")
                chunk = resp.read(_CHUNK)
                if not chunk:
                    break
                done += len(chunk)
                if done > MAX_ZIP_BYTES:
                    raise UpdateError("更新包超过大小上限，已中止")
                digest.update(chunk)
                out.write(chunk)
                if progress is not None:
                    progress(done, total)
    except UpdateError:
        raise
    except Exception as e:
        raise UpdateError("下载中断：%s" % e) from e
    if done != total:
        raise UpdateError("下载不完整：%d/%d 字节" % (done, total))
    if digest.hexdigest() != info["sha256"]:
        raise UpdateError("校验失败：更新包与清单不一致，已丢弃")
    return dest


# ============================================================
# 三、解压（zip-slip 防护）与暂存目录
# ============================================================
def _safe_parts(name):
    """把 zip 成员名拆成安全的分段；绝对路径 / 盘符 / .. 一律拒绝。"""
    text = str(name).replace("\\", "/")
    if text.startswith("/") or re.match(r"^[A-Za-z]:", text):
        raise UpdateError("更新包里有非法路径：%s" % name)
    parts = [p for p in text.split("/") if p not in ("", ".")]
    if any(p == ".." for p in parts):
        raise UpdateError("更新包里有非法路径：%s" % name)
    return parts


def extract_zip(zip_path, dest):
    """解压到 dest，逐块复制（不用 extractall：它不做路径校验）。"""
    os.makedirs(dest, exist_ok=True)
    try:
        with zipfile.ZipFile(zip_path) as zf:
            for item in zf.infolist():
                parts = _safe_parts(item.filename)
                if not parts:
                    continue
                target = os.path.join(dest, *parts)
                if item.is_dir():
                    os.makedirs(target, exist_ok=True)
                    continue
                os.makedirs(os.path.dirname(target), exist_ok=True)
                with zf.open(item) as src, open(target, "wb") as out:
                    shutil.copyfileobj(src, out, _CHUNK)
    except zipfile.BadZipFile as e:
        raise UpdateError("更新包不是有效的 zip：%s" % e) from e
    return dest


def find_staging_root(root):
    """zip 里若多包了一层目录，就退进去（只认唯一能定位到 exe 的那层）。"""
    if os.path.isfile(os.path.join(root, EXE_NAME)):
        return root
    for name in sorted(os.listdir(root)):
        cand = os.path.join(root, name)
        if os.path.isfile(os.path.join(cand, EXE_NAME)):
            return cand
    raise UpdateError("更新包里没有 %s" % EXE_NAME)


def prepare_staging(zip_path, workdir):
    """解压到 workdir/staging 并确认是 onedir 产物（exe + _internal 同级）。"""
    staging = os.path.join(workdir, "staging")
    if os.path.isdir(staging):
        shutil.rmtree(staging, ignore_errors=True)
    extract_zip(zip_path, staging)
    root = find_staging_root(staging)
    if not os.path.isdir(os.path.join(root, "_internal")):
        raise UpdateError("更新包里缺少 _internal 目录，不是 onedir 安装包")
    return root


def ensure_update_dir(app_dir):
    """确认程序目录可写（要原地替换 exe），返回 update 工作目录。

    装在 Program Files 之类只读位置时在这里就失败，别让用户白下载一次。
    """
    workdir = os.path.join(app_dir, "update")
    probe = os.path.join(workdir, ".write-probe")
    try:
        os.makedirs(workdir, exist_ok=True)
        with open(probe, "w", encoding="utf-8") as f:
            f.write("ok")
        os.remove(probe)
    except Exception as e:
        raise UpdateError("程序目录不可写（可能装在了 Program Files）：%s" % e) from e
    return workdir


# ============================================================
# 四、替换脚本（PowerShell：本进程退出后才动手）
# ============================================================
# 关键时序：等旧进程退出 → 独占打开 exe 确认真没人占 → 旧文件改名 →
# 新文件就位 → 启动并观察 1.5s → 失败按相反顺序回滚并启动旧版。
_APPLY_SCRIPT = r"""# 由 MonitorBrightness 生成（每次更新重写）
# 顺序：等旧进程退出 → 换 exe/_internal → 启动自检 → 失败回滚
$ErrorActionPreference = 'Stop'
$AppDir = __APP_DIR__
$Staging = __STAGING__
$OldPid = __OLD_PID__
$Version = __VERSION__
$ExeName = 'MonitorBrightness.exe'
$Exe = Join-Path $AppDir $ExeName
$Internal = Join-Path $AppDir '_internal'
$ExeOld = Join-Path $AppDir ($ExeName + '.old')
$InternalOld = Join-Path $AppDir '_internal.old'
$LogDir = Join-Path $AppDir 'update'
$LogFile = Join-Path $LogDir 'apply.log'

function Write-Log([string]$msg) {
    try {
        Add-Content -LiteralPath $LogFile -Encoding UTF8 -Value (
            "[{0}] {1}" -f (Get-Date).ToString('yyyy-MM-dd HH:mm:ss'), $msg)
    } catch { }
}

function Clear-Temp {
    # 失败路径也要清掉暂存与下载包，否则一次失败就在安装目录留下 ~44MB
    Remove-Item -LiteralPath $Staging -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath (Join-Path $LogDir 'update.zip') -Force -ErrorAction SilentlyContinue
}

function Undo-Update {
    # 先清掉放了一半的新文件，再把 .old 改回来
    if ($script:newPlaced) {
        if (Test-Path $Internal) { Remove-Item -LiteralPath $Internal -Recurse -Force -ErrorAction SilentlyContinue }
        if (Test-Path $Exe) { Remove-Item -LiteralPath $Exe -Force -ErrorAction SilentlyContinue }
    }
    if (Test-Path $InternalOld) { Rename-Item -LiteralPath $InternalOld -NewName '_internal' }
    if (Test-Path $ExeOld) { Rename-Item -LiteralPath $ExeOld -NewName $ExeName }
}

$newPlaced = $false
$mutex = New-Object System.Threading.Mutex($false, 'Local\MonitorBrightness.UpdateApply')
$locked = $false
try { $locked = $mutex.WaitOne(30000) } catch [System.Threading.AbandonedMutexException] { $locked = $true }
if (-not $locked) { Write-Log '另一个更新进程还没结束，本次放弃（文件未改动）'; exit 2 }
Write-Log ("开始更新到 {0}：{1}" -f $Version, $AppDir)

# 1) 等旧进程退出：它加载着 _internal 里的 DLL，不退出就没法换
$deadline = (Get-Date).AddSeconds(30)
while ((Get-Date) -lt $deadline) {
    if (-not (Get-Process -Id $OldPid -ErrorAction SilentlyContinue)) { break }
    Start-Sleep -Milliseconds 200
}
if (Get-Process -Id $OldPid -ErrorAction SilentlyContinue) {
    Write-Log ('旧进程 {0} 30 秒内没退出，放弃（文件未改动）' -f $OldPid)
    Clear-Temp
    exit 3
}

# 2) exe 能被独占打开 = 没有别的实例还占着它
$deadline = (Get-Date).AddSeconds(15)
while ($true) {
    try {
        $fs = [System.IO.File]::Open($Exe, 'Open', 'ReadWrite', 'None')
        $fs.Close()
        break
    } catch {
        if ((Get-Date) -gt $deadline) {
            Write-Log 'exe 仍被占用（可能还有另一份实例在跑），放弃（文件未改动）'
            Clear-Temp
            exit 4
        }
        Start-Sleep -Milliseconds 250
    }
}

# 3) 清掉上次中断留下的 .old
if (Test-Path $ExeOld) { Remove-Item -LiteralPath $ExeOld -Force }
if (Test-Path $InternalOld) { Remove-Item -LiteralPath $InternalOld -Recurse -Force }

# 4) 旧文件改名、新文件就位（同一分区内 rename，不搬数据）
try {
    if (Test-Path $Internal) { Rename-Item -LiteralPath $Internal -NewName '_internal.old' }
    Rename-Item -LiteralPath $Exe -NewName ($ExeName + '.old')
    Move-Item -LiteralPath (Join-Path $Staging '_internal') -Destination $Internal
    $script:newPlaced = $true
    Move-Item -LiteralPath (Join-Path $Staging $ExeName) -Destination $Exe
} catch {
    Write-Log ('换文件失败：{0}' -f $_.Exception.Message)
    Undo-Update
    Start-Process -FilePath $Exe -WorkingDirectory $AppDir -ErrorAction SilentlyContinue | Out-Null
    Clear-Temp
    exit 5
}

# 5) 启动并观察 1.5s：新版起不来就回滚，别让用户既没新版也没旧版
try {
    $proc = Start-Process -FilePath $Exe -WorkingDirectory $AppDir -PassThru
} catch {
    Write-Log ('新版本无法启动：{0}，回滚' -f $_.Exception.Message)
    Undo-Update
    Start-Process -FilePath $Exe -WorkingDirectory $AppDir -ErrorAction SilentlyContinue | Out-Null
    Clear-Temp
    exit 6
}
Start-Sleep -Milliseconds 1500
$proc.Refresh()
if ($proc.HasExited) {
    Write-Log ('新版本启动后立即退出（ExitCode={0}），回滚' -f $proc.ExitCode)
    Undo-Update
    Start-Process -FilePath $Exe -WorkingDirectory $AppDir -ErrorAction SilentlyContinue | Out-Null
    Clear-Temp
    exit 7
}

# 6) 成功：清掉旧文件、暂存目录与下载包
Remove-Item -LiteralPath $InternalOld -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $ExeOld -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $Staging -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath (Join-Path $LogDir 'update.zip') -Force -ErrorAction SilentlyContinue
Write-Log ('更新完成：{0}，新进程 PID {1}' -f $Version, $proc.Id)
exit 0
"""


def _psq(text):
    """PowerShell 单引号字符串：内部单引号写两遍。"""
    return "'" + str(text).replace("'", "''") + "'"


def build_apply_script(app_dir, staging, pid, version):
    """生成替换脚本正文（纯字符串，便于单测逐行断言）。"""
    text = _APPLY_SCRIPT.replace("__APP_DIR__", _psq(app_dir))
    text = text.replace("__STAGING__", _psq(staging))
    text = text.replace("__VERSION__", _psq(version))
    return text.replace("__OLD_PID__", str(int(pid)))


def apply(app_dir, staging, pid, version):
    """写好脚本并拉起它；返回脚本路径。调用方随后应立即退出本进程。

    脚本必须带 UTF-8 BOM 落盘：Windows PowerShell 5.1 读无 BOM 的 .ps1
    会按系统代码页解码，中文注释/日志直接变乱码甚至语法错误。
    """
    script = os.path.join(app_dir, "update", "apply.ps1")
    os.makedirs(os.path.dirname(script), exist_ok=True)
    with open(script, "w", encoding="utf-8-sig", newline="\r\n") as f:
        f.write(build_apply_script(app_dir, staging, pid, version))
    # ⚠️ 这里只能用 CREATE_NO_WINDOW，**不能用 DETACHED_PROCESS**：
    # 实测（2.16.0）DETACHED_PROCESS 下 powershell 立即退出码 0 却一行脚本都没执行，
    # 表现为"点了更新、程序关了、版本没变"。CREATE_NO_WINDOW 同样不弹窗，但会真的跑。
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    subprocess.Popen(
        ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass",
         "-WindowStyle", "Hidden", "-File", script],
        cwd=app_dir, creationflags=flags, close_fds=True)
    return script


def running_from_install():
    """是否打包安装态（有 exe 与 _MEIPASS）：源码运行不支持原地更新。"""
    return bool(getattr(sys, "frozen", False)) and bool(getattr(sys, "_MEIPASS", None))
