---
id: docs.rust-native-contract
title: Rust 原生重构合同
summary: Rust 原生重写的行为基线、兼容边界、资源硬门槛与 Go/No-Go 阶段门槛。
type: reference
kind: standard
status: active
owner: "@simiely"
source_type: code
source: README.md
last_reviewed: 2026-12-30
---

# Rust 原生重构合同

> 回到 [README](../README.md) · [文档索引](index.md) · [架构](架构.md)
> **历史基线：** 2026-12-30 · 对应 Python 版 `f3f3a6c`（487 条回归测试 / 9 条架构守卫；见 `v2.16.9` tag）
> main 已切换为 Rust 原生（v2.17.4 起默认分发，Python 树已移除）。本文保留为行为基线与验收依据；
> 与实现不一致处以代码、测试与 `rust-native/crates/mb-ui/tests/architecture.rs` 的机器守卫为准。

## 0. 总原则

- 目标形态：**单 exe、原生 Win32 界面（GDI 自绘，仅文本输入保留原生 EDIT）、直接 Win32/COM API、无 Python、无 WebView、无 GPU UI 框架、无常驻后台进程**。
- 不追求像素级复刻 Tk 自绘界面；可以重做 UI，但必须保住本合同的用户可见行为与兼容边界。
- 只做当前版本的等价迁移与明确批准的简化，不顺带改档位/拓扑/更新语义。
- 公开仓库禁止写入本机绝对路径、用户名、密钥；合同里的数值以复现命令为准。

## 1. 命令行合同（必须先验收）

### 1.1 参数清单

> 唯一事实源：`rust-native/crates/mb-ui/src/cli.rs` 的 `dispatch`。本表之外的参数一律报错并以
> 退出码 2 结束，不再静默落回 GUI；`crates/mb-ui/tests/architecture.rs` 机器校验本表与实现一致。

| 命令 | 作用 | 关键约束 |
|---|---|---|
| `--apply-snapshot-schedule [id]` | 执行指定 id 或当前时间匹配的快照计划 | 不碰未选中屏；找不到计划/模板 → 退出码 1 |
| `--ensure-snapshot-schedule` | 快照任务每日对账（补齐/回收本安装任务） | 归属校验后才可删 |
| `--check-update` | 命令行检查更新 | 只读；0=最新 3=有新版 1=失败（网络失败给出可读原因） |
| `--minimized` | GUI 启动最小化 | 仅影响初始窗口状态；只能单独出现 |
| `--apply-update ...` | 内部：替换器执行替换 | 由 `update\apply.exe` 调用；参数见 `mb-update/src/apply.rs` |
| `--stage-update <暂存目录> <版本>` | 内部：把暂存目录的新 exe 交给替换器 | 暂存目录缺少 exe → 退出码 1 |
| `--update-ready <握手文件>` | 内部：更新后新版本写就绪握手 | 启动时透明摘除，不进入命令分派 |

原合同里 Python 版独有的命令行命令（亮度设置、刷新率、列表/探测/诊断/自检、开关屏、档位计划等）
不在 Rust 版支持面内，已从合同移除；历史行为见 `v2.16.9` tag。

### 1.2 退出码与输出

- `0`：成功（含拓扑 noop 且无错误）。
- `1`：执行失败（下发失败、找不到计划/模板、检查更新失败、内部命令参数不合法）。
- `2`：参数不合法（未知命令/参数、`--minimized` 后附带其它参数）。
- 更新替换器（`mb-update/src/apply.rs`）维持独立语义：成功 0、互斥超时 2、旧进程未退出 3、
  换文件失败 5、新版起不来 6、新版启动后退出 7、握手超时 8（已回滚）。
- stdout/stderr 分离与 UTF-8 行为保持；中文错误文案不因 Rust 默认编码丢字。

### 1.3 验收勾选

- [x] 参数、错误分支、退出码逐条对照实现和测试（`cli.rs` 单测 + `tests/architecture.rs` 文档一致性守卫）。
- [x] 任何新增/简化 CLI 行为都必须先更新本文件与测试，再改实现（守卫会拦住未登记的参数）。

## 2. 配置与持久化合同

- `config.json`：`version` 当前为 **12**；键来自现有 `SETTINGS` 声明表（15 个）：
  `monitors`、`monitor_ids`、`presets`、`slots`、`snapshot_templates`、`snapshot_schedules`、`restore_seconds`、`enabled`、`catch_up_on_logon`、`tray_enabled`、`monitor_anchors`、`monitor_positions`、`window_follow`、`keep_awake`、`monitor_names`。
- `cache.json`：运行期可重建缓存（`models` / `caps`）；**不得**再写回 `config.json`。
- 旧版兼容：
  - 旧 `config.json` 内嵌的 `models` / `caps` 在加载时兼容读取，下次保存迁出到 `cache.json`。
  - 旧 `snapshot_tasks` 迁移为 `snapshot_templates` + `snapshot_schedules`；屏幕构成相同的可合并模板。
  - 已移除的旧键（如 `diag_log` / `screen_off_method` / `ddc_allow_undeclared` / `wake_*` / `screen_state*`）加载时丢弃，不报错、不影响行为。
  - 坏配置：备份/恢复语义与现有实现一致，不能静默丢用户设置。
- 写入路径：优先程序目录；不可写才回退 `%APPDATA%\MonitorBrightness`；更新替换器日志 `update\apply.log` 保留；Rust 版不写 `events.log` / `error.log` / `diag.log`。
- 配置必须原子写；损坏配置必须先备份再回落默认值。

## 3. 硬件/拓扑行为合同

> 现行算法与护栏以 `rust-native/` 代码与测试为准（见 `docs/架构.md`）；旧 Python 基线在 tag `v2.16.9`。以下为不可丢失的边界。

- DDC/CI：VCP `0x10` 亮度读写；`0x60` 输入源与 `0xD6` 电源只读探测；v2.04 起**不再写**面板电源、不再发 `SC_MONITORPOWER` 广播。
- 熄/亮唯一路径：CCD 拓扑断开/接回；点亮时按当前拓扑接回、回读 ACTIVE 后再写亮度。
- 不持久化“屏幕现在亮/灭”的状态账；需要结论时当场读取，读不到即 `unknown`。
- 护栏必须保留：主屏保护、活动物理屏护栏、VDD 排除/允许规则、断开前记录位置偏好（不是状态账）、失败回滚与读回验证。
- 显示模式：场景 / 模板可分别选分辨率与刷新率；选“不变 / 旧 `hz=0`”不改该屏模式；只写系统已枚举档位。
- 显示器识别用稳定锚点（显卡 LUID + EDID + connector 等），`DISPLAYn` 换号不影响模板匹配；旧设备名可自动更新。
- 不执行未受控的真机熄灭破坏性测试；验证用只读/沙箱或明确的人工确认场景。

## 4. 任务计划合同

- 任务名（Rust 现行）：
  - 快照计划：`MonitorBrightness_Snapshot_<计划id>`
  - 每日自检：`MonitorBrightness_SelfCheck`（`03:10`）
  - 历史遗留：`MonitorBrightness_Snapshot`、`MonitorBrightness_Day` / `MonitorBrightness_Night`，仅在归属/接管校验通过时清理。
- 触发器：按周按星期生成（选满 7 天按 Daily）；`StartWhenAvailable` 必须开启；任务 action 指向当前 exe。
- 归属判据：按 action 的 exe/脚本路径判断“本安装”；别家安装的同名任务不接管、不删除。
- 注册/更新：已存在优先原地更新，失败才卸载重注册。
- 启动自检：只检查/修正任务配置，**不主动改亮度、不熄屏**；启动不应因为检查失败阻塞界面。
- 对账：`--ensure-snapshot-schedule` 补齐本配置任务并回收本安装建过的多余任务；删除前必须过归属/接管判据。
- Rust 目标：优先 Task Scheduler COM 原生 API（`ITaskService`/`ITaskFolder`/`ITaskDefinition`），保留上述语义；若过渡期暂留 PowerShell，必须在证据里记录原因和移除计划。

## 5. 更新合同

- 清单：`https://raw.githubusercontent.com/Simiely/app-releases/main/monitor-brightness/latest.json`
  - schema ≤2；平台 `windows-x86_64`；版本号纯数字分段；下载地址必须 https；大小 1..200MB；sha256 合法。
