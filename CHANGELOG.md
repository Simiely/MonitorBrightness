# CHANGELOG

本文件记录项目所有值得注意的变更。
格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

## [Unreleased]

### 2026-12-31 · v2.17.7：文字与图标改走 DirectWrite（对齐系统桌面标签渲染栈）

- **问题**：`v2.17.6` 形状已抗锯齿，但文字仍是 GDI `DrawTextW` + ClearType（GDI 光栅器 hinting），与系统桌面标签使用的 DirectWrite 渲染栈不同，小字号观感偏硬、边缘发毛。
- **做法**：新增 `mb-platform/src/paint/text.rs`：`text_in` / `text` / `text_wrap` / `text_width` / `icon` 改走 DirectWrite（`Win32_Graphics_DirectWrite` + `IDWriteTextFormat`/`IDWriteTextLayout`，微软雅黑 UI / Segoe MDL2 Assets、常规字重、ClearType），通过 `IDWriteBitmapRenderTarget` 把文字区域（先拷入画布背景保证 ClearType 混合正确）绘制后 `BitBlt` 回画布；`windows-core` 直接依赖用于 `#[implement(IDWriteTextRenderer)]` 回调；DirectWrite 不可用时自动回退原 GDI `DrawTextW` 实现。字形尺寸按物理像素 `px * dpi / 96` 传入（与 GDI `lfHeight` 1:1，实测宽度差异 ≤ 2%）；超宽文本按字符二分截断并补 `…`（对齐 GDI `DT_END_ELLIPSIS` 语义）。
- **性能**：`IDWriteBitmapRenderTarget` 单条文本（含排版 + 2 次 `BitBlt`）约 9.8 µs；`text_width` 排版+度量约 1.8 µs（对比 D2D `ID2D1DCRenderTarget` 每次 `EndDraw` 刷新全画布 6–14 ms 不可用，故不用 D2D）。
- **发版**：代码提交 `a5f05fe` + tag `v2.17.7` → release.yml run `52919065311` success；资产 `MonitorBrightness-2.17.7-win-x64.zip` 503,179 B SHA256 `2a2d6f5e7df57e8b1d0f9bf49be67c0a42aa5b7d003a638c17b7bdb715208179`（内含 exe 904,704 B）；`Simiely/app-releases` 的 `monitor-brightness/latest.json` / `latest-rust.json` 已更新（提交 `7036566` / `42a301f`）；桌面 `MonitorBrightness.exe` 替换为 v2.17.7，`--check-update` → exit 0「已是最新版本 v2.17.7」。
- **验证**：`cargo test --workspace --locked --offline` 155 passed / 0 failed / 1 ignored；`clippy -D warnings` 0；`architecture` 5 passed（零例外）；桌面截图核对主窗口 / 设置 / 使用说明换行 / 调整当前场景 / 新建定时恢复，省略号与多行换行正常。

### 2026-12-31 · v2.17.6：自绘抗锯齿与高 DPI 适配（GDI+ 形状绘制）

- **问题**：自绘全部走 GDI 几何图元（`RoundRect` / `Ellipse`），GDI 不做抗锯齿，96 DPI 下圆角、椭圆、开关滑块与选中描边就已有毛刺；`Canvas::s()` 对坐标/半径/线宽取整，125% / 150% 等高 DPI 下粗细不均；`round_rect` 填充附带 1 物理像素未缩放画笔。
- **做法**：新增 `mb-platform/src/paint/shapes.rs`（`paint.rs` 拆为 `paint/{mod,shapes}.rs`）：`round_rect` / `round_stroke` / `ellipse` / `ring` / `line` 改走 GDI+ 浮点抗锯齿（`SmoothingModeAntiAlias` + `PixelOffsetModeHighQuality`，`windows` crate 启用 `Win32_Graphics_GdiPlus`，进程级 `GdiplusStartup` 一次，失败自动回退原 GDI 实现）；坐标/半径/线宽按 `dpi/96` 浮点缩放不取整，描边路径内缩线宽一半保持外缘几何一致；轴对齐 `rect` / 文字 / 图标仍走 GDI（ClearType 清晰度不变）；GDI+ 遵循 HDC 裁剪区，侧栏滚动与舞台裁剪无需改动。
- **高 DPI 兜底**：`ui::fit_client_logical(hwnd, w, h)` 在 `WM_DPICHANGED` 时按新 DPI 把客户区固定为逻辑尺寸（主窗口 + 设置 / 计划 / 调整场景 / 重命名 / 消息框），避免跨显示器拖动时因标题栏高度变化导致客户区逻辑尺寸差 1–2 像素裁边。
- **发版**：代码提交 `b47ba53` + tag `v2.17.6` → release.yml run `52904800609` success；资产 `MonitorBrightness-2.17.6-win-x64.zip` 497,114 B SHA256 `17f1d3821ad0bd04047a07f0fa6254946951d99a04899068b9839eec1751ef72`（内含 exe 894,464 B）；`Simiely/app-releases` 的 `monitor-brightness/latest.json` / `latest-rust.json` 已更新（提交 `437aea9` / `324a23c`）；桌面 `MonitorBrightness.exe` 替换为 v2.17.6 并截图核对（96 DPI 下圆角/椭圆/开关平滑，设置弹窗显示 v2.17.6），`--check-update` → exit 0「已是最新版本 v2.17.6」。
- **验证**：离屏原型实测 GDI+ 抗锯齿对比 GDI（圆角/椭圆平滑、文字保持 ClearType、HDC 裁剪生效），60 形状整屏约 0.46–0.50 ms/次重绘（每次新建 Graphics 约 2.4–2.7 µs）；`cargo test --workspace --locked --offline` 155 passed / 0 failed / 1 ignored；`clippy -D warnings` 0；`architecture` 5 passed（零例外）；release exe 894,464 B（≤ 3 MB）。

### 2026-12-31 · v2.17.5：架构收尾（配置清理 / 合同收口 / Working Set 评估 / 规模守卫零例外）

- **配置清理**：`diag_log` 从配置 schema 移除（`SETTING_KEYS` 16 → 15；旧 `config.json` 里的该键按未知键忽略并在下次保存时丢弃），`mb-config` 测试同步收敛。
- **合同收口**：`docs/Rust原生重构合同.md` §11.3 / §12.3 / §13.1 的陈旧待办条目按现状收口；本机只读硬件核实（`Win32_VideoController` = VMware SVGA 3D，`HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY` 仅 `Default_Monitor`）记录为物理 DDC / 多屏真机验收无法在本机执行。
- **Working Set 评估**：release 隐藏启动实测空闲 WS 15.5–18.3 MB、Private WS 3.1–3.9 MB、线程 4–10、句柄 198–314；加载模块（comctl32 / uxtheme / dwmapi / IMM32 / winhttp）均为功能必需，延迟加载收益在测量噪声量级，结论接受现状、不再压线（记录于合同 §12.3）。
- **规模守卫零例外**：清空 `FILE_LINE_EXCEPTIONS`（6 → 0）与 `FN_LINE_EXCEPTIONS`（39 → 0）：`topology.rs` / `task_scheduler.rs` / `ccd.rs` / `ui.rs` / `app.rs` / `dialogs.rs` 拆为模块目录（`topology/{mod,plan,off,on}`、`task_scheduler/{mod,com,xml,client}`、`ccd/{mod,snapshot}`、`ui/{mod,window,controls}`、`app/{mod,core,actions,update,paint,paint_dock,input}`、`dialogs/{mod,settings,schedule,heir,rename,quick}`），全部超长函数拆成 ≤ 60 行的辅助函数（纯函数抽取，文案与行为不变）。
- **发版**：代码提交 `de50661` + tag `v2.17.5` → release.yml run `52901222774` success；资产 `MonitorBrightness-2.17.5-win-x64.zip` 495,882 B SHA256 `05c198a1112857656f0e7f1211e1013c63b5859859eae7e1776915b58e806542`（内含 exe 890,880 B）；`Simiely/app-releases` 的 `monitor-brightness/latest.json` / `latest-rust.json` 已更新（提交 `abc0399` / `d6ce966`）；桌面 `MonitorBrightness.exe` 已替换为 v2.17.5，`--check-update` → exit 0「已是最新版本 v2.17.5」。
- **验证**：`cargo test --workspace --locked --offline` 155 passed / 0 failed / 1 ignored（共 156 条）；`cargo clippy --workspace --all-targets --locked --offline -- -D warnings` 0 警告；`cargo test -p mb-ui --test architecture --locked --offline` 5 passed；`py -3.12 tools/repo-kit/check_repo.py --root .` → `REPO CHECK: PASS`；release exe 890,880 B（≤ 3 MB）。

### 2026-12-31 · 刷新路径合并为单快照（性能）

- **问题**：一次界面刷新（启动 / 改亮度 / 熄亮屏 / 应用场景后）分别调用 `list_monitors`、`live_screens`、`screen_verdict`，重复触发 4 次 DDC 枚举、4 次 CCD 拓扑探查、2 轮亮度读取。
- **做法**：`ddc` 新增 `get_brightness_many_for(&targets, indices)`（对已枚举 targets 读取，不再重复枚举）；`mb-service::monitors::snapshot(cfg)` 一次采集共享 1 次 DDC 枚举 + 1 次 CCD 探查 + 1 次亮度读取，同时产出显示器行、实时亮灭与亮灭结论；删除旧的 `list_monitors` / `live_screens` / `screen_verdict` 三个重复入口；`ops::Op::Refresh` 改调 `snapshot`。同步补 2 条纯逻辑单测（锚点 / 共享亮度、live 亮度映射）。
- **行为不变**：输出结构（`MonitorRow` / `LiveScreen` / 亮灭结论）与判据不变，只是同一轮刷新只读一次硬件。
- **验证**：`cargo test --workspace --locked --offline` 156 passed / 0 failed / 1 ignored；`cargo clippy --workspace --all-targets --locked --offline -- -D warnings` 0 警告；`py -3.12 tools/repo-kit/check_repo.py --root .` → `REPO CHECK: PASS`。

### 2026-12-31 · 单主线收口：main 只留 Rust 原生、CLI 单一事实源、死代码清理与架构守卫

- **主线并轨**：`rust-native` 并入 `main`（结果树与 `rust-native` 一致），`main` 成为 Rust 原生唯一实现；Python 版（源码 / 测试 / 构建脚本 / 旧文档）从 `main` 移除，回退点保留 tag `v2.16.9`。
- **文档单一事实源**：`README.md` / `AGENTS.md` / `DEVELOPMENT.md` / `docs/架构.md` / `docs/index.md` 按 Rust 现状重写；`docs/` 只保留现行 8 篇文档；`.github/workflows/repo-check.yml` 改为 `invariants`（repo-kit 校验）+ `rust / windows`（`cargo test` + `cargo clippy -D warnings`）两个 job，删除 `release-rust.yml`（统一由 `release.yml` 的 `v*` tag 发布）。
- **CLI 单一事实源**：`mb-ui/src/cli.rs` 新增 `USAGE` / `Invocation` / `dispatch`；未知参数打印用法并以退出码 `2` 结束（不再静默回退 GUI）；删除未发布、未被依赖的 `mb-cli` crate；`docs/Rust原生重构合同.md` §1.1 命令表裁剪为实际支持的 7 个参数（`--apply-snapshot-schedule`、`--ensure-snapshot-schedule`、`--check-update`、`--minimized`、`--apply-update`、`--stage-update`、`--update-ready`），§1.2 补齐退出码。
- **死代码与重复实现**：删除 81 个未被引用的 `pub` 项及级联的不可达私有代码（`task_scheduler` 档位族旧实现 557 行，`ddc` / `ccd` / `ui` / `single_instance` / `display_mode` / `geometry` / `timeutil` / `snapshot` / `slots` / `store` / `service` / `present` / `theme` 等）；`normalize_days` / `parse_hhmm` 归并到 `mb-domain`，`mb-platform` 复用而不重复实现；同步重写受影响的测试（`domain_tests` / `service_tests` / `task_scheduler_tests` 等）。
- **守卫与补测**：新增 `mb-ui/tests/architecture.rs` 5 项守卫（`unsafe` 与依赖方向、未使用 `pub` 扫描、文件 ≤700 / 函数 ≤60 行只减不增例外表、文档 `--flag` ⊆ `cli.rs` 支持集、合同 §1.1 与支持集一一对应）；补 `dispatch` 单测与 `present::tray_tooltip` 单测。
- **验证**：`cargo test --workspace --locked --offline` 154 passed / 0 failed / 1 ignored；`cargo clippy --workspace --all-targets --locked --offline -- -D warnings` 0 警告；`py -3.12 tools/repo-kit/check_repo.py --root .` → `REPO CHECK: PASS`。

### 2026-12-30 · v2.17.4：走查根因收口（计划时间/模态异步/事务回滚/显示器身份）

- **定时下一次时间统一为系统事实**：计划表与卡片顶行只显示 Windows Task Scheduler 返回的 `NextRunTime`，删除自行按星期/钟点推算的旧路径与死代码；CLI 无 id 回退按星期匹配并补测重复时间。
- **模态窗与异步统一协调**：`run_modal`/`run_popup_loop` 标记模态深度；模态期间暂停主窗口定时器、延后处理后台完成消息，避免倒计时在弹窗未关闭时到点执行或旧模板覆盖；后台操作队列改为 FIFO 并合并只读刷新，不再静默丢操作。
- **计划修改统一事务**：启用/停用/增删计划成功后落盘、失败按同步快照回滚；无计划时拒绝开启定时恢复，删除最后一条计划自动停用并清理任务。
- **更新状态单一状态机**：手动检查/下载与启动静默检查共享 `UpdatePhase`，消除静默结果覆盖下载状态；设置「检查更新」接入统一流程。
- **显示器身份统一 anchor**：自定义名称按稳定 anchor 存取、兼容旧短名键；仅点击下方标签触发重命名，屏幕本体不再误触；两块同型号可分别命名。
- **UI 清理**：删除重复弹窗内容标题与设置中无实际写入的诊断日志开关；加宽计划状态列避免文字截断；移除无生产调用的 `mb-schedule` crate 及任务调度死函数。
- **验证**：`cargo test --workspace --locked --offline` 161 passed / 0 failed / 1 ignored；`clippy -D warnings` 0 警告；桌面真实构建走查通过（设置/弹窗/计划增删启停/倒计时跨模态/重命名/更新确认框），走查后配置与计划任务无残留。

### 2026-12-30 · v2.17.3：调整当前场景改为系统独立弹窗（自带原生阴影）

- 「调整当前场景」从主窗口内浮层改为独立模态弹窗（`QuickDialog`，复用 `create_dialog_window`/`run_modal`），获得 Windows 原生窗口阴影；不再自绘任何假投影。名称、每屏亮灭/亮度、切换场景倒计时与保存配置/取消交互保持不变。
- 清理主窗口内浮层的 `QuickState`/`paint_quick`/命中与控件管理代码。
- 验证：`cargo test --workspace --locked` 全绿、`clippy -D warnings` 0 警告；发 `v2.17.3` 并同步 `latest.json` / `latest-rust.json`。

### 2026-12-30 · v2.17.2：调整场景浮层去掉假投影，改为普通无阴影弹窗

- 移除「调整当前场景」浮层的 12 层渐隐假投影（多层圆角填充在深色底上出现色块/错位），只保留卡片与 1px 描边。
- 验证：`cargo test --workspace --locked` 全绿、`clippy -D warnings` 0 警告；发 `v2.17.2` 并同步 `latest.json` / `latest-rust.json`。

### 2026-12-30 · v2.17.1：倒计时改为切换场景前倒计时 + 文案修正

- **倒计时语义修正**：`restore_seconds` 改为「切换场景倒计时」。双击场景卡或点「应用场景」时先按设定秒数倒计时（亮度坞右侧显示「N 秒后切换到『场景名』」并可点「取消」），到期才执行切换；设为 0 立即切换。亮度调节、熄屏/点亮不再触发自动回滚，删除操作前快照与回滚分支。
- **文案修正**：不一致提示条「还原场景」→「应用场景」、「存入场景」→「保存配置」；调整浮层/设置改「切换场景倒计时」「秒后执行，可随时取消」「保存配置」；状态文案与使用说明同步。
- **验证**：`cargo test --workspace --locked` 全绿、`clippy -D warnings` 0 警告；发 `v2.17.1` 并同步 `latest.json` / `latest-rust.json`。

### 2026-12-30 · v2.17.0：Rust 原生单 exe 切为默认分发 + 应用内在线更新

- **默认分发切换**：v2.17.0 起 Release 资产改为 Rust 原生单 exe 兼容包（根目录
  `MonitorBrightness.exe` + `_internal/` 占位目录）。旧 Python onedir 2.16.x 的在线更新器
  强制校验 `_internal` 并整目录替换，带占位目录后旧客户端可在应用内直接升级；Rust 运行不需要
  `_internal`。`.github/workflows/release.yml` 改为构建 Rust 版并发布正式 Release；原
  `rust-v*` 预览通道保留。
- **在线更新**：新增 WinHTTP HTTPS 清单拉取（`app-releases` 的 `latest.json`）、版本比较、
  下载边算纯 Rust SHA-256 校验大小/摘要、zip 安全解压到暂存（防 zip-slip）、GUI「更新」流程
  （检查 → 确认框 → 下载校验 → 调替换器 → 重启，失败回滚）、启动 8s 静默检查、命令行
  `--check-update`（退出码 0 已最新 / 3 有新版 / 1 失败）。
- **UI/字体**：取消自绘小字加粗统一常规字重，解决 12–15px 中文发虚；修正舞台选中显示器
  顶部蓝色描边被裁剪的问题；新增显示器双击重命名、顶部「不息屏」开关、应用图标、深色弹窗
  与菜单等。
- **验证**：`cargo test --workspace --locked` 全绿、`clippy -D warnings` 0 警告；真实外网
  下载校验与旧版→2.17.0 端到端自动升级通过；发布 `v2.17.0` 并更新 `latest.json`。

### 2026-12-15 · v2.16.9：标题行左侧余量交给模板下拉（走查修正）

- **走查实测**（真实配置复现，窗口 821×742）：模板卡内宽 321px，而标题行内容
  只要 287px，左侧空出 **34px**（用户截图指出的浪费）。
- 修法：模板下拉改 `fill="x", expand=True` 吃掉余量 —— 91px → **125px**，
  名称多露 1~2 个字；右侧「数字 / 秒·已保存✓ / 倒计时恢复」仍贴右。
- 复核：`combo x=0`（空白归零）、切「秒 ↔ 已保存✓」时下拉宽度与左右控件
  坐标完全不变（125 / 131 / 241）；438 测试通过。

### 2026-12-15 · v2.16.8：倒计时恢复标题行重排（文字不再被裁）

- **实测**：模板卡标题行可用宽度只有 301px（窗口 801 宽时右栏就这么宽），
  v2.16.7 放在左侧的「已保存 N 秒 ✓」把整行撑出 77px，结果被裁成「已保」、
  右侧「秒」也顶到卡片边缘。
- 提示改为**数字右侧的固定 60px 反馈位**：平时显示「秒」，保存后显示
  「已保存✓」（实测 51px，完整可见），1.5 秒后恢复；固定像素宽 → 切文本
  不会推动下拉/数字/按钮。
- 模板下拉 16 字 → 10 字（名称左对齐，超长由控件裁切，`get()` 仍返回全名，
  选中项匹配不受影响）；秒数框 4 → 3 位。
- 整行请求宽度 301 → **287px**，窗口实测分配 289px（余量 2px），不再裁剪。
- 测试 438 条（新增 1 条：反馈位固定宽度，切文本不改变整行宽度）。

### 2026-12-15 · v2.16.7：保存倒计时秒数时给 UI 反馈

- 保存成功后在标题行左侧显示「已保存 N 秒 ✓」，1.5 秒自动消失
  （用户要求：保存了要看得见）；连续保存会重置计时，不会叠出多条提示。
- 值没变（点进点出 / 重复回车）不闪提示，也不写盘。
- 提示挂在标题行空白处、不挤动右侧「下拉 + 秒数 + 恢复」那组控件。
- 测试 437 条（新增 2 条：保存后出现提示、未变化不提示）。

### 2026-12-15 · v2.16.6：倒计时恢复的秒数可改并保存

- **修复（用户反馈）**：模板卡右上角「倒计时恢复」的秒数框以前写死 3 秒 ——
  改了不落盘，重启又变回 3 秒，等于改不动也存不下。
- 秒数进配置 `restore_seconds`（`kind=int`，0~60，默认 3）：打字 / 箭头 / 回车 /
  失焦即时保存，点「倒计时恢复」时再兜一次；重启后保持上次的值。
- 越界自动夹到 0~60；清空重打途中不写入（不会先存一个默认值）。
- 测试 435 条（新增 6 条：配置默认/夹取/落盘往返、面板初始化/保存/空值/点击兜底）。

### 2026-12-15 · v2.16.5：检查更新入口挪到主界面

- 「检查更新」从「设置 → 关于」挪到主界面右上角，和「说明」并排
  （用户要求：不必为了查更新翻设置页）；点击后的确认 / 下载 / 替换 / 回滚流程不变。
- 启动静默检查的提示文案改成「点右上角『更新』即可升级」。
- 设置页「关于」不再重复这一行；测试数 429。

### 2026-12-15 · v2.16.4：在线更新（读清单 / 校验 / 原地替换 / 失败回滚）

- **在线更新**：设置 → 关于 → 在线更新 → 「检查更新」。读 `app-releases` 仓库的
  `monitor-brightness/latest.json` → 按数字分段比版本 → 确认后下载 →
  校验大小与 sha256 → 退出程序，由 PowerShell 原地替换 `MonitorBrightness.exe`
  与 `_internal/` → 启动并观察 1.5s，起不来就回滚并拉起旧版。
- **只读 CLI**：`--check-update`，退出码 0=已是最新、3=有新版、1=检查失败；
  不下载、不写盘，可给排障/计划任务用。
- **启动静默检查**：打包态启动 8s 后后台查一次，有新版只在状态栏提示一行，
  不弹窗、不自动安装（是否安装始终由用户确认）。
- **替换脚本**（`update\apply.ps1`，UTF-8 BOM）：`Local\MonitorBrightness.UpdateApply`
  互斥体；等旧进程退出（30s）并确认 exe 能独占打开（15s）；同分区 rename 换文件；
  失败按相反顺序回滚；全程写 `update\apply.log`。
- **下载**：边下边算 sha256，大小或摘要不符立即丢弃；支持取消；`zip-slip`
  与绝对路径/盘符成员一律拒绝；暂存在 `<程序目录>\update\staging`（同分区）。
- **修复（v2.16.2）**：`DETACHED_PROCESS` 下 `powershell -File` 退出码 0 却一行没执行
  ——首次实测"程序关了、版本没变"的根因；改用 `CREATE_NO_WINDOW`（同样不弹窗）。
- **修复（v2.16.4）**：下载失败/回滚后清理 `update\staging` 与 `update.zip`
  （原先一次失败会留下约 44MB）。
- **分发**：源仓库打 tag `v*` → GitHub Actions（windows-latest + Python 3.12 +
  PyInstaller 6.22.3）打包 onedir → `--selftest` 冒烟 → 清理运行期文件并断言
  zip 根目录只有 `exe + _internal` → 用 `GITHUB_TOKEN` 发 Release。
  清单只存在 `app-releases`（不在客户端做镜像/灰度/版本下限）。
- **演练结果**：2.16.0→2.16.1、2.16.2→2.16.3、2.16.3→2.16.4 三次原地升级成功；
  「坏 sha 拒收」「坏 exe 回滚」两次失败演练通过；每次升级后 `config.json` SHA256
  与 5 条计划任务（Ready）均未变。
- **测试**：428 条通过（新增 45 条：版本比较、清单解析、下载校验、解压防护、
  替换脚本内容、CLI 退出码、进度窗与 App 流程）。
- ⚠️ v2.15.x 及更早版本没有更新器，需手动下载一次最新版（当前 v2.16.9）；从 2.16.2 起才能在
  界面里自助升级（2.16.0/2.16.1 的替换阶段拉不起脚本）。

### 2026-12-15 · v2.15.1：启动自检先对账，一致时零写入

- 启动自检新增本地任务 XML 对账：Command/Arguments/触发器/Enabled/
  StartWhenAvailable/电池策略/多实例/执行时限/失败重试全部一致 → 不启动 PowerShell。
- 另一份仍然存在的安装/源码检出的任务不再被启动自检改写；旧 action 路径已不存在的
  任务仍会静默重建（保留升级/搬家自愈）。
- 启动后台 PowerShell 从 3 次降到 1 次（只保留状态查询）；实测真实 config/任务
  对账 1.36ms，源码态能识别 5 条外来任务、不会劫持。
- 测试：383 条通过；onedir 热启动约 113ms。

### 2026-12-15 · 打包形态切到 onedir（v2.15.0 行为不变）

