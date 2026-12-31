# DEVELOPMENT.md · 开发文档

> 给开发者（自己）看的：**Rust 工作区架构总览 + 守卫 + 数据流**。细节在 `docs/`，本文只做门面。
> 现行实现只有 Rust（`rust-native/`）；Python 版已退场，回退点为 tag `v2.16.9`。

## 项目概览

MonitorBrightness 是一个 Windows 桌面小工具，用于**外接显示器亮度的手动 / 定时调节**。

- 通过 **DDC/CI** 直接向显示器下发亮度指令（VCP `0x10`），属**硬件级背光调节**，非软件滤镜。
- 定时**不依赖常驻进程**：程序把「时间 + 星期 + 场景」写入 **Windows 任务计划程序**，由系统到点调用 exe 的无界面入口执行。
- 单一可执行文件 `MonitorBrightness.exe`（原生 Win32 界面，无 Python / WebView / GPU 框架，体积硬门槛 ≤ 3 MB）。
- 抓取当前显示器布局存为**场景**，场景可被多个计划复用；熄 / 亮屏只走 **CCD 拓扑**（断开 / 按当前拓扑声明式接回）。

## 架构总览

```
MonitorBrightness.exe = mb-ui（bin）
├─ cli.rs        CLI 唯一事实源：dispatch(args) -> Exit(i32) / Gui / Unknown(arg)（未知参数 exit 2）
└─ app/          主窗口（mod·core·actions·update·paint·paint_dock·input）+ dialogs/ 模态弹窗 + ops.rs 后台工作线程
     │  业务能力
     ├─ mb-service   场景抓取/执行、显示器汇总/锚点、Win32Hardware（实现 Hardware trait）
     ├─ mb-config    config.json 的 schema / 迁移 / 原子读写、cache.json
     ├─ mb-update    更新清单、下载校验、SHA-256、就绪握手、替换器（mb-apply）
     ├─ mb-platform  ★ 唯一 unsafe 边界：DDC/CI、CCD 拓扑、显示模式、任务计划 COM、
     │               Win32 窗口/控件/托盘、GDI 绘制、WinHTTP、自启动、单实例、几何
     └─ mb-domain    纯逻辑：数据模型、时间解析、档位判定、场景布局、OpResult
```

依赖只准向下，由 [`rust-native/crates/mb-ui/tests/architecture.rs`](rust-native/crates/mb-ui/tests/architecture.rs) 机器守卫。

## 工作区与分层

| crate | 位置 | 职责 | 依赖 |
|---|---|---|---|
| `mb-domain` | `rust-native/crates/mb-domain` | 纯数据模型与纯逻辑：`model.rs`（`APP_VERSION`、场景 / 计划 / 预设 / 档位）、`timeutil.rs`（`parse_hhmm`、`normalize_days`、星期匹配）、`slots.rs`（档位判定）、`snapshot.rs`（布局位置 / 模板查找）、`result.rs`（`OpResult`） | 仅 `serde` |
| `mb-platform` | `rust-native/crates/mb-platform` | **唯一 `unsafe` 边界**：`ddc.rs`（dxva2 DDC/CI）、`ccd/`（mod + snapshot：CCD 查询与快照编解码）/ `topology/`（mod + plan / off / on：CCD 规划 / 断开 / 接回）、`display_mode.rs`（分辨率 / 刷新率）、`geometry.rs`、`task_scheduler/`（mod + com / client / xml：任务计划 COM 注册 / 回收 / 对账 / 归属校验）、`autostart.rs`、`single_instance.rs`（互斥 + 托盘）、`ui/`（mod + window / controls：窗口 / 消息 / 控件）、`paint/`（mod + shapes + text：GDI+ 抗锯齿圆角/椭圆/圆环/直线，DirectWrite 文字/图标，轴对齐矩形走 GDI）、`http.rs`（WinHTTP）、`filelock.rs`、`process.rs`、`power.rs`、`winfollow.rs` | `mb-domain` |
| `mb-config` | `rust-native/crates/mb-config` | `schema.rs`（15 个设置键与规整）、`migrate.rs`（旧配置 / 锚点 / 计划迁移）、`store.rs`（`config.json` 原子写、`cache.json`、坏配置备份、目录选择） | `mb-domain`、`mb-platform` |
| `mb-service` | `rust-native/crates/mb-service` | `lib.rs`（`Hardware` trait、`resolve_targets`）、`win32.rs`（Win32 硬件适配）、`monitors.rs`（显示器行 / 锚点 / 主屏交接候选）、`snapshot.rs`（场景抓取 / 执行编排） | `mb-domain`、`mb-config`、`mb-platform` |
| `mb-update` | `rust-native/crates/mb-update` | `manifest.rs`（清单解析 / 版本比较）、`online.rs`（拉清单 / 下载 / staging 解压）、`sha256.rs`、`ready.rs`（就绪握手）、`apply.rs` + `bin/mb_apply.rs`（替换器） | `mb-platform` |
| `mb-ui` | `rust-native/crates/mb-ui` | `cli.rs`（CLI 分派 / `USAGE`）、`app/`（mod / core / actions / update / paint / paint_dock / input：主窗口 / 事件 / 计时器 / 场景台）、`dialogs/`（mod / settings / schedule / heir / rename / quick：设置 / 场景 / 计划 / 主屏交接 / 说明等模态弹窗）、`ops.rs`（后台工作线程与 `Op`）、`present.rs`（纯展示文案）、`kit.rs` / `menu.rs` / `msgbox.rs` / `theme.rs` | 其余全部 |
| `spike-win32` | `rust-native/crates/spike-win32` | 早期探针 / 实验 crate，不参与分发 | `windows` |