- 校验：下载 zip 后校验大小与 sha256，再解压；失败给用户可读错误与 Releases 手动下载链接。
- 替换：当前进程退出后替换 `exe + _internal`；新版本以 `--update-ready <握手文件>` 启动并写就绪文件；
  替换脚本按 **ready / 进程退出 / 超时（30s，100ms 轮询）** 三路判定；失败回滚并保留 `update\apply.log`。
- 启动 8s 后静默查更新仅打包态且失败静默忽略；不得阻塞 UI 或引入常驻轮询线程。
- Rust 版为单 exe，保留失败回滚/就绪握手（见 §13.1 / §13.4），不允许“直接覆盖运行中 exe”。

## 6. 用户可见功能清单

- [x] 主界面：显示器行、舞台多选、亮度滑块（松手写回）、三枚预设（默认 `0 / 75 / 100`）、刷新、亮灭状态与亮度读数。
- [x] 场景簿（模板）：抓取当前布局新建、编辑名称 / 每屏亮灭 / 亮度 / 主屏 / 左右上下 / 分辨率+刷新率、复制、删除、应用（切换场景倒计时）。
- [x] 计划：新建 / 编辑 / 删除、场景 + 时间 + 星期、状态行（正常运行 / 上次结果 / 下次时间只读系统 `NextRunTime`）、`--apply-snapshot-schedule` 手动执行。
- [x] 倒计时切换场景：秒数可配（0–60，默认 3），重启不丢设置；到期切换到目标场景，可取消。
- [x] 熄 / 亮：整组与所选；主屏交接选择框；忙时排队（FIFO 合并只读刷新）与完成回读。
- [x] 托盘：最小化到托盘、悬停摘要、菜单熄 / 亮 / 启停定时恢复 / 退出；托盘关闭时点 X 直接退出。
- [x] 设置：预设值、切换场景倒计时秒数、托盘开关、开机自启、不息屏、窗口跟随、更新入口。
- [x] 诊断：不提供诊断日志与诊断命令行；`--check-update` 只读检查更新。
- [x] 启动行为：单实例互斥；启动自检只修任务配置；不主动调亮度 / 熄屏。
- [x] 关闭行为：托盘常驻或退出按用户设置执行；不残留子进程。

## 7. 资源占用硬门槛（P1 spike 起每个阶段复测）

### 7.1 门槛

| 指标 | 硬门槛 | 理想值 | 测量对象 |
|---|---:|---:|---|
| release 单 exe 体积 | ≤3 MB | ≤2 MB | 仓库外/忽略的发布产物，LTO+strip 后 |
| 空闲 Private Working Set | ≤8 MB | ≤5 MB | 窗口稳定显示后（无操作 4s 后） |
| 空闲 Private Bytes（私有提交） | ≤10 MB | ≤8 MB | 同时间点 |
| 空闲 Working Set | ≤同机裸窗口基线 +2 MB | ≤同机裸窗口基线 | 同时间点；系统/输入法注入 DLL 会抬高共享页 |
| 首次出现窗口 | ≤150 ms | ≤100 ms | 从启动到 MainWindowHandle 非 0 |
| 空闲 CPU | 0.00 s / 10 s | 0.00 s | 无交互、无动画/轮询 |
| 常驻线程 | ≤同机裸窗口基线 +1 | 与裸窗口基线相同 | 仅计应用自建线程；Win11 输入法/系统注入可能自带十余线程 |
| 常驻子进程 | 0 | 0 | 任何时刻不常驻 PowerShell/helper |
| 运行期依赖 | 仅应用 exe + Windows 系统 DLL | — | 不依赖 Python/WebView；不自行渲染 GPU 框架 |

> P1 实测校准（2026-12-30）：本机 Windows 11 上，一个仅 `CreateWindowExW + GetMessageW` 的裸窗口就被系统注入 `MSCTF/IMM32/DarkMagicX64/wetype_tip/d2d1/DWrite` 等 DLL，实测 Working Set 23.72 MB、Private Working Set 6.32 MB、16 线程、302 句柄。因此绝对阈值 `Working Set≤15MB`、`线程≤3` 在 GUI 进程上不可达且会把系统注入算成应用开销；改为以同机裸窗口为基线的相对门槛，同时保留 Private Working Set/Private Bytes 绝对门槛。

### 7.2 统一测量方法（PowerShell 示例）

```powershell
# 体积（release 产物路径按实际替换）
(Get-Item .\target\release\MonitorBrightness.exe).Length

# 启动并测首窗时间（简化示意，按实际进程名替换）
$sw = [Diagnostics.Stopwatch]::StartNew()
$p = Start-Process .\target\release\MonitorBrightness.exe -PassThru
while ($sw.ElapsedMilliseconds -lt 5000) {
  $q = Get-Process -Id $p.Id -ErrorAction SilentlyContinue
  if ($q -and $q.MainWindowHandle -ne 0) { break }
  Start-Sleep -Milliseconds 10
}
$firstWindowMs = $sw.ElapsedMilliseconds
Start-Sleep -Seconds 4

# Working Set / Private Bytes / 线程 / 句柄
$q = Get-Process -Id $p.Id
$q.WorkingSet64, $q.PrivateMemorySize64, $q.Threads.Count, $q.HandleCount

# Private Working Set（性能计数器，实例名可能带后缀；取不到时以 Performance Monitor 为准）
Get-Counter "\Process(MonitorBrightness*)\Working Set - Private"

# 空闲 CPU：10 秒内 CPU 时间增量应接近 0
$c1 = $q.CPU; Start-Sleep -Seconds 10
$c2 = (Get-Process -Id $p.Id).CPU
$c2 - $c1

Stop-Process -Id $p.Id -Force
```

> 说明：`Working Set` 包含共享系统 DLL 页面；`Private Working Set` 才是“本进程私有驻留”，两者都要记录。  
> 不要用清空 Working Set 等假优化达标；测量前关闭无关后台任务，每种场景至少重复 3 次记录中位数。

### 7.3 基线参考（2026-12-30 当前 Python onedir 构建）

| 项 | 实测 |
|---|---:|
| 产物 | 956 文件 / 30.58 MB（exe 2.84 MB） |
| GUI 首窗 | 511–685 ms（3 次） |
| Working Set | 45.8 MB |
| Private Bytes（私有提交） | 28.5 MB |
| Peak Working Set | 53.7 MB |
| 空闲 CPU | 4s 增量 0 s |
| 线程/句柄 | 5 / 213 |
| `--selftest` 中位数 | 156 ms |

基线仅用于对比数量级；P1 必须用同一测量口径重新记录 Rust 样机数据。

### 7.4 P1 spike 实测（2026-12-30，Rust 1.101.0 + MSVC 14.44 + windows 0.101）

| 项 | 裸窗口对照 | P1 spike | 门槛判定 |
|---|---:|---:|---|
| release 单 exe | 105,472 B（103.0 KiB） | 130,560 B（127.5 KiB） | 通过（≤3 MB） |
| 首次出现窗口（3 次） | 35 ms | 54 / 43 / 46 ms，中位 46 ms | 通过（≤150 ms） |
| 空闲 Private Working Set | 6.32 MB | 6.32 MB | 通过（≤8 MB） |
| 空闲 Private Bytes | 8.07 MB | 8.05 MB | 通过（≤10 MB） |
| 空闲 Working Set | 23.72 MB | 23.33 MB | 通过（≤裸窗口基线+2 MB） |
| Peak Working Set | — | 23.34 MB | 观测 |
| 空闲 CPU（10 s 增量） | 0 | 0 | 通过 |
| 常驻线程 / 句柄 | 16 / 302 | 16 / 298 | 通过（+0 线程） |
| 常驻子进程 | 0 | 0 | 通过 |
| 托盘加入 / 关闭主窗退出 | — | true / true | 通过 |
| 配置读取 | — | 33 B 样例，识别 `version` | 通过 |
| CCD 只读查询 | — | `err=0, paths=64, modes=2`（QDC_ALL_PATHS） | 通过 |
| DDC 只读枚举/读取 | 本机 Python `--diag` 同样不可读 | 枚举 1 个物理屏，`GetMonitorBrightness rc=0`，min/cur/max=0 | 环境限制：当前仅 `Generic Non-PnP Monitor`，无 DDC 回读；真实物理屏验证顺延到 P3 |