- `_build.py` 默认改为 PyInstaller `--onedir`；实测 `--diag-log` 冷启动
  2426ms → 116ms（约 21×），定时任务冷启动同步受益。
- 原地部署：exe 路径不变，config/日志/计划任务无需迁移；部署必须带 `_internal/`。
- `MB_BUILD_ONEFILE=1` 仍可产出 ~15MB 单文件便携版。
- 验证：375 条测试通过；`--selftest` 通过；5 条计划任务 Command/触发器未变。

### 2026-12-04 · v2.15.0：模板编辑分辨率/刷新率分开选，显示当前模式

- 模板编辑器改为两个独立下拉：先选分辨率，再选该分辨率支持的刷新率；
  不再在一个 168 项的长列表里找「分辨率 @刷新率」。
- 每块屏增加「当前：2560×1440 @120Hz（未点亮）」提示，编辑时能直接对照实机状态。
- 换分辨率时刷新率优先保持该屏当前值（如 120Hz），不支持则取 60Hz / 最低档。
- 物理屏分辨率首项仍是「不变」，老模板 `hz=0` 行为不变；记录值当前不可用时
  仍显示原值并在保存时保留。
- 模板弹层加宽到 660px，模式选择单独一行，避免下拉被挤窄。
- 测试：375 条通过。

### 2026-12-04 · v2.14.0：模板编辑器修复——按锚点解析设备，物理屏支持分辨率+刷新率

- 修复：模板里保存的 `\\.\DISPLAYn` 会因 VDD/显示器驱动重启而换号，编辑器拿旧名
  枚举不到模式，显示「无可用模式」并禁用下拉；现在按稳定锚点解析当前设备名。
- 修复：只有一块屏点亮、或目标屏熄灭时，其他屏的模式/刷新率无法编辑；现在熄灭的屏
  也会枚举完整模式清单，不再依赖“当前亮没亮”。
- 修复：模板记录的模式当前不可用时，下拉不再默认选中第一项、保存时静默覆盖；
  现在显示「记录值（当前不可用）」并保留原值。
- 物理屏模板现在可同时选分辨率和刷新率；执行模板会真正切换物理屏分辨率。
  「不变」或 `hz=0` 的旧模板仍然完全不改物理屏模式，保持兼容。
- 打开/保存模板时自动把过期 `dev` 更新为当前值，旧模板逐步自愈。
- 测试：373 条通过。

### 2026-12-04 · v2.13.0：物理屏刷新率参数（CLI + 布局模板）

- 新增 `--set-refresh <all|0,1> <hz>`：只改刷新率、不写分辨率；档位必须命中
  `EnumDisplaySettings` 枚举值，非法参数退出码 2，部分失败 1。
- `--list` 每行追加当前刷新率（如 `@120Hz`）；`--diag` 增加当前模式与当前分辨率
  的可用刷新率清单。
- 布局模板：抓取时记录物理屏当前刷新率；编辑器给物理屏新增「刷新率 / 不变」
  下拉；执行计划时物理屏**只写刷新率**（`hz=0` 或与当前一致则跳过），
  虚拟屏的分辨率 + 刷新率逻辑不变。
- 写入只设 `DM_DISPLAYFREQUENCY`，失败时用当前宽高重试一次（分辨率不变）；
  写后回读，实际值与请求不一致时在结果里点明，不假装成功。
- 配置里 `hz` 上限从 240 放宽到 1000（兼容 360/500Hz 屏）。
- 测试：367 条通过。

### 2026-12-03 · v2.12.1：模板失效改为行内「失效」+ 删除设置页冗余静态行

- 模板失效提示简化为模板行右侧橙色「失效」（悬停列出缺失锚点），不再做顶部
  横幅/可关闭条——用户要求“在模块右侧直接显示失效，不用专门做弹窗”。
- 设置 → 熄屏：删除“熄灭方式：拓扑断开（固定）”这一行静态说明及其悬停提示。
  熄灭方式已固定，用户不能改，留着只是噪音；熄屏分区保留“窗口跟着屏走”。

### 2026-12-03 · v2.12.0：模板失效提示

- 新增只读校验 `template_problems`：模板锚点是否还在当前拓扑；`inactive` 但
  `connected` 的屏不算失效（模板仍能把它接回来）。
- 启动自检后异步校验；保存/删除模板后立即重算，不阻塞 UI。
- 模板行显示橙色“缺少 N 块屏”，悬停列出缺失锚点；模板卡顶部出现一条
  **非模态**横幅，可点「知道了」关闭。
- 不弹启动弹窗，沿用“自检只写状态栏/事件日志”的原则。

### 2026-12-03 · v2.11.2：修卡片重建后高度不刷新

- 根因：`Card._resize` 用 `winfo_height()` 判重。`render()` 先销毁再重建列表时，
  `configure` 还没生效，`winfo_` 仍是旧值，最后一次放大被跳过，卡片停在中间高度。
- 影响：模板卡底部的「＋ 新建模板」被 Canvas 裁掉，点不到；保存模板后卡片
  错位、第三行被定时恢复卡盖住。
- 修复：改为和“上一次请求的尺寸”`_req` 比较，不再读 `winfo_`。
- 新增回归：连续 `render()` 后卡片请求高度必须 ≥ 内容高度 + 内边距。
- 测试：344 条通过。
- 阶段总结：`docs/阶段总结-2026-12-03.md`；
  经验总结：`docs/经验总结-2026-12-03.md`。

### 2026-12-03 · v2.11.1：快照面板交互修复、设置页清理与死代码删除

本版包含：
- 模板卡右上角改为「模板下拉 + 秒数 + 倒计时恢复」，模板行恢复「执行」；
- 定时行显示“正常运行 / 上次结果 / 计划中（下次时间）”，并自动换行；
- 补回「＋ 新建模板」入口，删除“3 模板 / 4 条定时恢复”计数；
- 设置页删除无开关死行，帮助页与注释改为拓扑语义；
- 删除未挂载的每日定时 UI 与控制器死方法（详见下方两条）。

**每日定时 UI 死代码清理**

- 删除未挂载的每日定时界面：`ui/panels.py::SchedulePanel`、
  `ui/sheets.py::SlotEditor`、`ui/widgets.py::_SlotRow`、
  `domain/screen_actions.py`（只被 SlotEditor 使用）。
- `_ScheduleActions` 缩减为托盘入口 `_tray_toggle_schedule`；删除
  `_start_auto_checks` / `_finish_auto_checks` / `on_slots_changed` /
  `rebuild_schedule_tasks` / `_set_schedule_enabled` / `_rollback_schedule` /
  `refresh_task_status` 等无入口方法，以及 `_finish_enable_register`、
  `_finish_tray_register`。
- 保留 `schedule.py`、`--apply-schedule` / `--ensure-schedule`：快照任务注册
  与命令行仍在复用，不在本次删除范围。
- 测试：删除 13 条只覆盖已删 UI 的用例，全量 **343 条通过**。

**设置页与过时文案清理**

**设置页**
- 删除「关闭窗口时最小化到托盘」死行：它没有开关，实际行为由「系统托盘图标」
  决定（关掉托盘 = 点 × 直接退出），说明已并入托盘开关的悬停提示。
- 「熄灭」分区保留固定说明：v2.04 起只有拓扑断开一种方式，不再提供已删除的
  DDC 待机 / 系统级广播选项。

**模板卡右上角**
- 去掉「3 模板 / 4 条定时恢复」计数文字（用户要求界面不显示）。
- 「恢复」按钮改名为「倒计时恢复」，宽度随文案加宽。

**补回误删的新建模板入口**
- `c059dfc` 把模板卡的新建按钮换成了「恢复」时，一并删掉了新建入口；模板删空后
  无法再创建。现已补回「＋ 新建模板」（抓取当前布局 → 打开模板编辑器 → 保存）。
- 分区标题从「快照：记住布局 + 定时恢复」改为「布局模板 + 定时恢复」；
  “还没有模板”时的提示不再指向不存在的「记住当前布局」。

**过时说明**
- 说明页：亮灭状态改为“以当前 CCD 拓扑为准”（程序不记历史状态）；
  模板/定时恢复说明去掉「记住当前布局」；计划任务改为“启动自检只补不删，
  删除计划时才回收”；`--ensure-snapshot-schedule` 说明同步为“只补不删”。
- 代码注释：`StatusCard` 的“单屏待机模式”、`ddc._idle_seconds` 的
  “系统级熄灭”均改为当前拓扑语义。

**死代码审计（本轮只记录，不删除）**
- `ui/panels.py::SchedulePanel`（每日定时面板）自 v2.05 快照页替换后未再挂载；
  `app/schedule.py::_ScheduleActions` 的每日定时 UI 方法同样不再有入口。
- `schedule.py` 仍被快照注册与 CLI `--apply-schedule` / `--ensure-schedule`
  复用，直接删除会牵动命令行与任务注册，留待单独任务处理。
- 测试：新增“新建模板入口存在”，全量 356 条通过。

### 2026-12-03 · v2.11.0：预设改完即存、滑块跟随读数、去掉旧「记住/恢复双屏」

**亮度预设改不了**
三个预设输入框只绑了 `<FocusOut>`，点 × 关窗时 Toplevel 直接销毁、事件不派发，
手打数字再关窗等于没改。改为 `command` + `<<Increment>>` / `<<Decrement>>` /
`<KeyRelease>` / `<Return>` / `<FocusOut>` 全部保存（三值都非空才写），行内提示
「已保存 ✓」。标签从“快捷键”改为“三个亮度预设按钮的值”。

**亮度滑块不跟实际读数**
`_render_states` 只更新“当前亮度”文字，没动滑块。现在每次刷新取选中屏（无选中取
全部屏）的读数调用 `set_level`；`set_level` 只移滑块和标签、不触发写回，不会形成
“刷新→写亮度”的循环。

**删除「记住/恢复双屏」**
该路径与快照系统重叠，且反复出现“快照与硬件不符 / 倒计时到点失败”的问题。
- 删除 `remember_layout` / `save_default_layout` / `load_default_layout` /
  `restore_default_layout` / `restore_delay` 配置项与迁移、恢复按钮和倒计时 UI、
  `DisplaySwitch` 兜底、`ask_restore_default` / `cancel_restore_default`。
- 定时恢复统一走「布局模板 + 计划」：模板行按钮改为「立即恢复」，计划行改为
  「立即执行」，计划编辑器里的「使用模板」下拉保持只读可选。
- `monitor_positions` 保留：它服务的是拓扑接回“摆回原位”，不是默认布局快照。

**接回/快照回读误报**
- `TOPO_VERIFY_TIMEOUT` 2.0 → 5.0s：锁屏 / VDD 场景回读慢，2 秒经常误判失败。
- `snapshots._apply_positions` 改用 `allow_vdd=True`：目标含虚拟屏时，原来
  `allow_vdd=False` 把 VDD 行过滤掉，回读永远等不到确认，必然误报。
- 位置回读超时只记 `snapshot.positions.unverified`，不再把“没确认”当“写失败”；
  拓扑接回保留安全线（未确认 ACTIVE 不写亮度），只加一次重试。

**锁屏 rc=5 不再反复试参数**
- `SetDisplayConfig` 返回 5（`ERROR_ACCESS_DENIED`）时，错误信息明确说明“锁屏
  安全桌面 / 非控制台会话”，并提示解锁回到桌面后重试；`topology_on` 直接停止，
  不再把三档参数各试一遍（锁屏下换参数不会放行）。
- rc=5 时诊断日志额外记录进程 session / 窗口站 / 桌面 / 活动控制台 session，
  用于区分“锁屏安全桌面”和“远程/非控制台会话”。
- 新增 `ccd_rc_hint`：rc=31 / 87 / 1168 也给出中文原因，不再是光秃秃的数字。

**恢复布局 / 锚点稳定化（v2.11.0）**
- 修模板周期性“锚点不存在”：CCD 锚点不再带 adapter LUID（会话级，登录/驱动
  重启后会变）；旧配置、旧模板、位置记录在 `load_config` 时自动归一化。
- 恢复改为模板卡右上角的「恢复」按钮：旁边就是模板下拉 + 倒计时秒数
  （0–60，默认 3），状态栏显示剩余秒数，到点执行；0 秒立即恢复。
  不再弹窗选模板，主界面直接看得见要恢复哪一个。
- 模板行恢复「执行」按钮，可以直接执行某条模板。
- 「启用定时恢复」开关移到「定时恢复」区域（原在模板卡标题行）。
- 定时行删除「立即执行」，改为显示“是否正常运行 + 是否有计划在准备运行”：
  `正常运行 · 上次 … 成功 · 计划中：…` / `上次 … 失败（返回码） · 计划中：…`。
- 修快照计划状态不刷新：`_SnapshotActions.refresh_task_status` 被
  `_ScheduleActions.refresh_task_status`（每日亮度定时）在 MRO 中覆盖，改名
  `refresh_snapshot_task_status` 区分。
- 删除死代码 `apply_snapshot_schedule_now` / `_finish_apply_schedule` 与
  弹窗 `RestoreSheet`。
- 测试：锚点迁移、恢复倒计时、0 秒立即执行、下拉/执行按钮/开关位置/定时行状态；
  补挂此前漏收集的 `SnapshotPositionVerifyTest` / `CcdRcHintTest`。全量 355 条通过。

**场景走查修复（v2.11.0）**
- 快照执行时多余屏映射不到下标，不再把空列表传给 `topology_off`（空 = 全部屏），
  改为记 `snapshot.extra.unmapped` 并跳过断开；新增回归测试。
- 模板抓取时熄灭的物理屏亮度记 50（原来记 0，勾选恢复会写 0 黑屏）；虚拟屏仍记 0。
- 删除最后一条计划后允许回收本安装的 Windows 任务，不再留到每日对账。
- 拖动滑块时后台读回不再抢手柄/标签，松手后以用户值为准。
- 删除死代码 `apply_presets_from_settings`（P0 后无调用者）与
  `_restore_after` / `_restore_deadline`（旧恢复双屏残留）。
- 修正 `topology_plan_on` 的 `allow_vdd` 过时注释；README FAQ 去掉“自动复亮”。
- 测试收集修复：`BrightnessSliderSyncTest` 补挂到 `test_core.py`，P0 的 3 条滑块
  用例从“写了没跑”变为实际执行。
- 快照面板文案改为「记住布局 + 定时恢复」：按钮「＋ 记住当前布局」、区域标题
  「定时恢复」、空态与帮助同步更新，避免与已删除的旧「恢复双屏」混淆。
- 走查文档：`docs/walkthrough/capabilities.md`（v2.11.0）、`scenarios-v2.11.md`、
  `report-v2.11.md`。

**仓库整理**
- 一次性重构脚本 `tools/split_*.py` / `plan_r*.py` 移入 `tools/archive/`；`tools/`
  只留活跃工具（`check_missing_names.py`、`make_icon.py`、`update-repo-kit.ps1`）。
- 测试里已失效的 `screen_off_method` / `_hotkeys_on` 残留删除。

**删除「熄灭后自动点亮」**
该设置（`screen_auto_relight_min`，0–120 分钟）只在整组熄灭成功后挂一个
`threading.Timer`，到点自动接回屏幕。用户确认日常无用途；远程防失联用「模板 +
计划」更可控。删除设置项、`auto_relight_minutes`、timer/取消逻辑与相关测试；
旧配置里的该键不在 `SETTING_BY_KEY` 中，会被自动丢弃。

**测试**：新增预设即时保存、滑块跟随/选中优先/回退全部、VDD 位置确认、位置超时
不算错误、rc=5 提示与只提交一次等用例；删除旧恢复路径与自动点亮的测试。
全量 355 条通过。

**模板失效复核（2026-12-03）**
- 复查 events.log：12-03 12:00 的计划失败发生在 v2.11.0 部署前，跑的是 v2.10.0，
  报错锚点仍是旧格式 `00010CBD:.../AE30/68C7/1`；当前会话 LUID 已变为
  `0000F42D:...`，与微软文档一致（adapter LUID 在适配器 PnP 停止/启动或重启后变化）。
- 只读比对：3 个模板的全部锚点在迁移后与当前拓扑 `AE30/68C7/1`、
  `AE30/68C7/2`、`9436/1337/0` 完全匹配。
- 真机验证：部署后的 exe 执行 `--apply-snapshot-schedule 473579bb`
  （双屏 75 亮度）退出码 0。
- 遗留边界：换显示器接口会让 `connectorInstance` 变化、锚点随之失效，需要重新
  抓一次模板；同型号双屏靠连接器实例区分。这是 CCD 提供的信息上限。

### 2026-12-01 · v2.10.0：恢复双屏倒计时可以改了，默认 3 秒

设置里的「恢复双屏倒计时」以前怎么改都回到 10 秒——`App.apply_setting` 里没有
`restore_delay` 的分支，Spinbox 的 `<<Increment>>` / `<FocusOut>` 回调虽然触发了，
写回却被静默丢弃，配置里永远留着旧默认值 10。

- 修复：补上 `restore_delay` 分支（过 `coerce_setting` 规整到 0–120 后落盘）。
- 修复第二条丢失路径：输入框只在 `<<Increment>>` / `<FocusOut>` 上保存，点 × 关窗时
  Toplevel 直接销毁、`FocusOut` 不派发，**手打数字再关窗等于没改**。改为 `command` +
  `<KeyRelease>` 即时保存（清空途中不写，避免把默认值写进去）。
- 默认值 10 → 3 秒；`ui/sheets.py` 与 `app/layout.py` 的兜底取值同步改成 3。
- 配置 `v11 → v12` 迁移：把旧配置里的 10 秒一次改成 3 秒。这个值此前从未被保存过，
  配置里的 10 只可能来自旧默认值；用户之后自己改的值带 `version=12`，不会再被搬。
- 新增 5 条测试：默认值为 3、旧默认迁移、用户值不被覆盖、`apply_setting` 确实落盘、
  打字后关窗仍落盘；全量 353 条通过，ruff 对改动文件通过。
- 机器层：repo-kit `2.9.1 → 2.10.0`、spec `2.1.5 → 3.0.0`（`KIT LOCK: PASS`、`REPO CHECK: PASS`）。
- 坑库结构化：`rules/坑位.md` 的 62 条坑全部拆成 `docs/pitfalls/*.md`（`kind: pitfall`，其中 11 条被知识点引用），
  `metrics/pitfalls.json` 按页面 id 记计数；`frontmatter_exempt` 从全豁免改为按文件名，`docs/index.md` 补 frontmatter。

### 2026-12-01 · v2.09.0：双栏布局，窗口不再又长又窄

主界面从单列竖排改成左右两栏：**左栏**放当场控制（显示器列表 / 屏幕状态卡 / 亮度），
**右栏**放布局模板与计划。两栏并排后窗口高度取较高的一栏，不再随模板/计划条数线性增长。

- 根因：原来五个区块全部 `pack` 到同一个 `body`，显示器 2 行 + 3 模板 + 5 计划就会把内容
  撑到 **1344px**，超过 `ScrollArea` 的 1260px 上限，底部状态行必须滚动才看得到；
  而窗口宽只有 523px，2560px 屏上的横向空间全浪费。
- 实测改造后窗口 **851×736**，body 请求高度 736px，滚动条消失，所有信息一屏可见；
  左栏内容 537px、右栏 694px，两栏各自 `fill="y"` 不拉伸高度。
- 四个面板构造都加可选 `parent` 参数（默认仍是 `app.body`）：`MonitorPanel` /
  `StatusCard` / `BrightnessPanel` 挂左栏，`SnapshotPanel` 挂右栏。
  **按钮回调、状态刷新、任务逻辑一行未动**，单测里的鸭子类型 app 不受影响。
- 新增 `TwoColumnLayoutTest`（3 条）：护栏两栏接线、parent 注入生效、默认回退到 `app.body`。
- 352 条测试全绿；ruff / repo-check 通过。

### 2026-11-30 · v2.08.2：删除必须先证明归属（v2.08.1 只堵住了一条路径）

v2.08.1 把**启动**这条路径改成了"只补不删"，但同一批删除逻辑还留在另外三处：
注册脚本第 1 步的固定名单（`MonitorBrightness_Snapshot` / `_Schedule` / `_CatchUp` /
`_Day` / `_Night` 无条件按名字删）、注册脚本里 `$keep -notcontains` 那条前缀管道、
以及"未启用 = 全部算多余"的对账规则。也就是说：保存一次配置、删一条计划、
或一次状态刷新，仍然能把**另一份安装**的任务删光。

这一版不再猜名字，改成读任务里的**属主指针**：`Actions[0].Execute`（源码态再比
`Arguments` 里的脚本路径）等于本安装 exe，才认为这条任务是自己建的。
Windows 一直替我们存着这个信息，之前只是没用。

- 新增 `snapshot_schedule.owner_signature()` 与 PowerShell `Is-Mine` 判据；三条删除
  路径统一为「名字只用来缩小查询范围，删不删看归属 + `$keep` 白名单」。
- 档位族（`_Schedule` / `_CatchUp`）从快照的清理名单里**移除** —— 它们是另一套功能
  的现役任务，以前会被快照顺手删掉；现在任何脚本里都不再出现这两个名字。
- `ensure_snapshot_tasks` 拆成 `sync_snapshot_tasks`（只补，启动/刷新用）与
  `apply_snapshot_tasks`（补齐 + 归属受限回收，显式动作用）。
- `_reconcile_gap` 未启用时返回空集：关闭状态不再"全部算多余"；`_maybe_reconcile`
  发现多余任务只写 `events.log` + 状态栏，**不删**。
- 删除留痕：脚本回传 `PRUNED=<任务名>`，`events.log` 记"回收 N 条（…）"；启动自检
  成功也写一行——事故当天要回答的第一个问题是"启动到底动了什么"，当时查不到。
- 真机验证：安装目录 exe 建的 6 条任务，从源码态跑回收脚本 → 一条未删；另造一条
  源码态任务 → 被正确回收并回传 `PRUNED`。

### 2026-11-30 · v2.08.1：启动不再删任务（一次真实的数据损失事故）

把 exe 单独复制到别的目录双击（旁边没有 config.json），程序会就地生成一份**空配置**；
而启动自检复用了 `ensure_snapshot_tasks`，它的规则是「未启用 / 没有计划 → 按前缀注销
全部」。结果：一启动就把**另一份安装**注册的 5 条计划任务连同对账任务全删了。
用户在任务计划程序里只看到空白，配置却一条没丢 —— 删除还是**静默**的，`events.log`
里连一行都没有。

- 新增 `snapshot_schedule.sync_snapshot_tasks()`：**启动专用，只注册、绝不注销**。
  未启用或没有计划时返回「启动不做任何改动」，一个写操作都不做。
- `_start_snapshot_auto_checks` 改走 `sync_snapshot_tasks`；`ensure_snapshot_tasks`
  保留给**用户显式动作**（关开关 / 删计划 / 保存配置），docstring 里写明它按前缀
  通配注销、会波及其它安装。
- 根因不只是"调错了函数"：任务名 `MonitorBrightness_Snapshot_<id>` **不含安装路径**，
  同机多份安装共享一个命名空间，谁都可能清掉别人的。「补齐」（幂等、可随时做）和
  「回收」（破坏性、需要明确意图）被同一个函数名 `ensure` 糊在了一起。
- 新增 4 条测试：未启用 / 零计划 → `unregister_snapshot_tasks` 一次都不许调；启用且
  有计划 → 走注册；接线防呆 —— 启动必须调 `sync`，且 `ensure` 不许被调用。
- 事故现场已按正式安装的 config 重建（`TASKS=5 / REGISTER_OK`），5 条计划与对账任务
  恢复，`NextRunTime` 正确。
- 问题记录：`docs/问题记录/startup-selfcheck-wipes-other-install.md`（旧 Python 文档，随 `v2.16.9` tag 归档）

### 2026-11-30 · v2.08.0：有图标了（exe / 窗口 / 托盘同一份）

以前这程序**一个图标都没有**：资源管理器里是 Windows 默认的空程序图标，任务栏和
Alt-Tab 是 Tk 的羽毛，托盘是代码里现画的 64px 圆点 —— 三处三种样子，还都跟"显示器
亮度"没有关系。

- **一份几何，两个产物**：`tools/make_icon.py` 用 pycairo 描述几何，直出
  `assets/icon.svg`（矢量源，改大尺寸/印刷从它改）+ `assets/MonitorBrightness.ico`
  （16/24/32/48/64/128/256 七档）。不做"手写 SVG 再转位图"：本机没有 cairo 运行时
  给 cairosvg 用，而**构建**也不该依赖一个 SVG 栅格化器 —— 打包只认 .ico 成品。
- **图形**：深色圆角底板 + 蓝色屏幕（与 UI accent `#0a84ff` 同族）+ 屏幕里的白色
  太阳。小尺寸单独做了降级（≤24px 去掉 8 根光线、太阳放大、支架加粗）：实测 8 根
  光线在 16px 下会糊成一团白斑，认不出来。
