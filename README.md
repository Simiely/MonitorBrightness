# MonitorBrightness · 显示器亮度定时调节

[![Release](https://img.shields.io/github/v/release/Simiely/MonitorBrightness)](https://github.com/Simiely/MonitorBrightness/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078d4)
![exe](https://img.shields.io/badge/download-Windows%20免安装-8A2BE2)

> Windows 外接显示器亮度调节小工具：走 **DDC/CI 硬件协议**真正调背光（非软件滤镜），
> 把“当前显示器布局”存成可复用的**场景**，再安排**计划**在不同时间自动恢复——写入 Windows 任务计划程序，**无需常驻后台**。
> v2.17.0 起为 **Rust 原生单 exe**（原生 Win32 界面，无 Python / WebView / GPU 框架，单文件 ≤ 3 MB）。

## 特性

- 🗂️ **场景簿 + 定时计划**：场景记录一组屏幕状态（亮灭、亮度、主屏、左右/上下位置、分辨率与刷新率），可被多个计划复用；计划只管时间与星期
- ⏱️ **倒计时切换场景**：双击场景卡或点「应用场景」先按设定秒数倒计时（可取消），到期才切换；设为 0 立即切换
- 🖥️ **物理屏模式写进场景**：分辨率、刷新率分两项，编辑时显示每块屏的「当前模式」；选「不变」的旧场景不会改动物理屏模式
- 🫥 **系统托盘 + 开机自启**：可最小化到托盘常驻（悬停看状态摘要、菜单直接整组熄/亮屏、启停定时恢复）
- ⬆️ **在线更新**：主界面右上角「更新」；比对 GitHub 上的版本清单，下载后校验大小与 sha256，退出程序后由替换器原地替换 exe 再重启，新版起不来会自动回滚旧版
- 🖥️ **一键熄屏 / 点亮**：界面按钮、托盘或计划；熄灭走拓扑断开，点亮走拓扑接回后回读再写亮度（不写面板电源命令）
- ⚡ **三个快捷预设**：默认 `0% / 75% / 100%`（设置里可改），一键把**全部**显示器切到该亮度
- 🎚️ **手动调节**：舞台点选 / 拖选显示器，拖亮度滑块**松手才写回**（拖动过程不刷 DDC）
- 🔎 **状态可读**：舞台实时显示每台屏的亮灭 / 亮度；读不到如实显示「不可读」，不猜
- 🪟 **深色原生界面**：自绘卡片与控件（形状 GDI+ 抗锯齿、文字 DirectWrite 与系统桌面标签同栈）、PerMonitorV2 DPI、应用图标
- 🔌 **硬件级调光**：DDC/CI（VCP `0x10`），不偏色、不降对比
- 📦 **单 exe 免安装**：`MonitorBrightness.exe` 一个文件即可运行（体积硬门槛 ≤ 3 MB）
- 🧩 **零常驻**：定时由 Windows 任务计划程序调度，程序关掉也照常执行
- ♻️ **启动自检**：每次启动校验 / 对齐本安装的计划任务；**只检查配置，不会主动熄屏**
- 🔒 **单实例**：命名互斥体；二次启动唤起已有窗口

## 环境要求

| 项 | 要求 |
|---|---|
| 系统 | Windows 10 / 11 |
| 显示器 | **支持 DDC/CI**，且已在显示器 OSD 菜单中**开启 DDC/CI** |
| 连接 | HDMI / DisplayPort / DVI **直连**（避免 KVM、USB 转接、部分扩展坞） |

> ⚠️ 笔记本**内置屏**不走 DDC/CI，本工具针对**外接显示器**。

## 快速开始

### 下载免安装版（推荐）

到 [Releases](https://github.com/Simiely/MonitorBrightness/releases) 下载 `MonitorBrightness-<版本>-win-x64.zip` →
解压后双击 `MonitorBrightness.exe` 运行。zip 根目录只有 exe 与 `_internal/` 占位目录
（`_internal/` 仅用于兼容旧 Python onedir 2.16.x 的在线更新器，Rust 版运行不需要它）。

1. **前提**：先在显示器物理菜单（OSD）里把 **DDC/CI** 设为「开」；
2. 打开程序 → 在舞台点选要调的显示器（不选 = 全部）→ 拖滑块**松手即生效**（或点预设）；
3. 想定时：先在场景簿点「抓取当前」生成场景 → 编辑名称、每块屏的亮灭 / 亮度 / 主屏 / 位置与模式 → 保存；
   再到定时恢复卡片新建计划（选场景 + 时间 + 星期）。一个场景可被多条计划复用，改场景后所有引用它的计划一起生效。
   **每条计划对应一个独立的 Windows 任务**（`MonitorBrightness_Snapshot_<计划id>`，同分钟也不会互相挤掉）；
   旧任务残留会在注册 / 启动自检时清理干净。

> 首次运行若被 SmartScreen 拦截，点「更多信息 → 仍要运行」即可（本机自打包程序）。

> ⬆️ 已装旧版 Python onedir（v2.15.x / v2.16.x）：没有更新器的版本需手动下载一次最新版；
> 装有更新器的 2.16.x 可在主界面右上角「更新」里直接升级到 Rust 版（换掉的只是 exe 与 `_internal/`，
> `config.json` 与计划任务都不动）。

### 从源码构建（Rust）

需要 **Rust stable 工具链（MSVC）**；源码在 `rust-native/` 工作区。

```powershell
cd rust-native
cargo build --release -p mb-ui
# 产物：target/release/MonitorBrightness.exe（单文件）
```

本地打包（先跑测试与 clippy，再校验 exe ≤ 3 MB）：

```powershell
cd rust-native
powershell -ExecutionPolicy Bypass -File .\release.ps1 -Offline
# 产物：dist-rust/MonitorBrightness-rust-<版本>-win-x64.zip（根目录只有 exe）
```

正式发布：推 `vX.Y.Z` tag 触发 [`.github/workflows/release.yml`](.github/workflows/release.yml)
（校验 tag 与 `APP_VERSION` 一致 → 测试 / clippy → 构建单 exe 并校验 3 MB 门槛 → 组装兼容 zip
根目录 `MonitorBrightness.exe` + `_internal/placeholder.txt` → 发布不可变 Release，同版本已存在直接失败）。
发布后把资产 size / sha256 / url 写入发版仓库 `Simiely/app-releases` 的 `monitor-brightness/latest.json`。

### 命令行

程序只有以下命令行入口（分派逻辑见 `rust-native/crates/mb-ui/src/cli.rs`，**未知参数打印用法并以退出码 2 结束**）：

| 参数 | 说明 |
|---|---|
| `--apply-snapshot-schedule [id]` | 按计划 id 或当前时间执行一条场景计划（无界面，供任务计划程序调用） |
| `--ensure-snapshot-schedule` | 按当前配置 / 当前 exe 补齐或回收本安装的快照计划任务 |
| `--check-update` | 只读检查更新（0=最新 / 3=有新版 / 1=失败） |
| `--minimized` | 启动界面并初始最小化到托盘（开机自启使用） |
| `--stage-update <目录> <版本>` | 内部：把暂存目录的新 exe 交给替换器 |
| `--apply-update ...` | 内部：替换器执行替换 |
| `--update-ready <握手文件>` | 内部：更新后写就绪握手 |

无参数或只带 `--minimized` 时启动图形界面；GUI 支持调整亮度、熄/亮屏、场景、计划与更新，
原 Python 版独有的其它命令行命令（亮度设置、刷新率、诊断等）不在支持面内。

## 常见问题（高频）

**调不动 / 提示「未检测到 DDC/CI 显示器」？** ① OSD 里 DDC/CI 是否已开；② 是否 HDMI / DP / DVI
直连（不走 KVM、USB 转接）；③ 笔记本内置屏不支持。

**计划没执行？** 先看每条计划下面的状态行（正常运行 / 上次结果 / 下次时间，下一次时间只读 Windows
任务计划程序返回值）；启用后每条计划在任务计划程序里都有一个 `MonitorBrightness_Snapshot_<计划id>`。
可点「立即执行」，或在命令行用 `--apply-snapshot-schedule <计划id>` 手动执行那一条
（不带 id 则按当前时间匹配），`--ensure-snapshot-schedule` 可重建缺失任务。

**点亮没反应？** 只走拓扑接回：点「点亮屏幕」会按当前拓扑把断开的屏加回桌面，回读 ACTIVE 后再写亮度。
如果面板被显示器自己的 Deep Sleep / Eco 置入深度待机，软件侧没有可靠的唤醒路径，请按显示器电源键，
或在 OSD 里关掉深度睡眠。

**刷新率改不了 / 高刷不生效？** 程序只写系统**已枚举**的档位，不会猜：高刷还受线材（HDMI 2.0 / DP 1.2
带宽）、DSC、显示器 OSD 里的 DP 版本影响；Win11 动态刷新率（DRR）开启时也可能接管固定值。
物理屏场景可以选「分辨率 + 刷新率」，选「不变」则完全不动该屏模式。场景按稳定锚点识别显示器，
`DISPLAYn` 换号不影响编辑和执行。

**以前有「单屏待机 / 系统级熄灭」，去哪了？** 早已移除。前者依赖面板固件正确实现 `0xD6=2`、
兼容性差；后者是整组广播、键鼠会点亮，也不适合串流。现在统一用拓扑断开，不会黑掉远程画面。

## 测试

不碰硬件的回归测试（配置迁移、时间解析、档位 / 场景判定、CCD 拓扑规划、任务计划 XML 与归属判据、
更新清单 / 替换流程、架构与规模守卫、CLI 文档守卫等；需外网的用例标 `#[ignore]` 手动运行）：

```powershell
cd rust-native
cargo test --workspace --locked --offline
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
```

仓库文档 / 链接校验（需 Python 3.12 与 PyYAML、markdown-it-py、jsonschema）：

```powershell
py -3.12 tools/repo-kit/check_repo.py --root .
```

## 项目文档

| 文件 | 内容 |
|---|---|
| [`docs/index.md`](docs/index.md) | **文档总索引**（先看这个） |
| [`AGENTS.md`](AGENTS.md) | 给 AI / 未来自己的项目规则、关键坑、常用命令 |
| [`DEVELOPMENT.md`](DEVELOPMENT.md) | Rust 工作区架构总览、守卫、数据流与构建发版 |
| [`docs/架构.md`](docs/架构.md) | 现行分层、模块职责、持久化与健康度（文首标核对版本） |
| [`docs/Rust原生重构合同.md`](docs/Rust原生重构合同.md) | Rust 版行为基线、兼容边界与命令 / 退出码合同 |
| [`CHANGELOG.md`](CHANGELOG.md) | 版本变更记录 |

文档组织遵循 [knowledge-base 单项目规范](https://github.com/Simiely/knowledge-base)。