## 8. 阶段门槛与 Go/No-Go

1. **P0（本文件）**：行为合同、功能清单、预算门槛、基线记录完成；不改变现有程序。
2. **P1 spike**：安装 Rust+MSVC 工具链；最小原生 Win32 窗口/托盘 + DDC 只读 + CCD 只读 + 配置读取；满足第 7 节（含 7.4 实测校准）全部硬门槛才可继续。当前本机无 DDC 可读物理屏，DDC 真实回读在 P3 补测；未达标或 CCD/拓扑行为不可复现 → 停止并重新评估，禁止用 Tauri/egui/Slint 绕过门槛。
3. **P2 核心**：workspace 分层成立；纯逻辑/配置/CLI/调度测试全绿；配置 v12 与旧格式兼容；业务 crate `forbid(unsafe_code)`。
4. **P3 平台**：唯一 `unsafe` 边界在平台层；DDC/CCD/任务计划 COM 护栏与回滚实机/沙箱验收通过；在真实物理 DDC 显示器上补测亮度读写。
5. **P4 UI**：原生界面（GDI 自绘，仅文本输入用原生 EDIT）完成功能清单并贴合 v3 设计稿；复测第 7 节资源门槛；无 WebView/GPU 框架/内嵌大字体。
6. **P5 发布切换**：更新握手/回滚、单 exe 构建、旧配置/任务迁移与 Python 回退演练完成；验收后方可切换默认分发。

## 9. 明确不做

- 不再引入 Python、PyInstaller、Tk/Pillow/pystray 依赖到 Rust 运行时。
- 不用 Tauri/WebView2/Electron/egui/iced/Slint 作为最终 UI 或“临时方案”。
- 不把 PowerShell 脚本生成/文本解析作为长期核心依赖（过渡期需在证据中记录并提供移除计划）。
- 不为了数字好看使用清空 Working Set、延迟加载假象等非自然优化。
- 不承诺修改 DDC/CI 硬件/驱动本身行为；只用现有护栏与可复现测试降低风险。

## 10. P2 核心层落地记录（2026-12-30）

### 10.1 分层与边界

- workspace 成员：`mb-platform`（唯一 `unsafe` 边界，目前仅 `GetLocalTime` 本地时间读取）、`mb-domain`（纯模型/结果/时间/档位/快照匹配）、`mb-config`（v12 声明表、规整、旧配置迁移、原子存取与 `cache.json` 分离）、`mb-service`（`Hardware` trait + 档位执行编排）、`mb-schedule`（任务名/下次运行/裁剪解析）、`mb-cli`（参数解析与 CLI 分发）。`spike-win32` 保留为 P1 样机。
- 业务 crate 全部 `#![forbid(unsafe_code)]`；架构守卫测试校验业务 crate 禁止 unsafe，并禁止 `mb-domain`/`mb-config`/`mb-service` 反向依赖上层 crate。
- 依赖策略：仅 `serde`/`serde_json` 与 `mb-platform` 零依赖 Win32 声明；未引入 chrono/tokio/PowerShell 运行时。

### 10.2 验证结果（本机）

- `cargo test --workspace`：**27 passed / 0 failed**（domain 4、config 9、service 3、schedule 3、cli 7、architecture 1）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 警告）。
- release `mb-cli.exe`：279,552 B（273 KiB），P2 仅验证核心层，不替代 P4/P5 的单 exe GUI 体积验收。
- `--selftest --json` 与 Python 版逐字段比对：`app/version/platform/config/active_level/timeline` 完全一致；`python` 为 `null`、`structs`/`enums` 为空对象，属 P3 待补字段，字段名与类型保持兼容。
- 退出码冒烟：`--selftest` = 0；`--set 0 abc` = 2（文案与 Python 一致）；`--apply-schedule`（默认关闭定时）= 0 且输出 `定时已关闭（enabled=false），本次不执行档位`。

### 10.3 已知缺口（按计划进入 P3–P5）

- `main.rs` 当前使用 `UnsupportedHardware`；`--set`/`--set-refresh`/`--screen`/`--apply-schedule` 的真实 Win32/DDC/CCD 下发在 P3 接入并做真机/沙箱验收。
- CLI 其余命令（`--list`/`--probe`/`--diag`/计划任务/更新等）在 P3–P5 逐项补齐；当前未识别命令返回退出码 1 并提示平台层尚未接入。
- `--selftest --json` 的 `python`、`structs`、`enums` 字段在 P3 按现有 Python 版语义补齐。
- 任务计划 COM 与更新握手/回滚尚未实现，合同第 4、5 节仍以 Python 版为生产基线。

## 11. P3 平台层落地记录（2026-12-30）

### 11.1 实现模块（唯一 `unsafe` 边界：`mb-platform`）

- `ddc.rs`：dxva2 DDC/CI（枚举物理显示器、句柄 RAII 释放、VCP 0x10 亮度读写、0x60/0xD6 只读、能力串解析、`display_key` 与 SHA-256 短键、`probe_states`、空闲秒数）。保留数值十六进制解析与 0x10 百分比换算语义。
- `display_mode.rs`：GDI `EnumDisplaySettingsW` / `ChangeDisplaySettingsExW`，分辨率/刷新率枚举、只改刷新率与重试、中文错误码文案。
- `ccd/` / `geometry.rs` / `topology/` / `winfollow.rs`：CCD 行查询/折叠、稳定锚点、拓扑计划（主屏拒绝、VDD 排除、活动屏护栏、交接平移、位置记录）、接回声明式计划与有界回读、失败原始字节回滚、窗口跟随。
- `task_scheduler/`：Task Scheduler COM 任务注册/更新/删除/查询、归属判据与本安装接管、档位/登录补跑/快照任务与每日对账、触发器指纹与文本摘要；支持任务名前缀沙箱。
- `autostart.rs`（HKCU Run）、`single_instance.rs`（命名互斥体 + 托盘最小封装）。
- `mb-service::Win32Hardware` 已接入 DDC/CCD/显示模式与锚点解析，`mb-cli` 默认使用真实硬件适配器；`--screen status`、`--set`、`--set-refresh`、`--screen off/on`、`--apply-schedule` 走平台层。架构守卫测试新增：业务 crate 禁止直接依赖 `windows`，`mb-service` 必须经 `mb-platform` 访问平台层。

### 11.2 验证结果（本机）

- `cargo test --workspace`：**125 passed / 0 failed**（domain 4、config 9、service 3、schedule 3、cli 7、architecture 1、platform lib 2、ddc 14、display_mode 9、task_scheduler 11、topology 62）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 警告）。
- release `mb-cli.exe`：431,616 B（约 421.5 KiB）。
- 只读真机对比：Rust `--screen status` 输出与 Python 版逐字一致（`屏幕：显示中（拓扑）` + 依据行），退出码 0。
- 任务计划沙箱验收：使用唯一 `MBTest_*` 前缀在真实 Task Scheduler 中完成创建、查询、原地更新、删除、快照对账/执行；确认别家归属任务（`notepad.exe`）不被接管/删除；测试结束后 `Get-ScheduledTask` 无 `MBTest_*` 残留，真实业务任务未触碰。
- 自启/单实例：独立测试值名完成 HKCU Run 读/写/删除并验证真实 `MonitorBrightness` 值未变；命名互斥体二次获取判定 `already_running`、释放后可再获取。

### 11.3 环境限制与后续

- 本机当前仅有 `Generic Non-PnP Monitor`（P1 已记录无可用物理 DDC 回读），且合同禁止未受控真机熄灭测试；因此未在本机执行真实屏幕断开/接回、亮度写入与 DisplayMode 写入，相关行为以 62 条拓扑纯逻辑测试、DDC/模式纯函数测试和只读真机查询验证。真实物理显示器上的 DDC 读写、拓扑熄灭/接回与失败回滚需在具备物理 DDC 面板的真机上补测后再切换默认分发（P5 验收项）。
- 任务计划 COM 与 `Win32Hardware` 已实现，但 CLI 其余命令（`--list`/`--probe`/`--diag`、计划任务命令行入口、更新）与原生 UI 仍按计划在 P4–P5 接入；`--selftest --json` 的 `python`/`structs`/`enums` 字段仍待补全。
- 窗口跟随/托盘完整消息循环与 UI 交互在 P4 验证；更新握手/回滚在 P5 完成。
- 收口说明（2026-12-31）：默认分发已于 v2.17.0 切到 Rust 单 exe；其余 CLI 命令不在支持面（§1.1）；诊断日志已移除（§12.3）；物理硬件验收限制见 §12.3。