- **三处接上同一个文件**：exe 的 PE 资源（打包 `--icon`）、窗口与任务栏
  （`iconbitmap(default=…)`，之后的 Toplevel 一并继承，否则帮助/设置窗会退回羽毛）、
  托盘（PIL 读同一份 ICO 缩到 64px）。
- **资源缺失只降级不报错**：托盘退回原来的内存绘制，窗口图标直接跳过。图标是外观，
  不该拦住启动；但打包前会先校验 ICO 存在，缺了立刻报错，不等 PyInstaller 跑到一半。
- 新增 10 条测试：ICO 七档齐全、SVG 源入库、托盘取图与兜底、窗口设置走 `-default`、
  Tk 拒图标不抛、以及"`_start_gui` 真的调了 `_apply_window_icon`"（防写了忘了接）。

### 2026-11-30 · v2.07.1：刷新即对账（只在真不一致时才动系统）

在任务计划程序里手动删了任务、杀软清了任务、或任务被禁用，以前只有「保存一次」
或重启程序才会修回来。现在每次刷新状态都会顺手比对一次。

- **条件触发，不是每次都重写**：刷新拿到状态后，比「配置里应有的任务 id 集合」与
  「系统里真实存在的集合」。一致 → 一个写操作都不做（纯内存比对）；不一致 →
  后台跑一次对账，状态栏显示「缺 N 条 / 多 N 条，正在自动对齐…」，完成后写 events.log。
- **实测成本**（5 条计划 + 1 个对账任务）：单次 `Set-ScheduledTask` 98 ms、
  一次只读状态查询 1.9–2.7 s（v2.07.0 就有）、一次全量对账 6.5–7.0 s（大头是
  PowerShell 冷启动 1.4 s）。所以常态追加开销≈0，异常时一次性 7 s，全程后台线程。
- 若每次刷新都全量重建，每次刷新会多出约 7 s 的后台子进程（启动/保存/开关/执行
  各来一遍），还可能撞上正在运行的那条任务 —— 这是刻意避开的设计。
- 保护：启动自检（`_start_snapshot_auto_checks`）跑之前不对账，避免两路同时
  `Set` 同一批任务；对账进行中不重复触发；对账完成后只再读一次状态，不再递归对账。

### 2026-11-30 · v2.07.0：计划能不能信，一眼看得出来

以前"启用计划"之后只有一句汇总，看不清每条计划到底有没有真的落到 Windows 里、
上次跑成没跑成、下次什么时候；失败只闪一下状态栏，事后查不到。

- **每条计划显示真实状态**：`上次 11-30 21:00 成功 · 下次 12-01 21:00`。
  数据来自 `Get-ScheduledTaskInfo`（一次查询取回全部 Snapshot 任务，不逐条起进程），
  后台线程执行，不卡界面；读不到时显示「状态读取失败」，**不会伪装成"没有任务"**。
- **结果码翻译成人话**：`0x41303` 是「尚未运行」不是失败；`0x41301` 运行中、
  `0x41302` 已禁用、`0x41306` 被中止、`0x80070005` 拒绝访问；其它非零按
  「失败（程序返回 N）」或「失败（0x…）」展示。
  ⚠️ 任务计划程序的"成功完成"**不代表** action 成功，所以看的是 action 返回码。
- **每条计划加「执行」按钮**：走和到点执行同一条路径（`apply_snapshot_task`），
  立即验证不用改时间等一分钟。
- **失败一律留痕**：开关注册失败、计划执行失败/异常、CLI 未捕获异常都写
  `events.log`；CLI 崩溃堆栈另写 `error.log`（`--windowed` 下 stderr 不可见，
  以前这些原因会彻底丢失）。
- **退出码可区分**：`--apply-snapshot-schedule` 成功 0 / 失败或异常 1 /
  **没有可执行的计划 3**（以前是 0 —— 残留任务会"成功"地什么都不做）。
- **失败重试**：任务设置加 `-RestartCount 3 -RestartInterval 1min`。
  只给 RestartCount 不生效，必须两个一起给；亮度/拓扑幂等，失败多是瞬时原因。
- **每日对账任务** `MonitorBrightness_SelfCheck`（每天 03:10 跑
  `--ensure-snapshot-schedule`）：程序不常驻，靠它把「配置」和「Windows 里真实存在
  的任务」重新对齐；关闭计划时一并注销。它失败不影响主任务注册。

### 2026-11-30 · v2.06.1：修非 UTF-8 代码页下 CLI 中文输出整行消失

- 现象：`--selftest` 只剩档位表、`--diag` 只剩几行英文，含中文的行整行不见；
  本地正常，换个代码页就复现（英文版 Windows、`chcp 437`、CI runner 的 cp1252）。
- 根因：输出被重定向/管道捕获时，子进程 `sys.stdout` 用系统代码页，写中文抛
  `UnicodeEncodeError`，被 `_out` 的 `except Exception: pass` 吞掉 —— 不是降级成 `?`，
  是整行丢弃。那条兜底本意只保护 `--windowed` 下 `sys.stdout is None` 的情况。
- 修复：入口 `main()` 先 `_ensure_utf8_stdio()` 把 stdout/stderr 切成 UTF-8（`errors="replace"`）；
  `_out`/`_err` 改走 `_write_line()`，编码失败时用目标编码 `errors="replace"` 重写，
  字符降级但行不丢。`--windowed` 无控制台仍安全跳过。
- `PYTHONIOENCODING=cp1252 py monitor_brightness.py --selftest` 可本地复现/验证。
- 这同时是 GitHub Actions `repo-check` 自 v2.04.6 起一直红的原因（`CliSmokeTest` 两个用例）。
- 验证：301 tests 全绿（新增 3 条编码回归）；`--selftest`/`--diag` 在 cp1252 下输出完整。
  问题记录：`docs/问题记录/cli-output-swallowed-nonutf8.md`（旧 Python 文档，随 `v2.16.9` tag 归档）。

### 2026-11-30 · v2.06.0：布局模板与计划分开（模板可复用）

- 数据模型：`snapshot_tasks` 拆成 `snapshot_templates`（一组屏幕状态）与
  `snapshot_schedules`（时间 + 星期 + 引用哪个模板）。schema 10 → 11。
- **一个模板可被任意多条计划复用**：改模板，引用它的所有计划一起生效；
  换个时间不用重新抓取。面板分成「布局模板」「计划」两张卡片。
- 抓取只产生模板（不再带时间）；「新建计划」弹窗选模板 + 时间 + 星期。
- 删模板时若仍有计划引用，明确拒绝并列出占用的计划时间（用户确认的方案）。
- 旧数据自动迁移：**屏幕构成完全相同的任务合并成一个模板**（当前 4 条任务 →
  2 个模板 + 4 个计划），计划沿用旧 id，Windows 任务名和 CLI 参数不断裂；
  迁移幂等，已迁移过绝不覆盖。
- Windows 任务名由计划 id 决定，描述里写模板名；托盘摘要、状态文案都改为“计划”。
- 验证：298 tests 全绿（新增 3 条迁移测试）；本机真实配置迁移得到 2 模板 + 4 计划；
  面板与两个编辑器的无头冒烟、注册脚本语法解析均通过。

### 2026-11-30 · v2.05.5：快照编辑器按「显示器N」区分同型号屏

- 两块同型号显示器在 CCD 里的 friendly 完全相同（例如都是 `R27qe Gen2`），
  编辑快照时根本看不出哪一行是哪一块。
- 现在标题统一写成 `显示器2 · R27qe Gen2`，编号取自 GDI 设备名（`\\.\DISPLAY2`），
  与 Windows 自己的「标识」编号一致；虚拟屏显示为 `虚拟屏 · VDD by MTT`
  （它的 DISPLAY92 编号写出来只会更糊涂）。
- 取不到设备名的老快照回退为原来的名称，不会出现空标题。

### 2026-11-30 · v2.05.4：修虚拟屏无法单独「熄灭」

- 现象：控制板上虚拟屏有「熄灭」按钮，点了没反应，状态栏提示“拿不到这块屏的锚点，
  无法单独断开”。
- 根因：`selection_anchors()` 里有一行 `if r["vdd"]: continue`——它是给"勾选/批量"
  用的口径，单台动作沿用了同一个函数，于是虚拟屏永远拿不到锚点，`monitor_off`
  在取锚点这一步就返回了，根本没走到拓扑断开。
- 修复：`selection_anchors(..., allow_vdd=False)` 新增开关；单台动作先按默认口径取，
  取不到再用 `allow_vdd=True` 试一次，取到就说明是虚拟屏，随后的熄灭/接班都带上
  这个标记。是否虚拟屏改由 `anchor_is_vdd(anchor)` 现读拓扑判定，不信界面缓存。
- 顺带：主屏是虚拟屏时的交接路径（`_ask_heir`）也补上 `allow_vdd`，否则选完接班屏
  仍然摘不掉。
- 验证：真机“接回虚拟屏 → 熄灭”闭环通过；新增 3 条回归（锚点口径、行内熄灭重试、
  混合接回只写物理屏亮度）。292 tests OK。

### 2026-11-30 · v2.05.3：控制板可直接接回/断开虚拟显示器

- 主界面「显示器」区域：断开状态的虚拟屏也有「显示」按钮，点一下接回桌面
  （之前刻意不给按钮，理由是“归串流软件管”；但快照已经能控制它，两处口径必须一致）。
- 已经在桌面上的虚拟屏也有「熄灭」按钮，可单独摘掉。
- 逐台接回虚拟屏时**不写亮度**（无 DDC 背光），不会再刷一堆“写入失败”；
  混合接回时只给物理屏写亮度。
- 全局「熄灭屏幕」仍不触碰虚拟屏（避免串流画面直接黑），只有点名那一行的按钮才摘。
- 验证：真机 `screen_on_cfg(allow_vdd=True)` 接回 → 1920×1080@60 → `screen_off_cfg` 摘掉；
  289 tests OK。

### 2026-11-30 · v2.05.2：虚拟显示器纳入快照（可选分辨率/刷新率/主屏）

- 快照现在包含**虚拟显示器**（以前被 `not vdd` 过滤掉，串流布局表达不出来）：
  抓取会把"连着但断开"的 VDD 也列出来，可直接在快照里把它点亮。
- 编辑器中虚拟屏多一个**分辨率下拉**（如 `2560×1440 @60`），选项来自驱动声明的
  模式表（本机 VDD 实测 9 档，含 1920×1080 / 2560×1440 / 3840×2160 等）；
  主屏单选沿用原逻辑，虚拟屏可设为主屏。
- 执行：目标集合放开 VDD；多余屏允许摘 VDD（仅快照路径显式允许，保留“至少剩一块屏”护栏）；
  接回后用 `ChangeDisplaySettingsEx` 写入分辨率+刷新率；虚拟屏跳过 DDC 亮度。
- 虚拟屏**没有 DDC 背光**，编辑器不再给它亮度输入，执行时也不会写亮度。
- 拆分：`SnapshotEditor` 移到 `ui/snapshot_editor.py`（`ui/sheets.py` 越过 700 行红线，
  且 ui 层不许 import hw，模式清单改由 app 层注入）；`_coerce_snapshot_tasks` 拆出单屏函数。
- 配置 schema 9→10（每块屏新增 `dev` / `vdd` / `hz`）。
- 验证：真机接上 VDD → 切 1920×1080@60 与 3840×2160@60 各一次 → 恢复断开；
  编辑器无头冒烟（9 个模式、亮度控件对虚拟屏不出现）。287 tests OK。

### 2026-11-30 · v2.05.1：一条快照一个计划任务 + 三处稳定性修复

- **计划任务改为「一条快照一个任务」**：`MonitorBrightness_Snapshot_<id>`，action 带
  `--apply-snapshot-schedule <id>`。解决两个老问题：同分钟多个快照只跑第一个（K-01）、
  睡眠后 `StartWhenAvailable` 补跑永远匹配不上（K-02）。配置新增稳定 `id`，schema 8→9。
- 注册时清掉不在配置里的旧任务（含 v2.05.0 的单任务与旧档位任务），改 id/删任务不留残骸。
- 修 P-32：启动自检失败不再弹模态框，只写状态栏 + `events.log`。
- 修 P-34：启用开关在注册失败时回滚配置与界面，不再出现“界面已启用、任务不存在”。
- 修 P-33：新增 `topology_index_map()`，抓快照亮度按锚点逐一取下标，不再靠两个序列同序。
- 修 P-36/P-37：删掉 `ensure_snapshot_tasks(force=)` 空参数；状态文案按 `days` 算下次触发。
- 验证：真机注册两条（Daily / Weekly）+ 删除残留清理 + 全部注销；282 tests OK。

### 2026-11-30 · v2.05 场景走查（18 条素材）

- 按 `scenario-walkthrough` v3 走完快照任务全链路（抓取 → 编辑 → 注册 → 到点执行）：
  16 条通顺、2 条不通；产出 `capabilities-v2.05.md` / `scenarios-v2.05.md` /
  `report-v2.05.md`。
- **修 P-31（🔴）**：抓取时 DDC 读不到亮度，`bright.get(a, 50) or 0` 会记成 0，
  到点执行把这块屏真的写到 0 亮度（用户侧就是“屏幕瞎了”）。改为读不到记 50，
  并补两条回归（读不到 → 50、读到 30 → 30）。
- 记录待确认项：P-32 启动自检失败弹模态框、P-33 锚点与下标靠顺序对齐、
  P-34 开关启用后注册失败不回滚；K-01/K-02（同分钟多任务、跨分钟补跑）
  由文档已知限制升级为“代码证实 + 建议单独立项”。

### 2026-11-30 · 测试卫生：单测不再写真机计划任务

- 修 `StartupCheckTest.test_consistent_task_returns_without_rebuild`：
  `ensure_task_registration` 在 R3-2 已沉到 `schedule.py`，原用例只改
  `monitor_brightness` 的绑定，打桩不生效 —— 真实 `task_match_reason()`/`register_tasks()`
  被执行，跑一次单测就在本机凭空注册 `MonitorBrightness_Schedule` / `CatchUp`
  （触发器 08:30 / 21:00，到点会套用档位改亮度/熄屏）。现改用 `patch_any()`
  覆盖所有持有该名字的模块。
- 加护栏：`tests/support.py` 在测试进程内拦掉 `subprocess.run` 的 powershell/pwsh 调用，
  忘记打桩会立刻报错并给出修法，而不是静默改本机任务。
- 修模块级夹具失效：`setUpModule`/`tearDownModule` 只写在 `tests/support.py`，
  而 unittest 只调用**被加载模块**的同名钩子，自 11-28 P1-8 拆分起这层
  “配置/日志路径隔离”从未执行；现于 `test_core` 与各 `cases_*.py` 显式再导出。
- 效果：265 条测试全绿（13.4s，原 17.1s）；跑前/跑后本机计划任务快照均为空。

### 2026-11-30 · v2.05.0：快照任务替换每日定时

- 新增 `snapshot_tasks`：抓取当前亮灭/亮度/主屏/位置，编辑后按每日或指定星期执行。
- 位置不再输入坐标：每块屏选「左侧/右侧 + 上对齐/下对齐」；主屏固定在 `(0,0)`，
  应用时计算坐标写回 CCD，再写每屏亮度。
- 新增「快照任务」面板：抓取当前为新任务、编辑、删除、立即执行、启用开关。
- 旧 `MonitorBrightness_Schedule` / `CatchUp` / 遗留任务全部注销；新的
  `MonitorBrightness_Snapshot` 一项任务挂所有触发时间。
- 启动自动对齐任务定义并清理旧任务；托盘/帮助/CLI 同步切换。
- 配置 schema 7 → 8，旧 `slots` 仅兼容读取，界面不再使用。

### 2026-11-30 · v2.04.6：显示器亮度/名称与恢复按钮位置

- 每台显示器行增加独立的“当前亮度 xx%”大字（11pt 加粗强调色），启动探测后自动刷新。
- `\\.\DISPLAY1` / `DISPLAY1` 在界面上统一显示为 `显示器1`。
- 「恢复双屏」从底部独立行移到“屏幕亮着”右侧、检测按钮上方，改为主按钮配色。
- 倒计时/取消仍在标题行右侧就地显示。

### 2026-11-30 · 取消独立 VDD 安装包

- 按用户决定，移除 `vdd-installer/` 附录程序与 GitHub Release 的 `VDD-Setup-*.zip` 资产。
- 主程序原有 VDD 识别/串流拓扑保留；VDD 部署不再由本项目管理，也不再做安装验证。

### 2026-11-30 · v2.04.5：兜底判定收紧

- `restore_all_monitors_default()` 有物理屏时要求**全部 connected 物理屏 ACTIVE** 才返回成功；
  只有纯 VDD 环境才接受任意活动输出，避免只恢复一块屏就误报成功。
- 其它同 v2.04.4：无预检、失败默认扩展兜底、源码 `APP_DIR` 修正。

### 2026-11-30 · v2.04.4：恢复流程收口 + 源码路径修正

- 「恢复双屏」不再调用任何预检函数，只判断快照文件是否存在；损坏快照也进入倒计时，
  由恢复流程统一兜底。
- 删除已无调用方的 `validate_only` 参数与对应分支。
- 兜底检查 `DisplaySwitch.exe` 返回码，并至少等到一块物理屏 ACTIVE；纯 VDD 环境
  才接受任意活动输出。
- 源码运行的 `APP_DIR` 改为仓库根目录（原先是 `core/`），与 exe 的“程序同目录”
  语义一致；设置页路径同步正确。

### 2026-11-30 · v2.04.3：恢复双屏预检失败自动兜底

- 「恢复双屏」按钮只检查快照文件是否存在；按钮倒计时不再被硬件差异或预检挡住。
- `SDC_VALIDATE` 拒绝、`SetDisplayConfig` 写回失败、或快照损坏时，自动执行
  `DisplaySwitch.exe /extend`，把所有已连接显示器按各屏首选模式恢复。
- 兜底不依赖记住的原始 CCD 字节；主屏由 Windows 决定，分辨率/刷新率用默认首选。
- 新增 `restore_all_monitors_default()` 与对应单测。

### 2026-11-30 · v2.04.2：修复「恢复双屏」总是报错

- 根因：`save_default_layout()` 记录的是 `QDC_ALL_PATHS` 全量 path（本机 233 条），
  但 `_layout_snapshot_error()` 的上限写死 32；「记住」能成功，「恢复」预检必然报
  “默认布局快照与当前显示器结构不符”。
- 上限放宽到 4096 paths / 4096 modes；仍保留形状与 hex 长度校验，防止畸形 JSON
  直接分配 ctypes 数组。
- 「记住当前显示器布局」成功后增加明确提示，不再只靠按钮短暂变字。
- 用本机真实 `dist\default_layout.json`（233 paths）复验：形状检查为空、`SDC_VALIDATE`
  预检通过。

### 2026-11-29 · v2.04.1：设置页显示真实配置目录

- 设置 → 关于里的「配置位置」原来写死 `%APPDATA%\MonitorBrightness`，与实际便携化路径不符。
- 改为显示 `CONFIG_DIR`：exe 同目录可写时显示 exe 所在目录；不可写时显示回退的 `%APPDATA%` 目录。
- 版本行与配置目录拆成两行，长路径自动换行。

### 2026-11-28 · v2.04.0：单一拓扑熄灭/点亮（破坏性变更）

用户决定只保留拓扑路径：**移除 DDC 单屏待机、系统级整组熄灭、`0x60` 快速点亮与整条唤醒阶梯**。
熄灭/点亮现在只通过 CCD 把显示器从 Windows 桌面拓扑断开/接回；亮度仍走 DDC/CI `0x10`。

**破坏性变更**
- 删除 `hw/power.py`（449 行）：不再写 `0xD6` 电源值、不再发 `SC_MONITORPOWER` 广播、不再切信号源。
- 配置键 `screen_off_method` / `ddc_allow_undeclared` / `wake_fast_flip` / `wake_switch_input` 移除；
  `CONFIG_VERSION` 6 → 7，旧键在读取时丢弃且不回写。
- 设置页、帮助页、README、使用指南同步为单一拓扑路径。

**修复（scenario-walkthrough 三轮，6 项）**
- W-01：拓扑已全亮时，定时/全局「点亮」跳过亮度，CLI 退出 1；noop 也按目标屏写亮度。
- W-02：活动行不再用 DDC 回读伪造「显示」按钮，活动行只给「熄灭」。
- W-03：拓扑熄灭 noop 不再被误报为失败。
- W-04：忙时「显示」排队保留锚点，补执行不会点亮错误的屏。
- W-05：断开行「显示」noop 不再停在“正在启用显示器…”。
- W-06：定时 off 目标态已达成时不再把任务标失败。

**验证**
- 260 条测试全绿；覆盖率 66%；Ruff（含 tests）通过；`check_missing_names` 退出 0。
- `_build.py` 打包通过，exe `--selftest` 通过；不包含本机 `config.json` / `diag.log`。

### 2026-11-27 · v2.03.1：滚轮改成进程级路由（修验收发现的回归）

用户验收反馈："滚轮无法控制上下滑块。"

- **根因不是没绑，是有人把它清掉了**：`Sheet.close()` 和 `ScrollArea` 的
  `<Leave>` 都调 `unbind_all("<MouseWheel>")`，而 Tk 的这个 API 会清掉
  **所有**绑定。于是「开一次设置页再关掉 → 主界面滚轮永久失效」。
  这是 P-27 那次修复（改成 bind_all）引入的副作用。
- **改法**：新增 `_route_wheel` + `install_wheel_router(root)`，
  整个进程只绑一次、永不解绑；可滚容器在自身上挂 `_wheel_target` 标记，
  路由沿 `master` 链往上找最近的。容器返回 `False`（内容放得下）就继续往上找，
  不吞事件。
- `ScrollArea` 不再依赖 `<Enter>`（P-27 的老问题：鼠标直接进子控件时不触发）。
- 回归锁：`WheelRouterTest` 三条，其中一条用 AST 扫描源码，
  **禁止任何 `unbind_all` 调用**再次出现。
- 单测 209 → 212。

### 2026-11-27 · v2.02.1：补 DPI 感知声明（解决非 100% 缩放模糊）

- 程序原先**没有 DPI 感知声明**，Windows 把窗口当"低 DPI 老程序"做位图拉伸：
  125%/150% 缩放下字体发虚、边框毛糙（多来源一致结论）。
- 在 `import tkinter` **之前**调用 `SetProcessDpiAwareness(1)`（Win7 回退
  `SetProcessDPIAware`）。用**系统级**而非 per-monitor：Tk 8.6 不响应
  `WM_DPICHANGED`，开 (2) 跨不同缩放屏会错乱甚至崩溃，多个来源都建议 Tk 不要开。
- 配套 `apply_tk_scaling(root)`：`tk scaling = 系统缩放百分比 / 75`
  （100%→1.333、125%→1.667、150%→2.0），在建控件前设置，否则字体小一号。
- 验证：进程 DPI 感知级别从 **0（不感知）→ 1（系统级）**；
  本机 100% 缩放下 `tk scaling` 保持 1.333，界面尺寸无变化。
- 178 单测全绿。

### 2026-11-27 · v2.02.0：定时档位可以只在指定星期生效

用户要求："希望计划任务可以选择星期几。"

- **数据**：档位新增 `days`（1=周一 … 7=周日，空=每天）。`normalize_days`
  统一归一并把"选满 7 天"折叠成空，所以**旧配置无需迁移**（没有这个字段=每天）。
- **触发器**：`days` 非空时注册 `New-ScheduledTaskTrigger -Weekly -WeeksInterval 1
  -DaysOfWeek Monday,Wednesday,...`；空则仍是 `-Daily`，与旧版注册结果逐字一致。
  已用真实任务计划验证：注册出的 XML 是 `ScheduleByWeek/DaysOfWeek`，与解析器匹配。
- **执行**：`apply_schedule` 先按 `datetime.now().isoweekday()` 过滤档位再判档。
  这是第二道防线——登录校准任务和卸载残留任务不经过 Weekly 触发器。
- **任务比对**：`task_match_reason` 新增触发星期比对（`_slot_trigger_fingerprint`
  vs `_xml_trigger_fingerprint`），改星期会触发重建；"全 7 天"与"每天"判为等价，
  避免每次启动都误重建。
- **下次运行**：`_next_run_text` 支持 `days_by_min`，按真实星期推算（周五看
  "仅周一"的档显示「周一 08:30」，不再说成"明天"）。
- **UI**：`SlotEditor` 新增「重复」7 按钮（`WeekdayPicker`），选中高亮；
  下方实时显示「生效于：工作日」。时间段行只在非"每天"时标出星期。
- 单测 170 → 178（`WeekdayScheduleTest` 8 项）。

### 2026-11-27 · v2.01.25：「记住」按钮加就地回执

用户反馈："记住显示器没有反馈，不知道是否成功。"

- **根因不是没写反馈**：`remember_layout` 一直有 `status_var.set(...)`，
  但**设置弹层是模态的、盖住主窗口的状态卡**，用户根本看不见。
