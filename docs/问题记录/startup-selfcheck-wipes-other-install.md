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
- **解决**（v2.08.1，只堵住了启动这一条路径）：
  1. `snapshot_schedule.sync_snapshot_tasks(cfg)`：启动专用，**只注册、绝不注销**；未启用或没有计划时返回 `(True, "未启用或没有计划，启动不做任何改动")`，一个写操作都不做。
  2. `_start_snapshot_auto_checks` 改用 `sync_snapshot_tasks`。
  3. 事故当时已按正式安装的 config 重建任务（`--ensure-snapshot-schedule` → `TASKS=5 / REGISTER_OK`），5 条计划 + 对账任务恢复，`NextRunTime` 正确。

- **真正的修法**（v2.08.2）：v2.08.1 只是让**启动**不再删，同一批删除逻辑还活在
  另外三处（注册脚本第 1 步的固定名单、`$keep -notcontains` 前缀管道、"未启用 = 全部
  算多余"的对账规则）—— 保存一次配置或一次状态刷新照样能删光。
  现在删除前先读**属主指针**：`Actions[0].Execute`（源码态再比 `Arguments` 里的脚本
  路径）等于本安装 exe 才删。名字只用来缩小查询范围，不再能决定"删不删"。
  详见 `docs/计划任务生命周期设计.md` 第五章 P0 与第八章复核附录。

- **预防**：
  - `tests/cases_schedule.py::SnapshotStartupNoWipeTest`（4 条）：
    - 未启用 → `unregister_snapshot_tasks` **一次都不许调**；
    - 启用但零计划 → 同样不许调；
    - 启用且有计划 → 走 `register_snapshot_tasks`；
    - 接线防呆：`_start_snapshot_auto_checks` 必须调 `sync_snapshot_tasks`，且 `apply_snapshot_tasks` 不许被调用。
  - `tests/cases_schedule.py::SnapshotOwnershipTest`（10 条，v2.08.2）：
    - 反向断言：任何 `Unregister-ScheduledTask` 之前都必须先过 `Is-Mine`；
    - 归属判据同时带 exe 与脚本路径（源码态 `pythonw.exe` 会撞车）；
    - 档位族 `_Schedule` / `_CatchUp` 不许出现在任何脚本里；
    - 只补模式（`prune=False`）的脚本里一个 `Unregister` 都没有；
    - `PRUNED=` 解析与 `events.log` 留痕。
  - 教训：**"对齐"这种词会把两件不同的事混在一起** —— 补齐（安全、幂等、可随时做）和回收（破坏性、需要明确意图）必须分开命名、分开调用点。启动路径只配做前者。
  - 教训二：**名字不是身份**。任务名前缀只说明"长得像"，能证明归属的是任务里存的
    exe 路径。凡是"按模式匹配出一批对象然后批量处置"的代码，都要问一句"我凭什么
    确定这批对象归我管"。
  - 仍存在的限制：两份安装若**计划 id 相同**（复制 config 得到），会抢同一个任务名，
    后写者用 `Set-ScheduledTask` 覆盖且不报错 —— 归属判断救不了这一条，只有给任务名
    或 TaskPath 加安装标识（设计文档 P2）才能解。