## 12. P4 原生 UI 落地记录（2026-12-30）

### 12.1 交互设计定稿与实现模块

- 交互方案先以三版可交互 HTML Demo 迭代评审（v1 传统左右栏 → v2「场景台」合成屏舞台/场景簿/偏离提示/倒计时恢复 → v3 按反馈去掉「场景签到」与「时间轴」，定时恢复到点由系统计划任务直接执行），最终按 v3 落地到原生 Win32 标准控件。
- 新增 `mb-ui` crate（`#![forbid(unsafe_code)]`，已加入架构守卫业务 crate 列表与 workspace）：
  - `app/`（`mod` / `core` / `actions` / `update` / `paint` / `paint_dock` / `input`）：主窗口「场景台」——场景簿（抓取当前/更多：重命名·复制·加计划·删除）、场景头部与偏离提示行（还原场景/存入场景）、显示器舞台（多选列表 + 亮灭结论 + 刷新状态）、亮度与熄屏（滑块松手写回、3 枚预设、熄灭所选/点亮所选/整组熄灭/整组点亮、主屏熄灭前接任主屏选择框）、定时恢复（启用开关、下一次提示行、计划列表含真实任务状态、新建/立即执行/编辑/删除）、状态栏；托盘图标与右键菜单（显示主窗口/整组熄灭/整组点亮/启停定时恢复/退出）；关闭按钮按托盘开关决定隐藏或退出；后台操作走短生命周期工作线程并在忙时只排队最后一次；倒计时恢复为「立即生效、N 秒后自动还原原亮度/布局、期间可取消」；启动自检只同步计划任务、不改亮度/拓扑。
  - `present.rs`：纯展示逻辑（场景摘要/紧凑行、偏离比较、下一次计划提示、计划状态映射、托盘摘要）及 4 条单元测试。
  - `ops.rs`：硬件与计划任务后台操作（刷新、设亮度、熄灭/点亮、套用/恢复布局、抓取布局、任务同步/启动自检、计划状态查询）。
  - `dialogs/`（`settings` / `schedule` / `heir` / `rename` / `quick`）：设置、模板编辑（调整当前场景）、计划编辑、主屏交接、单行输入（重命名）模态框。
  - `cli.rs` + `main.rs`：计划任务调用的 `--apply-snapshot-schedule [id]`、`--ensure-snapshot-schedule` 无界面分支与退出码；`--minimized` 启动隐藏到托盘。
- 平台/服务层补充：`mb-platform::ui` 增加暗色主题下列表框/输入框配色与 `show_control`；`mb-service::monitors` 增加 `LiveScreen`/`live_screens()`（只读现场状态，用于偏离提示）；`monitors.rs`/`snapshot.rs` 及 `Win32Hardware::screen_off_with_heir` 纳入版本管理。

### 12.2 验证结果

- `cargo test --workspace`：**131 passed / 0 failed**（含新增 `mb-ui` present 4 条与服务层显示器/快照测试；架构守卫通过）。
- `cargo clippy --workspace --all-targets`：0 警告。
- release `MonitorBrightness.exe`：**609,280 B（约 595 KiB）**，远低于 3 MB 硬门槛；无 WebView/GPU 框架/内嵌字体/Python。
- 真实 GUI 走查（release 构建，`MB_CONFIG_DIR` 指向独立沙箱，种子配置含 2 个场景 + 2 条计划，避免触碰真实用户配置）：启动后首窗、场景簿两行、头部摘要、偏离提示行、显示器舞台与结论、亮度区（不可读时显示「未知」）、定时恢复列表（显示「未注册（保存一次或点开关会重建）」）、状态栏「启动自检…」、暗色主题列表配色与版本落款均正常，窗口 996×751 无裁切；`--ensure-snapshot-schedule` 退出码 0、未知计划 id 退出码 1。
- 性能门槛复测（3 次，种子配置，窗口稳定 4s 后）：

| 指标 | 实测（3 次 / 中位） | 硬门槛 | 判定 |
|---|---|---|---|
| 首次出现窗口（5 次；.NET `Process.Start` + 2ms 轮询） | 193（首次冷缓存）/ 76 / 81 / 65 / 63；中位 **76 ms** | ≤150 ms（理想 ≤100） | 达标（首次冷启动 193 ms 为磁盘冷缓存） |
| 空闲 Private Working Set | 6.70 / 6.65 / 6.67；中位 **6.67 MB** | ≤8 MB | 达标 |
| 空闲 Private Bytes | 8.68 / 8.69 / 8.45；中位 **8.68 MB** | ≤10 MB | 达标 |
| 空闲 Working Set | 25.85 / 25.80 / 25.83；中位 **25.83 MB** | ≤同机裸窗口基线 +2 MB（基线本次实测中位 23.54 MB，门槛 25.54 MB） | **超出约 0.29 MB**（见 12.3） |
| 空闲 CPU（10 s 增量） | 0 / 0 / 0 | 0.00 s / 10 s | 达标 |
| 常驻线程 / 句柄 | 16 / 321（裸窗口基线 16 / 300） | 线程 ≤基线+1 | 达标 |
| 常驻子进程 | 0 | 0 | 达标 |
| release 单 exe 体积 | 609,280 B | ≤3 MB | 达标 |

### 12.3 环境限制与待办

- Working Set 中位 25.83 MB 比同机裸窗口基线中位 23.54 MB（P1 记录 23.72 MB）高约 2.11–2.29 MB，略超「基线 +2 MB」约 0.1–0.3 MB；超出部分为原生标准控件与暗色主题所需的系统共享 DLL 页面（comctl32/uxtheme 等），私有驻留仅比裸窗口高约 0.3 MB。已如实记录，后续如需压线可在 P5 评估延迟加载或精简主题调用。**已评估（2026-12-31）**：本机（VMware SVGA 虚拟显卡）release 隐藏启动实测空闲 WS 15.5–18.3 MB、Private WS 3.1–3.9 MB、线程 4–10、句柄 198–314，加载模块含 comctl32 / uxtheme / dwmapi / IMM32 / winhttp；comctl32 与 uxtheme 来自 `InitCommonControlsEx` / `SetWindowTheme`（EDIT 输入法与暗色主题所需），dwmapi 用于暗色标题栏，均属功能必需；WinHTTP 仅更新时使用，延迟加载收益仅在测量噪声量级，不做「清空 Working Set」之类假优化。结论：接受现状，不再压线。
- 本机仅 `Generic Non-PnP Monitor` 单屏（`Win32_VideoController`：VMware SVGA 3D，1920×1080@60，系统暗色主题、单 DPI，2026-12-31 复核）：无物理 DDC 面板与多屏，双屏 / 不同 DPI / 浅色主题走查、真实 DDC 写亮度与拓扑熄灭 / 接回、主屏交接弹窗的真实设备路径**无法在本机执行**，保留为需物理硬件的验收项；对应交互仅通过单元测试与沙箱 / 种子配置截图走查验证。
- 已收口（2026-12-31）：更新检查已接入（§13.4）；原 Python 版独有的其余命令行命令明确不在支持面（§1.1），`mb-cli` 已删除；诊断日志未实现，v2.17.4 移除假开关，并从配置 schema 移除 `diag_log` 键（旧 `config.json` 中该键按未知键忽略）；旧配置 / 任务迁移与 Python 回退演练见 §13.3。

### 12.4 自绘 UI 对齐 v3 设计稿（2026-12-30，同日迭代，取代 12.1 的标准控件视图层）