- 修法：结果直接显示在按钮自己身上 —— 成功变「已记住 ✓」（1.8 秒后复原），
  快照失败变「快照失败」（2.6 秒）。弹层先被关掉时静默跳过，不抛异常。
- 单测 +1（`test_remember_btn_flashes_result`），169→170。

### 2026-11-27 · v2.01.24：第 4 轮走查（默认值变更影响）

默认熄灭方式改成 topology 属高风险改动，按 B6 变更影响分析走查 6 条受影
响链路（定时熄灭、CLI、主界面全选熄灭、逐台熄主屏、定时带亮度、首次检测）。

- **S-40/41 无人值守熄灭**：`topology_off(indices, cfg)` 不传 heir →
  `topology_plan_off` 走自动选择（优先物理屏，其次 VDD），不需要弹窗 ✅
- **S-42 全选熄灭**：有 VDD → 进入串流形态（只留 VDD）；无 VDD → 明确报
  "断开后一块屏都不剩"，拒绝黑屏 ✅
- **S-44 定时带亮度**：topology 下跳过亮度（inactive 屏读不到），点亮时在
  接回后写 ✅
- **P-31 🟡（已修）**：`_first_run_detect` 把 `monitors: []`（=全部）写成
  `[0,1]`，以后插新屏不会自动纳入。改为**只写 anchors**，不动
  `monitors`/`monitor_ids`——锚点只负责"认得住屏"，不承担"范围"语义。

**风险提示（已按官方文档/源码交叉验证，纠正此前口头说法）**：
远控会不会黑屏，取决于**它抓的那块输出还在不在线**，不是"物理/虚拟"之争。
- 抓「主显示器」或自带虚拟屏的（Sunshine 默认选默认显示器；ToDesk 官方说明
  虚拟屏开启后"原显示器会显示黑屏"、远程正常）→ 拓扑断开后主屏已交给在线
  虚拟屏，**画面正常**。
- 只有把输出名**写死**成被断开的物理屏（如 Sunshine `output_name = \\.\DISPLAY1`）
  才会失败。
- **Win 11 24H2 已知回归**：选中显示器离线/断电会让 DXGI 整体初始化失败
  （Sunshine issue #5673、24H2DummyFix）。所以"一定留一块在线屏"才是关键，
  默认拓扑反而确定性最高；DDC 待机在深度睡眠面板上也可能触发该问题。
- 依据：微软 DXGI `DuplicateOutput` 文档（per-output、模式变更使 duplication 失效）、
  Sunshine `output_name` 文档、ToDesk 帮助中心「虚拟屏」、24H2DummyFix。

### 2026-11-27 · v2.01.23：默认熄灭方式改为「拓扑断开」

用户："设置应该是默认拓扑断开的。"

- `SETTINGS` 里 `screen_off_method` 的 `default` 从 `ddc` 改为 `topology`。
  理由：这条路只改 Windows 拓扑、不碰面板电源，唤不回的风险最低；本机面板
  能力串不声明 `0xD6=2`，ddc 那条路本来也要"明知有风险"的授权才能走。
- 设置页 Segmented 的 fallback 从硬编码 `"system"` 改为跟 `SETTINGS` 默认值走。
- **不动** `load_config` 里"system 且未授权 ddc → ddc"的反向恢复：那是撤销
  v1.9.0 误迁移的历史逻辑，恢复的是用户原本的选择，与默认值无关。
- 测试：默认值断言改为 topology；两处依赖默认 ddc 的用例改为显式指定模式
  （测的是特定路径，不该依赖默认值）。

### 2026-11-27 · v2.01.22：第 3 轮走查（交互与刷新遗漏，4 项）

按 `scenario-walkthrough` 第 3 轮：回归重走 + 探索会话
（charter「弹层与托盘交互」）。本轮全是 🟡/⚪，无 🔴。

- **P-27 设置页滚轮失灵**：滚轮靠 Canvas 的 `<Enter>` 才 `bind_all`，鼠标从
  外部直接进到 Label/Frame 上时 Canvas 收不到 Enter（Tk 事件不冒泡）→
  只能拖滚动条。改为 `show()` 时 `bind_all`、`<Destroy>` 时解绑；
  无滚动条时不吞滚轮。
- **P-29 切换熄灭方式不重建列表**：`apply_off_method` 只 `probe_screens`，
  ddc→topology 后看不到可接回的物理屏。补 `refresh_monitors(silent=True)`。
- **P-30 托盘唤起不刷新显示器**：`_tray_show_main` 只 deiconify+lift，
  窗口在托盘期间拔插屏/开关串流后打开还是旧列表。补刷新 + 探测。
- **P-28 "Generic PnP Monitor" 被当名字**：CCD 查询失败时 desc 兜底成
  驱动占位名。`display_name_for_row` 过滤该占位名（VDD 分支同样处理）。

三轮总计：27 个问题、8 个 🔴 全修、单测 150→169、坑库六类根因。
停止理由：达到技能"轮次上限 3 轮"，残余风险见 `docs/walkthrough/report.md`。

### 2026-11-27 · v2.01.21：名称秒显真名 + VDD 始终列出 + 打包目录固定

用户截图（20:05）：显示器只剩"显示器 0/1"、VDD 不见、状态栏提示旧配置。
走查后确认这三个现象同一个根因：**新目录没有 config.json**。

- **根因（实测，非推断）**：`monitor_model()` 走 DDC 读 EDID，两块屏
  **6213ms**；旧配置里有 `models` 缓存所以秒显型号，配置一重置就只能
  先显示"显示器 0"。VDD 则是 `refresh_monitors` 只在 topology 模式才探测
  断开屏，默认 ddc 模式下整条列表为空。
- **名称秒显**：`refresh_monitors` 改为**任何模式**都调 `ccd_probe_topology()`
  （实测 0.5ms），填 `_ccd_names`；`display_name_for_row` 在型号缓存未到位时
  用 CCD friendly（"R27qe Gen2"）兜底，不再显示"显示器 N"。
- **VDD 始终列出**：ddc/system 模式也把虚拟显示器列进 `topo_inactive`
  （灰显、无按钮、副标题说明"由串流软件管理"）。物理断开屏仍只在
  topology 模式列（只有该模式能接回）。
- **打包目录固定为 `dist`**：不再每次建 `dist_v201xx`。配置便携化后，
  换版本目录就等于配置丢失（用户每版都要手动拷）。现在覆盖 exe、配置与
  日志原地保留，双击同一路径即最新版。历史版本请先整目录复制再打包。
- 已把 `%APPDATA%` 的旧配置与布局快照复制到 `dist/`（源文件保留不删）。

### 2026-11-27 · v2.01.20：走查待决策项处理（不自动迁移 + 恢复并发护栏）

用户决策："② 不自动迁移，这个迁不迁移的也不重要，每个电脑都不同。"

- **P-21 改为不自动迁移**：删掉 `_migrate_old_config()` 与 main 里的调用；
  `save_config` 也不镜像回 APPDATA（配置只有程序目录这一份）。
  新增 `old_config_present()`：程序目录没有配置而 APPDATA 有时，启动后
  状态栏提示一句（含路径），由用户自己决定要不要拷，并记入 events.log。
- **P-22 恢复双屏并发护栏**：倒计时到点时若 `_busy`（用户刚点了熄灭/点亮），
  直接取消并提示"有屏幕操作正在进行"，避免两个任务同时改拓扑、
  `_busy` 归属错乱（先完成的先把按钮启用了，另一个还在跑）。
- **P-24 单测隔离**（走查时自查发现）：`TempConfigCase` 与 `setUpModule`
  都把 `_LEGACY_CONFIG_DIR` 一起指到临时目录 —— 否则任何碰到
  `save_config` 的用例都会写进用户**真实的** APPDATA 配置。
- 单测：删除迁移用例，新增"保存不碰旧目录""旧配置只报告不复制"两项，166→167。

### 2026-11-27 · v2.01.19：按 scenario-walkthrough 走查修复 4 项

用户："使用仓库里的抽查技能，对程序走查吧，又是反复的小错误。"
按 `workbuddy-skills/skills/scenario-walkthrough` v3 做变更影响分析
（v2.01.11→工作区 +687 行、24 个新函数），走查 9 条新链路，发现 6 个问题。

**已修 4 项**：
- **P-18 🔴 VDD 名称修复无效**：v2.01.12 用 DDC 的 `desc` 取名，真机实测
  `desc` **恒为 "Generic PnP Monitor"**。改 `App.ccd_friendly()` 优先取 CCD 的
  `monitorFriendlyDeviceName`（"VDD by MTT"），desc 仅兜底。
- **P-23 🟡 首次检测把单选改成全选**：`_first_run_detect` 无条件全选，老配置
  缺锚点时用户的选择被静默改掉。改为先 `resolve_monitors(cfg)`，[] 才全选。
- **P-20 🟡 Tooltip 覆盖按钮 hover**：`bind` 不带 `add="+"` 替换了自绘 Button
  的 `<Enter>`，按钮不再高亮。四个事件全部追加绑定。
- **P-19 🟡 恢复双屏误报失败**：快照含 VDD 时 `allow_vdd=False` 把目标过滤掉，
  永远等不到确认。验证前按当前拓扑剔掉 VDD 锚点。

**待决策 2 项**（见 `docs/walkthrough/report.md` 第 2 轮）：
- P-21 便携化后换 `dist_*` 目录，配置从 APPDATA 旧快照迁移 → 回退。
- P-22 倒计时到点与屏幕动作理论上可并发（低概率）。

坑库新增第 5 类根因「修了名字却没修名字的来源」：显示/提示/默认值类改动
必须打印真实取值验证，不能只读代码。单测 164 → 166。

### 2026-11-27 · v2.01.18：修交接弹窗候选少一个（截图实证）

用户 19:46 截图：3 块屏（主屏 Legion R27qe Gen2 active + 物理屏 R27qe Gen2
断开 + VDD 断开），点主屏「熄灭」的交接弹窗里**只有 VDD 一个候选**，应该 2 个。

**根因（纯函数精确复现，非猜）**：
`selection_anchors([主屏])` 按 `gdi` 匹配锚点，但没排除 inactive 行。物理屏断开后
没有 ACTIVE path，折叠后残留的 gdi 和主屏撞名（都是 DISPLAY1），于是主屏和断开屏
**都被命中** → `topology_heir_candidates` 的 skip 把两块都排除 → 候选只剩 VDD。
复现脚本输出：命中 `['A1','A2']`、候选 `['VDD']`，与截图完全一致。

**修法（依据微软官方文档 DISPLAYCONFIG_PATH_ACTIVE = "路径处于活动状态且是
桌面的一部分"）**：`selection_anchors` 匹配时加 `if not r.get("active"): continue`，
只认 ACTIVE path 的 gdi。修复后：命中 `['A1']`、候选 `['A2','VDD']` 两个。

单测 +1（`test_inactive_screen_with_same_gdi_does_not_steal_anchor`），163→164。

### 2026-11-27 · v2.01.17：配置便携化 + 首次启动自动检测

用户："配置文件的路径是程序所在文件夹吗""第一次打开需要自动刷新显示器"。
两项都要（用户明确选"改到程序文件夹"和"两个都要"）。

**配置便携化**（检索依据 SO #4897525：便携版配置放程序根目录是标准做法）：
- `CONFIG_DIR` 改为程序目录（可写时），不可写（Program Files/只读介质）才
  回退 `%APPDATA%` —— 和日志同策略。现在 `config.json`、`default_layout.json`、
  三个日志都在程序同目录，整个目录拷走就能用。
- 旧配置迁移：首次运行把 `%APPDATA%\MonitorBrightness` 下的 `config.json` 和
  `default_layout.json` **复制**到程序目录（SO #37822688 的一次性 Upgrade 标志
  模式：只在目标不存在时复制、不覆盖、旧的保留留后路）。仅 `main()` 调用，
  单测无副作用。
- `.gitignore` 新增 `config.json` / `default_layout.json` — 用户配置绝不入库。

**首次启动自动检测**（检索依据 SO #20577621 / #49682006：`after_idle` 是
Tk 官方推荐的"窗口显示后再初始化"做法，Bryan Oakley 也推荐）：
- 启动时若配置里 `monitor_anchors` 为空（首次打开），用 `after_idle` 补一次
  全量 `probe_screens()`，并把当前检测到的显示器锚点/index/设备名写进配置。
- 之前锚点只在用户手动勾选时才存，首次打开配置里 anchors 是空的，定时/熄灭
  逻辑只能靠纯 index 兜底，换屏或重排后会认错屏。

单测 +1（`test_migrate_old_config_copies_without_overwrite`），162 → 163。

### 2026-11-27 · v2.01.16：修复悬停气泡"有的显示、有的不显示"

用户报："悬停没有正确显示""有的有显示 有的没有"。按要求先检索交叉验证
（StackOverflow #12356068 Bryan Oakley：**事件不向父控件传播**；
#39551850：绑在 Frame 上的 Enter/Leave 不触发、绑子控件才行；
#9135302 / #69869659：模态/置顶父窗口下 tooltip 要加 `-topmost`），
再按可信结论修，不靠猜。

- **根因 1**：v2.01.15 把 `<Enter>` 绑在 `row` 这个 Frame 上，但 Tk 事件
  **不冒泡**——鼠标停在里面的 Label/Switch 上时父 Frame 收不到。修法：
  `Tooltip.bind_tree()` 递归给整棵子控件树绑定；`Sheet.row` 在 builder
  之后调用（此时子控件才建好）。
- **根因 2**：设置弹层是 `grab_set()` 模态窗口，气泡 Toplevel 没设
  `-topmost`，被模态窗口按 Z 序压住——这就是"有的能看到有的看不到"。
  修法：气泡加 `attributes("-topmost", True)`。
- 单测：新增 `test_tooltip_on_child_widget`（断言 bind_tree 覆盖子树，
  不用 event_generate + 固定 update 轮数，避免 CI flake）。159→162。

### 2026-11-27 · v2.01.15：设置说明改成悬停气泡

用户："设置里面太多说明文字了，修改成鼠标移动到菜单，弹出说明显示。"

- 新增 `Tooltip` 类：鼠标停在控件上 400ms 后弹深色气泡，跟随鼠标、超出屏幕
  自动翻边；Enter/Leave/按下/失焦都会正确显示或销毁，不留残影。
- `Sheet.row` 新增 `tip` 参数：给了 tip 就不显示 `sub` 文字，说明全部藏进
  气泡；不传 tip 的调用（如 HeirSheet 的候选说明）行为完全不变。
- 设置页 9 处说明 + "熄灭方式"三种方式的解释 + "三个快捷按钮的值" 全部
  改成悬停气泡。
- 正文高度 **869px → 636px**（再降 27%）；滚动条封顶同步 650 → 520px，
  保证滚动条仍明确出现（用户要"有滑动条"）。
- 单测 +2（`TooltipTest`）：气泡显示/隐藏/文字正确、row 传 tip 藏 sub。
  150 → 161。

### 2026-11-27 · v2.01.14：设置页紧凑化 + 滚动条封顶 650px

用户："设置页重构一下，太长了，而且空间占用太多了。也没有滑动条。"
（后者是因为他还在跑 v2.01.12；但这轮把"太长/太松"也一并解决了。）

**紧凑化**（只改布局，不删任何功能）：
- `Sheet.row` 的 `pady` 9 → 4；副标题 `wraplength` 加到 `width-130`，少换行。
- `Sheet.section` 的标题 pady (14,6) → (9,3)（5 个分区省 ~90px）。
- 删掉设置页"熄灭方式"下 4 行说明（和「说明」页完全重复），改成一句
  "各方式区别见「说明」"（省 ~70px）。
- "关于"区 5 行 → 3 行：版本与配置路径合并；诊断开关和「日志/导出」
  两个按钮并排一行。
- 窗口宽度 440 → 480。

实测正文高度 **1232px → 869px**（降 29%）。

**滚动条**：用户要"要有滑动条"，封顶从 `screenheight-220`（本机 1220px）
改成 **650px**（下限 400）。现在设置正文 869px > 650px，滚动条明确出现、
窗口更矮；交接弹窗内容小（237px）不受影响，仍无滚动条。

### 2026-11-27 · v2.01.13：设置弹层滚动条 + 移除全局热键 + 修行变量覆盖

- **设置菜单滚动条**：`Sheet` 正文原来只是裸 Frame（文档却写着"带滚动正文"），
  设置项一多底部就点不到。现在所有弹层正文统一包一层 Canvas + 垂直滚动条，
  高度按屏幕封顶（`screenheight - 220`），超出才出滚动条、支持鼠标滚轮。
  实测设置正文 1232px > 封顶 1220px，滚动条正确出现。
- **移除全局热键**（用户要求"取消不要了"）：删掉设置项、启动监听、
  `RegisterHotKey` 线程、托盘/退出清理、配置 key；自动复亮的队列信号从
  `hotkey` 改名为通用的 `screen_action`（功能不变）。旧配置里残留的
  `screen_hotkeys` 字段会被 `load_config` 忽略，不报错、不迁移。
- **修行变量覆盖**：`MonitorPanel.rebuild` 里我把局部变量 `row`（那一行
  tk.Frame）覆盖成名称字典，导致 `self.mon_rows[i]` 存了错东西。虽然目前
  `mon_rows` 只写不读、没造成可见故障，但属于埋雷，改名 `name_row` 修掉。

> **交接弹窗候选数（用户报"3 块屏、出错那次只显示 1 个"）**：本轮未能复现 ——
> 真机只读探针显示三块屏都 connected，`topology_heir_candidates([主屏锚点])`
> 实返 2 个候选（正确值），`HeirSheet` 渲染正常。日志 18:38 的三次交接都成功。
> 按仓库规则"只修被复现的 bug"，**没改候选过滤逻辑**。改了两处零风险的辅助：
>  1. `_ask_heir` 加 `dlog("app.heir_prompt", ...)`：记录候选数与每块的
>     anchor/vdd/active，下次出错看 diag.log 就知道是不是当时
>     `targetAvailable=False`（串流软件停了）还是查询失败；
>  2. HeirSheet 给物理屏候选加序号（"物理显示器 1/2"），两块同型号屏
>     friendly 都叫 "R27qe Gen2" 时不再分不清。

### 2026-11-27 · v2.01.12：「恢复双屏」按钮（倒计时可配）+ 修 VDD 当主屏时名称错位

**起因**：用户把物理屏全断开串流后，屏幕无法恢复，要求加一个"点一下、倒计时后
自动恢复默认双屏"的按钮；同时指出虚拟显示器当主屏时名字显示错。

**恢复双屏**

- 状态卡新增「恢复双屏」按钮。点击 → 先做 `SDC_VALIDATE` 预检（不碰桌面）→
  倒计时（默认 10 秒，设置 → 熄屏 → 「恢复双屏倒计时」可改 0~120）→ 到点整份
  CCD 快照写回。倒计时期间按钮显示剩余秒数、右侧出现「取消」；最小化到托盘会
  自动取消，不在用户看不见时偷偷恢复。
- 默认布局快照与 `monitor_positions` 一起记：**只在用户主动点「记住布局」时写**
  （`%APPDATA%\MonitorBrightness\default_layout.json`），不自动覆盖。理由同
  v2.01.11：交接主屏那一刻的布局不是用户摆的。
- 为什么整份写回而不是逐个 `topology_on`：VDD 占着 (0,0) 时逐个接回会把物理屏
  挤到桌面最右（17:40 的 diag.log 实证 `saved_positions` 全 (0,0)、
  `layout=[[0,0,1920,1080]]`）。整份快照同时做到接回两屏 + VDD 退场 + 摆回原位。
- 校验旗标坑：`SDC_VALIDATE` 必须与 `_CCD_APPLY_FLAGS` 完全同一套，只把 APPLY
  换成 VALIDATE；漏掉 `SAVE_TO_DATABASE` 会 rc=87 假失败（真机验证抓到并修）。
- 快照长度不符 / 校验被拒 → 一个 `SetDisplayConfig` 都不发，直接报错让用户
  重新「记住布局」。

**VDD 名称错位**

- 证据：配置 `models={"0":"Legion R27qe Gen2", ...}` 按 index 存；
  diag.log 18:38:43 `topo.off.handover heir=1589A778.../VDD`（VDD 接班成主屏）
  后它成为 index 0，界面就套用了物理屏的型号名。
- 修复：抽纯函数 `display_name_for_row()` —— VDD 行永远用自身 friendly 名
  （"VDD by MTT"）或"虚拟显示器"，不读 `mon_models[index]`；
  `_fetch_models` 也不再给 VDD 缓存型号，防止旧配置残留串味。
- 单测：`VddNameTest` 4 项、`DefaultLayoutTest` 5 项。合计 150 → 159。

> 注意：新用户第一次用要点一次「记住布局」才会生成默认布局快照，
> 「恢复双屏」在此之前会提示"还没记住默认布局"。

### 2026-11-27 · v2.01.11：位置记录不再被交接污染 + 「记住布局」 + 虚拟屏不给按钮

用户："你看看日志，现在出 bug 了。"

**日志还原（17:36~17:38）**

```
17:36:36 断开主屏 A2，交接给 A1（当时 A1 是断开的）
         → 记录 A2 = (0,0)        ← A2 被交接挪到原点，这是"被迫的位置"
17:36:43 断开新主屏 A1，交接给虚拟屏 VDD
         → 记录 A1 = (0,0)        ← 同样
17:38:33 接回 A1 → 记录 (0,0)，但 VDD 占着 (0,0)，退到 1920
17:38:39 接回 A2 → 记录 (0,0)，也退到 4480
         最终：VDD(0,0) + A1(1920) + A2(4480)，三块屏并排挂着
```

根因：**位置记录会被交接污染**。交接主屏必然把接班屏挪到桌面原点，
那一刻的"真实位置"不是用户摆的；照它记下来，下一次接回就再也回不去了。

**改动**

1. 位置记录**不再自动覆盖**：断开时只在"没有记录"时补一条，已有的不动。
   用户想更新布局，用新入口 **设置 → 熄屏 → 「记住当前显示器布局」**
   （`remember_layout_snapshot()`，主线程同步做，一次 CCD 查询 ~50ms）。
   这同时回答了 v2.01.9 留下的"方案 1 / 方案 2"——两个都不要，
   改成"默认不覆盖 + 主动记住"，最不偷偷动用户的东西。
2. **虚拟屏不给逐台按钮**：VDD 当主屏时它也会出现在列表里，之前给了
   「熄灭」，点了只会"拿不到锚点"（VDD 永不作目标），纯属骗人。
   `App.is_vdd(index)` + `refresh_monitors` 顺手记下虚拟屏设备名。
3. 真机手工把三块屏收拾回"A1 (0,0) + A2 (-2560,0)、VDD 摘掉"
   （`SetDisplayConfig rc=0`，位置记录对齐）。

测试 148 → 150。

### 2026-11-27 · v2.01.10：启动默认全选所有显示器

用户："打开的时候，应该默认勾选两个显示器，这样我可以方便的，一起调节亮度。"

之前启动会沿用 `cfg["monitors"]`（上一轮只勾了一块），每次开程序都得先手动补勾。
现在 `_restore_selection(prev)`：

- `prev` 为空（启动）→ **全选**；
- `prev` 非空（刷新：改分辨率、插拔）→ 保留用户当前勾选，不打断他正在做的事；
- 越界的旧下标丢掉。

定时任务的目标仍是另一套解析（`resolve_monitors` 读 `monitor_anchors`），
不受界面勾选影响。

> 另外：用 `scripts` 外的一次性脚本把真机布局修回了"副屏在左"
> （A1 `(0,0)` + A2 `(-2560,0)`，`rc=0`，窗口跟着搬），并把
> `cfg["monitor_positions"]` 对齐成这个真实布局，便于下一轮测试。

测试 145 → 148。

### 2026-11-27 · v2.01.9：改显示器时，应用窗口跟着自己的屏走

用户："还是那个问题，窗口的位置关系变化了。它能记录窗口位置关系吗，这样修改的
时候，可以正确的恢复。"

交接主屏会让所有屏平移（接班屏挪到桌面原点），Windows 这时会把各应用的窗口
挤到"还能显示"的地方，而且**拓扑恢复后不会搬回来**——用户看到的就是"一改设置，
窗口全乱"。

**做法：动作前记，动作后搬，只在这一次操作内**

- `win_snapshot(layout)`：枚举应用窗口，按**窗口中心点**落在哪块屏的矩形里，
  记下 `{hwnd, rect, anchor}`。
  过滤掉：不可见、最小化（动它等于还原，是另一回事）、无标题、工具窗/不激活窗
  （输入法、悬浮条）、本进程自己的窗口。
- `win_follow(snap, shift, dropped)`：按屏的平移量把窗口挪过去；
  **所在屏被摘掉的窗口不动**（那块屏没了，交给 Windows 挤到剩下的屏上）；
  只在窗口确实偏离目标位置时才动手，已经在位的不碰。
- 只在 `shift ≠ 0`（真的会平移，也就是涉及主屏交接）时才做。普通断开副屏
  shift 为 0，窗口不用动。
