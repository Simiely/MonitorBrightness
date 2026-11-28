# 15 条链路走查报告（v2.04）

> 方法：`scenario-walkthrough` v3（能力清单 → 素材剧本 → 分级走查 → 报告 → 修复闭环）  
> 基线：HEAD `f512d54` + 本轮走查修复  
> 范围：15 条素材（10 深度 + 5 快速），覆盖拓扑熄灭/点亮、主屏交接、定时、CLI、配置迁移、托盘、单实例、自动复亮。

## 总体结论

**三轮走查（10 条深度链 + 2 个探索会话）共发现 6 个问题，已全部修复；第三轮 0 新问题，已收敛。** 没有素材与程序不符，没有权限/离线类适用项。

- 🔴 W-01（已修复）：拓扑已全亮时，定时/全局“点亮”跳过亮度，且 CLI 退出码为 1。
- 🟡 W-02（已修复）：行内「显示」按钮仍由 DDC `0xD6` 状态触发，但 v2.04 已删除 DDC 唤醒。
- 🟡 W-03（已修复）：全局「熄灭」在“本来就没有可断开的屏”时，CLI 可能报失败/界面可能停在“正在熄灭”。
- 🟡 W-04（已修复）：忙时点断开行「显示」，排队只记 `"on"` 不记锚点；补执行会退化成按勾选点亮，可能点错屏。
- 🟡 W-05（已修复）：断开行「显示」在 noop 时没有成功分支，界面会停在“正在启用显示器…”。
- 🟡 W-06（已修复）：定时 off 档位在“本来就已经全灭”时 `ok=[]`，`cli_apply_schedule` 仍退出 1，任务被标失败。

## 问题清单

| 编号 | 级别 | 问题 | 位置 | 受影响链路 | 风险分(L×I) | 影响 |
|---|---|---|---|---|---|---|
| W-01 | 🔴 真缺陷（已修复） | `topology_on` 在目标已 ACTIVE 时返回 noop `([],[],[])`；`screen_on_cfg` 因此不写亮度。定时 `on` 档位把亮度写在这里，导致“08:30 该亮到 80%”实际不生效；`cli_apply_schedule` 见 `ok=[]` 退出 1，任务被标失败；GUI 也会停在“正在点亮显示器…” | `hw/topology.py:536-537`、`service.py:57-79`、`schedule.py:58-65`、`cli.py:98-103`、`app/screen_power.py:161-171` | S-04/S-11/S-01 | 4×4=16 | 亮度不生效 + 任务假失败 + 界面假进行中 |
| W-02 | 🟡 UX/能力不一致（已修复） | `_row_is_off` 仍按 `_screen_states`（DDC `0xD6`）决定显示「熄灭」还是「显示」；v2.04 已删 DDC 唤醒，`monitor_on` 只写亮度。面板被外部待机时，点「显示」可能“报成功但屏不亮” | `ui/panels.py:137-147`、`app/screen_power.py:49-60`、`service.py:34-55` | S-01/S-02 | 3×3=9 | 用户看到「已点亮」但面板仍黑 |
| W-03 | 🟡 UX（已修复） | `topology_off` 的 noop 返回 `normalize_indices(indices)`；全选时 `indices=[]` 返回空，`screen_off_cfg` 得到 `ok=[]`，CLI 打印“熄灭失败”、GUI 可能不更新状态 | `hw/topology.py:376-377`、`service.py:34-41`、`app/screen_power.py:108-134` | S-08/S-01 | 2×3=6 | 本来无事可做，却被当成失败 |
| W-04 | 🟡 状态/目标错误（已修复） | `topology_enable` 忙时只排队 `"on"`，丢掉 anchor；`_dispatch_pending_screen` 补执行 `screen_on()`，按当前勾选点亮，可能点错屏 | `app/topology_actions.py:54-56`、`app/screen_power.py:62-92` | S-05/S-02 | 3×3=9 | 点的是 A 屏，补执行可能亮 B 屏 |
| W-05 | 🟡 UX（已修复） | `_finish_topology_enable` 只在 `ok` 非空时更新状态；noop 时停在“正在启用显示器…” | `app/topology_actions.py:65-77` | S-02 | 2×2=4 | 界面假进行中 |
| W-06 | 🟡 任务状态（已修复） | 定时 off 档位本来就已经全灭时，`apply_schedule` 返回 `ok=[]`；`cli_apply_schedule` 仍 `exit(1)`，任务计划显示失败 | `schedule.py:62-73`、`cli.py:98-104` | S-11/S-04 | 3×3=9 | 正常的“无事可做”被记为任务失败 |

## 探索会话（B5）