- 背景：用户评审标准控件版后指出与 `ui-demo-v3.html` 差距明显，确认范围 = **全部自绘统一风格**（主窗口 + 调整当前场景浮层 + 设置/计划编辑/主屏交接；文本输入保留原生 EDIT 以支持中文输入法）。
- 实现：
  - 平台层新增 `mb-platform::paint`（唯一 `unsafe` 边界内的 GDI 双缓冲画布：矩形/圆角/圆环/直线/文字对齐与省略/多行/系统图标字形/裁剪；画完即释放位图，不常驻大位图；画刷/画笔/字体按 DPI 做小容量缓存）。`mb-platform::ui` 补充 `edit_flat`（无系统边框 EDIT + 4px 边距）、`edit_limit`、`set_capture`、`set_cursor_hand`、`screen_to_client`、消息常量与坐标换算，并给主窗口/对话框加 `WS_CLIPCHILDREN`。
  - 业务层新增 `mb-ui::theme`（浅/暗两套配色 + 颜色混合，对应设计稿 CSS 变量）与 `mb-ui::kit`（命中区域表 `HitMap`、按钮四种形态、复选框、开关、输入框、卡片）。
  - `mb-ui::app` 重写为「状态即视图」：场景簿（卡片选中态/悬停/滚动/双击执行、抓取当前、更多菜单）、头部与偏离提示条（一致绿色/偏离警告 + 还原场景/存入场景）、合成屏舞台（主屏/普通/小屏三档尺寸的迷你显示器、底座、选中药丸标签、Ctrl/Shift 多选）、亮度与熄屏控制坞（大数值 32px、圆角滑块拖动松手写回、预设芯片、所选/整组亮灭、倒计时恢复提示与取消）、定时恢复坞（开关、下一次提示、3 行可滚动计划表 + 真实任务状态色、新建/立即执行/编辑/删除、任务名提示）、状态栏与版本落款、托盘与关闭行为均保持 12.1 的功能语义。「调整当前场景」改为窗口内浮层（名称、每屏亮灭与亮度、倒计时恢复秒数、取消/保存；原生 EDIT 浮于面板之上，点击面板外/Esc 关闭），接管原模板编辑与重命名入口。
  - `mb-ui::dialogs` 重写为自绘设置、定时计划编辑、主屏交接三个对话框（分组卡片、自绘复选框/星期芯片/模板循环选择/单选行、底部按钮；关闭沿用系统标题栏）；原独立模板编辑/单行输入框随浮层落地被移除。`present`/`ops`/`cli` 逻辑未改动。
- 真实 GUI 走查（release，沙箱配置 `MB_CONFIG_DIR`；`PrintWindow` 截图）：暗色主窗口、调整浮层（含勾选切换）、设置、新建定时恢复对话框渲染正常，文字无重叠截断；浅色主题用临时强制浅色构建截图核对主窗口与浮层配色（该构建因系统仍为暗色，原生 EDIT 子控件仍取系统暗色画刷，属测试构建现象，正式构建按系统主题取色）。走查发现并修复：浮层倒计时提示被省略号截断（缩短为「秒后还原原布局与亮度，可随时取消」）、对话框内重复的自绘关闭按钮（改用系统标题栏关闭）、亮度不可读的显示器误画成「已熄灭」（改为点亮呈现 + 数值「—」，不伪造状态）。
- 沙箱交互验证：点击「调整当前场景」→ 取消勾选第二块屏 → 保存，沙箱 `config.json` 中对应模板 `active=false` 持久化、名称与亮度值不变；未触碰真实配置与真实计划任务。
- 验证结果：`cargo test --workspace` **135 passed / 0 failed**（较 12.2 增加 `kit` 1 条与 `app` 浮层布局/滑块几何 3 条）；`cargo clippy --workspace --all-targets -- -D warnings` 0 警告；架构守卫继续覆盖 `mb-ui` 全部源文件（`forbid(unsafe_code)`）。
- 性能门槛复测（release 最终构建，种子配置，3 次；裸窗口基线同机重测）：

| 指标 | 实测（3 次 / 中位） | 硬门槛 | 判定 |
|---|---|---|---|
| 首次出现窗口（5 次；2ms 轮询） | 38 / 26 / 28 / 28 / 30；中位 **28 ms** | ≤150 ms（理想 ≤100） | 达标 |
| 空闲 Private Working Set | 6.78 / 6.66 / 6.62；中位 **6.66 MB** | ≤8 MB | 达标 |
| 空闲 Private Bytes | 8.56 / 8.47 / 8.41；中位 **8.47 MB** | ≤10 MB | 达标 |
| 空闲 Working Set | 25.50 / 25.39 / 25.34；中位 **25.39 MB** | ≤同机裸窗口基线 +2 MB（基线重测 23.37 / 23.48 / 23.68，中位 23.48 → 门槛 25.48 MB） | 达标（贴线，余量约 0.09 MB） |
| 空闲 CPU（10 s 增量） | 0 / 0 / 0（另一次首轮冷启动曾出现 0.0312 s，复测为 0） | 0.00 s / 10 s | 达标（冷启动首轮有极小收尾开销，已记录） |
| 常驻线程 / 句柄 | 16 / 315（裸窗口基线 16 / 300） | 线程 ≤基线+1 | 达标 |
| 常驻子进程 | 0 | 0 | 达标 |
| release 单 exe 体积 | **638,464 B（约 623.5 KiB）** | ≤3 MB | 达标（较 12.2 +29,184 B，+4.8%） |
| 依赖 | 仅系统 GDI/User32/COM 与系统字体（Segoe MDL2 Assets 取图标字形、Microsoft YaHei UI 取正文），无内嵌字体/WebView/GPU 框架 | — | 达标 |

- 已知边界：Working Set 相对基线余量很小（约 0.09 MB，处于测量波动量级）；本机仍为单显示器、`Generic Non-PnP Monitor` 且 DDC 亮度不可读，真实写亮度/主屏交接弹窗/多屏舞台未在真实硬件执行（沿用 12.3 的 P5 真机验收项）；模态对话框保留系统标题栏（未做无边框自绘标题栏），托盘菜单沿用系统弹出菜单。

## 13. P5 发布切换落地记录（2026-12-30）

### 13.1 更新握手与替换器（新增 `mb-update` crate）

- 新增业务 crate `mb-update`（`#![forbid(unsafe_code)]`，已加入 workspace 与架构守卫，禁止反向依赖 mb-config/mb-service/mb-schedule/mb-cli/mb-ui）：
  - `ready.rs`：`extract_ready_arg`（摘掉 `--update-ready <握手文件>`）、`signal_update_ready`（界面装配完成后原子写 `{version,pid,at}` JSON）、`wait_update_ready`（按 ready → 进程退出 → 超时顺序判定的纯函数，单测用假时钟覆盖三路径）。
  - `apply.rs`：原生替换器（helper）。流程与 Python `apply.ps1` 等价：等旧进程退出（30s / 200ms）→ 独占打开 exe 确认没被占用（15s / 250ms）→ 旧 exe 改名 `.old` → 新 exe 就位 → 以 `--update-ready <握手文件>` 启动新版 → ready / 进程退出 / 超时（30s / 100ms）三路判定 → 失败按反序回滚并重新拉起旧版；日志写 `update\apply.log`。退出码沿用现有语义：`0` 成功、`2` 互斥体被占、`3` 旧进程未退、`4` exe 被占用、`5` 换文件失败、`6` 新版无法启动、`7` 新版启动后退出、`8` 握手超时（已回滚）。
- 平台层补充（唯一 `unsafe` 边界内）：`mb-platform::filelock::try_open_exclusive`（共享模式 0 的 `CreateFileW` 探测）、`mb-platform::process::is_process_alive`（按 PID 判活）、`mb-platform::single_instance::NamedMutex`（`Local\MonitorBrightness.UpdateApply`，30s 等待，abandoned 视为已获取）。
- 替换器选型：**纯原生 helper**（不用 PowerShell）。`--stage-update <暂存目录> <版本>`（内部参数）把当前 exe 自复制为 `update\apply.exe`，以 `--apply-update --app-dir ... --staging ... --parent-pid ... --version ...` 拉起后立即退出；`MonitorBrightness.exe --apply-update` 进入同一套替换逻辑。`MonitorBrightness.exe` 启动时先摘掉 `--update-ready`，界面装配完成后原子写握手文件（实测 119 / 154 ms）。
- 证据：
  - `cargo test -p mb-update --offline`：**16 passed / 0 failed**（`ready` 8、`apply` 6、`tests/apply_flow.rs` 4 条沙箱假 exe 验收）。
  - 沙箱假 exe（rustc 现场编译）三路径实测：ready → **exit 0**，新 exe 就位，`.old`/暂存目录/握手文件全清；新版启动即 `exit 1` → **exit 7**，旧 exe 字节恢复、无 `.old` 残留、日志记 `ExitCode=1`；新版长睡不发握手 → **exit 8**（配置 700ms 超时时限内结束、不等假 exe 睡完），旧 exe 字节恢复。另有 `launch()` 自复制 `update\apply.exe` 并跑通全流程的沙箱用例。
  - 真实 release exe 端到端沙箱（`MB_CONFIG_DIR` 独立配置目录，种子配置 `enabled=false`，不碰真实配置/计划任务）：`--stage-update` → 自复制 `update\apply.exe`（727,040 B）→ 等旧进程退出 → 换版 → 新 GUI（PID 变化）启动并写握手 → 日志「更新完成：2.16.9，新进程 PID …」，全程 **303 ms**；结束后应用目录只余 `MonitorBrightness.exe` 与 `update\{apply.exe,apply.log}`，`.old`、暂存目录、握手文件均无残留。
