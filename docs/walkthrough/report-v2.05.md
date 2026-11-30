# v2.05 场景走查报告（步骤 4）

> 基线：HEAD `400b9f1` · 走查日期：2026-11-30
> 方法：`workbuddy-skills/skills/scenario-walkthrough/SKILL.md` v3
> 素材：`scenarios-v2.05.md`（18 条）· 能力：`capabilities-v2.05.md`（C-01~C-29）

## 总体结论

18 条素材走完：**16 条通顺，2 条不通**（1 个 🔴 真缺陷、1 个 🟡 状态不一致；两者已在第 2 轮修复，见文末），
另有 4 个 🟡/⚪ 隐患与 2 条“已知限制”被代码证实。
素材与程序**无冲突**（没有出现清单外功能）。

本轮重点是新链路「抓取 → 保存 → 注册计划任务 → 到点执行」，
旧链路（亮度/熄灭/点亮/恢复双屏）按 v2.04 报告快速复核，未发现回归。

## 问题清单

| 编号 | 级别 | 问题 | 位置 | 受影响链路 | 风险分 | 影响 |
|---|---|---|---|---|---|---|
| P-31 | 🔴 真缺陷 | 抓取时 DDC 读不到亮度 → `level` 记成 **0**，到点执行把该屏真的写到 0 亮度 | `snapshots.py:72`（原 `bright.get(a, 50) or 0`） | S-01 / S-10 | 3×4=**12** | 屏幕变黑，用户以为显示器坏了 |
| P-32 | 🟡 UX | 启动自检失败会弹**模态错误框**（`_start_snapshot_auto_checks` 复用 `_finish_snapshot_register`），与旧自检“只写状态栏、不糊脸”的设计相反 | `app/snapshot_actions.py:110` ← `app/base.py:218` | S-04 / S-11 | 3×2=6 | 任务注册被安全软件/组策略拒的机器每次开机弹窗 |
| P-33 | 🟡 隐患 | `_brightness_for` 用 `zip(anchors, idxs)` 把「锚点顺序」当「下标顺序」，而 `topology_indices_for_anchors` 返回的是 `sorted(out)` | `snapshots.py:39` ↔ `hw/topology.py:465` | S-01 / S-10 | 2×4=8 | 多屏时抓到的亮度可能挂到另一块屏上（当前靠两序恰好一致） |
| P-34 | 🟡 状态不一致 | 打开开关先 `save_config(enabled=true)` 再异步注册；注册失败只弹框、不回滚 | `app/snapshot_actions.py:88-96` | S-04 / S-13 | 3×3=9 | 界面说“已启用”，Windows 里没有任务，到点不执行 |
| P-35 | ⚪ 低 | 断开但连着的屏在做快照时 `w/h=0`；若在快照里把它设为点亮，位置按 1920×1080 假尺寸算 | `snapshots.py:86` | S-18 | 2×2=4 | 三屏且分辨率不同时相邻屏重叠 |
| P-36 | ⚪ 低 | `ensure_snapshot_tasks(force=)` 的 `force` 参数**从未被使用**，调用方 `force=True` 是空转 | `snapshot_schedule.py:87` | S-04 | 2×1=2 | 误导后续维护者 |
| P-37 | ⚪ 低 | `task_status_text` 的“最近触发”按时间取最小，**不看 days** | `snapshot_schedule.py:103` | S-13 | 1×1=1 | 显示一个今天根本不跑的任务 |

### 已知限制（文档 §8 已列，本轮代码证实，非新问题）

| 编号 | 结论 | 证据 | 修法建议 |
|---|---|---|---|
| K-01 | 同分钟多个快照只会执行配置里的**第一个** | `find_due_task` 返回首个匹配；注册脚本给同分钟建了多条等价触发器 | 一个快照一个 Windows 任务，把任务名/序号写进 action 参数 |
| K-02 | 睡眠错过触发点后补跑必然失效 | `task_matches` 要求 `HH:MM` 精确相等；`StartWhenAvailable` 补跑时已是别的分钟 | 同上；或放宽为“到点后 N 分钟内允许执行一次” |

> K-02 补充：即使没有睡眠，进程在 `22:00:5x` 才启动（杀软扫描/机械盘解包）也会跨分钟漏掉。
> 这条不是理论风险 —— onefile exe 解包实测就在 1~3 秒。

## 覆盖矩阵结论

- 每行 ≥1 格、每列 ≥1 格；L4（S-04/05/16）、L5（S-06）、L8（S-09~12/17/18）、
  L9（S-11/14）都有素材。
- **仍空**：真机三屏布局（本机只有两块物理屏）、真实睡眠唤醒（需挂起机器）。
  这两处用纯函数用例 + 代码时序分析代替，已在素材文档标注。