- 开关：设置 → 熄屏 → 「改显示器时窗口跟着屏走」（默认开）。
- 不落盘、不跨操作：跨操作记录会跟用户后来的手动摆放打架，他挪过的窗口
  会被我们又搬回去。

真机只读验证：可搬顶层窗口 14 个，13 个正确映射到所在屏（`68C7/1` 在 0，
`68C7/2` 在 2560）。

测试 139 → 145。

### 2026-11-27 · v2.01.8：断开主屏前先交接主屏角色（纯拓扑，不碰面板电源）

用户提出的方案，比我上一版好：

> 可以修改为，禁用主显示器，会先切换主显示器，然后再禁用吗，这样不就没问题了。
> 弹窗就会让选择使用哪个显示器是主显示器。如果禁用所有显示器，就是把虚拟显示器
> 设置为主显示器。

上一版我把主屏的「熄灭」引到 DDC 待机——那是唯一有"唤不回"风险的路。用户这句
话绕开了它：**先交接主屏角色，再纯拓扑断开**，全程不碰面板电源。

**关键技术事实**：Windows 没有"设置主显示器"的 API。主屏就是桌面原点 `(0,0)`
所在的那块屏，所以"交接" = **把接班屏挪到 `(0,0)`**，其余屏跟着平移。
`scripts/topology_handover_probe.py` 只读验证（SDC_VALIDATE）：

| 做法 | rc |
|---|---|
| 只改 source mode 的 position | 0 |
| 接班屏移到 (0,0) + 摘掉原主屏 | 0 |
| **VDD 当主屏 + 物理屏全摘** | **0** ← 串流形态 |

**改动**

- `topology_plan_off()` 重写：允许把主屏放进"要摘掉"的名单，但要求有人接班，
  返回 `{off: [...], heir: 锚点, heir_active: bool}`。护栏从"活动物理屏 ≤1 拒绝"
  换成"断开后桌面必须还剩至少一块屏"（否则黑屏，Windows 也不允许）。
  接班屏优先级：先物理屏（用户看得见），全部物理屏都要断时才是虚拟屏。
- `topology_off(indices, cfg, heir=...)`：一次提交里完成「接班屏挪到 (0,0) +
  其余屏平移 + 原主屏摘掉」；接班屏若是虚拟屏，先按 v2.01.2 的合成逻辑接回再放 `(0,0)`。
  位置记录按**平移后**的坐标存，接回时正好落在新主屏旁边。
- 新增 `HeirSheet`：点主屏那行的「熄灭」时弹窗「把主屏交给谁」，列出可接任的屏。
  没有候选就直说"断开后一块屏都不剩（会黑屏）"，不硬提交。
- 死代码：上一版的 DDC 待机分支删掉（那条路只有风险，没有必要性）。

**顺带修掉一个真 bug（日志里发现的）**

16:49 的日志：点**单台**的「显示」，`screen.on.enter` 却带着**两块屏**的锚点。

根因在 `selection_anchors`：它拿 `gdi + aliases` 一起匹配，而
`QDC_ALL_PATHS` 下**每块屏的 aliases 都列出 DISPLAY1~4 全部四个名字**
（同一 target 的所有 source），所以任何勾选都会命中所有屏。
后果不只是"点一块亮两块"，`_remember_selection` 还会把两块的锚点都写进
`monitor_anchors`，让定时任务对多块屏生效。

改成只按 `gdi`（当前 ACTIVE 的 source 名）匹配。实测：
`selection_anchors([0]) → [.../68C7/1]`，`[1] → [.../68C7/2]`。

测试 133 → 139。

### 2026-11-27 · v2.01.7：行内按钮按状态切换，主屏「熄灭」改成问一句

用户："灰色的熄灭是正常的吗，感觉不符合直觉呢。"

确实不符合。灰按钮同时说了两句矛盾的话——"这里有个功能"和"你用不了"。
而且主屏明明是亮的，旁边还摆着一个「显示」，更奇诡。

**改法（用户选的方案）**

1. **一行只有一个动作按钮**：亮着给「熄灭」，灭着给「显示」。
   按钮只表达"现在能做的那一件事"，不再有灰按钮。
   - 状态看**上一次探测**的逐台结论（`_screen_states`），不按模式猜；
   - 探测不到（unknown）就按"亮着"给「熄灭」；
   - 拓扑模式下主屏被 DDC 待机后，探测会报 `off`，按钮自动变「显示」——
     否则用户就唤不回来了。

2. **主屏的「熄灭」可点**：点了先解释"拓扑模式移不走主屏（Windows 实测 rc=87）"，
   再问一句要不要改用「单屏待机」把面板熄灭，并写明风险（个别面板唤不回）。
   - 同意 → 走 `screen_off_many([idx], allow_undeclared=True)`；
   - **这次授权只管当下这一下**，不写进配置（pitfalls N-04：一次性授权不能变永久）。
   - 不同意 → 什么都不做。

3. 新增 `screen_on_row()`：拓扑模式下点「显示」时，先看有没有真的需要接回 ——
   接回了就写亮度；本来就在拓扑里（`restored` 为空）说明只是面板被待机了，
   改走 DDC 唤醒，且**禁止切信号源**（拓扑模式下切源会把副屏切到空口）。

测试 132 → 133。

### 2026-11-27 · v2.01.6：界面不再挂历史事件（那几条不是报错）

用户截图问："一直显示这些 是有问题吗"。

那三条是 16:29 / 16:39 的历史记录：

```
拓扑接回：…/AE30/68C7/2 的 source mode 已不在 modes 数组里（断开后被 Windows 摘掉），
现造一条 2560x1440 放在 (-2560,0) 补在第 5 位
```

它记录的是**一次成功接回**的实现细节，不是错误。挂在界面上有两个毛病：

1. **读的是整个 events.log 的历史** —— 开机就把上周的排障记录摆出来，
   永远不会自己消失（直到被更新的 3 条挤掉），看着就像"一直在报错"。
2. **说的是内部术语** —— "source mode""modes 数组""补在第 5 位"，
   对用户没有信息量，只会增加焦虑。

**改动**

- `read_session_events()`：界面只读**本次运行**写入的事件（内存里那份），
  不再读 `events.log` 文件。历史仍留在文件里，给 `--diag` / 诊断包用。
- `_ccd_fill_missing_source_modes` 里那条 `_write_event_log` 删掉 ——
  `_write_event_log` 的既定规则就是「不得在熄灭、点亮调用链里使用」，
  我在 v2.01.2 加它时违反了自己写的规则。细节改走 `dlog`。
- 降级重试那条改成说人话：
  「接回显示器：第一套参数被 Windows 拒绝（rc=87），已自动换一种方式重试」
- 没有事件时把那一行 `pack_forget`，不留空白条。

> 顺带说明：截图里的「任务计划：未注册」不是故障 —— 没打开「启用每日定时」
> 就是这个状态，打开开关就会注册。

测试 130 → 132。

### 2026-11-27 · v2.01.5：日志改到**程序同目录** + 一键导出诊断包

用户原话："你这个日志明显应该跟程序同目录，我才好发给你呢。"

**1) 日志目录：程序目录优先，不可写才回退 APPDATA**

- `LOG_DIR = _pick_log_dir()`：打包态取 exe 所在目录，源码运行取脚本目录。
- 可写性**真写一个探针文件再删**来判断 —— `os.access(W_OK)` 在 Program Files
  下会骗人（返回 True，写的时候才报错）。
- 装在 Program Files / 只读介质 / 网络盘上时，自动回退 `%APPDATA%\MonitorBrightness`，
  `--diag` 里会写明当前用的是哪一种。
- 老版本的 `events.log` / `diag.log` 在 `main()` 里**搬一次**过来（不覆盖已有），
  用户之前那些记录不会丢。搬移只在 `main()` 里做，单元测试没有这个副作用。
- 配置本身仍留在 APPDATA：换版本目录（dist_v2014 → dist_v2015）时设置不丢。

**2) 「导出诊断包」**

设置 → 关于 → 「导出」：把 `diag.log` / `events.log` / `error.log`（含轮转的 .1）、
`config.json` 和一份 `环境.txt`（版本、目录、熄灭方式、锚点、位置记录）打成一个
zip，放在程序目录，并在资源管理器里选中。命令行也有：`--diag-export`。

**3) 修「可以熄灭的显示器没有正常显示」**

拓扑模式下我把主屏那行的「熄灭」**藏掉**了（因为 Windows 不让移除主屏）。
结果两行不一致，用户看到的是"这一行没正常显示"而不是"这里不可用"。

现在改成：**两种按钮始终都在**，不可用时置灰，并在副标题写明原因
（`… · 主显示器 · DISPLAY1 · 拓扑模式不可断开`）。

> 这是本轮第二次因为"同一件事在多处各写一遍"而出问题（上一次是日志路径）。
> 重构提案见对话，不在这里混着做。

测试 126 → 130。

### 2026-11-27 · v2.01.4：加一个**临时**诊断日志模块（问题收敛后整体删掉）

用户的诉求很直接："方便快速迭代定位问题，等软件没问题之后再把模块去掉。"
所以这一版的重点不是日志功能多强，而是**好删**。

**设计：只有两个函数，埋点全是单行**

- `dlog(tag, **fields)` —— 唯一入口，JSON Lines 落 `%APPDATA%\MonitorBrightness\diag.log`。
- `diag_dump(limit)` —— 给 CLI / 界面读最近若干行。
- 埋点一律写成单行 `dlog("topo.on.plan", ...)`，不写多行调用，
  将来 `grep -n "dlog(" monitor_brightness.py` 就能一次找全。
- 开关是配置项 `diag_log`（默认开），关掉后 `dlog` 立即 return，零 IO。

**删干净的四步**（写在代码里那段注释的开头）
1. 删掉 `DIAG_FILE` 那一段（含 `_DIAG_LOCK/_DIAG_ON/_DIAG_LIMIT`、`_diag_file`、
   `diag_set_enabled`、`diag_enabled`、`dlog`、`diag_dump`）；
2. 删掉 `SETTINGS` 里的 `diag_log` 一项，以及 `load_config` / `apply_setting`
   里那两行同步；
3. 删掉设置页「关于」里的两个 row 和 `App.open_log_dir`；
4. `grep -n "dlog(" monitor_brightness.py` 把埋点行整行删掉，外加 `--diag-log`
   分支和 `--diag` 里那两行输出。

**记什么（按前缀筛）**

| tag | 内容 |
|---|---|
| `app.start` | 版本、argv、是否打包态 |
| `app.action` | 点了哪个按钮、哪个下标 / 锚点 |
| `screen.*.enter/exit` | 熄灭/点亮的入口出口，含方式与结果 |
| `topo.off` / `topo.off.plan` / `topo.off.positions` / `topo.off.done` | 断开全过程 |
| `topo.on` / `topo.on.plan` / `topo.on.synth.*` / `topo.on.done` | 接回全过程（含合成 source mode） |
| `ccd.apply` | 每一次 `SetDisplayConfig` 的 pc/mc/flags/rc |
| `ccd.plan.write` | 就地改写了哪条 path、三个 modeInfoIdx 是什么 |
| `sch.decide` / `sch.result` | 定时档位判定的输入与结果 |

一次接回的完整链路可以直接串起来看：

```
findstr /c:"\"tag\": \"topo.on" diag.log
```

**用起来**

- 界面：设置 → 关于 → 「诊断日志」开关 + 「打开日志目录」按钮。
- 命令行：`MonitorBrightness.exe --diag-log` 直接打印最近 200 行；
  `--diag` 里也会显示日志路径和开关状态。

**顺带修掉的测试污染**：有些用例类直接继承 `unittest.TestCase`（不经过
`TempConfigCase`），跑测试会把假数据写进**真实的** `%APPDATA%` 日志目录 ——
实测把单元测试里的 `anchor=A2` 写进了用户的 diag.log。加了 `setUpModule`，
整份测试统一兜到临时目录。

测试 120 → 126。

### 2026-11-27 · v2.01.3：接回摆回原位 + 每行独立的「熄灭 / 显示」

**1) 接回后位置跳变（用户报的 bug）**

原因是我上一版偷懒：断开后 Windows 会把该屏的 mode 项摘掉，位置无从得知，
于是统一把接回的屏放到**桌面最右边**。用户原来把副屏放在左边，接回后跑到右边。

修法：**断开前把位置抓一次**（`monitor_positions`），接回时摆回去。
这不算"状态账"，界线在于：

| | 状态账（被用户否掉的） | 位置偏好（本次新增的） |
|---|---|---|
| 内容 | "屏幕现在是灭的" | "这块屏摆在 (-2560,0)" |
| 会不会和现实脱节 | 会（用户随时能改） | 不会 —— **每次断开前都按当下真实值重写** |
| 断开之后还读得到吗 | 读得到，所以没必要存 | 读不到（Windows 摘掉了 mode 项），只能事先抓 |

再退一步：位置与现有屏**重叠**时丢弃记录、退回最右边 —— 实测重叠会让
`SetDisplayConfig` 直接 rc=87。

真机验证（`scripts/topology_simulate_reconnect.py`，SDC_VALIDATE 只读）：

```
记录到的位置：{'…/AE30/68C7/2': [-2560, 0, 2560, 1440]}
不带位置：合成 pos=(2560,0)   ← 这就是"跑到右边"
带位置：  合成 pos=(-2560,0)  ✅ 与原位置一致，校验 rc=0
```

**2) 每行独立的「熄灭 / 显示」**

- 活动屏行右侧加「熄灭」「显示」；断开屏行的「启用」改叫「显示」
  （用户的原话是"熄灭和显示的按钮"）。
- 逐台动作**不改勾选**：点的是这一行，不是改选择（`_row_action`）。
- 系统级熄灭绝不给逐台按钮 —— 它是整组广播，给了按钮只会点了没反应。
- 拓扑模式下主屏行不给「熄灭」（Windows 不允许移除主屏，实测 rc=87），
  只留「显示」。
- `set_row_text()` 改成记住文本容器，不再按 `winfo_children()[1]` 猜 ——
  行里现在有「勾选 / 按钮 / 文本」三段，按下标猜必错。

### 2026-11-27 · v2.01.2：接回时现造 source mode（真机闭环，不再需要人肉试）

v2.01.1 上线后，真机点「点亮屏幕」弹的是：
> 锚点 00010CBD:…/AE30/68C7/2 的 source mode 不在当前 modes 数组里

这句提示本身是对的，也说明 v2.01.1 的判断没错——但**结论下错了**：
我把"source mode 不存在"当成"接不回来"，其实它只是"要去造一条"。

**关键工具：`SDC_VALIDATE` + VDD 样本**

一台机器上总有"连着、但整块不在拓扑里"的屏（本机是 `VDD by MTT`），
它的状态和"物理屏刚被断开"完全一样：path inactive、source mode 已从
modes 数组里被摘掉。拿它当样本，用 `SDC_VALIDATE` 反复试提交，
既不用真断物理屏，也不用请用户来点按钮。

`scripts/topology_mode_synthesis.py` 的真机矩阵：

| 做法 | rc |
|---|---|
| `sourceInfo.modeInfoIdx = INVALID` | 87 |
| 借用另一块屏的 source mode 项 | 87 |
| **自己往 modes 末尾补一条 SOURCE mode** | **0** |
| 自己补一条，但 `pixelFormat=32BPP` | 87 |
| 自己补一条，但位置 (0,0) 与主屏重叠 | 87 |

于是结论是：**自己补，pixelFormat 用 NONGDI(4)，位置不能和现有屏重叠。**

**顺手挖出一个会写坏堆的老 bug**

为了端到端验证，我写了 `scripts/topology_live_synthesis_check.py`：
拿 VDD 当样本真跑一次接回，`finally` 里无条件还原。第一次跑就段错误
（exit 139），faulthandler 指到一行无辜的 `print` —— 是堆被踩了。

根因在 `_ccd_make_snapshot`：
- `GetDisplayConfigBufferSizes` 给的是**缓冲上限**（本机 modes 699 条）；
- `QueryDisplayConfig` 只填真正用到的（本机 6 条）并把计数改回 6；
- 快照却用 `bytes(modes)` 存了整个 **699** 条（44736 字节），`modeCount` 仍记 6；
- 回滚时按 6 条建 384 字节的数组，再 `memmove` 44736 字节 → 越界写坏堆。

这是 `topology_off` 回滚路径上的既有 bug，只在"回读失败要回滚"时才触发，
所以一直没暴露。现在快照只取前 `count` 个元素，且长度不符时**拒绝提交**。

**改动**

- `_ccd_append_source_mode()`：在 modes 数组末尾补一条 SOURCE mode 项
  （NONGDI + 指定位置），不动原数组。
- `_ccd_fill_missing_source_modes()`：把 plan 里 source mode 已缺失的项补齐，
  尺寸取 `GET_TARGET_PREFERRED_MODE`（真机确认 type=3 才对），
  失败则抄一块正在用的屏，再不行才 1920x1080；
  位置取桌面最右边，多块时依次往右排。
- `_ccd_free_origin()` / `_ccd_live_size()` / `_ccd_preferred_size()`。
- `topology_plan_on()` 不再因 source mode 缺失而报错，改为标记
  `makeSourceMode`；并修了一个**跨 adapter 撞 id** 的真 bug：
  `_ccd_pick_mode` 现在按 `(infoType, adapter, id)` 查，source 占用判断也按
  adapter 分组。本机 VDD 的 src=0 与物理屏的 src=0 撞在一起，之前会挑到
  另一块显卡的 mode 项（就是上表第二行那个 87）。
- `_ccd_slice_bytes()` + 快照/回滚长度校验，修堆越界。
- 新增 `scripts/topology_mode_synthesis.py`（矩阵证据，只读）与
  `scripts/topology_live_synthesis_check.py`（真机端到端 + 自动还原）。

**真机验证（我自己跑的，不需要用户操作）**

```
样本：1589A778:00000000/9436/1337/0（VDD）
补齐后 modes：6 → 7 条  sourceModeIdx=[6]
SetDisplayConfig rc=0（67ms）
✅ 回读：已 ACTIVE
还原原始拓扑：rc=0   → VDD 回到 inactive
```

> ⚠️ 位置语义：断开后 Windows 不记得这块屏原来摆在哪（我们也不记账），
> 所以接回时统一放到**桌面最右边**。这和 Windows 设置里点"扩展这些显示器"
> 的行为一致。如果原来副屏在左侧，接回后会跑到右侧，需要手动拖一次。

### 2026-11-27 · v2.01.1：接回 rc=87 的真机定论（推翻我自己上一轮的诊断）

现场：点「点亮屏幕」弹出 `SetDisplayConfig 失败 rc=87`，events.log 里 15:50 / 15:59
一共 4 次「拓扑接回：现算 mode 被拒，降级为由 Windows 自选模式」。

**先说结论：上一轮我的两处判断都是错的。**

1. **那句日志是假的。** 它写在第 1 档（`use_plan_modes=False`）的 `else` 分支里，
   无条件输出——第 1 档成功时也会打出来。所以我看到的"现算 mode 总是被拒"
   根本不是事实。
2. **据此做的"修复"方向反了。** 我以为 87 来自"`QDC_ALL_PATHS` 的 233 条里
   有 224 条未连接组合，全量提交过不了 full solution 校验"，于是把接回改成
   `SDC_TOPOLOGY_SUPPLIED` 部分提交。实测**部分提交才是 87**，全量提交一直是好的。

真机定论（`scripts/topology_repro87.py`，全程只用 `SDC_VALIDATE`，不改拓扑）：

| # | 提交形态 | rc |
|---|---|---|
| C1 | 全量 233 条（含 224 条未连接组合），现状原样重交 | **0** |
| C2 | `sourceInfo.modeInfoIdx = INVALID` | **87**（加 `PATH_PERSIST_IF_REQUIRED` / `FORCE_MODE_ENUMERATION` / `ALLOW_PATH_ORDER_CHANGES` 全部无效） |
| C3 | `targetInfo.modeInfoIdx = INVALID`（source 有效） | **0** |

即：**source 侧 mode 是硬要求，target/desktop 侧可以交 Windows 定。**
老代码 `if None in (s, t, d)` 把**两个**都置 INVALID —— 这才是 rc=87 的唯一来源。

**修复**

- `_ccd_apply_plan_on()`：`sourceInfo.modeInfoIdx` 永不为 INVALID；只有
  `targetModeIdx` / `desktopModeIdx` 缺失时才把 target 侧交 Windows。
  source 缺失时**不改这条 path**（半改的数组提交上去就是 87）。
- `topology_plan_on()`：source mode 查不到时进 `errs`，在**计划阶段**就拒绝，
  错误文案写明"请重新插一次或重启，再接回"——不再硬提交换一个裸 rc=87。
- `topology_on()` 两档：`现算三元组` → `source 现算 + target/desktop 交 Windows`。
  删除 `SDC_TOPOLOGY_SUPPLIED` / `_CCD_PARTIAL_FLAGS` / `_ccd_plan_paths()`（已被证伪）。
- 降级日志只在**真的**被拒之后才写，且带上真实 rc。
- 新增 `scripts/topology_repro87.py`：上面三条结论的可复跑证据。
- 测试 95 → 102（新增 `TopologySubmitShapeTest`，钉住"source 绝不 INVALID"、
  "只有一种提交方式"、"降级必须真的被拒过"）。

> ⚠️ 仍未验证：**真实断开之后** Windows 会不会把那块屏的 source mode 从 modes
> 数组里丢掉。如果会，症状从"裸 rc=87"变成一句明确的
> 「锚点 … 的 source mode 不在当前 modes 数组里」。需要真机点一次
> 「熄灭屏幕」→「点亮屏幕」才能确认。

### 2026-11-27 · 设计纠偏 v2.01.0：程序不维护任何屏幕状态

> 用户纠偏原文："拓扑就是可以被修改的，这个软件的职责只是读取当前状态和调整当前状态。
> 它不需要维护任何状态。定时任务的话是可以在指定时间调整到指定状态的。"

这条纠正推翻了我此前把"上次操作结果"当成"当前事实"的设计，走查第 2 轮保留的
4 项全部是它的衍生问题。本轮按"现读 / 现算 / 不记账"重做。

**1) 删掉屏幕状态账**

- 删除配置项 `screen_state` / `screen_state_at` / `screen_off_tick`，
  以及 `mark_screen_state()`、`_screen_woke_by_input()`、`_merge_runtime_state()`、
  `screen_time_text()`、`coerce_setting` 的 `stamp` / `screenstate` 分支。
- `screen_verdict()` 重写：拓扑模式用 CCD 的 ACTIVE flag 当结论；`system`/`ddc`
  模式**不再给亮灭断言**——Windows 没有可靠的显示器电源读取接口（实测 `0xD6`
  在面板已黑时仍报 1），只有一个可信方向：**报了待机（2/3/4/5）才算灭**，
  其余一律 `unknown`，把寄存器值和"上次输入距今多久"摊给用户自己判断。
- `wake_options()` 的 `expect_off` 改为**当场探测**，不再读记账；
  `_render_states` / `_finish_screen_*` / `cli_screen` / 托盘 tooltip 一律不再回写状态。
- `save_config()` 回到纯原子写（不需要跨进程合并运行态，因为没有运行态）。

**2) 拓扑接回不再恢复历史快照（这是"第 1 个问题"本身）**

- 旧实现：断开时把整份 CCD 字节快照落盘，接回时原样恢复。期间用户在 Windows
  设置里改过的排布 / 分辨率 / 主屏会被旧快照覆盖 —— 典型的"程序替用户维护状态"。
- 新实现 `topology_plan_on()` + `_ccd_apply_plan_on()`：现读当前拓扑，
  按锚点挑一条**空闲 source**（未被其它 ACTIVE path 占用，取 id 最小者），
  再从**当前** modes 数组现算 `sourceInfo.modeInfoIdx = (srcMode<<16)|0xFFFF`、
  `targetInfo.modeInfoIdx = (tgtMode<<16)|desktopMode`。
- 真机实测支撑（`scripts/topo-declarative-probe.py --verify`，2026-11-27）：
  现算出的三元组与 Windows 自己填的值**逐位一致**
  （path#0 `0x0001FFFF/0x00000002`、path#1 `0x0004FFFF/0x00030005`）。
- 两级尝试：现算 mode 被拒时降级为 `INVALID` 交 `SDC_ALLOW_CHANGES` 由 Windows 挑。
  （**v2.01.1 推翻**：这一档把 source 侧也置了 INVALID，必然 rc=87，真机矩阵见上。）
- 快照只活在**内存**里，仅供本次操作失败回滚；`_ccd_save_snapshot` /
  `_ccd_load_snapshot` / `topology_snapshot_path` / `TOPO_SNAPSHOT_FILE` 全部删除。
- `topology_enable_anchor()` 不再检查"快照里有没有它"，只问当前拓扑 connected+inactive。
- `_ccd_wait_state()` 改为要求**每个**目标锚点都出现且状态一致，多屏接回少接一块
  不再误报成功。