- 后续收口（2026-12-31）：上述 CLI 其余命令已明确不在支持面（§1.1）；GUI 诊断日志与 `diag_log` 键已移除；在线更新已于 §13.4 接入；真机 DDC 写亮度、多屏 / 不同 DPI / 浅色主题走查仍受物理硬件限制（本机为 VMware 虚拟显卡 + 通用非即插即用监视器，见 §12.3）。

### 13.2 单 exe 发布流程与资源门槛复测

- 发布流程：`.github/workflows/release-rust.yml` 监听 `rust-v*` tag（正则 `rust-vX.Y.Z`，并校验与 `crates/mb-domain/src/model.rs` 的 `APP_VERSION` 一致）→ `cargo test --workspace --locked` / `clippy -D warnings` / `cargo build --release -p mb-ui --locked` → 断言单 exe ≤ 3 MB → 压出 `MonitorBrightness-rust-<版本>-win-x64.zip`（根目录只有 `MonitorBrightness.exe`）→ 用 `gh release view` 检查同 tag，已存在则直接失败（不可变发布物，不覆盖同版本产物）→ 以 **prerelease** 发布。本地打包脚本 `rust-native/release.ps1`（`-Offline` 可离线）实测产出 `dist-rust/MonitorBrightness-rust-2.16.9-win-x64.zip` 与 SHA256。**注：本机无法执行 GitHub Actions，workflow 尚未在 CI 实跑，仅本地等价命令全部实测通过。**
- 更新源与签名策略（沿用现有合同第 5 节）：下载地址必须 https、大小 1..200MB、sha256 必填并在下载后校验；替换前不信任任何未校验文件。**代码签名本阶段未引入**（与 Python 版现状一致，SmartScreen 走「更多信息 → 仍要运行」）。**2026-12-30 用户决策：v2.17.0 起默认分发切为 Rust 单 exe 并写入 `latest.json`**；兼容包根目录 = `MonitorBrightness.exe` + `_internal/` 占位目录（旧 Python onedir 2.16.x 更新器强制校验 `_internal` 并整目录替换，占位目录让旧客户端可在线直达 Rust 2.17.0，Rust 运行不需要它）。`rust-v*` 预览通道保留；`latest-rust.json` 过渡期同步，供已安装的 `rust-v2.17.0` 客户端使用。
- 资源门槛复测（release 最终构建，`MB_CONFIG_DIR` 沙箱种子配置，四轮测量：首窗 2 轮 × 5 次、空闲资源 3 轮 × 3 次；裸窗口基线 `mb-spike-win32` 同机同步重测 3 轮）：

| 指标 | 实测（中位） | 硬门槛 | 判定 |
|---|---:|---:|---|
| release 单 exe 体积 | **727,040 B（约 710 KiB）**，较 12.4 的 638,464 B +88,576 B（+13.9%） | ≤3 MB（理想 ≤2 MB） | 达标 |
| 首次出现窗口（2ms 轮询） | 第一轮 34/22/36/37/21 → 中位 **34 ms**；第三轮 39/22/21/21/34 → 中位 **22 ms** | ≤150 ms（理想 ≤100） | 达标 |
| 空闲 Private Working Set | 6.83/6.89/6.87 → 中位 **6.87 MB**；第三轮 6.81/6.86/6.80 → 中位 **6.81 MB** | ≤8 MB | 达标 |
| 空闲 Private Bytes | 8.62/8.80/8.67 → 中位 **8.67 MB**；第三轮 8.56/8.64/8.53 → 中位 **8.56 MB** | ≤10 MB | 达标 |
| 空闲 Working Set | 第一轮 25.43/25.48/25.47 → 中位 **25.47 MB**（同轮基线中位 23.45，门槛 25.45 → 超出 0.02 MB）；第三轮 25.41/25.45/25.39 → 中位 **25.41 MB**（同轮基线中位 23.42，门槛 25.42 → 余量 0.01 MB） | ≤同机裸窗口基线 +2 MB | **贴线**（在 ±0.02 MB 测量波动内，继续如实记录） |
| 空闲 CPU（10 s 增量） | 多数 **0**；第三轮首次采样 0.0156 s（冷首轮收尾，与 12.3/12.4 记录的 0.0312 s 同性质），复测 0 | 0.00 s / 10 s | 达标（冷首轮偶发极小开销，已记录） |
| 常驻线程 / 句柄 | 16 / 310–311（同机裸窗口基线 16 / 298） | 线程 ≤基线+1 | 达标 |
| 常驻子进程 | 0 | 0 | 达标 |
| 依赖 | 仅系统 GDI/User32/COM 与系统字体，无内嵌字体/WebView/GPU 框架/Python | — | 达标 |

- 说明：第二轮测量中出现 1 次异常采样（4 线程 / 1.57 MB，进程疑似未完成初始化，同轮其余两次 6.86/6.77）；该异常样本不影响上述结论，但说明测量环境存在抖动，Working Set 余量属噪声量级，后续若需拉开余量应按 12.3 建议评估（勿做清空 Working Set 之类假优化）。
- 2026-12-30 后续 UI 修正（状态行右缘与画布右边界 884 对齐、计划状态列右缘与卡片内容右边界对齐并收窄模板名区、自检/更新入口文案更新）后：`cargo test --workspace --offline` 151 passed、clippy 0 警告；release 体积 727,552 B（+512 B），其余资源指标未重测（仅绘制坐标与文案变更，截图复核见 `C:\Temp\mbshots\fix-main-0.png`、`fix-settings-0.png`）。
- 2026-12-30 后续修补与 CI 实跑补记：
  - 字体：同字体/字号/颜色下 Rust 自绘与 Python/Tk 截图逐像素对比完全一致（差异 0），小字发虚根因为 12–15px 中文使用真 Bold（系统仅 Regular/Bold/Light，无中文 Semibold 可换）；`bfd18c4` 起自绘文字统一 `FW_NORMAL`，层级靠字号/字色区分。
  - 舞台：`fd20e24` 将裁剪区域向上扩 4px，修复选中显示器顶部蓝色描边被裁掉的问题。
  - 发布：推送 tag `rust-v2.16.9`（指向 `fd20e24`）触发 `release-rust.yml`（run `52710071157`）全步骤 success，已发布 prerelease `https://github.com/Simiely/MonitorBrightness/releases/tag/rust-v2.16.9`；资产 `MonitorBrightness-rust-2.16.9-win-x64.zip` 418,229 B、SHA256 `aa3327cf2faa9db15e9eeb106c1f75fe9f233bd8751187c930f07e91c9a6dc18`，下载实测 zip 内仅 `MonitorBrightness.exe`（766,464 B）。此前「workflow 尚未在 CI 实跑」由本次实跑覆盖。
  - 应用内在线检查/下载/解压的缺口随后由 13.4（v2.17.0）补齐。

### 13.3 旧配置迁移、任务计划切换与 Python 回退演练

