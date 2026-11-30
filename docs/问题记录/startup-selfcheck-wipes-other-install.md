# 问题：启动自检把别的安装的计划任务全删了

**TL;DR**：启动自检复用了 `ensure_snapshot_tasks`，而它的规则是「未启用 / 没有计划 → 按前缀注销全部」。于是**任意一份空配置的便携拷贝**（把 exe 单独复制到别处双击）一启动，就把另一份安装注册的任务连根删掉，用户看到的只是"任务计划程序里什么都没有了"。

- **现象**（2026-11-30 实机）：
  - 用户的正式安装是 `D:\Tool\MonitorBrightness\`（config.json 里 3 模板 / 5 计划 / enabled=true），14:49 刚注册过，任务计划程序里 5 条 + 1 条对账任务都在。
  - 用户把新版 exe 复制到了 `D:\Tool\` 根下双击（**这个位置没有 config.json**），程序就地生成了一份默认配置（695 字节、enabled=false、0 计划）。
  - 再打开任务计划程序 / 程序里的计划状态行：`Get-ScheduledTask -TaskName 'MonitorBrightness*'` 返回**空**。用户问"是不是被清理了"。
  - `config.json` 完好无损，`events.log` 里也没有任何"清理"记录 —— 删除是**静默**发生的。
- **根因**：
  1. `app/base.py` 启动 900 ms 后调 `_start_snapshot_auto_checks`，它执行 `ensure_snapshot_tasks(cfg)`；
  2. `snapshot_schedule.ensure_snapshot_tasks` 的语义是"对齐"：`not cfg["enabled"] or not tasks` → `unregister_snapshot_tasks()`；
  3. `build_unregister_script()` 用的是**前缀通配**：`Get-ScheduledTask | ? TaskName -like 'MonitorBrightness*' | Unregister-ScheduledTask`；
  4. 任务名只由计划 id 决定（`MonitorBrightness_Snapshot_<id>`），**不含安装路径**，所以同机多份安装共享同一个命名空间；
  5. 成功路径只改状态栏、不写 `events.log`，于是"谁删的"事后完全无痕。
- **为什么是设计问题，不是误操作**：
  - 启动不是用户意图的表达。空配置只说明"这份拷贝还没配过"，绝不等于"请把系统里所有相关任务删掉"。
  - 便携程序本来就鼓励"复制 exe 到任意目录试一下"，这个动作不该有破坏性副作用。
- **解决**（v2.08.1）：
  1. `snapshot_schedule.sync_snapshot_tasks(cfg)`：启动专用，**只注册、绝不注销**；未启用或没有计划时返回 `(True, "未启用或没有计划，启动不做任何改动")`，一个写操作都不做。
  2. `_start_snapshot_auto_checks` 改用 `sync_snapshot_tasks`；`ensure_snapshot_tasks` 保留，但只允许在**用户显式动作**路径上调用（关开关 / 删计划 / 保存配置），并在 docstring 里写明它按前缀注销、会波及其它安装。
  3. 事故当时已按正式安装的 config 重建任务（`--ensure-snapshot-schedule` → `TASKS=5 / REGISTER_OK`），5 条计划 + 对账任务恢复，`NextRunTime` 正确。
- **预防**：
  - `tests/cases_schedule.py::SnapshotStartupNoWipeTest`（4 条）：
    - 未启用 → `unregister_snapshot_tasks` **一次都不许调**；
    - 启用但零计划 → 同样不许调；
    - 启用且有计划 → 走 `register_snapshot_tasks`；
    - 接线防呆：`_start_snapshot_auto_checks` 必须调 `sync_snapshot_tasks`，且 `ensure_snapshot_tasks` 不许被调用。
  - 教训：**"对齐"这种词会把两件不同的事混在一起** —— 补齐（安全、幂等、可随时做）和回收（破坏性、需要明确意图）必须分开命名、分开调用点。启动路径只配做前者。
  - 同类隐患还在：`_maybe_reconcile`（刷新即对账）也会在发现孤儿任务时走 `ensure_snapshot_tasks`，但它有 `cfg["enabled"]` 前置判断，未启用时直接返回 —— 也就是说它只会对"已启用安装"的命名空间动手，风险可接受；若将来要支持同机多份安装并存，需要给任务名加安装路径标识。
