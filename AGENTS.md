# AGENTS.md · 项目规则

> 📌 **文档基线**：2026-12-31（v2.17.7，Rust 主线；最新 commit `b47ba53`）：main 只保留 Rust 原生实现（`rust-native/`），Python 版退场（回退点 tag `v2.16.9`）；CLI 以 `rust-native/crates/mb-ui/src/cli.rs` 为唯一事实源；死代码清理与架构守卫（`rust-native/crates/mb-ui/tests/architecture.rs`）落地；规模守卫零例外（源文件 ≤ 700 行、函数 ≤ 60 行）。**更早的逐版基线见 CHANGELOG，不再在此累积**（**155 passed + 1 ignored = 156 tests OK**）。
> **更新文档/代码后，请更新此行**（日期 + 新 commit hash），并在 CHANGELOG 追加版本
> 🧠 经验总结：[`docs/经验总结-2026-12-30.md`](docs/经验总结-2026-12-30.md)（Rust v2.17.4 走查根因收口 / 模态异步生命周期 / 系统时间权威 / 事务回滚 / 不可变发版）
> 🏗 现行结构：[`docs/架构.md`](docs/架构.md)（文首标了核对版本）；文档总索引见 [`docs/index.md`](docs/index.md)。旧 Python 版源码与文档已从 main 移除，随 tag `v2.16.9` 冻结。

## 最高优先级硬约束（高于其它一切规则）

**只修被复现的 bug、只做用户明确要求的改动。**

- 任何**默认值、操作流程、交互顺序**的变更，必须先向用户说明并得到同意，才能写代码。
- 不允许把「理论上的风险」当成 bug 顺手修掉。没有用户可复现现象的问题，只能记录，不能改。
- 改动前先问两句：「这是被用户报告过的 bug 吗？」「这是用户点名要的吗？」两者都不是 → 不动。
- 用户已验收的路径（尤其是熄灭/唤醒）是**基线**，不是“待优化代码”。要改先说服用户，不许先改后解释。
- **反例（v1.9.0）**：未经要求改变已验收的熄灭/唤醒行为，直接改操作流程——v1.9.3 全部回滚。**这就是“没有 bug 却改操作逻辑”的代价。**

## 架构红线（v2.01.0 用户纠偏）

**程序只读取当前状态、调整当前状态；不维护任何自己的状态。**

- 拓扑（CCD）与系统是**唯一事实源**，每次需要结论就现场读，不缓存、不落盘、不记账。
- 判断一个字段该不该存在，先问：它存的是“系统当前事实”还是“我上次做了什么”？后者一律不能用来回答“现在是什么”。
- 读不到就如实说 `unknown` / 不可读。给假结论比说不知道更糟。
- 定时任务 = 到点执行一次动作，**不是**维持一个状态机，因此也不需要跨进程协调运行态。
- 亮灭只走 CCD 拓扑（断开 / 按当前拓扑声明式接回），不写面板电源命令；**不持久化屏幕亮灭状态**。
- 计划任务经 Windows Task Scheduler COM 管理（`mb-platform::task_scheduler`），不用 PowerShell / `schtasks.exe` 子进程。
- 细节见 [`docs/架构.md`](docs/架构.md) 与 [`docs/经验总结-2026-12-30.md`](docs/经验总结-2026-12-30.md)。

## 技术栈

- **Rust stable**（edition 2021），工作区在 `rust-native/`：`mb-domain`（纯逻辑）→ `mb-platform`（**唯一 `unsafe` 边界**）→ `mb-config` / `mb-service` / `mb-update` → `mb-ui`（单 exe：CLI + 原生 Win32 界面）；`spike-win32` 仅实验、不参与分发
- GUI：原生 **Win32 + 自绘**（`mb-platform::ui` / `paint`：形状走 GDI+ 浮点抗锯齿，文字与图标走 DirectWrite 经 `IDWriteBitmapRenderTarget` 合成——与系统桌面标签同一渲染栈，轴对齐矩形走 GDI；`mb-ui` 负责布局与交互），无 Python / WebView / GPU 框架
- 显示器控制：`dxva2` **DDC/CI**（VCP `0x10` 亮度）、**CCD 拓扑**（`QDC_ALL_PATHS` + `SDC_*` 断开 / 接回）、`ChangeDisplaySettingsEx` 分辨率 / 刷新率
- 定时：**Windows 任务计划程序 COM**（`ITaskService` 等），任务名 `MonitorBrightness_Snapshot_<计划id>`，另有 `MonitorBrightness_SelfCheck` 自检任务；归属签名校验防止误删别的安装或别家任务
- 更新：WinHTTP 拉 `Simiely/app-releases` 的 `latest.json` → 纯 Rust SHA-256 校验 → zip 安全解压 staging → 自复制替换器 `update\apply.exe`（`--stage-update` / `--apply-update` / `--update-ready`）→ 失败回滚
- 打包：`cargo build --release -p mb-ui`（`opt-level="z"` + LTO + strip + `panic="abort"`）；`release.ps1` 本地出 `dist-rust/` zip；CI `.github/workflows/release.yml` 出兼容 zip（exe + `_internal/placeholder.txt`）；**单 exe ≤ 3 MB 硬门槛**
- 仓库校验：`tools/repo-kit/check_repo.py`（link-only profile）+ `.github/workflows/repo-check.yml`（`invariants` + `rust / windows` 两个 job）

## 关键坑（先看这几条）