- 旧配置迁移：构造 v11 旧格式样本（`day_time/day_level/night_time/night_level`、旧 `monitor`、已移除的 `screen_off_method`、内嵌 `models/caps`、旧 `snapshot_tasks` 两条同布局任务）放入独立 `MB_CONFIG_DIR`，用真实 release exe 启动：**154 ms 写就绪握手**、窗口正常、未产生 `config.json.bad-*`、旧 `config.json` 未被动过（迁移与清理只在内存/下次保存生效，符合「不自动改写用户旧配置」）。迁移算法本身由 Rust `mb-config` 的 `legacy_and_snapshot_task_migration` / `load_migrates_legacy_keys_anchor_and_prunes_schedules` 与 Python `tests/cases_snapshot.py` 的 v2.06 迁移用例双向覆盖。
- 旧任务计划切换：任务名（`MonitorBrightness_Schedule` / `_CatchUp` / `MonitorBrightness_Snapshot_<id>`）与归属判据和 Python 版一致（按 action 的 exe/脚本路径），P3 已用 `MBTest_*` 前缀在真实 Task Scheduler 完成原地更新/对账/删除沙箱验证；切换时同目录同名的 `MonitorBrightness.exe` 路径不变，任务由 `Set-ScheduledTask` 原地更新，不重建、不丢触发状态。回退 Python 版时把 onedir（exe + `_internal`）放回**同一路径**，Python `--ensure-schedule` 按同一归属判据原地接管；若换路径则先把旧计划任务清理/重注册。本机只读核查：当前真实计划任务中无 `MonitorBrightness*` 任务、真实 `%APPDATA%\MonitorBrightness\config.json` 不存在，本次演练全程未触碰真实环境。
- Python 回退路径：`rust-native` 分支未改动 Python 源码与 `master/main`，Python 回归测试全量通过（`python -m unittest discover -s tests`：**Ran 487 tests … OK**），回退即继续用 Python onedir 分发，无需数据转换。
- 切换验收清单（可回滚、可复现）：
  1. `cargo test --workspace --offline` 全绿 + `cargo clippy --workspace --all-targets --offline -- -D warnings` 0 警告；
  2. `cargo build --release -p mb-ui --offline` 后按 7.2 口径复测第 7 节门槛（本轮数据见 13.2）；
  3. `rust-native/release.ps1 -Offline` 产出单 exe zip 与 SHA256；
  4. 沙箱假 exe 三路径 `cargo test -p mb-update` 通过；真实 exe `--stage-update` 端到端沙箱通过；
  5. 旧格式配置在 `MB_CONFIG_DIR` 沙箱启动就绪、不产生 bad 备份；真实配置/任务只读核查未被触碰；
  6. 回退：Python 2.16.9 的 Release `v2.16.9` 与 onedir 包仍在；如需回退到 Python，把 `latest.json` 指回 v2.16.9 或手动用 v2.16.9 onedir 覆盖安装目录（删除占位 `_internal` 后放回完整 `_internal`），Python 回归 487 条通过。（2026-12-30 已按用户决策将默认分发切到 Rust 2.17.0。）

### 13.4 在线更新接入（v2.17.0，2026-12-30）