## 架构守卫（`mb-ui/tests/architecture.rs`，5 项）

1. **`unsafe` 与依赖方向**：`mb-domain/mb-config/mb-service/mb-update/mb-ui` 必须 `#![forbid(unsafe_code)]`、不得直接依赖 `windows`、禁止反向依赖；`mb-service` 必须经 `mb-platform`；`mb-platform` 只额外允许依赖 `mb-domain`。
2. **未使用 `pub` 扫描**：`crates/*/src` 里声明的 `pub` 项若在整个 `src` 语料中没有其它引用即失败（lib 的 pub 不会被 `dead_code` 提醒）。
3. **规模守门（只减不增）**：文件 ≤ 700 行、函数 ≤ 60 行；例外表 `FILE_LINE_EXCEPTIONS` / `FN_LINE_EXCEPTIONS` 已清零（均为空），任何新增超标直接失败，只能拆分。
4. **文档 CLI 子集**：`README.md`、`AGENTS.md`、`DEVELOPMENT.md`、`docs/架构.md`、`docs/index.md` 里出现的命令行参数（`--<name>` 形式）必须 ⊆ `mb-ui/src/cli.rs` 生产代码的支持集（构建 / 测试工具参数如 `--release`、`--locked`、`--offline`、`--root` 等在白名单 `TOOL_FLAGS` 中）。
5. **合同一一对应**：`docs/Rust原生重构合同.md` §1.1 参数清单与 `cli.rs` 支持集双向一致。

## 数据流

1. **手动亮度**：舞台点选 / 拖选 → UI 派发 `ops::Op::SetLevel` → 工作线程经 `mb_service` / `Win32Hardware` 写 DDC VCP `0x10` → `PostMessage` 回 UI 刷新状态；滑块只在松手时下发。界面刷新统一由 `mb_service::monitors::snapshot` 一次采集（1 次 DDC 枚举 + 1 次 CCD 探查 + 1 次亮度读取，共享给显示器行 / 实时亮灭 / 亮灭结论）。
2. **整组熄 / 亮**：UI / 托盘 / 计划 → `mb_platform::topology` 规划断开或声明式接回 → 提交 CCD → 有界回读 ACTIVE → 写亮度；读不到就如实报错。
3. **场景抓取 / 执行**：`mb_service::snapshot`（`capture` 读当前 CCD / DDC / 显示模式生成场景；`apply_template` 按场景设置拓扑、显示模式与亮度，任一失败记入错误列表）。
4. **定时到点**：任务计划程序触发 `MonitorBrightness.exe --apply-snapshot-schedule <计划id>` → `cli::dispatch` → 读配置与场景 → `snapshot::apply_template`；无 id 时按当前时间与星期匹配。
5. **在线更新**：`--check-update` 只读比对 `latest.json`；GUI「更新」下载 → 校验大小 / SHA-256 → 解压 staging → `--stage-update` 自复制为 `update\apply.exe` 并退出 → 替换器 `--apply-update` 旧 exe 改名备份、新 exe 就位、以 `--update-ready <握手文件>` 拉起新版 → ready / 进程退出 / 超时三路判定 → 失败按反序回滚。

