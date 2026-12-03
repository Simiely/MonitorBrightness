# 场景走查报告 · v2.11.0（2026-12-03）

> 方法：`scenario-walkthrough` v3。能力清单见 `capabilities.md`，素材与覆盖矩阵见
> `scenarios-v2.11.md`。走查基线：commit `81dc028`（删除自动点亮后）。
> 本轮聚焦 v2.11.0 改动链与拓扑/快照高风险路径；不做真机破坏性操作，拓扑结论均以
> 代码路径 + mock 复现为依据。

## 结论三问

1. **用户能不能走通？** 能。预设改值、滑块跟随、模板恢复、计划执行的主路径闭合。
2. **有没有会黑屏/丢配置的断链？** 有 1 条潜在高风险：快照执行时多余屏映射不到下标，
   会把空列表传给 `topology_off`，其语义是“所有屏”；多屏 + 有熄灭屏的场景下可能把
   当前亮着的屏全断开。已用 mock 复现调用参数（见 P-03）。
3. **改动有没有引入新坑？** 没有发现 P0/P1 改动导致的功能回归；但留下 2 处死代码、
   1 处默认值风险（模板勾选熄灭屏后亮度为 0）、1 处计划任务残留。

## 问题清单

> 处置结果：8 项已全部修复并回归（345 tests OK）；另发现并修复 1 个测试收集缺陷
> （P-09）。修复后全量测试从 339 增至 345。

| ID | 级别 | 问题 | 证据 | 建议 | 风险分 |
|---|---|---|---|---|---|
| P-01 | 🟡 死代码 | `apply_presets_from_settings` 无运行时调用者（P0 改为逐格即时保存后遗留） | `app/brightness.py`；仅 `tests/cases_coverage_app.py` 直接调用 | 删除方法与对应测试 | 1 |
| P-02 | 🟡 死代码 | `_restore_after` / `_restore_deadline` 是旧恢复双屏残留，无任何读取 | `app/base.py:159-160` | 删除 | 1 |
| P-03 | 🔴 高 | `apply_snapshot_task` 中 `extra` 非空但 `topology_indices_for_anchors(extra)` 返回空时，调用 `topology_off([], allow_vdd=True)`；空索引在 `topology_plan_off` 里等于“全部屏” | mock 复现：`topology_off calls: [([], True)]`；`topology_plan_off([])` 返回 `off=[P,V]` 并尝试交接 | `if off_idxs:` 才调用 `topology_off`；空则记日志跳过 | 2×5=10 |
| P-04 | 🟡 中 | 抓取模板时熄灭屏 `level=0`；编辑器勾选该屏为 active 后直接恢复 → 写 0 亮度（黑屏） | `capture_snapshot` 非 active 屏 `level: 0`；TemplateEditor 非 VDD 屏显示 `s.get("level", 0)` | 抓取时非 active 屏记中性值（如 50），或编辑器勾选 active 时把 0 提升为 50 | 3×4=12 |
| P-05 | 🟡 低 | 删除最后一条计划后，Windows 计划任务不立即回收（`_register_snapshot_async` 默认 `allow_disable=False`），残留到每日对账 | `app/snapshot_actions.py:delete_snapshot_schedule`；`snapshot_schedule.apply_snapshot_tasks` 的 `allow_disable` 分支 | 删除计划后显式 `allow_disable=True` 回收，或状态栏提示“将在每日对账时清理” | 4×2=8 |
| P-06 | ⚪ 文档 | `topology_plan_on` docstring 称 `allow_vdd=True` 产品路径永不传，实际快照执行与 GUI 启用都传 | `hw/topology.py` docstring vs `snapshots.py` / `service.py` | 更新注释 | 1 |
| P-07 | 🟡 低 | 用户拖动滑块时，后台读数返回会 `Slider.set` 覆盖正在拖的值（`set` 不检查 `_dragging`） | `ui/widgets.py:Slider.set`；`app/layout.py:_render_states` | `set` 在 `_dragging` 时跳过，松手后以用户值为准 | 2×2=4 |
| P-08 | ⚪ 文档 | README FAQ 仍写“自动复亮”，功能已删除 | `README.md` FAQ 第 106 行附近 | 改为“快照模板 + 计划” | 1 |
| P-09 | 🟡 流程 | `BrightnessSliderSyncTest` 未挂到 `tests/test_core.py`，P0 新增的 3 条滑块测试从未运行 | `tests/test_core.py` 导入列表缺该类 | 补导入；全量 339→345（新增 P-04/P-05/P-07 用例） | 2 |

## 走查通过项（抽样）

- S-40/41：预设 Spinbox 的 `command` / `<<Increment>>` / `<KeyRelease>` / `<Return>` /
  `<FocusOut>` 均落到 `apply_setting("presets", …)`，点 × 关窗也会触发 FocusOut（P0 修复有效）。
- S-42/43：`_render_states` 取选中屏优先、回退全部屏；`Slider.set` 只改 UI，无写回循环。
- S-46：快照执行 `allow_vdd=True` 贯穿接回、位置回读、熄灭多余屏；`_apply_positions`
  超时不再判失败。
- S-52/53：整组熄灭保持“断开后至少留一块”的护栏；接回回读未确认 ACTIVE 不写亮度。
- S-56：旧键 `screen_auto_relight_min` / `restore_delay` / `screen_off_method` 不在
  `SETTING_BY_KEY`，加载时自动丢弃。

## 未覆盖 / 限制

- 未在真机上执行拓扑断开/接回、锁屏场景；P-03 仅证明调用参数，实际后果依赖多屏 +
  `EnumDisplayMonitors` 失败，未做破坏性验证。
- C-05/C-07/C-08（逐台亮度/电源）只做了代码快速走查，未生成独立素材。
- C-41 自启、C-44 诊断日志仅回归测试覆盖。