- **Charter**：Explore 拓扑 noop 与忙时排队 with 单屏/双屏/VDD 场景 to discover 假成功、错误目标与状态残留。
- **时间盒**：30 分钟（代码读走 + 单测模拟，不碰真机）。
- **Findings**：W-04（排队丢锚点，可能点亮错误屏）、W-05（启用 noop 假进行中）。
- **Debrief（PROOF）**：Past 走了 5 条边界/并发链；Results 2 个新问题；Obstacles 无真机 VDD，使用 fake 拓扑；Outlook 下一轮可探索“托盘与自动复亮同时触发”；Feelings 对拓扑单一路径信心较高。

## 覆盖矩阵结论

- 行覆盖：亮度、列表、熄灭/点亮、主屏交接、定时、CLI、配置、托盘、诊断均有素材。
- 列覆盖：L4（S-04/S-11）、L5（S-05）、L8（S-08/S-11/S-12）、L9（S-09/S-14）均非空；L6/L7 因单机无云端/无角色，已在素材中写明不适用。
- 无整行/整列空白；没有素材写了清单外功能。

## 走查验证的良好点

- **单一归属**：熄灭/点亮只经 `service.screen_off_cfg` / `screen_on_cfg`，没有第二套 DDC/system 分支。
- **先交接再断主屏**：`monitor_off` 对主屏先走 `_ask_heir`，无候选直接拒绝，不会黑屏。
- **忙时排队**：`_queue_screen_action` + `_poll_read_queue_inner` 只补执行最后一次请求，避免 `_busy` 静默丢点击。
- **失败不谎报**：`topology_on` 在回读未确认 ACTIVE 时返回错误，且不写亮度。
- **配置迁移**：v7 旧键丢弃、不回写；有测试锁。
- **自动复亮可取消**：手动点亮会取消旧 timer，避免“无缘无故再亮”。

## 结论三问

1. **链路逻辑通顺吗？** 总体通顺；W-01 修复后，定时 on 的亮度与退出码一致；W-02/W-03 修复后，按钮语义与 noop 提示也一致。
2. **是补丁叠补丁吗？** 不是。v2.04 已把 DDC/system 分支整体删除，拓扑路径是单点归属；三次修复都在既有入口收紧语义，没有新增第二套实现。
3. **会无法操作/出 bug 吗？** 修复后无已知链路断裂；外部深度待机仍无软件唤醒路径，这是 v2.04 明确的能力边界，不是隐藏 bug。

## 修复闭环

- **W-01**：`service.screen_on_cfg` 在 `topology_on` noop 时用 `topology_indices_for_anchors(want)` 解析目标；仍为空则取当前 ACTIVE 物理屏（排除 VDD）；再写亮度；完全没有屏才报错。回归：`test_screen_on_noop_still_writes_brightness`、`test_screen_on_without_monitors_reports_error`。
- **W-02**：`ui/panels.py::_row_is_off` 固定返回 False（活动行只给「熄灭」），删除 `_screen_states` 对按钮的影响；回归：`test_active_rows_always_offer_off_button`。
- **W-03**：`app/screen_power._finish_screen_off` 与 `cli.cli_screen` 把 `no errs` 也视为成功；回归：`test_cli_screen_noop_is_success`。
- **W-04**：`_queue_screen_action(action, anchor=None)` 保留锚点；`_dispatch_pending_screen` 对带锚点的 `on` 调 `topology_enable(anchor)`；回归：`test_queued_enable_keeps_anchor`、`test_pending_enable_replays_anchor`。
- **W-05**：`_finish_topology_enable` 改为 `ok or not errs` 即成功并刷新；回归由上述 noop 语义覆盖。
- **W-06**：`cli_apply_schedule` 改为 `ok or not errs` 即退出 0；回归：`test_apply_schedule_noop_is_success`。
- 复验：**260 条测试全绿**，覆盖率 66%。

## 第三轮探索（收敛确认）

- **Charter**：Explore 托盘 × 自动复亮 × VDD-only × 拓扑 noop with 单屏/双屏/串流形态 to discover 交叉状态残留、假成功与错误目标。
- **检查点**：托盘「熄灭/点亮」与主界面共用 `screen_off`/`screen_on`；`_relight_timer` 在手动静音/再次熄灭时取消；VDD 永不作断/接目标；`_pending_anchor` 被后续 `screen_off` 清空；配置 v7 旧键丢弃。
- **结果**：**0 个新缺陷**。没有新增代码改动。
- **残余观察（不计缺陷）**：① 托盘动作在“未勾选任何屏”时只更新隐藏窗口状态，用户看不到提示；② VDD-only 时「点亮」返回“没有可点亮的显示器”，措辞直接但没有物理屏可操作。
- **停止判定**：🔴 0 + 本轮新发现 0（≤ 上轮 3 的一半）+ 260 条回归全绿 + 探索 0 新问题 → **收敛**；轮次 3，未超上限。

## 建议处理

六项均已完成，无待决代码项。唯一需要产品层面确认的是：外部深度待机时软件不提供唤醒，是否接受“物理按键/系统电源管理恢复”的边界（当前文档已写明）。