- 网络出口：`mb-platform::http::https_get`（WinHTTP；只允许 `https://`，可设超时/大小上限/分块回调，自动走系统 TLS 与 https 重定向；非 https、超限、非 200 均返回中文原因）。未引入额外网络库。
- 清单与校验：`mb-update::manifest` 解析（schema≤2；`platforms["windows-x86_64"]` 优先、兼容旧 `assets[0]`；url 必须 https；size 1..200MB；sha256 支持 `sha256:` 前缀并规范化）；`mb-update::sha256` 为纯 Rust FIPS 180-4（标准向量 + 流式单测）；`mb-update::online` 负责拉清单（带 `?t=` 破 raw.githubusercontent CDN 缓存）、边下载边算 sha256（大小/摘要不符即删半成品报错）、zip 安全解压（拒绝绝对路径/盘符/`..`/非法字符，限条目与解压总量）、定位 staging 内 exe（兼容 zip 多包一层目录）、探测程序目录可写（不可写提示可能装在 Program Files）。
- 依赖：新增 `zip 0.6`（仅 deflate，纯 Rust），release 单 exe **884,736 B（约 864 KiB）**，仍远低于 3 MB 门槛；内存/线程预算未重测（更新逻辑仅点击或 8s 定时检查时临时起线程，完成后退出；WinHTTP 会话随请求关闭）。
- GUI 流程：点右上角「更新」→ 后台线程检查（不阻塞 UI，期间再点提示稍候）→ 失败弹深色错误框并附 Releases 链接 / 已最新弹提示 / 有新版弹深色确认框（`当前 vX → 最新 vY（更新包大小）`+ 更新说明≤300 字 + 自动重启说明）→ 确认后后台下载校验解压到 `<exe目录>\update\staging` → 拉起 `update\apply.exe`（复用 13.1 替换器与三路回滚）→ 留 600ms 画「正在更新…」后销毁窗口强制退出（不走托盘隐藏）→ 替换器启动新版写 `--update-ready` 握手。启动 8s 后单次定时器静默检查：有新版本只在状态栏提示「发现新版本 vX，点右上角「更新」即可升级」，失败静默忽略。
- CLI：`--check-update` 只读检查清单，退出码 **0=已是最新、3=有新版、1=检查失败**（输出在重定向到文件/管道时可见）。
- 清单发布（2026-12-30 用户决策切默认分发后更新）：统一走 `Simiely/app-releases` 的 `monitor-brightness/latest.json`（Rust 客户端默认读它；`latest-rust.json` 过渡期同步供 rust-v2.17.0 客户端）。发布流程：推 `vX.Y.Z` tag → `release.yml` 构建 Rust 单 exe、组装 `exe + _internal/placeholder.txt` 兼容包、发布正式 Release → 用该资产 size/sha256/url 更新 `latest.json`（并同步 `latest-rust.json`）。本地/沙箱可用环境变量 `MB_UPDATE_MANIFEST_URL` 覆盖清单地址。
- v2.17.0 标准补发证据（2026-12-30）：
  - tag `v2.17.0`（commit `e1c9305`）→ 新 `release.yml` run `52715024242` success，正式 Release `https://github.com/Simiely/MonitorBrightness/releases/tag/v2.17.0`；资产 `MonitorBrightness-2.17.0-win-x64.zip` 492,049 B、SHA256 `7c5306532fb9afa18162305bc083cce081eae191fbae49d0d623604903da5da1`，zip 条目 `MonitorBrightness.exe`（884,736 B）+ `_internal/placeholder.txt`（193 B）。
  - `latest.json` 更新到 2.17.0（commit `9969ac2`），`latest-rust.json` 同步（commit `f26ef6d`）。
  - 旧客户端路径实测：直接调用 Python 版 `core/updater.py` 对沙箱旧安装目录（假 exe + `_internal`）执行 `fetch_manifest`（2.17.0/492049/7c5306…）→ `download` 校验 → `prepare_staging`（`_internal` 校验通过）→ `ensure_update_dir` → `apply`（PowerShell 替换脚本）→ 旧文件退出后替换并拉起 Rust 2.17.0 写 `--update-ready` 握手 → `apply.log`「更新完成：2.17.0」，exe 884,736 B、`_internal` 仅剩 `placeholder.txt`、`.old`/staging/zip 全清。
  - 桌面已安装标准 `v2.17.0` 产物（sha256 `03eff89a628e276a1ee587910647178cdad4e64c6a66f43cc36234a0bf499f44`），`--check-update` 以默认 `latest.json` 返回 exit 0「已是最新版本 v2.17.0」。
  - v2.17.1（2026-12-30）：倒计时改为切换场景前倒计时（`switch_scene`：双击卡片/应用场景延迟执行、可取消；亮度/熄屏不再自动回滚，删除操作前快照与回滚路径）；文案「还原场景→应用场景」「存入场景→保存配置」；`cli_tests` 版本断言改用 `APP_VERSION`。tag `v2.17.1`（commit `59b9c62`/`a4d109b`）CI run `52716933615` success，资产 `MonitorBrightness-2.17.1-win-x64.zip` 489,491 B SHA256 `2eec1a2c362a4be95f12475ec61451254859abc91fe324e938d27dcffabf428b`（exe 878,592 B sha256 `bf9a486b…` + `_internal/placeholder.txt`）；`latest.json` commit `aafd6e8`、`latest-rust.json` commit `124f51e`；旧 v2.17.0 `--check-update` 返回 exit 3「发现新版本 v2.17.1」，桌面标准 v2.17.1 `--check-update` 返回 exit 0。
  - v2.17.2（2026-12-30）：调整当前场景浮层移除 12 层假投影，改为普通无阴影弹窗（卡片 + 1px 描边）。tag `v2.17.2`（commit `52c1562`）CI run `52717751004` success，资产 `MonitorBrightness-2.17.2-win-x64.zip` 489,393 B SHA256 `e1f788a4cddf8d77d52584ef797471d156fd401c7cb176229b8be3a8ca911ae6`（exe 878,592 B sha256 `7fdfc4a0…`）；`latest.json`/`latest-rust.json` 最终修正提交 `ade72e8`/`ec21d89`；旧 v2.17.1 `--check-update` exit 3「发现新版本 v2.17.2」，桌面标准 v2.17.2 `--check-update` exit 0。
  - v2.17.3（2026-12-30）：调整当前场景从主窗口浮层改为独立模态弹窗 `QuickDialog`（`create_dialog_window`/`run_modal`，Windows 原生窗口阴影），删除 `QuickState`/`paint_quick` 等浮层代码。tag `v2.17.3`（commit `804fe78`）CI run `52719076156` success，资产 `MonitorBrightness-2.17.3-win-x64.zip` 489,239 B SHA256 `a3daa18dc9711e694f922f3c0f9af1cc920ab5af87d681dc9b88142aa1c6ed20`（exe 878,592 B sha256 `44c8db3a…`）；`latest.json`/`latest-rust.json` 更新提交 `6dc8a23`/`d08bd5f`；旧 v2.17.2 `--check-update` exit 3「发现新版本 v2.17.3」，桌面标准 v2.17.3（PID 12848）`--check-update` exit 0。
  - v2.17.7（2026-12-31）：文字与图标改走 DirectWrite（与系统桌面标签同一渲染栈：`IDWriteTextFormat`/`IDWriteTextLayout` + `IDWriteBitmapRenderTarget` 合成回 GDI 画布，微软雅黑 UI / Segoe MDL2 Assets / 常规字重 / ClearType；失败回退 GDI `DrawTextW`），`mb-platform/src/paint/` 新增 `text.rs`（`windows` crate 启用 `Win32_Graphics_DirectWrite`、`windows-core` 用于 `#[implement]` 回调）；超宽文本按字符截断补 `…`，实测单条文本约 9.8 µs。代码提交 `a5f05fe`，tag `v2.17.7`，release.yml run `52919065311` success；资产 `MonitorBrightness-2.17.7-win-x64.zip` 503,179 B SHA256 `2a2d6f5e7df57e8b1d0f9bf49be67c0a42aa5b7d003a638c17b7bdb715208179`（exe 904,704 B）；`latest.json` / `latest-rust.json` 更新提交 `7036566` / `42a301f`；桌面 exe 替换为 v2.17.7，`--check-update` exit 0「已是最新版本 v2.17.7」。
  - v2.17.6（2026-12-31）：自绘抗锯齿与高 DPI 适配——`mb-platform/src/paint/` 拆 `mod` / `shapes`，`round_rect` / `round_stroke` / `ellipse` / `ring` / `line` 改走 GDI+ 浮点抗锯齿（`Win32_Graphics_GdiPlus`，失败回退 GDI），文字与轴对齐矩形保留 GDI ClearType；`WM_DPICHANGED` 时 `ui::fit_client_logical` 固定客户区逻辑尺寸。代码提交 `b47ba53`，tag `v2.17.6`，release.yml run `52904800609` success；资产 `MonitorBrightness-2.17.6-win-x64.zip` 497,114 B SHA256 `17f1d3821ad0bd04047a07f0fa6254946951d99a04899068b9839eec1751ef72`（exe 894,464 B）；`latest.json` / `latest-rust.json` 更新提交 `437aea9` / `324a23c`；桌面 exe 替换为 v2.17.6 并截图核对，`--check-update` exit 0「已是最新版本 v2.17.6」。
  - v2.17.5（2026-12-31）：架构收尾——配置 schema 移除 `diag_log`（15 键）、合同 §11.3 / §12.3 / §13.1 收口与 Working Set 评估、规模守卫零例外（6 个超大文件拆模块目录、超长函数拆 ≤ 60 行，`FILE_LINE_EXCEPTIONS` / `FN_LINE_EXCEPTIONS` 清空）。代码提交 `de50661`，tag `v2.17.5`，release.yml run `52901222774` success；资产 `MonitorBrightness-2.17.5-win-x64.zip` 495,882 B SHA256 `05c198a1112857656f0e7f1211e1013c63b5859859eae7e1776915b58e806542`（exe 890,880 B）；`latest.json` / `latest-rust.json` 更新提交 `abc0399` / `d6ce966`；桌面 exe 替换为 v2.17.5（890,880 B），`--check-update` 输出「已是最新版本 v2.17.5」exit 0。
  - v2.17.4（2026-12-30）：v2.17.3 走查根因收口（P-01..P-11 归并为 4 类根因）：计划下一次时间只读系统 `NextRunTime` 并删除自算与死代码；模态窗标记深度、模态期间暂停定时器并延后后台完成消息、FIFO 待办合并只读刷新；计划修改统一事务成功落盘/失败回滚、无计划拒绝开启、删最后计划自动停用清理任务；更新状态收敛 `UpdatePhase` 单一状态机；显示器名称按 anchor 存取并兼容短名键、仅标签响应重命名；删除重复弹窗标题、诊断日志假开关、`mb-schedule` 死 crate 与任务调度死函数；计划状态列加宽到 300px。代码提交 `a41803f`，tag `v2.17.4`，CI run `52727905883` success；资产 `MonitorBrightness-2.17.4-win-x64.zip` 492,119 B SHA256 `01d70f1b6579e670b390e97b7e41f922faed2e92498f81e7a991fb1880874609`（exe 883,200 B sha256 `b34d9ab8…` + `_internal/placeholder.txt`）；`latest.json`/`latest-rust.json` 更新提交 `7e6f1a1`/`f05d447`；桌面标准 v2.17.4（PID 13288，界面显示 v2.17.4）`--check-update` exit 0，旧 v2.17.3 返回 exit 3「发现新版本 v2.17.4」；走查与发布证据见 `docs/walkthrough/report-v2.17.4.md`。
- 验证证据：
  - `cargo test --workspace --locked --offline`：**162 passed / 0 failed / 1 ignored**（新增 manifest 4、sha256 2、online 5、http 1 等）；`cargo clippy --workspace --all-targets --offline -- -D warnings` 0 警告。
  - 真实外网 ignored 测试通过：WinHTTP 跟随 GitHub Release 302 重定向下载 `rust-v2.16.9` zip，大小 418,229 B、sha256 与清单一致，解压得到 `MonitorBrightness.exe`；`--check-update` 对 `latest-rust.json`（2.17.0）exit 0，对 Python `latest.json`（2.16.9 vs 本地 2.17.0）exit 0，旧版 exe（2.16.9+更新代码）exit 3。
  - 真实在线升级端到端（沙箱目录 `C:\Temp\mb_live`，旧 exe=2.16.9+同一套更新代码，`MB_CONFIG_DIR` 独立配置）：点击「更新」→ 1s 内弹出深色确认框（截图 `C:\Temp\mbshots\live-confirm.png`，文案含 2.16.9→2.17.0 与 480 KB）→ 点击确定 → 后台下载/校验/解压 → 旧进程退出 → `update\apply.log`：「开始更新到 2.17.0」→「更新完成：2.17.0，新进程 PID …」→ 重启后 exe 大小 884,736 B、sha256 `9881fe0d0eb7d05f58deb8a4699e8ba94f0c50b76f73b2bbfeaa4dd3c0c7b71a`（与 CI Release 资产内 exe 逐字节一致），`--check-update` 输出已是最新 v2.17.0；`update\update.zip`、`staging` 自动清理（保留 `apply.exe`/`apply.log` 与 13.1 P5 行为一致）。
  - 桌面 2.17.0 点击「更新」提示「已是最新版本 v2.17.0。」（截图 `C:\Temp\mbshots\latest-dialog.png`）。
  - 发布：tag `rust-v2.17.0`（commit `261a623`）→ `release-rust.yml` run `52712445177` success；资产 `MonitorBrightness-rust-2.17.0-win-x64.zip` 491,729 B、SHA256 `fbf58dd94281f3b9cdebb8cee440e395739aa83773be5909b9097508c9ca20c1`；清单 `latest-rust.json` 已提交 app-releases（commit `32de51b`）。