**3) 走查第 2 轮保留的另两项（同源）**

- E2-04 `--force` 被 `enabled=False` 吞掉 → `ensure_task_registration` 的 force
  变成"对齐"语义，两个方向都做：启用则重建，未启用则清残留任务。
- E2-05 `ddc_allow_undeclared` 单向阀门 → 离开 ddc 方式时收回授权，
  避免"旧屏点过一次同意、换屏后风险被继承"。

- 新增 `TopologyPlanOnTest`（9 项）+ 改写受影响用例 → **92 tests OK**。
- 用户可见变化：非拓扑模式下状态卡不再显示"屏幕亮着/已熄灭"
  （读不到就不假装知道）；拓扑模式仍显示准确结论。

### 2026-11-27 · 场景走查第 2 轮（探索会话 + 收敛）

- 2 个 SBTM 探索会话（状态残留 / 少用入口）发现 16 项，新增 7 项回归测试 → **76 tests OK**。
- **2 个🔴已修复**：
  - E1-01 定时"亮度成功但熄屏失败"仍记 off/报成功 → 记账改用屏幕动作自己的 `sok`；
  - E1-02 GUI 陈旧内存整文件覆盖 CLI 刚写的屏幕状态 → `save_config` 按时间戳合并磁盘新值。
- 另修 5 项🟡：轮询链重入护栏、热键注册失败回滚、自动复亮 Timer 可取消、
  缺 Pillow 时 CLI 启动崩溃、caps 类型错误丢整份配置、models 坏键让 GUI 崩溃、热键 stop/restart 竞态。
- **保留 4 项需用户决策**（交互/CLI 语义/低风险）：拓扑快照过期、`load_config` 读中写盘、
  `--force` 在 disabled 被忽略、`ddc_allow_undeclared` 单向阀门。详见 `docs/walkthrough/report.md`。
- 验收：76 tests OK、REPO CHECK PASS。

### 2026-11-27 · 场景走查第 1 轮（scenario-walkthrough v3）

- 按仓库 `workbuddy-skills` 的走查方法，产出 `docs/walkthrough/`：
  能力清单（52 项 C-ID）/ 17 条素材剧本 + 覆盖矩阵 / 走查报告 / 坑库。
- **4 个🔴真缺陷 + 1 个命名混淆，全部修复并收敛到单点归属**：
  - P-01 托盘注册失败不落盘 → `_set_schedule_enabled` 单点写入 + `_rollback_schedule` 单点回滚；
  - P-02 注销失败残留任务继续熄屏 → 失败恢复 `enabled=True` 并落盘 + `cli_apply_schedule` 执行前复核 `enabled`；
  - P-03 屏幕状态 GUI/CLI 分歧 → 探测发现唤醒也落盘；
  - P-04 6 入口 4 种失败处理 → 5 个失败回调统一回滚，全仓 `cfg["enabled"]=` 只剩单点函数内 2 处；
  - P-05 `App.apply_schedule` 与模块同名 → 改名 `rebuild_schedule_tasks`。
- 回归 **69 tests OK**（原 62 + 7 项走查回归）；REPO CHECK PASS；
  `enabled=True` 时定时正常执行（用户已验收路径零改动）。
- 残余 13 项 🟡/⚪ 风险记录在 `docs/walkthrough/report.md`，按 skill 停止准则需第 2 轮收敛。

## [2.00.1] - 2026-11-27

> v2 首个版本：新增**拓扑显示方案**（把副屏从 Windows 桌面断开/接回，串流时只留 VDD）。
> 默认熄灭方式仍是 `ddc`，已验收的熄灭/唤醒路径零改动。

### 2026-11-27 · E3 动作层 + E4 配置与 GUI（拓扑显示方案）

- **E3 动作层**：主程序新增 CCD 写路径，但只在 `screen_off_method=topology` 下进入；
  默认 `ddc` / `system` 的熄灭与唤醒路径**一行未动**。
  - 断开：快照原始 `PATH_INFO` / `MODE_INFO` 字节 → 清 ACTIVE path（与 C2/C4 同口径）
    → `SetDisplayConfig`（`SAVE_TO_DATABASE`）→ 有界回读；失败自动回滚**一次**，
    错误码原样上报。快照落在 `%APPDATA%\MonitorBrightness\topology-snapshot.json`，不入仓。
  - 接回：恢复快照 → 回读 `ACTIVE`（≤2s 轮询）→ 写亮度；顺序按 D3，inactive 时不再写 DDC。
  - 护栏（D4）：VDD 永不作目标；主屏直接拒绝（实测 rc=87）；活动物理屏 ≤1 拒绝；
    一次只断一块；按 ACTIVE source 判定选中项，避免同源别名把主屏勾到副屏上。
  - 新单测 10 项（护栏 / 快照时序 / 回滚一次 / 快照失败不提交 / 档位亮度顺序），
    全部 monkeypatch，**不碰真机屏幕**；回归 **54 tests OK**。
- **E4 配置与 GUI**：`OFF_METHODS` 增加 `topology`（标签「拓扑断开」），
  设置页分段控件与说明文案同步；`SETTINGS.choice` 的值从 `OFF_METHODS` 派生，
  默认值仍 `ddc`。档位层在 topology 模式下 `off` 跳过亮度、`on` 把亮度交给
  `screen_on_cfg` 在回读成功后写。旧配置不写盘、继续可用。
- 跨机器验证按用户要求**暂缓**（E3 前置项未做完即进入实现）；E5 串流回归仍需用户执行。
- 验收：`REPO CHECK: PASS`、`KIT LOCK: PASS (v2.9.1, spec=2.1.5)`、56 tests OK。
- **接回亮度漏写修复**（同日，用户指出"断开的屏也应被检测"后复现的 E3 缺陷）：
  断开期间副屏不在 `EnumDisplayMonitors` 里，`apply_schedule` 算出的下标只有主屏；
  恢复快照后若照旧下标写亮度，刚接回的副屏拿不到亮度。改为按快照锚点**恢复后重新映射**
  下标（`topology_indices_for_anchors`，只认 ACTIVE source 的 gdi，不碰 aliases 串味），
  与旧下标取并集再写。新增 2 项回归单测 → **56 tests OK**。
- **GUI 显示断开屏**（用户点名要求，对齐 Windows 设置）：拓扑模式下列表额外列出
  `ACTIVE=0 但 targetAvailable=1` 的物理屏，灰显并带「启用」按钮；VDD 永不显示。
  断开/接回完成后自动重刷列表；`topology_enable_anchor()` 先校验快照覆盖该锚点，
  再走完整接回 + 写亮度。默认 `ddc` / `system` 的界面与列表一行未动。
  新增 4 项 GUI 单测（含隐藏 Tk 渲染断言「启用」按钮）→ **60 tests OK**。
- **计划任务清空**（用户要求）：`MonitorBrightness_Schedule` / `CatchUp` 已注销；
  复查 `Get-ScheduledTask` 已无 `MonitorBrightness*` 任务（其余系统任务未动）。
- **修复「应用亮度」界面异常**（用户提供 error.log：11-26 12:07 / 11-27 09:47 / 12:00
  三次 `TypeError: App._finish_apply() missing 1 required positional argument: 'before_xml'`）：
  根因是 `App` 里**两个同名 `_finish_apply`**——亮度回调 `(result, level)` 被任务重建回调
  `(result, part, before_xml)` 覆盖。亮度回调改名 `_finish_apply_level`，调用点同步；
  扫了全部类确认没有别的同名方法被覆盖。新增 2 项回归单测 → **62 tests OK**。
- 验收：`REPO CHECK: PASS`、`KIT LOCK: PASS (v2.9.1, spec=2.1.5)`、62 tests OK。

### 2026-11-27 · 按单项目规范 2.1.5 整理文档维护

- **文档拆分（阈值触发，先复制后删）**
  - `README.md` 264 → 118 行：余下内容进 `docs/使用指南.md`（定时机制 / 完整 CLI /
    完整 FAQ / 备选方案），主文件只留 环境要求 · 快速开始 · 高频 FAQ 4 条 · 文档索引
  - `DEVELOPMENT.md` 367 → 60 行：架构细节进 `docs/架构.md`，
    13 个历史问题拆成 `docs/问题记录/`（一坑一篇，模板与 knowledge-base 一致）
  - 新增 `docs/index.md` 作为文档总索引
- **修文档失真**（`REPO CHECK` 查不出这类问题）
  - 架构图里的 `monitorcontrol`（v1.7.0 起已直连 dxva2）、`apply_slot()` /
    `catch_up_decision()`（v1.9.4 已删）、6 个不存在的函数名
  - 坑位条数「15 / 16 条」→ 实际 **60 条**
  - 删掉「`docs/` 下三篇分析文档目前没有入口」—— README 早已链上
- `AGENTS.md` 新增「边界」节：声明 link-only 只查链接 / 锚点，语义正确性靠人审
- **机器层**：repo-kit 2.7.2 → **2.9.1**，spec 2.1.3 → **2.1.5**
  （按上游口径先手工替换带 BOM 的 `update-repo-kit.ps1`，再跑安装器；
  `schema/taxonomy.json` 的 version 同步，否则 fleet 审计报 skew）
- **CI**：新增 `tests` job（windows-latest）跑 35 项回归 + Tk 探针 + `skipped` 假绿拦截；
  不设 `continue-on-error`（它会让失败的 job 仍报绿，观察期等于盲区）
- **测试去墙钟化**：两个 GUI 回归用例原本用 `time.time() + 0.3` 轮询弹窗（Fowler 的非确定性
  清单里「时间」和「异步」两坑）。实测弹窗要么在点击调用内同步创建、要么经 `after(0)`
  投递，**1 次 Tk 事件循环就 mapped**，完全不用等真实时间。改成固定轮数 `pump_ui()`：
  CI runner 上 Tk 初始化实测 810ms，旧的 300ms 时限是潜在的 flake 源。本地连跑 10 次全绿
- **阶段 0 只读探针**：新增 `scripts/topology_probe.py`（无第三方依赖，只查不写）与
  `docs/拓扑探针.md`。本机实测：`QDC_ALL_PATHS` 返回 **233 条 path 却只有 3 块屏**
  （2 物理 + 1 VDD）；`DISPLAYn` **不唯一**（同一块屏对应 4 个 source）；
  稳定锚点（显卡 LUID + EDID mfr/prod + `connectorInstance`）唯一区分两块同型号屏；
  VDD 可单独识别；只有 ACTIVE 的屏能读到 DDC
- **C2/C3/C4 真机实测**（scripts/topology_switch.py，两屏交替、任一时刻最多灭一块）：
  副屏断开 rc=0 / 全程 805ms、接回 986ms 且 DDC 恢复；**主屏断开 rc=87，Windows 不允许**
  （已加护栏）；计划任务（Interactive principal）内 CCD 查询 `rc=0`，可用。
  结论：有界轮询取 2 秒足够；主屏不能直接作为断开目标
- **C5 回滚验证**：`--force-verify-fail` 让"提交成功但回读失败"真实发生，原始字节快照
  自动恢复成功，两屏仍 ACTIVE → 回滚路径可用，不会卡在半途状态
- **阶段 D 设计定稿**：写进 `DEVELOPMENT.md`，6 条决策（稳定锚点 / topology 选项 /
  档位顺序 / VDD+主屏护栏 / 旧配置迁移 / 快照回滚）+ E1–E5 实现顺序；
  新增一坑一篇 `docs/问题记录/topology-primary-rc87.md`
- **持久化与副作用实测**：新增 `scripts/topology_side_probe.py`（只读）。
  `QDC_DATABASE_CURRENT` 在断开中变为 `topologyId=1 / active=1/1` → `SDC_SAVE_TO_DATABASE`
  确实写入数据库。窗口副作用量化：off 时 3 个窗口被移动、6 个消失；接回后 17/19 回原位、
  5/6 回来 → 不保证完全恢复，文档已写明
- **待办**：跨机器验证（不同显卡 / 单屏 / Python 3.10~3.12 / 32 位 / 不同 Windows 版本）
  已写进 `DEVELOPMENT.md`，用户指定稍后执行；不阻塞 E1/E2
- **E1 只读层接入**（主程序第一次改动，仍不碰开关）：
  - 主脚本内新增 CCD 只读查询（`ccd_probe_topology`）：按官方 `QueryDisplayConfig` /
    `DisplayConfigGetDeviceInfo` 字段构造，按锚点折叠同一块屏的多个 source；
    `edidIdsValid` 按官方 bit 2 判断，`targetAvailable=0` 的瞬态路径直接过滤
  - `screen_verdict` 仅在 `screen_off_method=topology` 时把拓扑 ACTIVE 当结论；
    默认 `ddc`/`system` 逻辑与文案**完全不变**（有单测守着）
  - `SETTINGS` 新增 `monitor_anchors`（kind=anchors，E2 迁移用）
  - `--diag` 新增"四、显示拓扑"段：每块屏的 ACTIVE / 锚点 / GDI 名 / 同源别名
  - 实测 `QDC_ALL_PATHS` 约 0.10ms（233 条 path），折叠后 3 块屏；39 tests OK
- **E2 身份层迁移**：`monitor_anchors` 成为第一优先，`monitor_ids` / `monitors` 依次兜底；
  任一层没命中就继续往下走，绝不静默清空用户选择。新增 `selection_anchors()`，
  GUI 两处保存路径（勾选记忆 / 定时保存）都写入锚点；VDD 锚点永不参与解析。
  `--diag` 打印锚点与解析结果。真机闭环验证：勾选 0,1 → 两个 EDID 锚点 → 解析回 [0,1]
- 验收：`REPO CHECK: PASS`、`KIT LOCK: PASS (v2.9.1, spec=2.1.5)`、44 tests OK

### 2026-11-17 · 接入单项目规范机器层

- 接入 knowledge-base 的**单项目规范**（spec 2.1.3 / repo-kit 2.7.2，profile `link-only`）
- 新增 `schema/taxonomy.json`、`tools/repo-kit/`、`tools/update-repo-kit.ps1`、`schema/kit.lock.json` 与 CI
- 只查链接与入口，**不要求 frontmatter**
- 10 个相对链接纳入检查
- **不新增 `requirements.txt`**：本仓是 Python 应用但无依赖声明，只含文档依赖的清单会误导；CI 改为显式安装
- 验收：`REPO CHECK: PASS`（ERROR=0）、`KIT LOCK: PASS (v2.7.2, spec=2.1.3)`

## [1.9.7] - 2026-11-04

### 新增（0x60 切源翻转的快速点亮）

- 现场依据：两次独立实测（Legion R27qe Gen2 / DISPLAY2，16:57 与 17:00），
  `0x60` 读当前源 → 写 17 → **立即**写回原值：单台 182~188ms，两次都点亮，
  读回 `0x60` 均回到 15。点亮来自「离开当前口再回来」的边沿（DP 接收端重跑链路
  训练并重锁时序），与停在中途多久无关，所以本路径**不 sleep**。
- 新增 `screen_wake_entry(cfg, indices)` 作为点亮统一入口（GUI 点亮、CLI
  `--screen on`、计划任务 `apply_schedule` 都改走这里）：
  - `wake_fast_flip`（默认 1）+ `screen_off_method=ddc` + `wake_switch_input` +
    记账认为屏熄过 → 走 `screen_wake_flip()`，逐台 `0x60` 翻转，单台 ~180ms；
    全选/部分选择都只动勾选的屏，**绝不发 SC_MONITORPOWER 广播**。
  - 其余情况（开关关闭、system 模式、屏亮着、禁用切源）→ 原样调用
    `screen_on_cfg()`，v1.9.6 行为不变。
  - 同一台 8 秒内第二次触发点亮 → 该台升级为 `_wake_one()` 完整阶梯，
    状态行提示「已升级为完整点亮」。
  - 读不到当前源 / 无可用中间源 / 写失败 → 回退完整阶梯；写回失败会立即补写一次
    并读回校验，避免把屏留在中间源。
- 中间源选择：优先 17；当前就是 17 时取能力串已声明的另一个口（优先 15）。
- 旧配置缺 `wake_fast_flip` 按默认 1 处理；`CONFIG_VERSION` 不变（读侧逐键 coerce）。
- `_wake_one` / `screen_off_cfg` / `screen_on_cfg` / `_switch_input_roundtrip` /
  `_output_recycle` / `screen_wake_many` / `wake_options` 与 v1.9.6 逐字节一致
  （见 `_mb_func_diff` 验证），本轮只新增路由层与新函数。
- 单测 +9：翻转序列无等待、当前值 17 的中间源、8 秒二击升级、8 秒二击的完整阶梯、
  门控（屏亮/禁用切源/system 模式）、全选零广播、开关关闭回退、旧配置缺键兼容。

## [1.9.6] - 2026-11-04

### 修复（点亮误伤未勾选显示器）

- 根因：点亮第 3 级 `_output_recycle()` 调用 `SendMessageTimeoutW(HWND_BROADCAST,
  SC_MONITORPOWER, ...)`，这是**系统级广播**，会黑掉所有显示器；而且每个被选中的
  显示器各执行一次，2 台就是 2×OFF + 2×ON。
- 修法（只加过滤层）：`screen_wake_many()` 计算 `allow_recycle = 选中台数 == 总台数`，
  传给 `_wake_one(..., allow_recycle)`；只勾部分时**跳过系统级广播**，仅对勾选的
  那台发 `0xD6=1` / 写亮度 / 输入注入 /（允许时）切输入源。
- 全选时 `allow_recycle=True`，调用序列、sleep、广播次数与 v1.9.5 完全一致。

### 修复（空勾选）

- `screen_on` / `screen_off` 在 `selected_indices()` 为空时不再落到 `_select` 的
  “空=全部”分支，改为状态行提示「请先勾选要操作的显示器」，不发任何命令。

### UI

- 「任务计划」下方事件行 `event_lbl` 由橙色 `#ff9f0a` 改为辅助灰 `#6c6c70`
  （与 `task_sub`/`task_next` 同色）；`pady`、字号、wraplength 均未动。
- 该行若包含「失败/错误/异常/未就绪」字样，仍保留橙色，避免把告警灰掉。

### 验证

- 干跑序列（写/广播打桩、读与 sleep 真实）：只勾 1 台 → 仅 DISPLAY1 4 次写
  （`0xD6=1`、`0x10=80`、`0x60=17`、`0x60=15`），广播 **0** 次，3167ms；
  勾 2 台 → 两台各 4 次写，广播 4 次（2×OFF + 2×ON），4029ms。
- 真机（仅 DISPLAY1，`allow_switch=True`）：4 次写全部落在 DISPLAY1，
  广播 0 次，**3406ms**；DISPLAY2 全程 0 次写、状态读回前后不变；
  DISPLAY1 输入源已写回 15，亮度 80、电源 1 与测试前一致。
- 26 项单元测试通过（新增 3 项），`--selftest` 通过。

## [1.9.5] - 2026-11-04

### 修复（仅 C 项：忙时点击被静默丢弃）

- `_busy` 窗口内（点亮约 4.03s）点「熄灭/点亮」或用热键，原来直接 `return`，
  无日志无提示。现在：
  - 状态行立刻显示「正在唤醒中…（或 正在熄灭中…）点亮/熄灭请求已排队，完成后自动执行」；
  - 记住**最后一次**请求（连点只保留最后一个意图），当前忙任务结束后补执行一次；
  - `events.log` 记录「忙时…请求已排队」与「补执行忙时排队的…请求」。
- **未改任何时序**：`_wake_one`、`screen_off_cfg`、`screen_on_cfg`、sleep 时长、
  `_busy` 窗口长度、失败回退行为全部保持 v1.9.4 原样；补执行在忙任务回调结束时
  触发（受现有 150ms 轮询节拍约束，最多晚 150ms）。

### 明确不做（用户裁定）

- **A 取消**：不改熄灭值，不把 `0xD6=2` 替换成能力串声明的 `04/05`，不加
  「用声明值替换硬编码值」的逻辑（`ddc` 熄灭在这台机器上一直可用）。
- **B 不做**：不做分级升级、不改 sleep、不加早退判据；**亮屏逻辑与 v1.8.5 一致**
  （固定阶梯属基线固有行为，不是本次回归）。

### 验证

- 函数级 diff：`_wake_one` / `screen_off_many` / `screen_wake_many` /
  `_switch_input_roundtrip` / `_output_recycle` / `_finish_screen_off` /
  `_finish_screen_on` / `run_bg` 与 v1.8.5 **逐字节一致**；仅
  `screen_off` / `screen_on`（新增 `_busy_action` 赋值）与 `_poll_read_queue`
  （新增排队补执行）有差异，均在 GUI 层。
- 23 项单元测试通过（新增 4 项：忙时提示/排队、只补执行一次、轮询顺序、空闲点击）；
  `--selftest` 通过。
- 部署：覆盖 `D:\Tool\MonitorBrightness.exe`（部署前后体积/SHA256 见交付记录）。

## [1.9.4] - 2026-11-04

### 变更（用户对三项待定的裁定）

- **启动自检 = 只检查任务配置**：保留读 `System32\Tasks\*` XML、比对路径/参数/触发点/
  `StartWhenAvailable`、不一致则原地重建；**删除** v1.9.0 新增的 in-app 补执行、
  12 小时补检阈值与 `last_fired` 记账。配置一致时状态行只显示
  「定时任务已就绪，下次运行 X」，不弹窗。**本程序启动时不会主动熄屏。**
  （v1.8.5 已有的登录校准任务 `MonitorBrightness_CatchUp` 保持不动。）
- **撤销 DPI 感知**：删除 `SetProcessDpiAwarenessContext/SetProcessDpiAwareness/
  SetProcessDPIAware` 三档回退；`ScrollArea` 恢复 `winfo_screenheight() - 180` 的封顶逻辑；
  `--diag` 无 DPI 输出，保持原样。
- **保留旁路增强**（均不在熄灭/点亮调用链）：`events.log` + 界面事件行、
  `woke_by_input` 只做内存记账（删掉探测回调里的 `save_config`）、
  `_fetch_models` 线程内销毁句柄（其 `join(20)` 是 v1.8.5 原有等待，未新增）。
- **`apply_schedule` 恢复 v1.8.5 语义**：不再写 `last_fired`，只由计划任务
  （`--apply-schedule`）调用；GUI 启动自检不再调用它。

### 验证（不触碰屏幕）

- 30 项函数级 diff：26 项与 v1.8.5 **逐字节一致**；4 项（`_capabilities_cached`、
  `_luminance_max`、`_switch_input_roundtrip`、`screen_off_many`）仅缓存 key 不同
  （`DEV#EDID`，用户点名保留）。
- 熄灭/点亮调用链内无 `_write_event_log`、无新增 `join`/`sleep`；
  `_write_event_log` 只出现在配置恢复、任务重建、界面异常兜底、时间段重写四处。
- 19 项单元测试通过；`--selftest` 通过。
- 部署：覆盖 `D:\Tool\MonitorBrightness.exe`（部署前后体积/SHA256 见交付记录）。

## [1.9.3] - 2026-11-04

### 回滚（用户裁定：只修被复现的 bug，不许改已验证的操作逻辑）

- **熄灭方式默认值恢复 `ddc`**：撤销 v1.9.0 把默认值从 `ddc` 改成 `system` 的改动。
- **撤销「旧配置 ddc→system」自动迁移**：不再静默改用户配置；被迁成 `system` 且
  未允许未声明值的配置，加载时反向恢复为 `ddc`，并把「system → ddc」写进事件日志。
- **点亮恢复 `mouse_event` 1px**：撤销 `SetThreadExecutionState(ES_DISPLAY_REQUIRED)`，
  恢复 v1.8.5 的 `_nudge_user_input`（点亮命令后移 1px 再移回，用于把系统从"显示器关闭"
  状态踢回有显示）。
- **唤醒句柄生命周期恢复 v1.8.5**：撤销"谁用谁销毁 + 全局 30 秒 deadline"，
  恢复线程 `join(30)` 后统一 `release_targets(targets)`。
- **保留**（用户点名保留）：能力串缓存 key 的 `DEV#EDID` 修复、任务路径重建、
  `parse_hhmm` TypeError、静默异常写入 error.log/状态栏、config 原子写、Pillow 守卫。

### 验证（不触碰屏幕）

- 函数级 diff：`_broadcast_monitor_power` / `screen_off_system` / `screen_on_system` /
  `_nudge_user_input` / `_wake_one` / `_output_recycle` / `screen_off_cfg` / `screen_on_cfg` /
  `wake_options` / `mark_screen_state` / `_write_vcp` / `_read_vcp` / `enumerate_targets` /
  `release_targets` / GUI 的 `screen_off`/`screen_on`/`run_bg` 与 v1.8.5 **逐字节一致**；
  仅剩缓存 key 差异（用户点名保留）。