## 走查验证的良好点

1. **计划任务不会被 GUI 挡掉**：`main()` 先 `_run_cli()`（`app/base.py:510`）再进 GUI 抢互斥体，
   `--apply-snapshot-schedule` 在 GUI 运行时照常执行（S-14 通）。
2. **“只亮副屏”不会黑屏**：`topology_off` 发现接班屏是断着的时候，会先 `_topo_off_activate_heir`
   接回并平移到 `(0,0)`，再摘原主屏（`hw/topology.py:403-405`，S-05 通）。
3. **同侧多屏不重叠**：`layout_positions` 对 `left`/`right` 分别累加边缘坐标
   （`left_edge` / `right_edge`），我原本怀疑会叠在一起，读代码后排除。
4. **注册即清旧任务**：注册脚本第一条就是注销 `Schedule`/`CatchUp`/`_LEGACY_TASKS`，
   升级后不会出现新旧两套任务同时跑（S-12 通）。
5. **双层校验**：编辑器保存与 `_coerce_snapshot_tasks` 各校验一遍（时间格式、亮度夹紧、
   主屏最多一块、至少一块点亮），手改坏配置不会让程序崩。

## 结论三问

1. **链路逻辑通顺吗？** 主体通顺。18 条里 16 条通，断的两条是 P-31（数据写成 0）与 P-34（状态不一致）。
2. **是补丁叠补丁吗？** 执行链没有引入自己的“状态账”，每次现读 CCD，架构红线守住了。
   但“到点匹配”用 `HH:MM` 反查任务，等于在 Windows 触发器之外又立了一套真值源，
   K-01/K-02 都是它的派生问题 —— 这是结构性隐患，不是局部 bug。
3. **会无法操作/出 bug 吗？** 会：抓取读不到亮度时把屏写黑（P-31，已修）；
   任务注册被拒的机器每次开机弹框（P-32）；开关显示已启用但实际没注册（P-34）。

## 建议处理（按风险分）

| 顺序 | 编号 | 动作 | 状态 |
|---|---|---|---|
| 1 | P-31 | 读不到亮度记 50，补两条回归（读不到→50 / 读到→原值） | ✅ 本轮已修 |
| 2 | P-34 | 注册失败时把开关回滚到 `false` 并提示“未生效” | ✅ v2.05.1 已修 |
| 3 | P-33 | 新增 `topology_index_map(anchors)`，抓亮度改为逐锚点对应 | ✅ v2.05.1 已修 |
| 4 | P-32 | 启动自检失败只写状态栏 + `events.log`，不弹窗 | ✅ v2.05.1 已修 |
| 5 | P-35/P-36/P-37 | 断开屏补真实尺寸（未做）/ 删死参数（已做）/ 文案按 days 算（已做） | ✅ 2/3 |
| 6 | K-01/K-02 | 一条快照一个 Windows 任务 + action 带任务 id | ✅ v2.05.1 已修 |


## 第 2 轮修复（2026-11-30，v2.05.1）

按“修复 bug、程序稳定流畅”的目标，把上表 2~6 项全部落地：

| 项 | 做法 | 验证 |
|---|---|---|
| K-01/K-02 | 一条快照一个 Windows 任务 `MonitorBrightness_Snapshot_<id>`，action 带 `--apply-snapshot-schedule <id>`；配置新增稳定 `id`（schema 8→9）；`apply_due_snapshot(cfg, id)` 优先按 id 认领，无 id 才退回按分钟匹配 | 真机注册两条：Daily / Weekly(周一~周三) 触发器正确、参数带对应 id；删到只剩一条后旧任务被自动清理，`TASKS=1`；注销后 `CLEAN` |
| P-34 | 开关注册失败 → `_revert_enabled()` 回滚配置与界面开关 | `SnapshotRegisterCallbackTest.test_toggle_rolls_back_when_register_fails` |
| P-32 | 启动自检改走 `_finish_snapshot_autocheck`：只写状态栏 + `events.log`，不弹窗 | `test_startup_check_failure_never_pops_dialog` / `test_startup_check_writes_event_log` |
| P-33 | 新增 `hw/topology.py:topology_index_map`，抓亮度逐锚点取下标 | `test_capture_keeps_real_brightness`（旧写法会错配） |
| P-36/P-37 | 删掉 `ensure_snapshot_tasks(force=)` 空参数；状态文案按 `days` 算下次触发 | `test_status_text_respects_days` |
| P-35 | **未做**：断开屏的真实分辨率要读它的 preferred mode，属新能力；用假尺寸硬猜只会把错误藏得更深 | — |

回归：282 tests 全绿；ruff / 缺失名称检查通过；跑前跑后计划任务快照均为空。
