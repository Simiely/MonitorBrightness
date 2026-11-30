# v2.05 能力清单（场景走查 · 步骤 1）

> 基线：HEAD `400b9f1`（v2.05.0 + 测试卫生修复）
> 范围：`monitor_brightness.py` / `app/` / `service.py` / `schedule.py` /
> `schedule_report.py` / `snapshots.py` / `snapshot_schedule.py` / `hw/` / `ui/` / `cli.py`
> 铁律：素材里出现本清单外的功能 = 素材错误。
> 与 `capabilities-v2.04.md` 的差异：新增 C-20~C-26（快照任务六件套），
> C-12 的“定时”拆成 C-21（快照）与 C-22（旧档位兼容）两条。

| C-ID | 能力 | 真实入口 | 关键约束 |
|---|---|---|---|
| C-01 | 主界面亮度调节 | `app/brightness.py`、`ui/panels.py` | 滑杆松手才回调；`0–100` 夹紧 |
| C-02 | 亮度预设三档 | `app/brightness.py:apply_preset` | 预设值来自配置；整体下发 |
| C-03 | 显示器列表与勾选 | `ui/panels.py:MonitorPanel` | 活动屏 + 断开屏灰显；空勾选=全部 |
| C-04 | 逐台熄灭 | `app/screen_power.py:monitor_off` → `topology_off` | 主屏先交接；VDD 不给按钮 |
| C-05 | 逐台点亮 | `app/screen_power.py:monitor_on` → `screen_on_row` | 只接回这一块；接回后写亮度 |
| C-06 | 全局熄灭 | `app/screen_power.py:screen_off` | 选中集为空则提示先勾选 |
| C-07 | 全局点亮 | `app/screen_power.py:screen_on` | 拓扑接回 + 写亮度 |
| C-08 | 主屏交接 | `app/topology_actions.py:_ask_heir` + `HeirSheet` | 候选来自当前拓扑；无候选拒绝 |
| C-09 | 检测亮灭/亮度 | `app/brightness.py:probe_screens`、`cli.py:cli_probe` | 结论只认 CCD ACTIVE；DDC 仅证据 |
| C-10 | 自动复亮 | `app/screen_power.py:_finish_screen_off` | 0=关；再次动作取消旧 timer |
| C-11 | 恢复双屏 | `app/layout.py:restore_default_layout` | 无预检；失败走 `DisplaySwitch /extend` 兜底 |
| C-12 | 布局记忆/窗口跟随 | `app/layout.py:remember_layout`、`hw/winfollow.py` | 只在用户点「记住布局」时写 `monitor_positions` |
| C-13 | 拓扑判定 | `hw/ccd.py:screen_verdict`、`hw/topology.py` | 只认 ACTIVE；读不到 unknown |
| C-14 | 配置读写与迁移 | `core/config.py` | schema 8；`slots` 兼容读、界面不用 |
| C-15 | CLI（无界面） | `cli.py`、`app/cli_entry.py` | **先跑 CLI 再抢单实例**，计划任务不会被 GUI 挡掉 |
| C-16 | 单实例互斥 | `app/base.py:acquire_single_instance` | 只作用于 GUI 分支 |
| C-17 | 托盘 | `app/settings.py` | 悬停摘要读 `snapshot_tasks`；菜单开关写 `enabled` |
| C-18 | 开机自启 | `app/settings.py:apply_autostart` | 计划任务/注册表路径 |
| C-19 | 诊断日志/导出 | `core/logging.py`、`app/diag.py` | `--diag` / `--diag-log` / `--diag-export` |
| C-20 | 抓取当前为新快照 | `snapshots.py:capture_snapshot`、`ui/snapshot_panel.py:add_btn` | 物理屏 + 虚拟屏（连着即列出，断开时补 `active=false`） |
| C-21 | 快照任务执行 | `snapshots.py:apply_snapshot_task` | 顺序：关多余 → 接回目标 → 写分辨率 → 写位置 → 写亮度（虚拟屏跳过亮度） |
| C-22 | 相对布局计算 | `snapshots.py:layout_positions` | 主屏 `(0,0)`；同侧多屏沿边缘累加，不重叠 |
| C-23 | 位置写回 CCD | `snapshots.py:_apply_positions` | 按 `modeInfoIdx` 高 16 位取 source mode |
| C-24 | 快照编辑器 | `ui/sheets.py:SnapshotEditor` | 时间必须 `HH:MM`；至少一块点亮；主屏最多一块 |
| C-25 | 快照任务面板 | `ui/snapshot_panel.py` | 抓取/编辑/删除/立即执行/启用开关 |
| C-26 | 快照计划任务注册 | `snapshot_schedule.py` | 一条快照一个 `MonitorBrightness_Snapshot_<id>`，action 带 id；每次清掉不在配置里的旧任务 |
| C-27 | 启动自检 | `app/base.py:218` → `app/snapshot_actions.py:_start_snapshot_auto_checks` | 无任务/未启用 → 全部注销；有任务 → 强制重建 |
| C-28 | 到点分发 | `snapshots.py:apply_due_snapshot`、`cli.py:cli_apply_snapshot_schedule` | 优先按 action 里的 id 认领；无 id 才退回「HH:MM + 星期」 |
| C-29 | 旧档位定时（兼容） | `schedule.py:apply_schedule`、`cli.py:cli_apply_schedule` | 界面已不用；`enabled` 与快照共用 |
| C-30 | 虚拟屏分辨率/刷新率 | `hw/display_mode.py`、`ui/snapshot_editor.py` | 模式表来自 `EnumDisplaySettings`；写回用 `ChangeDisplaySettingsEx`，必须已接回桌面 |

## 明确不适用

- **多角色权限矩阵（L7）**：单机单用户，无账号/协作者。
- **离线重放（L6）**：无云端队列，动作是本地同步调用。
- **多端并发（L5 跨端形态）**：只有本进程 GUI/托盘/CLI 三个本地触发源；
  但 v2.05 起**计划任务是独立进程**，与 GUI 构成真并发（→ 素材 S-06）。

## 与 v2.04 相比新增的状态机

1. **快照执行 4 阶段**：`关多余 → 接回目标 → 写位置 → 写亮度`，任一阶段失败即记 errs，
   不回滚已完成的阶段（与「断开/接回」路径的“失败回滚一次”不同）。
2. **计划任务 ↔ 配置**：`snapshot_tasks` / `enabled` / Windows 任务三者要对齐，
   写入入口有 4 个（面板开关、保存、删除、启动自检）。
3. **到点匹配**：Windows 按触发器启动进程，进程再按 `HH:MM` 反查任务 —— 触发器与
   匹配键是**两套真值源**，存在跨分钟不一致。