- 干跑（写操作全部打桩）：ddc 熄灭 = 每台 1 次 `0xD6=2`，2 台共 1.4 ms；
  system 熄灭 = 1 次 `SC_MONITORPOWER` 广播；与 v1.8.5 调用序列一致（1.7 ms / 0.5 ms）。
  点亮序列与耗时（~4.0 s，含固定的 0.35/0.8/2 s 等待）与 v1.8.5 一致。
- 22 项单元测试通过（新增默认值/反向恢复断言）。

## [1.9.2] - 2026-11-04

### 新增（用户要求：任务重建成功要有明确提示）

- **新增「应用」按钮**：定时卡片状态行加了显式的「应用」，按当前时间段强制重建
  计划任务（旧版只有切换开关或改时间段才会写任务，想"照现在配置再来一遍"没入口）。
- **成功确认弹窗**：手动「应用」/ 开启「启用每日定时」重建成功后，弹自绘深色窗
  （1px 描边、圆角、主色「确认」按钮），正文含触发档位数与具体时间、下次运行时间、
  本次是否更新了任务路径/触发点、登录校准状态；点「确认」关闭。不是原生 messagebox。
- **失败不弹**：重建失败仍走 `showerror` + 状态栏，不伪装成功。
- **启动自动重建不弹窗**：开机自检每次都可能自愈（换 exe 目录尤其常见），弹窗会糊脸；
  反馈改走状态卡 + 事件日志，日志现在带"档位数 + 下次运行时间"。
- **线程**：`run_bg` 完成回调再 `root.after(0, …)` 回 Tk 线程弹窗，不在后台线程碰 UI。

### 修复（截图取证时发现的 Tk 合成输入问题）

- Tk 的 Windows 端口会用线程键盘状态里的 `VK_LBUTTON` 过滤 `PostMessage` 合成鼠标消息；
  取证脚本改为按下/抬起各设一次 `SetKeyboardState`（只影响本线程），否则点击被静默丢弃。
  弹窗本身是普通 Toplevel + 子控件，没有 `UpdateLayeredWindow`，按钮由 DWM 正常合成。

## [1.9.1] - 2026-11-04

### 修复（真机反馈：点「添加时间段」仍无弹窗，窗口像没反应）

- **根因（具体到行）**：`parse_hhmm()`（`monitor_brightness.py:1450`）返回的是
  "当天分钟数 int"，而 `SchedulePanel.add_row()`（`:3699`）写成
  `hh, mm = parse_hhmm(...)`，点击瞬间抛
  `TypeError: cannot unpack non-iterable int object`。v1.9.0 只是把按钮从禁用
  改成可点，第一次真正执行到这条路径；windowed 打包后 `sys.stderr` 为 `None`，
  Tk 回调异常被静默吞掉，所以界面看起来"完全没反应"。
- **改法**：`add_row` 按分钟数直接 `(m + 60) % 1440` 递增；同时给根窗口安装
  `report_callback_exception`，异常写 `%APPDATA%\MonitorBrightness\error.log`，
  并在状态栏显式显示"界面异常：…"，不再出现点了没反应的黑洞。
- **回归**：`AddButtonRegression` 改为真实 `SlotEditor`：点击后 300ms 内断言
  Toplevel `winfo_ismapped()` 且宽高 > 0；再在弹窗填 `07:20 / 60%` 保存，
  断言列表 6 档、config 落盘、弹窗关闭。
- **截图取证**：独立桌面 + `PrintWindow`，不抢前台、不移动真实光标：
  `proof_v191/01_before_click.png`、`02_dialog_visible.png`、`03_after_add.png`。
- **构建**：`APP_VERSION` 1.9.1，`VERSION_DIR=dist_v191`。

## [1.9.0] - 2026-11-04

### 修复（用户反馈：定时没准时执行）

- **根因（运行取证）**：任务 `\MonitorBrightness_Schedule` 只有用户手动点「应用」才重建；
  exe 每版换目录（`dist_v185` → `dist_v186`）后 action 仍指旧路径，任务"跑了"却找不到
  程序（`LastTaskResult` 0x80070002）。而每次重建又是先 `Unregister` 再 `Register`，
  把 `LastRunTime` 重置成"从未运行"，且新触发的 `StartBoundary` 从"今天"算起，
  当天已过去的档位不会再触发。
- **改法**：启动时读落盘的任务 XML，比对程序路径 / 参数 / 全部触发点 / `StartWhenAvailable`，
  不一致就**静默重建**（后台线程，写事件日志）；已存在时优先 `Set-ScheduledTask` 原地更新
  （尽量保留上次运行记录），失败才回退卸载重注册。新增 `--ensure-schedule` 供无界面自愈。
- **改法**：时间段增删改后立即落盘；定时已启用时 500ms 防抖自动重写任务
  （旧版只有开关切换才保存，改完时间不关开关触发器还是旧的）。
- **界面**：任务状态行现在显示**下次运行 / 上次运行 / 上次结果**（`0x0` 成功、
  `0x41303` 从未运行），失败不再是"沉默的"。

### 新增（用户反馈：打开程序先补检一次）

- 窗口显示后 900ms 在后台线程判定：今天已到点的最后一档若错过 ≤12 小时、且
  `last_fired` 不是"今天 + 这一档"，就补执行一次。12 小时的取舍：覆盖前一晚关机、
  早上开机的场景；更久的档位意图已过期，下一档往往就在眼前。
- 防重复：`last_fired`（日期 + 档位 + 秒级时间戳）由计划任务与补检共同写入；
  保存时与磁盘记录取较新者，避免常驻 GUI 用旧内存值覆盖任务刚写的记录。
- 事件日志 `%APPDATA%\MonitorBrightness\events.log`，界面「定时」卡下方直接显示
  `今天 08:15 补执行 08:30 档（错过 31 分钟）`、`计划任务已按当前程序重建` 等记录。

### 修复（用户反馈：「添加」按钮没反应）

- **根因（最小复现）**：`render()` 把「＋ 添加时间段」的可用状态与"启用每日定时"开关绑定，
  默认关闭时按钮置灰；自绘 `Button` 在禁用时点击静默 `return`（连提示都没有）。
  仅在"定时未启用"或"正在注册"时无效。
- **改法**：添加/编辑始终可用，只受执行中的忙碌门闩影响；新增回归测试
  （隐藏 Tk 下点击 → 列表 +1 → config 落盘）。

### 变更（用户反馈：左右滑块不好用）

- 定时时间控件改为**可直接键入** `HH:MM`（接受 `9:5`、全角冒号、`0905`）+ ▲▼ 15 分钟步进
  + 四个常用预设（08:30 / 12:00 / 18:00 / 21:00），键盘 ↑/↓ 也能步进。
- 配置 schema 不变（`slots[].time/level/screen`），旧的 `day_time/night_time` 迁移、
  `9:5` 这类写法统一规整为 `09:05` 并去重。

### 稳定性（复核清单中判定"必须修"的项）

- **DPI**：启动前声明 per-monitor v2（失败回退 per-monitor / system aware）；
  `ScrollArea` 限高改用当前显示器 `rcWork`（扣任务栏），不再用主屏全高 -180。
- **配置**：`config.json` 改原子写（同目录 mkstemp + `os.replace`）；读失败不再静默，
  保留 `config.json.bad-*.json` 副本并在界面显式提示。
- **缓存**：能力串 / 亮度上限的 key 改为 `DEV#EDID 短哈希`，换面板不再沿用旧缓存；
  读不到 EDID 时退回旧行为。
- **Pillow**：改为守卫 import。缺 Pillow 时 CLI 全部可用，GUI 明确提示后退出。
- **点亮**：移除 `mouse_event`（真实移动光标 1px），改用
  `SetThreadExecutionState(ES_DISPLAY_REQUIRED)`，不产生任何输入事件。
- **句柄生命周期**：唤醒/型号线程改为"谁用谁销毁"句柄，`join(30)` 超时后不再
  `DestroyPhysicalMonitor` 仍在被线程使用的句柄；超时会在结果里明确说明。
- **默认熄灭方式**：`ddc` → `system`。旧默认值与 `ddc_allow_undeclared=False` 组合会
  让新装用户点「熄灭」被"面板未声明待机"闸门全部跳过（按钮像没反应）。读取旧配置时，
  这条组合（只可能是没动过的默认）自动迁移为 `system`；主动选过 DDC 的用户
  （确认框会置 `ddc_allow_undeclared=True`）保持原选择。

### 构建

- `APP_VERSION` 1.9.0，`VERSION_DIR` 改为 `dist_v190`；新增 `tests/`（`python -m unittest`，18 项，不碰硬件）。

## [1.8.5] - 2026-11-03

### 修复（用户反馈两项）

- **修：时间段行鼠标扫过文字就消失**。根因：行复用了自绘 Button，行内容是
  "额外"画上去的，而 Button 的 hover 事件会 `delete("all")` 重画底色——
  把自定义文字一起抹掉。修复：新增 `_SlotRow(Button)` 子类，重写 `_draw`
  让底色和内容同一次绘制（hover 重画天然完整）；定时未启用的整行变暗
  也改走 `set_dim()`，旧版找子 Label 的置灰循环删除。
- **修：双显示器上弹窗先闪现在别处再跳到主窗前**。根因：Toplevel 创建后
  先被窗口管理器按默认级联位置显示一帧，`show()` 里才 `geometry()` 挪过来。
  修复：Sheet 与 DarkBox 一律**创建即 `withdraw()`，定位完成 `deiconify()`**
  —— 弹窗只出现一次，直接在主窗中心。六项回归全过（hover 前后文字一致、
  置灰/恢复、设置/编辑器/消息框定位与显示）。

## [1.8.4] - 2026-11-03

### 修复（用户反馈"熄灭屏幕时间太久" → 实测定位）

- **根因（实测）**：DDC 熄灭前按 v1.7.x 的能力串闸门逐台读能力串，而能力串读
  实测 **3.1 秒/台**（VCP 读写各只要 62ms）——两台串行 6.3 秒，占了熄灭耗时的 97%。
- **修复**：能力串是面板的**静态固件属性**，按设备名缓存并随配置持久化
  （load 播种 / save 写回，换显示器后首次仍会实测刷新）。
  实测：冷启动（含实读）6163ms → 热路径 **1ms**（写打桩下），实际熄灭只剩
  每台一次 0xD6 写入（约 125ms）。
- `monitor_model` 与点亮时的信号源选择同样走缓存（型号显示也因此秒出）。
- 能力串闸门（未声明 02 不盲写）逻辑不变，只是不再重复读。

### 构建（用户问"exe 还能更小吗"）

- **32MB → 15MB（-53%）**。用 archive viewer 取证发现两条"鲸鱼"：
  1. **numpy 全家桶（含 20.5MB 的 OpenBLAS DLL）** —— 被 PIL 的 `_typing` /
     `Image.__array_interface__` 等可选依赖静态引入，运行时从不执行
     （`TYPE_CHECKING` 分支 / 函数内懒导入），排除完全安全；
  2. **AVIF 插件（4.3MB 的 `_avif.pyd`）** —— 只创建内存位图的本程序用不到。
  另排除 Pillow 用不到的编解码插件与 freetype/lcms/webp（约 -2MB）。
  安全性：PIL 对插件缺失的设计就是"静默跳过"；打包脚本 `_build.py` 已固化
  排除清单，后续打包自动生效。验证：GUI 启动、AA 渲染、CLI 均正常。
  （如需再压可上 UPX 到 ~11MB，但有杀软误报风险，未采用。）

## [1.8.3] - 2026-11-03

### 变更（用户反馈两项）

- **主界面不再出现任何 DDC 字样**（"太深奥了"）：单屏待机模式下状态卡的
  "圆点 + 标题 + 时间"整行隐藏，只留提示行（亮度/恢复提示）与操作按钮；
  设置里「DDC 单屏待机」改名「单屏待机」，相关提示/错误文案同步改写。
  DDC 的完整解释只保留在「说明」弹层。
- **修：定时卡下缘贴窗口下边**。在滚动内容末尾加 10px 底部留白
  （实测卡底到窗口底正好 10px）。

## [1.8.2] - 2026-11-03

### 修复（用户反馈"响应速度不正常" → 检索 + 实测定位）

- **根因（实测）**：v1.8.1 把"探测亮灭+读亮度"合并进 `read_current`，而它会在
  每次应用亮度/切换勾选后自动执行 —— DDC 事务量从 1 读/屏（124ms）涨到
  3 读/屏（371ms，实测 2 屏）；再叠加每次探测后的 `geometry("")` 整窗重排。
  渲染层实测无恙（启动 470ms、滑块 50 步 18ms）。
- **自动刷新回归轻量路径**：`read_current` → `refresh_brightness()`（1 读/屏），
  全量探测（371ms）只留给「检测」按钮、启动和熄灭/点亮状态切换点。
  实测：切换勾选 UI 即时响应（读走后台线程）、应用预设 435ms。
- **修：启动时状态卡停在默认值**。轻量刷新与全量探测共用 `_probing` 标志，
  启动时前者占住标志导致后者被守卫静默跳过（DDC 模式下显示"屏幕亮着"而非
  「DDC 单屏待机」）。改用独立 `_brighting` 标志。
- **`_fit_window` 防抖**：合并 80ms 内的连环触发；窗口请求高度没变就跳过
  `geometry("")`（整窗重排不便宜且会闪）。
- **卡片渲染守卫**：尺寸没变不重画（防 `<Configure>` 反馈循环互相喂事件）；
  滑块填充宽度量化到 4px，拖动不再逐像素生成新贴图。
  依据：tkinter 图片性能共识——"UI 卡顿多因在 resize/mousemove 等高频事件里
  重采样而缺少防抖与缓存"；实测取证后才动手。

## [1.8.1] - 2026-11-03

### 变更（用户反馈四项）

- **默认熄灭方式改为 DDC 单屏待机**（`screen_off_method` 默认值 system → ddc）；
  配置里同时打开 `ddc_allow_undeclared`（本机两台面板实测可唤醒）。
- **DDC 模式下状态卡不再显示"亮着/熄灭"结论**：`0xD6` 回读不可信（本机实测会撒谎），
  状态卡改为显示「DDC 单屏待机」+ 灰点，右侧时间结论一并隐藏；
  熄灭/点亮两个按钮都可用（不再按结论互斥置灰）；亮度提示行保留。
  切回「系统级」即恢复亮灭结论显示。
- **主界面重排**：显示器选择移到最上面，屏幕控制（状态卡）下移到其后面，
  之后依次是亮度、定时。
- **修复：定时区下边缘被窗口裁切**。根因是窗口 `resizable(False)` 后 WM 不跟随
  异步晚到的内容（任务状态行、新增时间段）长高。修复：`ScrollArea.refresh()`
  触发 `App._fit_window()`（`geometry("")` 按请求尺寸重排），内容超高仍由
  滚动区封顶兜底；封顶余量从 140px 加到 180px。

## [1.8.0] - 2026-11-03

### 变更（界面按 Apple HIG 重构：先出 HTML 设计稿 → 按"上个版本 + 设计稿"重做）

设计稿：`design/ui-mockup.html`（可交互，含状态切换演示与两个弹层）。

**主界面只留四块**（对照设计稿逐项落地，删除了全部旧交互残留）：

- **状态卡**：`● 屏幕亮着 · 15:11 点亮`（短格式）+ 常驻提示行。
  「熄灭 / 点亮 / 检测」三按钮随状态切换主次并自动置灰；检测动作合并了
  亮灭结论与当前亮度读取（一次后台任务），提示行显示 `当前 75% · 2 台显示器`。
- **显示器**：圆角勾选框 + 型号 + `分辨率 · 主/副 · DISPLAYx`；
  分组标题行右侧「全选 / 全不选 / 刷新」轻链接。
- **亮度**：自绘细轨道滑块 + 百分比，**松手即写回**选中显示器（拖动过程不刷 DDC）；
  预设为分段控件，当前值匹配时高亮。**删除了「应用到选中显示器」「读取」
  「当前亮度：…」整行** —— 设计稿中没有这些。
- **定时**：药丸开关「启用每日定时」，**切换即注册 / 注销任务计划**
  （注册失败自动把开关拨回去）；时间段列表点行弹编辑器（时间 / 亮度 /
  到点熄屏点亮 / 删除）；底部任务状态行
  `● 任务计划：已启用 · N 个触发点 · 补跑已开 · 下次 21:00 · 检测`。
  **删除了「保存并启用定时」「取消定时」「测试当前档」三个按钮** ——
  开关本身承担保存/取消，测试档属于旧交互。
- **删除底部状态栏**：所有操作反馈改为状态卡提示行的**临时消息**
  （闪 3 秒回到常驻提示，`status_var` 经 trace 统一接入）。
- **弹层**：「设置」（托盘 / 最小化到托盘 / 自启 / 热键 / 熄灭方式 / 自动点亮 /
  切信号源 / 预设数值 / 关于）与「说明」（状态判据 / 两种熄灭方式 / 唤醒阶梯 /
  排查命令）只从标题栏右侧进入，主界面不再出现任何解释性文字。
- **控件全部自绘**：圆角卡片、三态圆角按钮（含置灰）、药丸开关、分段控件、
  细轨道滑块、圆角勾选框（逐行按圆方程内缩绘制，四角透明）。

### 变更（用户反馈"圆角和设计稿差太多" → 检索后整体换渲染管线）

- **根因（检索交叉验证）**：Tk Canvas 在 Windows 上没有抗锯齿 ——
  CustomTkinter 官方 README 明说"只有 macOS 有"；`smooth=True` 多边形只能改善
  曲率（Stack Overflow 权威答案），消除不了锯齿。矢量画圆角到不了设计稿的质量。
- **方案**：全部圆角改用 **Pillow 4× 超采样渲染 + LANCZOS 缩小 + 带 alpha 的
  PhotoImage 贴图**（Tk 8.6+ Canvas 原生支持图片 alpha；Pillow 本就是依赖）。
  覆盖：卡片、按钮、开关、分段控件、滑块轨道/手柄、状态圆点、时间段 chip、
  勾选框（对勾改为带 joint 的折线）。矢量圆角代码（`_round_rect`、四角啃角）
  全部移除。
- 卡片从 Frame 改为 Canvas 承载：内部 Frame 用 `create_window` 挂载，
  尺寸按内部请求值显式设置（Canvas 不传播子控件尺寸）；
  渲染结果按参数缓存（`_AA_CACHE`），引用全局持有（`_AA_REFS`）。

### 修复（重构中踩到的，已记入 AGENTS.md）

- **`self._w = width` 会覆盖 tkinter 的控件路径**（`Misc._w`）→ 之后建子控件直接
  `TypeError: unsupported operand type(s) for +: 'int' and 'str'`。改名为 `_width`。
- **Toplevel 弹层没有强引用会被 GC 连窗口一起收走** → 必须由 App 持有；
  否则"点了设置没反应"。已用 `self._sheet` / `self._editor` 持有。
- **弹层尺寸必须在内容搭完后再设置**：基类构造时 body 还是空的，量出来只有 144px，
  被 `resizable(False)` 锁死后内容全被裁掉。改为子类末尾调用 `show()`。
- **控件必须在目标父容器里创建**：先 `Switch(卡片)` 再 `row.pack(...)` 会跑到卡片其它位置，
  已改成 `row(..., builder=lambda p: Switch(p, ...))` 的写法。
- **测试脚本把每个步骤调度两次会制造假阴性**（链式 `after` + 顶层 `after` 各一次）→
  验证异步流程时只允许一个调度入口；本次曾据此误判"滑块下发错值"，排查后确认代码正确。

## [1.7.1] - 2026-11-03

### 变更（用户反馈："动鼠标不会亮屏吗" → 检索取证后定案）

- **DDC 熄灭：能力串闸门 + 显式风险确认**。本机面板声明 `D6(01 04 05)`，
  **不含 `02`（待机）**；而 v1.7.0 事故正是盲写 02。现在：
  - 默认跳过未声明的值，并在错误里说明面板只支持哪些值；
  - 用户在下拉里主动选「DDC 单屏待机」时，弹风险确认；确认后才置
    `ddc_allow_undeclared=True`，允许强制写入。
  依据：MS Learn `SetVCPFeature` 明确警告盲写未实现的 MCCS 值会导致
  "undefined monitor behavior"；ddcutil 文档说明 I2C 只确认"包收到了"、不确认执行。
- **唤醒序列新增"输出重驱动"一级**：`SC_MONITORPOWER 2 → -1`，强制 GPU 与面板重新握手。
  依据：公开排查一致把"亮着却黑屏"归因为 GPU-面板握手失败，标准恢复手段就是
  切一次显示模式 / 让输出重新上电。此级只在屏幕本来就黑时执行，不产生额外闪烁。
- 熄灭时同时锁屏的方案已否决（用户不要；且锁屏会打断远程会话）。

### 新增（用户反馈："检测亮灭看不出结果"）

### 新增（用户反馈："检测亮灭看不出结果"）

- **「检测亮灭」改成"一句结论 + 一行依据"**：
  - 结论行（正常字色）：`屏幕：亮着（11-03 15:11 点亮）` / `屏幕：熄灭中（… 熄灭）`；
    不再把 `0=亮（0xD6=1 开）· 1=亮（…）` 这种原始回读堆给人看。
  - 依据行（灰字，自动换行）：`依据：记账为主 · DDC 回读 0=开、1=开（会撒谎，仅参考） · 上次输入 3 分钟前`
  - 状态栏同时回声一句「检测完成 — 屏幕：…」，点完必须看得见有结果。
- **新增真正能判"亮没亮"的判据**：系统级熄灭后，只要出现过键鼠输入，Windows 就已经把
  屏幕唤醒 —— 用「熄灭时刻的 `GetTickCount`」与「当前 `GetLastInputInfo` idle」比对即可确定，
  不需要猜。判据优先级：**输入唤醒 > 软件记账 > DDC 回读**。
- 结论为"被输入唤醒"时会**顺手把记账纠正为亮**（否则界面一直显示熄灭中，而用户明明看着亮屏）。
- `--probe` / `--screen status` 输出同一套结论。

### 修复（现场事故驱动，优先级最高）

- **「熄灭」改为 Windows 系统级 `SC_MONITORPOWER`，不再用 DDC `0xD6=2`**
  - 事故记录：v1.7.0 在本机（Legion R27qe ×2，DP 直连）实测写入 `0xD6=2` 后，
    面板背光真的灭了，但**回读仍是 `1`、亮度照样读得到**；
    随后 `0xD6=1` → 写回亮度 → `0x60` 切源（4 秒往返 + 补发）全部下发成功，
    **屏幕依然是黑的**，最后靠物理电源键才恢复。
  - 结论：DDC 待机这条路"熄灭很容易、点亮不由软件决定"，不能作为默认行为。
  - 现在：熄灭 = `SendMessage(HWND_BROADCAST, WM_SYSCOMMAND, SC_MONITORPOWER, 2)`，
    点亮 = `…, -1` + 一次输入注入。恢复由系统负责，不依赖面板固件。
  - 代价：只能**整组熄灭**，不能只灭其中几台（防窥场景没有区别）。
- 新增配置 `screen_off_method`：`system`（默认）/ `ddc`（高级，保留逐台 DDC 待机）。
  界面上是一个「熄灭方式」下拉框，DDC 项旁标注"本机实测可能唤不醒"。
- 定时档位的「同时熄屏 / 点亮」也走同一分派，因此定时熄屏同样可恢复
- 计划任务里的 `--apply-schedule`、CLI `--screen off|on` 一致

### 修复（走查发现）

- **枚举句柄泄漏**：`resolve_monitors()` / `selection_payload()` 每次调用都会
  `enumerate_targets()` 却不 `release_targets()` —— 保存设置、解析选择时每次漏一个句柄；
  长跑会慢慢耗尽（正是"越用越不灵"的来源之一）。现已加 try/finally
- 移除死代码 `list_monitors()`（返回未释放的句柄，纯陷阱）

## [1.7.0] - 2026-11-03

### 新增

- **三个快捷预设亮度按钮**（用户需求：一键切到常用亮度，不想拖滑块）：
  「快捷预设 `0% / 75% / 100%`」一行，点一下把**全部**显示器切到该亮度；
  值存在配置里（点「改值」改，深色模态框），按钮文字始终显示当前值。
  预设故意**不受勾选影响** —— 预设的语义是"整体到位"，少调一台会留下亮度不一致的屏
- **亮灭状态可读**（用户需求：能不能读出显示器现在亮没亮）：
  新增 `probe_states()` + 界面「检测亮灭」按钮，综合 `0xD6` 电源模式回读与
  `0x10` 亮度可达性，给出 `亮 / 灭 / 未知` **并标注依据**；
  熄屏/点亮后自动重测一次。`--probe` 等价命令行
- **`--diag` 只读诊断报告**：枚举结果（设备名/分辨率/主副屏/物理描述）、
  每个输出的 `0xD6 / 0x60 / 0x10` 回读、能力串解析出的型号与支持输入源、
  设备名锚点解析结果、三条例行任务状态。专为"另一台电脑点不亮、现场无法调试"设计
- `--list` 增加当前输入源（`DP-1` / `HDMI-1` …）
- 点亮时是否允许「切信号源」做成一开关（`wake_switch_input`，默认开）

