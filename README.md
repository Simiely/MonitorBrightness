# MonitorBrightness · 显示器亮度定时调节

[![Release](https://img.shields.io/github/v/release/Simiely/MonitorBrightness)](https://github.com/Simiely/MonitorBrightness/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078d4)
![exe](https://img.shields.io/badge/download-Windows%20免安装-8A2BE2)

> Windows 外接显示器亮度调节小工具：走 **DDC/CI 硬件协议**真正调背光（非软件滤镜），
> 既能手动即时调节，也能把“当前显示器布局”存成可复用的**模板**，再安排多个**计划**在不同时间自动恢复——写入 Windows 任务计划程序，**无需常驻后台**。

## 特性

- 🗂️ **布局模板 + 计划**：模板存一组屏幕状态（亮灭、亮度、主屏、左右/上下），可被多个计划复用；计划只管时间和星期
- 🖥️ **虚拟显示器也能直接控制**：列表里可一键接回/断开，模板里可单独设分辨率与刷新率
  （如 `3840×2160 @60`）并指定它当主屏，适合串流/远程布局一键切换
- 🔄 **物理屏模式也能写进模板**：分辨率和刷新率分两个下拉单独选（如 `2560×1440`
  + `144Hz`），编辑时显示每块屏的「当前模式」，主界面列表也会带上 `@120Hz`；
  执行模板时真的切换，选「不变」的旧模板不会改物理屏模式。命令行 `--set-refresh 0 144`
  仍只改刷新率（档位必须系统支持）
- 🫥 **系统托盘 + 开机自启**：可最小化到托盘常驻（悬停看快照摘要、菜单直接熄/亮屏、切换快照任务）
- ⬆️ **在线更新**：主界面右上角「更新」；比对 GitHub 上的版本清单，下载后校验
  sha256，退出程序原地替换 `exe + _internal` 再重启，新版起不来会自动回滚旧版
- 🖥️ **一键熄屏 / 点亮**：`--screen off` 或界面按钮；熄灭走拓扑断开，点亮走拓扑接回
- ⚡ **三个快捷预设**：`0% / 75% / 100%` 一键把**全部**显示器切到该亮度（值可改）
- 🔎 **亮灭状态可读**：点「检测」实测每台屏现在亮还是灭 + 当前亮度
- 🩺 **`--diag` 一键诊断**：枚举结果、每台的电源 / 输入源 / 亮度回读、能力串支持的口
- 🪟 **深色界面（Apple 风格）**：状态卡 + 分组卡片 + 自绘开关 / 分段 / 滑块
- 🖥️ **多显示器勾选**：每台前面一个勾选框，勾上哪几台就一起调；带「刷新」重新枚举
- 🎚️ **手动调节**：拖亮度滑块**松手即写回**（拖动过程不刷 DDC）
- ⏰ **计划（每日/每周）**：数量不限，点「新建计划」选模板 + 时间 + 星期；同一模板可挂多个时间
- ♻️ **自愈 + 启动自检**：每次启动校验任务是否仍指向当前 exe；**只检查配置，不会主动熄屏**
- 🔌 **拓扑熄灭/点亮**：把选中的屏从 Windows 桌面拓扑断开，点亮时按当前拓扑接回再写亮度；不写面板电源命令
- 🔌 **硬件级调光**：DDC/CI（VCP `0x10`），不偏色、不降对比
- 📦 **免安装、快速启动**：默认 onedir（exe + `_internal`，约 35 MB / 1000 文件，冷启动约 0.1s）；另可出单文件便携版
- 🧩 **零常驻**：定时由系统调度，程序关掉也照常执行

## 环境要求

| 项 | 要求 |
|---|---|
| 系统 | Windows 10 / 11 |
| 显示器 | **支持 DDC/CI**，且已在显示器 OSD 菜单中**开启 DDC/CI** |
| 连接 | HDMI / DisplayPort / DVI **直连**（避免 KVM、USB 转接、部分扩展坞） |

> ⚠️ 笔记本**内置屏**不走 DDC/CI，本工具针对**外接显示器**。

## 快速开始

### 方式 A：下载免安装版（推荐）

到 [Releases](https://github.com/Simiely/MonitorBrightness/releases) 下载 `MonitorBrightness-v*.zip`
（内含 `MonitorBrightness.exe` + `_internal/`）→ 整个文件夹解压，双击 exe 运行。
不要只把 exe 拷出来：缺 `_internal/` 会启动失败，或退回单文件版的慢速启动。

1. **前提**：先在显示器物理菜单（OSD）里把 **DDC/CI** 设为「开」；
2. 打开程序 → **勾选**要调的显示器（一个都不勾 = 全部）→ 拖滑块**松手即生效**（或点预设）；
3. 想定时：先点「抓取当前为新模板」→ 编辑名称、每块屏的亮灭/亮度/主屏和左右上下关系 → 保存；
   再到「计划」卡片点「新建计划」→ 选模板 + 时间 + 星期。一个模板可被多条计划复用，改模板后所有引用它的计划一起生效。
   **每条计划生成一个独立的 Windows 任务**（`MonitorBrightness_Snapshot_<计划id>`，同分钟也不会互相挤掉）；
   旧版任务残留会在注册/启动时清理干净。

> 首次运行若被 SmartScreen 拦截，点「更多信息 → 仍要运行」即可（本机自打包程序）。

> ⬆️ 已装 v2.15.x 或更早：旧版没有更新器，需**手动下载一次最新版**（当前 v2.16.9）；装好后可在
> 主界面右上角「更新」或「设置 → 关于 → 在线更新」里自助升级（换掉的只是 exe 与 `_internal/`，
> `config.json`、日志和计划任务都不动）。

### 方式 B：从源码运行

需**完整版 Python 3.10+（含 tkinter）**。亮度 / 枚举直接走 Windows `dxva2` 的 DDC/CI
接口（v1.7.0 起不再需要 `monitorcontrol`）。

| 用途 | 需要 |
|---|---|
| 图形界面 | `pillow`（自绘圆角抗锯齿贴图；exe 已内置） |
| 系统托盘 | `pystray`（可选；没有就自动不启用托盘） |
| 纯命令行 | 无第三方依赖，**缺 Pillow 也能跑** |

```bash
pip install pillow pystray
python monitor_brightness.py
```

打包（打包环境必须是**含 tkinter 的完整版 Python**）：

```powershell
pip install pyinstaller
py _build.py                              # 默认 onedir（推荐，冷启动约 0.1s）
$env:MB_BUILD_ONEFILE=1; py _build.py     # 单文件便携版（约 15MB，冷启动约 2.4s）
```

> onedir 产物在 `dist/MonitorBrightness/`，部署时把 `MonitorBrightness.exe` 和
> `_internal/` 一起复制；onefile 产物是 `dist/MonitorBrightness.exe`。
> CMD 用 `set MB_BUILD_ONEFILE=1`，PowerShell 用 `$env:MB_BUILD_ONEFILE=1`。

> `legacy/monitor_brightness_qt.py` 是 v1.0.0 的 PySide6/Qt 旧变体（单选 / 浅色 /
> 旧定时逻辑），**不随新版分发**；它只读写 `config_qt_legacy.json`，不会覆盖新版
> `config.json`。仅作历史参考，不建议继续使用。

### 方式 C：Rust 原生单 exe（v2.17.0 起默认分发）

`rust-native/` 是原生 Win32 重写的单 exe（无 Python / WebView / GPU 框架）；**v2.17.0 起已切为默认分发**，
旧 Python onedir 2.16.x 可在应用内直接在线升级到 2.17.0。行为基线与验收记录见
[`docs/Rust原生重构合同.md`](docs/Rust原生重构合同.md)。

- 本地构建：`cd rust-native` → `cargo build --release -p mb-ui` → 产物 `target/release/MonitorBrightness.exe`（单文件）
- 本地打包：`powershell -ExecutionPolicy Bypass -File .\release.ps1 -Offline` → `dist-rust/MonitorBrightness-rust-<版本>-win-x64.zip`（根目录只有 exe）
- 正式发布：推 `vX.Y.Z` tag 触发 `.github/workflows/release.yml`，打兼容 zip（根目录 `MonitorBrightness.exe` + `_internal/` 占位目录，供旧 Python onedir 更新器校验/替换）并发布正式 Release（已存在同版本直接失败，不覆盖）；发布后把资产 size/sha256/url 更新到发版仓库 `Simiely/app-releases` 的 `monitor-brightness/latest.json`（过渡期同步 `latest-rust.json`，供已安装的 `rust-v2.17.0` 过渡客户端使用）
- 最新版下载：[v2.17.0](https://github.com/Simiely/MonitorBrightness/releases/tag/v2.17.0)（资产 `MonitorBrightness-2.17.0-win-x64.zip`，解压得到 `MonitorBrightness.exe` + `_internal/` 占位目录；旧 onedir 更新器可直接识别替换，Rust 运行不需要 `_internal`）
- 更新机制：应用内点右上角「更新」→ 后台拉 `latest.json` 比版本 → 确认框 → 下载并校验大小/sha256 → 解压暂存 → 替换器在旧进程退出后换 exe → 新版写就绪握手（`--update-ready`）→ 失败自动回滚；启动 8s 后静默查一次，有新版仅状态栏提示；`--check-update` 可命令行检查（0 最新 / 3 有新版 / 1 失败）

## 常见问题（高频 4 条）

**调不动 / 提示「未检测到 DDC/CI 显示器」？** ① OSD 里 DDC/CI 是否已开；② 是否 HDMI / DP / DVI
直连（不走 KVM、USB 转接）；③ 笔记本内置屏不支持。

**计划没执行？** 先看每条计划下面的状态行（正常运行 / 上次结果 / 计划中：下次时间）；
启用后每条计划在任务计划程序里都有一个 `MonitorBrightness_Snapshot_<计划id>`。
模板卡「＋ 新建模板」抓取当前布局；右上角选模板 + 秒数，点「倒计时恢复」执行；
模板行「执行」可直接跑一次；
命令行跑 `--apply-snapshot-schedule <计划id>` 可按 id 手动执行那一条，
不带 id 则按当前时间匹配；`--diag` 查结果码。

**点亮没反应？** v2.04 起只走拓扑接回：点「点亮屏幕」会按当前拓扑把断开的屏加回桌面，
回读 ACTIVE 后再写亮度。如果面板被显示器自己的 Deep Sleep / Eco 置入深度待机，软件侧
没有可靠的唤醒路径，请按显示器电源键，或在 OSD 里关掉深度睡眠。

**刷新率改不了 / 高刷不生效？** 程序只写系统**已枚举**的档位，不会猜：
命令行 `--diag` 能看到当前分辨率的可选清单；高刷还受线材（HDMI 2.0 / DP 1.2 带宽）、
DSC、显示器 OSD 里的 DP 版本影响。Win11 动态刷新率（DRR）开启时也可能接管固定值。
物理屏模板现在可以选「分辨率 + 刷新率」，选「不变」（旧模板 `hz=0`）则完全不动该屏模式；
命令行 `--set-refresh` 仍然只改刷新率、不写分辨率。模板按锚点识别显示器，`DISPLAYn`
换号不影响编辑和执行，打开模板时会自动把旧设备名更新为当前值。

**以前有「单屏待机 / 系统级熄灭」，去哪了？** v2.04 起已移除。前者依赖面板固件正确实现
`0xD6=2`、兼容性差；后者是整组广播、键鼠会点亮，也不适合串流。现在统一用拓扑断开，
不会黑掉远程画面。

**界面点了没反应？** v1.9.1 起所有 Tk 回调异常都会写程序目录的 `error.log`（不可写时
回退 `%APPDATA%\MonitorBrightness`），并在状态栏显示「界面异常：…」。把该日志发回即可定位。

> 完整 FAQ（多屏识别、拓扑接回、远程操作选型、快照模板与计划）
> 见 **[docs/使用指南.md](docs/使用指南.md)**。

## 测试

不碰硬件的回归测试（当前 **487 条全绿**；配置原子写、坏配置备份、时间解析、
快照模板/定时恢复、启动自检只补不删、任务参数拼装、刷新率只写频率字段、
模板按锚点解析设备、分辨率/刷新率分开选与「不变」语义）：

```bash
python -m unittest discover -s tests -v
```

## 项目文档

| 文件 | 内容 |
|---|---|
| [`docs/index.md`](docs/index.md) | **文档总索引**（先看这个） |
| [`AGENTS.md`](AGENTS.md) | 给 AI / 未来自己的项目规则、关键坑、常用命令 |
| [`DEVELOPMENT.md`](DEVELOPMENT.md) | 架构总览 + 13 篇问题记录索引 |
| [`CHANGELOG.md`](CHANGELOG.md) | 版本变更记录 |
| [`rules/坑位.md`](rules/坑位.md) | 全部关键坑清单（`AGENTS.md` 只留最该先看的 5 条） |

文档组织遵循 [knowledge-base 单项目规范](https://github.com/Simiely/knowledge-base)。