- **`unsafe` 只能在 `mb-platform`**：业务 crate 一律 `#![forbid(unsafe_code)]`，且不得直接依赖 `windows`（要系统能力就加到 `mb-platform`）。由 `architecture.rs` 守卫。
- **CLI 只有一处入口**：所有参数分派在 `rust-native/crates/mb-ui/src/cli.rs::dispatch`；文档里出现的参数必须 ⊆ 支持集（守卫检查），**未知参数打印用法并退出码 2**，不要回退成 GUI；`cli.rs` 以外不要偷偷解析参数。
- **新增 `pub` 必须有引用**：lib crate 里没人用的 `pub` 项不会被 `dead_code` 提醒，守卫扫描 `crates/*/src`；私有死代码由 `clippy -D warnings` 拦。
- **规模只减不增**：源文件 ≤ 700 行、函数 ≤ 60 行；例外表 `FILE_LINE_EXCEPTIONS` / `FN_LINE_EXCEPTIONS` 已清零（均为空），任何新增超标直接失败，**只能拆分，不许加例外**。
- **🔴 不要用真机屏幕做「熄灭」类破坏性测试，也不要拿真参数试跑**：`--apply-snapshot-schedule` 会真的切换场景 / 改亮度。验证用单测（临时目录 / sandbox 任务名前缀 / 桩硬件）；CLI 无副作用验证只用 `--check-update`（只读）或未知参数（退出码 2）。
- **计划任务归属**：注册 / 回收快照任务前必须通过归属签名判断，不能删别的安装或别家的同名任务；自检只对账自己的任务（`MonitorBrightness_Snapshot_*` 与 `MonitorBrightness_SelfCheck`）。
- **模态与异步生命周期**：模态窗打开期间主窗口暂停定时器、延后处理后台完成消息（`is_modal_active`）；工作线程只把结果 `PostMessage` 回 UI 线程，不直接碰窗口状态。
- **系统时间是权威**：计划的下一次时间只读任务计划程序返回的 `NextRunTime`，不要按星期 / 钟点自行推算。

## 约定

- UI 文案、代码注释、文档统一用**中文**
- 业务 crate `#![forbid(unsafe_code)]`；系统调用全部收口在 `mb-platform`
- 公开仓库红线：禁止提交 token / 密码 / API Key / 本地绝对路径 / 个人信息
- 改文档 / 代码后更新本文件顶部基线行（日期 + 新 commit hash），并在 [`CHANGELOG.md`](CHANGELOG.md) 追加条目
- 单 exe 体积硬门槛 3 MB（`release.ps1` 与 CI 都校验）

## 常用命令

```powershell
cd rust-native
cargo test --workspace --locked --offline
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo build --release -p mb-ui --locked --offline     # 产物 target/release/MonitorBrightness.exe
powershell -ExecutionPolicy Bypass -File .\release.ps1 -Offline   # 产物 dist-rust/MonitorBrightness-rust-<版本>-win-x64.zip
```

```powershell
# 根目录：仓库文档 / 链接校验（需 Python 3.12 + PyYAML、markdown-it-py、jsonschema）
py -3.12 tools/repo-kit/check_repo.py --root .
pwsh tools/update-repo-kit.ps1 -Check
```

CLI 支持面（以 `rust-native/crates/mb-ui/src/cli.rs` 为准）：

| 参数 | 作用 |
|---|---|
| `--apply-snapshot-schedule [id]` | 按 id 或当前时间执行快照计划（任务计划程序到点调用） |
| `--ensure-snapshot-schedule` | 按当前配置 / 当前 exe 补齐或回收本安装的快照任务 |
| `--check-update` | 只读检查更新（0=最新 / 3=有新版 / 1=失败） |
| `--minimized` | 启动界面并初始最小化（唯一可与空参数一样进 GUI 的标志） |
| `--stage-update <目录> <版本>` | 内部：把暂存目录的新 exe 交给替换器 |
| `--apply-update ...` | 内部：替换器执行替换 |
| `--update-ready <握手文件>` | 内部：更新后写就绪握手 |

验证 CLI 无副作用的方式：未知参数应打印用法到 stderr 并以退出码 `2` 结束。

## 边界

本仓库采用 repo-kit 的 `link-only` profile：机器层只查**本地链接、锚点与入口**，
不要求 frontmatter（`schema/taxonomy.json` 已把 `**/*.md` 全部豁免）。
内容真源由本仓库自己的文档管线保证，**语义正确性靠人审**——
`REPO CHECK: PASS` 只能证明“结构整齐、链接可达”，不能证明文档说的是真的。

## 详细规则（按需）

- [`docs/index.md`](docs/index.md)：文档总索引（四件套 + 现行文档 + 历史归档说明）
- [`docs/架构.md`](docs/架构.md)：现行分层、模块职责、五条数据流、持久化与健康度
- [`docs/Rust原生重构合同.md`](docs/Rust原生重构合同.md)：Rust 版行为基线、命令行合同与退出码
- [`docs/经验总结-2026-12-30.md`](docs/经验总结-2026-12-30.md)：可复用经验（走查根因归并 / 模态 / 时间权威 / 事务回滚 / 发版）
- [`docs/walkthrough/report-v2.17.4.md`](docs/walkthrough/report-v2.17.4.md)：v2.17.4 走查与根因收口报告
- 旧 Python 版（v2.16.9 及更早）的源码、测试与文档：GitHub 上的 `v2.16.9` tag