### 修复

- **点亮不可靠（换电脑后有时点不亮，尤其 DP+HDMI 双线的屏）**，三层原因都改掉了：
  1. 旧版**唯一**的唤醒手段是 `0x60` 切信号源再切回，且固定的"另一个输入"写死成
     `4`（DVI-2）—— 多数显示器根本没有这个口，切过去即无信号、面板进省电，
     切回来能不能醒取决于链路重训练，"有时行有时不行"就是这么来的。
     现在改为**分级唤醒**：`0xD6=1` → 写回亮度 → 系统输入注入（`mouse_event` 抖动
     1px，踢醒 Windows 的显示状态）→ 最后才切信号源，且只在能力串声明的口里选、
     只选 DP/HDMI、优先"另一种口"
  2. **序号漂移**：`monitors` 只存下标，而 `EnumDisplayMonitors` 的顺序会随驱动/接线
     重排 → 熄的是 A、开机后点的是 B。现在配置同时存 `monitor_ids`（设备名锚点），
     执行前先按设备名重算下标
  3. **已经亮着的屏也被切信号源**（白闪 2~3 秒，双线时还可能切到空口）：
     现在只有"软件确实熄过这块屏"时才做这一招，亮着的时候只发电源/亮度/输入三级
- **`0xD6` 回读在待机状态下也会撒谎**（现场取证）：写入 `0xD6=2` 之后回读仍是 `1`、
  亮度照样读得到。所以**不拿回读判断"是否点亮成功"**——只保证命令下发到位，
  界面把回读值作为"证据"显示，并提示"若确实黑着该怎么办"（否则会出现
  "程序说点亮成功、屏幕其实黑着"，与 v1.5.0 事故同源）
- **`monitorcontrol` 4.2.0 在 Python 3.14 上枚举直接抛 `TypeError`**
  （`expected LP_PHYSICAL_MONITOR instance`，新版 ctypes 对"数组冒充指针"更严格），
  源码态根本列不出显示器。改为**自带 dxva2 后端**，`monitorcontrol` 不再是依赖
- **两套枚举各排一次序**：`monitorcontrol` 与 `enum_displays()` 各自枚举，
  顺序一旦不同就整体错位。现在只有 `enumerate_targets()` 一个枚举源
- **DDC 句柄泄漏**：旧代码只 `GetPhysicalMonitorsFromHMONITOR` 不
  `DestroyPhysicalMonitor`，反复操作会慢慢耗尽句柄（长跑后"越用越不灵"）
- **能力串数值是十六进制**（本机实测 `60(11 12 0F)` = HDMI-1/HDMI-2/DP-1）：
  按十进制解析会得到 `11/12/0` 这种不存在的口，拿去切信号源等于把画面切进黑洞
- **窗口高度超过 1080p 屏幕**（5 个时间段时 1117px，底部控件点不到）：
  内容区改为可滚动，高度按屏幕可用高度封顶，宽度仍随内容自适应

### 变更

- 依赖：`monitorcontrol` 从"必需"改为"不需要"；托盘仍需 `pystray` + `pillow`（可选）
- 配置文件版本 `4 → 5`（新增 `presets` / `monitor_ids` / `wake_switch_input`，旧配置自动兼容）

## [1.6.5] - 2026-10-08

### 新增（用户需求：屏幕是显示还是熄灭，能读出并显示）

- **屏幕状态记账与显示**：软件每次执行熄灭/点亮（按钮 / 托盘 / 热键 / CLI / 定时档）
  成功后都把状态记入配置并落盘；界面「熄屏 / 点亮 / 托盘」区、托盘悬停、
  `--screen status` 都会显示当前状态（熄灭中 / 点亮中）
- ⚠️ **如实标注数据来源**：本机 DDC `0xD6` 硬件回读不可信（寄存器值 ≠ 面板事实，
  v1.5.0 熄屏事故实测），故显示的是「软件最后一次操作记录」——
  物理电源键 / 系统自动熄屏不在此追踪，界面已注明
- 自测 139 → 144 项（记账 / 显式 cfg 不落盘由调用方管 / 无动作档不改状态）

## [1.6.4] - 2026-10-08

### 修复

- **「屏幕」下拉框回显方向反了**（用户反馈：重启后设置的熄灭/点亮全变回「不变」）：
  存储一直是对的（config 里 screen=off/on 都在），但重开程序构建行时，
  用「标签→值」字典去查「值」—— 永远查不到而回落「不变」；
  此时再点保存就会把「不变」写回去（破坏性）。改为正确的「值→标签」映射
  `SCREEN_LABEL_BY_VALUE`，并新增往返测试（config → 下拉框显示 → 读回不丢）

## [1.6.3] - 2026-10-08

### 新增

- **任务计划状态展示真实注册的定时清单**（用户需求：能看清现在已有的定时）：
  「定时」行展开为系统里**实际注册**的每个触发时间，并与当前配置联显
  亮度 / 屏幕动作 —— 如 `• 21:00 → 0%`、`• 23:00 → 0%（同时熄屏）`；
  时间在任务里注册了但配置中已删的档，会标注「当前配置中无此档」，
  方便发现配置与注册不同步；数据来自任务 XML（快路径，无 TRIG 的兜底路径回退单行）
- 窗口高度随触发清单行数自适应
- 自测 131 → 137 项（清单渲染 / 兜底回退 / 不同步标注；单实例互斥体名可注入，
  测试不再受"用户正开着 GUI"影响）

## [1.6.2] - 2026-10-08

### 新增

- **托盘开关**：界面新增「系统托盘图标」勾选框（默认开）——关闭后不创建托盘、
  点 X 直接退出程序；随时可再打开（运行中即时生效）
- **单实例限制**（用户反馈：多次打开会开多个）：GUI 启动时获取命名互斥体，
  重复启动时唤起已有实例的主窗口（含托盘隐藏态）然后退出；
  ⚠️ **只约束 GUI** —— CLI 模式（计划任务的 --apply-schedule 等）不获取互斥体，
  避免托盘常驻时定时任务被自己拦死
- 自测 126 → 131 项（tray_enabled coerce / 单实例首次获取与二次拒绝实测）

## [1.6.1] - 2026-10-08

### 修复

- **「屏幕」下拉框深色模式**（用户反馈）：ttk Combobox 输入框部分走 `TCombobox` style
  （fieldbackground/arrowcolor 均深色）；弹出的下拉列表是原生 Listbox 且弹层路径
  可能不含 TCombobox 前缀，故 `*TCombobox*Listbox.*` 与 `*Listbox.*` 两种
  option 模式双保险，深色底/浅色字/主题蓝选中

## [1.6.0] - 2026-10-08

### 新增（S7：定时熄屏 + 托盘 + 开机启动）

- **定时熄屏/点亮**（调度模型 v4）：每个时间段新增「屏幕」下拉框（不变/熄灭/点亮），
  到点由任务计划执行 `--apply-schedule` 时同时下发亮度 + 屏幕动作 —— 依旧零常驻；
  旧配置自动迁移（缺 screen 字段补「不变」）
- **系统托盘**（pystray，独立 daemon 线程；回调经 `root.after(0,…)` 回主线程）：
  悬停显示定时摘要（各档位 + 下次运行时间）；左键打开主窗口；
  右键菜单：打开 / 熄灭 / 点亮 / 启用定时（勾选态实时反映）/ 退出
- **点 X = 最小化到托盘**（退出在托盘菜单）；缺 pystray 环境自动降级为直接退出
- **开机自动启动**：HKCU Run 注册表键（免管理员），界面勾选即生效，
  启动后直接进托盘（`--minimized`）
- 托盘菜单可直接切换「启用定时」—— 勾上=写任务计划，取消=注销任务，与主窗口同步
- 自测 113 → 126 项（v4 迁移 / screen 字段 coerce / active_slot_dict 含跨午夜回绕 /
  apply_schedule 亮度+屏幕动作联动；另修测试自身两处缺陷）

## [1.5.0] - 2026-10-08

### 新增（S6：熄屏 / 点亮 —— 远程防窥场景）

- **熄灭显示器**：DDC `0xD6=2`（待机）—— 面板全黑，Windows/远程输入都唤不醒它
- **点亮显示器**：**信号源自动切换**（`0x60` 换输入口 3 秒再切回）—— 本机单变量实测
  唯一可靠的软件唤醒路径（端到端 2/2 成功）；点亮时亮着的屏会闪 3 秒（正常现象）
- **命令行**：`--screen off|on`（远程时敲命令即可，零常驻）
- **可选热键**（默认关）：Ctrl+Alt+Shift+O 熄灭 / P 点亮；开启需保持程序运行（常驻监听）
- **保险丝**：熄灭后 N 分钟自动点亮（可设 0-120 分钟，默认关；远程建议设值防失联）
- ⚠️ **硬件红线（实测事故换来的）**：`0xD6=4/5`（软关/硬关）在本机 Legion R27qe 上
  面板固件级唤不醒 —— DDC 点亮/驱动重启/拓扑重握手/信号源切换全部无效，
  只有物理电源键能救，且 0xD6 回读值是假的。**代码只允许用待机档(2)**，红线写进源码注释
- 自测 104 → 113 项（含 AST"未定义名"守卫抓到一处真 bug：`import ctypes.wintypes`
  不绑定裸名 wintypes，服务层运行时会 NameError —— 模块级显式导入修复）

## [1.4.1] - 2026-10-08

### 变更（仓库信息维护；程序行为与 1.4.0 完全一致）

- 新增 **LICENSE**（MIT）
- 新增 **.gitattributes**（行尾规范：仓库 LF，`*.bat`/`*.cmd` 强制 CRLF —— cmd 对 LF 的
  goto/标签解析不可靠；图片与 exe 标记 binary）
- README 顶部加 Release / License / Platform 徽章
- GitHub 仓库元信息：补 topics、homepage（指向 releases/latest）、description 更新为多时间段口径

## [1.4.0] - 2026-10-08

### 新增（深色弹窗）

- **所有弹出通知改为深色模式**（用户反馈：启用定时后弹出的通知不是深色）：
  自定义 `DarkBox` 模态对话框全面替代 `messagebox` —— 深色背景/文字、主题蓝"确定"按钮、
  居中于主窗口、支持 Enter/ESC 关闭，info/warn/error 三种类型各配图标与颜色
- 原因：messagebox 是 Windows 原生对话框，不吃 ttk 深色主题；
  实测 `SetPreferredAppMode(ForceDark)` 只能暗标题栏、内容区仍为浅色（A/B 截图：
  标题栏暗但内容均值 184 vs 基线 196），故放弃该未公开 API 路线，改用完全可控的自绘对话框
- 模态模式与 CustomTkinter 对话框一致（Toplevel + grab_set + wait_window）
- 移除无效果的 `_force_dark_dialogs`（未公开序数 API，避免系统更新后失效的隐患）

## [1.3.2] - 2026-10-08

### 修复

- **任务计划状态显示「读取失败」**（用户实机抓到）：S5 新增的 `_next_run_text` 里
  `(now or datetime.now()).hour * 60 + now.minute` —— `.minute` 读的还是原始 `now`（None）
  → AttributeError；而 `query_task_status_local` 的解析段没有 try 保护，异常炸出去
  被 job 兜底接住 → 返回空串 → 两条任务都显示「读取失败」。
  现改为 `now_dt = now if now is not None else datetime.now()`（与 `_minutes` 同款写法），
  并补了真实路径测试（query_task_status 本机实测返回 Schedule/CatchUp 两行）。
  此前 96 项自测没抓到的原因：任务状态查询这条真实路径从未被任何测试调用过。

## [1.3.1] - 2026-10-08

### 修复

- **点「保存并启用定时」报 NameError: register_tasks is not defined**（用户实机抓到）：
  S5 施工按锚点整段替换时，把夹在 `build_register_script` 与 `build_unregister_script`
  之间的 `register_tasks` 一并删掉了；96 项自测当时没抓到 —— 因为没有任何测试调用它。
  现已恢复，并加了两道守卫：
  1. **模块完整性检查**（新增自测）：迷你"未定义名"分析 —— 全模块每个函数体内引用的、
     既非局部又非模块级/builtin 的名字必须为 0（含反向对照：在内存里删掉
     register_tasks 后检查器必须报出 `App._save_schedule_inner -> register_tasks`）
  2. `register_tasks` / `unregister_tasks` 存在性断言

## [1.3.0] - 2026-10-08

### 新增（S5：多时间段）

- **时间段数量不再固定为两档**：定时区改为动态行，点「+ 添加时间段」随时追加
  （时间 + 亮度），每行带「删除」按钮（至少保留一档）
- **调度语义（N 档）**：按时间排序，取「time <= 当前时刻」的最后一档生效；
   早于全部档位时取最后一档（跨午夜回绕）。同一时刻只能有一档
- **计划任务合并**：Day/Night 两条任务合并为一条 `MonitorBrightness_Schedule`，
  挂 N 个 Daily 触发器（一条任务多触发器是任务计划程序标准能力）；
  旧任务名注册时自动清理；CatchUp 登录校准任务保留
- **配置 v3**：`slots` 列表取代 day_time/day_level/night_time/night_level 四键，
  旧配置自动迁移（v1/v2 → v3 不丢设置）；「测试当前档」按钮按当前时刻判定下发
- 实测：96 项自测（含 N 档回绕/单档/三档/乱序/迁移）+ 表单交互 9 项 + 下发 4 项全过

## [1.2.3] - 2026-10-08

### 变更（S3 视图/协调者分离，行为不变）

- `App`（517 行 / 34 方法）拆为三个 `ttk.Frame` 子类 + 瘦身后的协调者：
  - `MonitorPanel`（64 行 / 5 方法）：勾选行、全选/全不选、就地改文字
  - `BrightnessPanel`（44 行 / 5 方法）：滑块、"当前亮度"行、应用/读取按钮
  - `SchedulePanel`（101 行 / 9 方法）：启用开关、两档表单与校验、测试/保存/取消、任务状态
  - `App`（**304 行 / 24 方法**，-41%）只保留服务调用、异步编排与弹窗，不再出现建控件细节
- 实测：91 项自测 + 勾选/读取功能 5/5 通过；CC>10 为 0；6 处耗时调用全部后台化
- 顺带：`load_config` 拆出 `_load_model_cache`（CC 11 → 7）
## [1.2.2] - 2026-10-08

### 变更

- **计划任务改指 v1.2.x 的 exe**（此前指向 v1.1.0.exe，工作区一旦清理任务会静默失效）：
  用应用自己的 `build_register_script` 重新注册三条任务（用户真实配置不变），
  实测 `CATCHUP=OK / StartWhenAvailable=True / CatchUpTask=Ready / REGISTER_OK`，
  三个任务 XML 的 Command 均指向 v1.2.x exe
- 文档：AGENTS 基线更新到 v1.2.x、REFACTOR_PLAN 标记 S1/S2/S4 完成（S3 待做）
- 代码行为与 1.2.1 一致，本次升号对应上述文档与任务指向变化
- **规则固化**：今后任何修改（含文档）→ 版本号 +1 → 重新打包 → 重注册任务 → 交付

## [1.2.1] - 2026-10-08

### 变更

- **型号名读取提速**：实测读亮度只要 **~127 ms**，慢的是型号名 —— DDC 能力串 **~3.1 s/台**，
  原先串行读 2 台要 **6.2 s**。改为：
  1. 每台一个线程**并行**读（2 台 ~3.1 s）；
  2. 型号名**持久缓存**进 config.json 的 `models` 字典（按显示器序号），
     **第二次启动起 0 ms 秒出**，DDC 只在缓存缺失时才读
     （换插口导致序号变化时会重新读一次再缓存）。

## [1.2.0] - 2026-10-08

### 变更（架构重构，行为不变）

- **S1 统一异步入口** `run_bg(job, on_done, busy=False)`：此前 6 个耗时动作各自手写
  「建线程 + 投队列 + 写 `_handle_*` + 注册分发表」；现在只剩一个入口，
  新增异步动作只需写一个回调。job 抛出的异常也会回主线程交给回调，不再后台静默吞掉。
- **S2 设置单一来源**：新增 `SETTINGS` 声明表（key/kind/default）与 `SCHEDULE_ROWS`
  （时间+亮度+任务名+标题 绑成一行），默认配置、逐键校验 `coerce_setting`、表单变量、
  两行控件、测试按钮、读表单、注册脚本参数、档位判定全部由表派生。
  实测触点：`day_time`/`day_level`/`night_time`/`night_level` 从 8~9 处降到 **2 处**；
  新增一档只需 `SCHEDULE_ROWS` 加一行 + `SETTINGS` 加两个键。
- 性能保持：`App(root)` 构造+首帧 **~70 ms**（重构前 2639 ms）；6 处耗时调用全部后台化。
- **型号名读取提速**（用户反馈"亮度读取感觉也慢"）：实测读亮度只要 **~127 ms**，
  慢的是型号名 —— DDC 能力串 **~3.1 s/台**，原先串行读 2 台要 **6.2 s**。
  改为①每台一个线程**并行**读（2 台 ~3.1 s）；②型号名**持久缓存**进 config.json，
  第二次启动起 **0 ms** 秒出，DDC 只在缓存缺失时才读（按显示器序号缓存，
  换插口导致序号变化时会重新读一次再缓存）。

### 已知

- `App` 类 517 行 / 34 方法，仍超 Fowler 大类阈值；下一阶段（S3）把三个分区抽成
  `ttk.Frame` 子类，计划见 `REFACTOR_PLAN.md`。

## [1.1.0] - 2026-10-08

### 新增

- **深色主题**：ttk `clam` 主题自定义配色 + DWM 沉浸式深色标题栏，界面无白色区域残留
- **显示器勾选列表**：**每台显示器前面一个勾选框**（勾选态清晰、支持禁用态），
  勾上哪几台就一起下发同一亮度，不用再按 Ctrl/Shift 做多选；
  保留「刷新 / 全选 / 全不选」按钮
- 显示器条目显示**型号 · 分辨率 · 主/副屏 · 设备名**（如 `Legion R27qe Gen2 · 2560×1440 · 主显示器 · DISPLAY1`），
  同型号屏幕也能区分
- 「当前亮度」异步读取，界面不卡死；新增「读取当前亮度」按钮
- 新增 CLI：`--apply-schedule`（按当前时间判定档位下发）、`--list`、`--selftest`

### 修复

- **界面底部「任务计划状态」一直显示「读取失败」**：`query_task_status` 用 `'; '.join`
  拼接 PowerShell 语句，把分号插到了 `}` 和 `else` 之间 →
  PowerShell **语法错误**（实测报「无法将"else"项识别为 cmdlet」）→ 整段解析失败、
  退出码非 0 → 界面只能显示「读取失败」。
  现统一改用换行拼接的 `_ps_script()`（register / unregister / query 三处），
  并只认三个已知任务名，避免 PowerShell 的错误文本混进状态列表被渲成假条目。
- **「登录后自动校准」任务注册不出来**（实机抓到的 bug）：`New-ScheduledTaskTrigger -AtLogOn`
  不带 `-User` 会被判成"任意用户登录"触发，非管理员注册直接报「拒绝访问」；
  又因为脚本带 `$ErrorActionPreference='Stop'`，整段在注册 logon 任务那一步中断，
  白/黑两条日任务之后的所有语句（含 `StartWhenAvailable` 回读）都没执行。
  现改为 `-AtLogOn -User $me`，并把这条单独包 `try/catch`：失败也不拖垮其余任务，
  原因通过 `CATCHUP=FAIL` 带回界面提示。
- **点「保存并启用定时」无声无息**：`save_schedule` 里引用了不存在的属性
  `self.catch_up_on_logon`（正确是 `self.catchup_var`），抛 `AttributeError`；
  而 `--windowed` 打包没有控制台，异常直接消失、连对话框都不弹。
  现整个回调包了异常兜底 —— 任何意外都会变成对话框，不再"点了没反应"。
- **定时在开机时间已过时不生效**（核心修复）：`schtasks.exe` 命令行**没有**「错过就尽快补跑」开关，
  v1.0.0 用它注册的任务在电脑关机 / 睡眠错过时间点后不会补跑。
  改为 PowerShell `Register-ScheduledTask` + `New-ScheduledTaskSettingsSet -StartWhenAvailable`。
- **两条任务同时被补跑会互相覆盖**：任务动作统一改为 `--apply-schedule`，
  由程序按**执行时刻**自行判定该用白天还是晚上档（带 ±2 分钟抖动容错），因此结果幂等。
- **新增「登录后自动校准」任务**（`MonitorBrightness_CatchUp`，登录后 30 秒执行），
  保证开机时间已晚于切换点时也能立刻补上，不依赖 StartWhenAvailable 单独生效。
- 源码模式下注册的任务跑不起来：v1.0.0 用 `sys.executable` 当程序路径，
  直接跑脚本时那是 `python.exe` 而非目标程序。现改为打包态用自身 exe、源码态带上脚本路径。
- 界面卡在「读取中…」：后台线程里调 `root.after` 会抛 `main thread is not in main loop`。
  改为「后台线程 → 队列 → 主线程轮询」，全程不跨线程碰 Tk 控件。
- 「当前亮度」迟迟不出：型号名（MCCS 能力串）实测约 3 秒/台，与亮度读取解耦成两个后台任务。
- 显示器名称显示成 `<Monitor object at 0x...>`：`monitorcontrol` 的 Monitor **没有** `model` 属性，
  旧写法从未生效。现从 MCCS 能力串取型号，并配合 Win32 枚举补分辨率与主/副屏。

### 变更

- **性能：把所有耗时操作移出主线程**（用户反馈"卡顿感太强"）。修复后「双击到看见窗口」
  从 **2639 ms 降到 70 ms**：
  | 操作 | 修复前（主线程同步） | 修复后 |
  |---|---|---|
  | 启动时查任务计划状态 | 2441 ms（PowerShell 冷启动） | **0 ms**（改读本地任务 XML，~1 ms） |
  | 点「保存 / 取消定时」 | ~3000 ms 界面冻结 | 后台执行，不冻结 |
  | 点「应用到选中显示器 / 测试」 | 370 ms 界面冻结 | 后台执行，不冻结 |
  - 任务状态改走 `query_task_status_local()`：直接解析 `<SystemRoot>\System32\Tasks\<任务名>`
    的 XML（UTF-16 LE），取 Enabled / StartWhenAvailable / StartBoundary，
    「下次运行」由 StartBoundary 的本地时间推算（显示为「今天/明天 HH:MM」）；读不到才回退 PowerShell。
  - 状态区**固定 4 行**（启动即写占位），消除异步结果回来时的窗口高度跳变。
  - 型号名到达时**就地改那一行文字**，不再销毁重建整个勾选列表。
  - 耗时操作进行中禁用相关按钮，避免连点起一串后台线程。
- **结构：按量化审计结果重构**（判据见 DEVELOPMENT.md「架构健康度」）
  - `App._build` 92 行 → 拆成 `_build_monitor_group` / `_build_brightness_group` /
    `_build_schedule_group`（最长 35 行）
  - 白天/晚上两行输入合并为 `_build_time_row()`，去掉一份重复
  - 圈复杂度 >10 的方法：**4 个 → 0 个**
- **显示器改为每台一个勾选框**：勾上哪几台就一起下发同一亮度，不用再按 Ctrl/Shift 多选；
  保留「刷新 / 全选 / 全不选」
- 配置文件升级到 v2：`monitor`（单序号）→ `monitors`（序号列表）；旧配置自动迁移
- 定时档位校验：白天与晚上时间不得相同，时间格式必须是 `HH:MM`
- **界面配色重做**：去掉满屏饱和蓝，改成中性灰打底（`#1e1e1e` / `#252525` / `#333`），
  强调色只出现在「主按钮 / 勾选框选中态 / 列表选中」三处；分组标题由"蓝色粗体"改为常规字重浅灰；
  滑块改为中性灰
- **勾选框改为 ttk 官方扩展方式**：用 `style.element_create` + `style.layout`
  替换 `Checkbutton.indicator` 指示器元素（纯代码生成的图片，不引入外部资源文件）。
  ⚠️ 修正上一版的做法：原先给 `tk.Checkbutton` 设 `selectcolor=强调色`，
  导致**未勾选时方块也是蓝色的**，跟勾上分不出来（用户反馈的问题）

## [1.0.0] - 2026-09-25

### 新增

- 图形界面（tkinter）：显示器选择、亮度滑块即时调节
- 每日定时：白天 / 晚上两个时间点与亮度，一键写入 Windows 任务计划程序
- 命令行模式：`--set <index> <value>`，供任务计划静默调用
- 单文件 exe 打包（PyInstaller `--onefile --windowed`，约 14 MB）
- 配置持久化：`%APPDATA%/MonitorBrightness/config.json`
- 附 PySide6/Qt 界面变体源码（`monitor_brightness_qt.py`）

[1.0.0]: https://github.com/Simiely/MonitorBrightness/releases/tag/v1.0.0
