---
id: docs.walkthrough.report-v2.17.3
title: 场景走查报告 · Rust 原生 v2.17.3（2026-12-30）
summary: Rust 原生 v2.17.3 场景走查：8 个功能/状态一致性缺陷与 3 个异步边界问题，随后在 v2.17.4 按根因收口。
type: explanation
kind: report
status: archived
owner: "@simiely"
source_type: code
source: docs/walkthrough/scenarios.md
last_reviewed: 2026-12-30
---

# 场景走查报告 · Rust 原生 v2.17.3（2026-12-30）

> 方法：`scenario-walkthrough`（Simiely/workbuddy-skills）。
> 基线：`rust-native` @ `4291696`；范围：Rust 单 exe 自 v2.17.0 成为默认分发后的主路径。
> 素材：[capabilities.md](capabilities.md)（C-46..C-73）、[scenarios.md](scenarios.md)（S-01..S-17）。
> 方式：以代码静态走查 + 已有单测/发布验收证据为主；未执行真实黑屏/断开显示器等破坏性操作。

## 结论三问

1. **用户能不能走通？** 基本主路径能：抓取/保存/应用场景、切换倒计时、独立调整弹窗、亮度写回、计划增删改与任务对账、在线更新（2.17.0/2.17.1/2.17.2/2.17.3 均实际发版验证）闭合。本轮发现 **8 个可复现的功能/状态一致性缺陷**（均为 🟡，无 🔴 致命项），其中 3 个属于状态机/异步边界。
2. **有没有会黑屏/丢配置的断链？** 没发现新的致命断链。旧 Python onedir 2.16.9 → Rust 2.17.0 在线升级已实测；配置同目录复用；计划任务由 Rust 接管/对账；耗电/熄屏仅通过现有硬件路径完成。
3. **版本有没有正常迭代？** 是：`APP_VERSION=2.17.3`，正式 Release `v2.17.3`（资产 `MonitorBrightness-2.17.3-win-x64.zip`，489,239 B，SHA256 `a3daa18d…`），`latest.json`/`latest-rust.json` 已同步。

## 版本与部署一致性

| 项 | 结果 |
|---|---|
| `APP_VERSION` | 2.17.3（`mb-domain/src/model.rs`） |
| 业务/平台测试 | `cargo test --workspace --locked --offline`：160 passed / 0 failed（31 组 test result: ok） |
| 静态检查 | `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`：0 警告 |
| Release | `v2.17.3`，正式 Release，资产 489,239 B；zip 含 `MonitorBrightness.exe` + `_internal/placeholder.txt` |
| 清单 | `app-releases/monitor-brightness/latest.json`、`latest-rust.json` 指向 2.17.3 |
| 桌面 | 已安装标准 2.17.3；`--check-update` 返回 exit 0「已是最新版本 v2.17.3」；旧 2.17.2 返回 exit 3「发现新版本 v2.17.3」 |
| git 工作区 | 本轮走查前 `HEAD=4291696`；工作区只有行尾差异（无内容改动） |

## 发现与处置（待确认，未擅自改码）