## 持久化

| 文件 | 位置 | 内容 |
|---|---|---|
| `config.json` | exe 同目录；不可写回退 `%APPDATA%\MonitorBrightness`（`MB_CONFIG_DIR` 可覆盖） | 15 个设置键（`monitors`、`monitor_ids`、`presets`、`slots`、`snapshot_templates`、`snapshot_schedules`、`restore_seconds`、`enabled`、`catch_up_on_logon`、`tray_enabled`、`monitor_anchors`、`monitor_positions`、`window_follow`、`keep_awake`、`monitor_names`）+ `version`（当前 12）；原子写，坏配置备份为 `config.json.bad-<时间戳>.json` |
| `cache.json` | 与 `config.json` 同目录 | 运行期可重建缓存：`models`（型号）+ `caps`（能力串） |
| `update\apply.log` | exe 同目录 | 替换器运行记录（成功 / 回滚原因） |
| `update\staging\`、`update\apply.exe`、`update\update-ready.flag` | exe 同目录 | 更新过程中的暂存、替换器副本与就绪握手文件 |

**不持久化屏幕亮灭状态**：当前状态一律现读 CCD / DDC，读不到如实报错。Rust 版没有 Python 时代的 `events.log` / `diag.log` / `error.log`。

## 构建、测试与发版

```powershell
cd rust-native
cargo test --workspace --locked --offline
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo build --release -p mb-ui --locked --offline
powershell -ExecutionPolicy Bypass -File .\release.ps1 -Offline
```

- 本地打包 `release.ps1`：测试 → clippy → release 构建 → 校验 exe ≤ 3 MB → 输出 `dist-rust/MonitorBrightness-rust-<版本>-win-x64.zip`（根目录只有 exe）。
- 正式发布：推 `vX.Y.Z` tag 触发 `.github/workflows/release.yml`（校验 tag 与 `APP_VERSION` 一致 → 测试 / clippy → 构建与 3 MB 校验 → 组装兼容 zip：`MonitorBrightness.exe` + `_internal/placeholder.txt` → 发布不可变 Release，同版本已存在直接失败）。
- 仓库校验：`.github/workflows/repo-check.yml` 两个 job —— `invariants`（`tools/repo-kit/check_repo.py --root .` + `tools/update-repo-kit.ps1 -Check`）与 `rust / windows`（`cargo test --workspace --locked` + `cargo clippy --workspace --all-targets --locked -- -D warnings`）。
- 测试分布：`crates/*/tests/*.rs`（配置、领域、DDC 解析、显示模式、拓扑、任务计划、服务、架构、更新替换流程）+ 各 `src` 内 `#[cfg(test)]` 单测；需外网的用例（`online.rs`）标 `#[ignore]`。
- 任务计划相关测试使用临时 / sandbox 任务名前缀与临时目录，不碰真实用户计划和真实显示器。

## 三条不能破的约束

1. **业务 crate 不写 `unsafe`，不直接依赖 `windows`** —— 系统能力只加在 `mb-platform`。
2. **程序不维护自身状态** —— 不缓存 / 不落盘屏幕亮灭；计划任务的「下一次时间」只信系统返回值。
3. **不用真机屏幕做破坏性测试** —— 熄灭 / 改亮度类验证走单测与桩，真实参数只在用户确认后手动执行。

变更记录见 [CHANGELOG.md](CHANGELOG.md)，完整分层与健康度见 [docs/架构.md](docs/架构.md)。