| ID | 级别 | 场景/路径 | 发现 | 根因 | 证据 |
|---|---|---|---|---|---|
| P-01 | 🟡 | S-04 定时预告 | 计划只在特定星期生效时，「下一次 …」仍按今天的钟点计算（如仅周一 22:00，周三却显示“今天 22:00，还有 12 小时”） | `next_plan_line` 只解析 `HH:mm` 求最小分钟差，从不读 `schedule.days` | `mb-ui/src/present.rs:113-145`；调用 `app.rs:2224`；Windows 任务触发器按 days 生成 |
| P-02 | 🟡 | S-13 设置检查更新 | 顶栏「更新」已是在线更新，但『设置 → 检查更新』仍弹旧占位文案“在线检查/下载尚未接入，请手动下载新版”，且关于区仍写“待接入” | 在线更新接入时只改顶栏入口，未收敛 SettingsDialog 的 `S_HIT_UPDATE` 与文案 | `mb-ui/src/dialogs.rs:442`、`516-525`；在线逻辑 `app.rs:1083-1246` |
| P-03 | 🟡 | S-05 倒计时 + 模态窗 | 双击场景启动倒计时后立刻打开『调整当前场景/设置/删除场景确认框』，倒计时仍在后台计时并在模态窗未关闭时应用旧模板；若期间删除该场景，到期仍会用克隆的旧模板切换 | `run_modal` 的消息循环会 Dispatch 线程内所有消息（含主窗口 `WM_TIMER`）；`SwitchState` 只存无取消令牌的克隆；`delete_template` 未 `cancel_switch` | `mb-platform/src/ui.rs:634-651`；`app.rs:607-678`、`736`（delete_template 828-872 无取消）、`782/931/1035` 打开模态窗 |
| P-04 | 🟡 | S-06 忙时连点 | 后台 `busy` 时只有一个 `pending` 槽，后续操作直接覆盖前一条，用户操作被静默丢弃（如启动 Refresh 未返回时连点「保存配置」→「整组熄灭」，保存请求消失） | `dispatch` 的 `self.pending = Some(...)` 覆盖写；无队列/合并说明、无丢弃提示 | `mb-ui/src/app.rs:292-309`（pending 单槽）、`311-321`（取出后派发） |
| P-05 | 🟡 | S-16 停用定时失败 | 从托盘/卡片关闭定时恢复时，若注销任务失败，只弹错并把状态置为“计划任务写入失败”，但 `cfg.enabled` 已在调用前落盘为 `false`，不会回滚；界面显示停用、磁盘 `enabled=false`，残留任务仍在（依靠 CLI 的 enabled 闸避免到点执行） | `toggle_plan_enabled(false)` 传 `revert_enabled: None`，`Tag::SyncTasks` 只在 `Some(prev)` 时恢复 | `app.rs:736-742`、`415-427`；与坑库 P-02 同类 |
| P-06 | 🟡 | S-16 无计划启用 | 没有任何计划时打开定时开关，开关显示「已启用」，状态栏说“还没有定时计划/不做任何改动”，但 `cfg.enabled` 为 true 且任务为零；之后新增计划才会补注册，用户以为已定时生效 | `apply_snapshots(enabled=true, plans=[])` 返回 `ok=true, wrote=false`；`SyncTasks` 只当 `ok=false` 回滚，收到成功消息却不改变已存的 true | `mb-platform/src/task_scheduler.rs:2300-2332`；`ops.rs:154-200`；`app.rs:736-742,415-421` |
| P-07 | 🟡 | S-14 假设置 | 设置里可勾选「写入诊断日志」，保存后落盘 `diag_log`，但 Rust 版没有任何诊断日志写入实现，开关纯空转 | 合同 §13.4 已注明“GUI 诊断日志未纳入”，但 UI 仍保留可勾选项且默认 true | `dialogs.rs:322`；全仓仅 `schema.rs/app.rs/dialogs.rs` 读写字段；`mb-platform/src/topology.rs:13` 注明未迁移 |
| P-08 | 🟡 | S-12 显示器双击 | 双击舞台显示器时，屏幕本体（bezel）任意位置也弹「重命名显示器」，不只是下方标签；想双击选屏/查看时被意外弹窗打断 | 命中矩形 `hr` 从 `bezel.y` 起且宽取 bezel/tag 最大值，覆盖整块屏 | `app.rs:1852-1858`；双击处理器 `2433-2496` |

补充低优先级观察（🟢，不计入必修）：

| ID | 发现 | 证据 |
|---|---|---|
| P-09 | 启动 8s 静默更新检查与手动「更新」共用 `update_slot`：若静默请求在手动下载开始后才返回且槽为空，会把 `SilentAvailable` 写入并在下载期间触发 `WM_APP_UPDATE_DONE`，状态栏被“发现新版本…点更新”覆盖“正在下载…”（不破坏下载本身） | `app.rs:1083-1135,1188-1246` |
| P-10 | 显示器自定义名称以 `monitor_short_name`（通常为型号短名）为键：两块同型号显示器改名会一起变，无法分别命名 | `app.rs:2491-2513`；`present::monitor_short_name` |
| P-11 | 调整当前场景改为独立弹窗后，标题栏与内容区各显示一次「调整当前场景」（与设置弹窗风格一致，但略冗余） | `dialogs.rs:315 paint_head` + `create_dialog_window` 标题 |

## 已核对通过的路径（本轮证据）

- **切换倒计时（v2.17.1）**：`restore_seconds=3` 时双击卡片/应用场景先倒计时、可取消、到期 `ApplyTemplate`；0 立即执行；亮度/熄屏/点亮不再回滚（旧快照/回滚路径已删）。
- **旧客户端在线升级**：Python `core/updater.py` 对沙箱旧安装执行 `latest.json` → 下载校验 → `_internal` 校验 → PowerShell 替换 → Rust 2.17.0 `--update-ready` 握手成功，`apply.log` 记录更新完成。
- **版本与清单**：v2.17.0～v2.17.3 均通过 `release.yml`（测试/clippy/体积≤3MB/不可变发布）；旧版 `--check-update` 检测到新版、最新版返回 0。
- **独立弹窗（v2.17.3）**：本地打开「调整当前场景」截图确认布局完整、无假阴影，由系统窗口阴影提供。
- **配置兼容**：Python 同目录 `config.json` 仍为 exe 目录 `config.json`，schema 表含 `monitor_names/keep_awake/restore_seconds` 等，未知键丢弃。

## 未覆盖 / 限制与已知缺口

- 未做真机多屏断开/接回、真实 DDC 写亮度、非 96 DPI、浅色主题走查（与合同 §13.4 真机验收缺口一致）。
- Rust CLI 仅实现 `--apply-snapshot-schedule`、`--ensure-snapshot-schedule`、`--stage-update`、`--apply-update`、`--check-update`；旧 Python 的 `--get/--set/--list/--diag*/--selftest/--screen/--probe` 等未迁入，当前默认分发切换后属于已知能力回退（合同 §13.4 记录为未纳入）。
- 诊断日志写入未实现（见 P-07）。
- 本次只读走查，未修改业务代码；上述 P-01～P-08 建议按优先级修复后再走一轮 S-04/S-05/S-06/S-12/S-13/S-14 回归。
