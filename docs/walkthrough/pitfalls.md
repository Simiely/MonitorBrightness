# 走查坑库

> 格式：现象 / 原因 / 解决 / 预防 / 相关。状态：`open → fixed → verified`。

## P-01 · 托盘注册失败不落盘 ✅ verified

- **现象**：从托盘开启定时 → 注册失败 → 界面开关拨回 OFF，但磁盘 `config.json` 仍是 `enabled=true`。
- **原因**：`_finish_tray_register` 只改内存 `cfg["enabled"]`，面板入口 `_finish_register` 有 `save_config`，两处实现分叉。
- **解决**：统一走 `App._set_schedule_enabled(enabled, persist=True)` 单点写入 + `_rollback_schedule` 单点回滚。
- **预防**：新增回归测试断言失败后磁盘配置为 false；走查矩阵 S-05/S-08 覆盖。
- **相关**：`monitor_brightness.py` `_set_schedule_enabled:5710`、`_rollback_schedule:5726`。

## P-02 · 注销失败残留任务继续熄屏 ✅ verified

- **现象**：关闭定时 → 注销任务失败 → 磁盘 `enabled=false` 但任务仍在 → 到点照样熄屏。
- **原因**：① `cancel_schedule` 先落盘 `enabled=False` 再注销，失败后 `_finish_unregister` 不恢复；② `cli_apply_schedule()` 执行时不查 `enabled`，残留任务无条件执行。
- **解决**：① 注销失败走 `_rollback_schedule(True)` 恢复开关并落盘；② `cli_apply_schedule` 执行前检查磁盘 `enabled`，false 则拒绝执行（双保险）。
- **预防**：两项回归测试；启用/注销状态机只走单点写入函数。
- **相关**：`cli_apply_schedule:3118`、`_finish_unregister:5720`。

## P-03 · 屏幕状态账 GUI/CLI 分歧 ✅ verified

- **现象**：GUI 检测到键鼠已唤醒屏幕（状态卡说"亮着"），但 CLI `--screen status` 下次读磁盘仍是"off"。
- **原因**：`_render_states` 发现 `woke_by_input` 后只在内存 `mark_screen_state`，注释明确说"避免探测回调里同步 IO"——但 `save_config` 只写小 JSON、不碰硬件，这个权衡不成立。
- **解决**：探测发现唤醒后 `mark_screen_state` 紧接着 `save_config`。
- **预防**：回归测试断言磁盘配置随探测更新；文档化"屏幕状态只有一份磁盘账"。
- **相关**：`_render_states:5198`。

## P-04 · 6 个任务入口失败回滚策略四种不同 ✅ verified

- **现象**：同一个"启用定时"动作，从面板/托盘/改档位/应用/自检/注销不同入口失败，回滚行为互不相同。
- **原因**：每个入口各自实现"保存 config + 注册 + 提示"，没有单一归属。
- **解决**：`cfg["enabled"]` 直接赋值收敛到 `_set_schedule_enabled` 一处（全仓只剩 2 处：写入与回滚）；5 个失败回调统一走 `_rollback_schedule`。
- **预防**：回归重走断言 5/5 回调含 `_rollback_schedule`、全仓无散落的 `cfg["enabled"]=`。
- **相关**：`_finish_register` / `_finish_tray_register` / `_finish_edit_register` / `_finish_apply` / `_finish_unregister`。

## P-05 · App.apply_schedule 与模块 apply_schedule 同名 ✅ verified

- **现象**：GUI「应用」按钮调 `App.apply_schedule`（重建任务），CLI `--apply-schedule` 调模块 `apply_schedule`（套当前档位）。读代码的人与 AI 都容易混淆，本轮走查的子代理也踩了。
- **原因**：历史命名未区分"重建任务"与"应用档位"两个职责。
- **解决**：GUI 侧改名 `rebuild_schedule_tasks`，按钮引用同步。
- **预防**：回归测试断言 `App` 不再有 `apply_schedule` 属性。
- **相关**：`SchedulePanel:4479`、`App.rebuild_schedule_tasks:5653`。

## 第 2 轮探索会话新增（E1/E2 编号）

### E1-01 · 定时记账把亮度成功当屏幕动作成功 ✅ verified
- **现象**：档位 off 时亮度写成功、熄屏失败 → 状态记 off、任务报成功、屏幕亮着。
- **原因**：`apply_schedule` 用合并后的 `ok`（含亮度成功）判断记不记账。
- **解决**：改用 `sok`（屏幕动作自己的成功）；`cli_apply_schedule` 退出码仍反映合并结果。
- **预防**：回归测试 `test_schedule_state_uses_screen_action_result_only`。

### E1-02 · GUI 陈旧内存覆盖 CLI 新状态 ✅ verified
- **现象**：GUI 开着的几小时里定时任务写了 `screen_state=off`，用户改个无关设置保存 → 状态被打回 on。
- **原因**：`self.cfg` 只在启动时 load 一次；`save_config` 整文件覆盖、无版本合并。
- **解决**：`save_config` 前按 `screen_state_at` 合并磁盘更新的三字段（谁新用谁）。
- **预防**：双向回归测试（磁盘新用磁盘 / 内存新用内存）。

### E1-03/04/05/06 · 轮询链累积 / 热键泄漏 / Timer 残留 / 快照过期
- 前三项已修（`_polling` 护栏、注册失败回滚、timer 句柄可取消）；快照过期保留待用户决策。

### E2-01/02/03 · 缺 Pillow CLI 崩 / caps 类型错丢配置 / models 坏键 GUI 崩 ✅ verified
- 均为"容错边界"类：模块级冗余 import 删除、类型守卫、跳过坏键。三项都有回归测试。

## 根因沉淀（写给未来的自己）

这 5 个坑的共同根因是**同一职责多处写入**：定时开关 6 入口、屏幕状态 5 源、回调重名。
每次只在出事的那条路径补一下，另一条路径迟早再犯。
修复时优先问"这个状态/动作有几个写入者？"，把写入收敛到单点，而不是再加 if 特判。

## 第 3 类根因：连"要不要有这份状态"都没问（v2.01.0 沉淀）

前两轮的坑库都在回答"这份状态该由谁写"。用户纠偏后发现问题更靠上一层：
**这份状态本来就不该存在。**

### N-01 · 把"上次操作结果"当成"当前事实" ✅ verified
- **现象**：`screen_state` 记着 off，但用户可能已经按了显示器电源键、或 Windows
  自动熄屏又唤醒；程序仍理直气壮显示"熄灭中"。反过来，DDC 回读在黑屏时报 1，
  程序显示"亮着"——v1.5.0 的熄屏事故就是这么来的。
- **本质**：存"我做了什么"，却拿它回答"现在是什么"。这两个问题不是一回事。
- **解决**：整份删掉。拓扑模式读 CCD ACTIVE（系统事实），其余模式读不到就说
  `unknown`，把可读的寄存器值摊给用户判断。
- **预防**：`test_ddc_path_never_claims_on`、`test_screen_verdict_never_reads_state_bookkeeping`。

### N-02 · 用"恢复历史快照"实现"接回" ✅ verified（本轮最大一项）
- **现象**：断开副屏时把整份 CCD 字节存盘，接回时原样写回。期间用户在 Windows
  设置里调过排布 / 分辨率 / 换过主屏，接回后这些改动全被抹掉。
- **本质**：把"某一刻的完整系统配置"当成"目标配置"。系统是所有人的，不是我的。
- **解决**：现读当前拓扑 → 挑一条空闲 source → 从**当前** modes 数组现算
  `(srcMode<<16)|0xFFFF` 与 `(tgtMode<<16)|desktopMode` → 提交 → 回读。
  真机实测现算值与 Windows 自己填的**逐位一致**。
  快照降级为"本次操作失败时的内存回滚材料"，用完即弃。
- **预防**：`TopologyPlanOnTest` 9 项 + `test_snapshot_helpers_are_memory_only`。

### N-03 · 让"记住的开关"否决"当下的指令" ✅ verified
- **现象**：`--ensure-schedule --force` 在 `enabled=false` 时被静默 return，
  用户显式要求"对齐一次"却什么都没发生。
- **本质**：记忆优先于意志。用户此刻说的话，比上次的勾选更重要。
- **解决**：`force` 定义为"对齐"，两个方向都做。

### N-04 · 危险动作的"一次性授权"被当成永久设置 ✅ verified
- **现象**：`ddc_allow_undeclared` 一旦置 True 就再也不会 False；换显示器后，
  "盲写未声明的 0xD6=2" 这个风险被悄悄继承。
- **本质**：授权是有上下文的（哪块屏、哪种方式），却被存成了全局永久布尔。
- **解决**：离开 ddc 方式即收回授权，下次选择重新确认。

## 判断"这是不是状态账"的三个问句

1. 这个字段存的是**系统的当前事实**，还是**我上次做了什么**？
2. 如果用户在我不知情时改过系统，我还对不对？
3. 把这个字段删掉，功能会真的坏吗？（常常不会——现读往往比记账更准）

> 前两轮修的是"谁来写这份状态"；这一轮修的是"根本不该有这份状态"。
> 后者才是"反反复复修很多遍都是打补丁"的真正原因：补丁修补的是一个不该存在的洞。

## 第 4 类根因：拿假证据改代码（v2.01.1 沉淀）

### N-05 · 日志写在"降级分支"里，却当成"降级发生了" ✅ verified

- **现象**：events.log 里 4 次「拓扑接回：现算 mode 被拒，降级为由 Windows 自选模式」。
  我据此认定"现算 mode 这条路总被 Windows 拒"，把两档顺序反转了。
- **真相**：那句 `_write_event_log` 写在第 1 档的 `else` 分支里，**无条件输出**——
  第 1 档成功也会打出来。现算 mode 其实一直是好的，真正失败的是第 2 档（INVALID）。
- **代价**：顺序反转后，第 1 档变成了注定失败的 INVALID 路径，rc=87 反而更容易出现。
- **规则**：日志必须在**动作结果已知之后**写，且带上真实返回值（`rc=%d`）。
  凡是"提示某人做了降级"的日志，都要能回答"哪一次判断得出要降级"。

### N-06 · 有一个不需要改系统就能验证的手段，却先改代码 ✅ verified

- **现象**：围绕 rc=87 我先后猜了两次根因（未连接组合 / 部分提交），
  两次都改了代码、两次都错。而 `SetDisplayConfig` 支持 `SDC_VALIDATE`(0x40)：
  把 `SDC_APPLY`/`SDC_SAVE_TO_DATABASE` 换成它，Windows 只校验不落地，
  可以在内存里随便模拟"断开 → 接回"，一秒跑十种组合。
- **规则**：动硬件之前先问一句"这个 API 有没有 dry-run / validate 模式？"
  有的话，先把它写成脚本（本项目的 `scripts/topology_repro87.py`），
  让结论变成一张可复跑的表，再动产品代码。
- **附带好处**：那张表直接成了回归测试的依据（`TopologySubmitShapeTest`）。

> 这两条合起来是一件事：**先把"事实"拿到手，再决定改什么。**
> 假日志 + 无验证手段 = 一定会改错，而且会反复改错。

### N-07 · 把"这条数据不存在"当成"这件事做不到" ✅ verified

- **现象**：真机报「source mode 不在当前 modes 数组里」，我据此在计划阶段
  直接报错、把屏判成"接不回来"。用户看到的是"启用失败"。
- **本质**：数据缺失只说明**需要自己造**。Windows 把断开屏的 mode 项摘掉了，
  是它的记账方式，不是"不可能"。
  用 `SDC_VALIDATE` 一测就知道：自己往 modes 数组补一条 SOURCE mode 就能过。
- **规则**：报"做不到"之前，先问"缺的这个东西我能不能自己构造出来"。

### N-08 · 现成的验证样本就摆在机器上 ✅ verified

- **现象**：为了验证"断开屏怎么接回"，我一直在想"要不要真断一次物理屏"，
  甚至准备再请用户点按钮。实际上机器上早有一块"连着、但整块不在拓扑里"的屏
  （`VDD by MTT`），它的 CCD 状态和"物理屏刚被断开"完全相同。
- **本质**：我要的不是"断开这块具体的屏"，而是"一个断开的样本"。
  这两件事被混成一件，于是就卡住了。
- **规则**：先问"我要的状态，机器上现在有没有别的途径已经处于这个状态？"
  有的话就不用制造它。
- **附带**：`SDC_VALIDATE`(0x40) 让"试提交"变成无副作用的操作，两者合起来
  就是完整的真机验证闭环——不碰硬件、不麻烦用户。

## 第 5 类根因：修了"名字"却没修"名字的来源"（v2.01.19 走查沉淀）

### P-18 · VDD 名称修复用了恒为常量的字段 ✅ verified

- **现象**：用户报"虚拟显示器当主屏时名称错误"。v2.01.12 改成 VDD 行用
  `mon.get("desc")` 取名，但真机实测 `enumerate_targets()` 的 `desc`
  **恒为 `"Generic PnP Monitor"`**（DDC 的物理监视器描述，不是型号名）。
  修复上线后 VDD 只会显示成 "Generic PnP Monitor"，等于没修。
- **原因**：把"拿得到字段"当成"字段有信息量"。CCD 的
  `monitorFriendlyDeviceName` 才是 "VDD by MTT"，DDC 的 desc 是通用驱动名。
- **解决**：`refresh_monitors` 缓存 CCD friendly（`_ccd_names`，按 gdi 归一），
  `App.ccd_friendly(index)` 优先返回它，desc 只作兜底。
- **预防**：走查时对"用来显示的字段"必须真机打印取值，不能只看字段存在。
- **相关**：`ccd_friendly:6710`、`rebuild` 名称行。

### P-19 · 验证条件把目标自己过滤掉 → 永远等不到 ✅ verified

- **现象**：串流形态（VDD 当主屏）下点过「记住布局」，之后「恢复双屏」
  布局已写回，却提示"2 秒内没读到确认"。
- **原因**：快照 `targetAnchors` 含 VDD；`_ccd_wait_state(..., allow_vdd=False)`
  把 VDD 从**回读结果**里过滤掉，而 `wanted` 仍含 VDD → 集合永不满足。
- **解决**：验证前按当前拓扑剔掉 VDD 锚点，只等物理屏。
- **预防**：凡是"wanted ⊆ got"的等待，先检查过滤条件会不会把 wanted 里的元素
  从 got 里剔掉。
- **相关**：`restore_default_layout:3491`、`_ccd_wait_state:1733`。

### P-20 · 绑事件不带 add 覆盖了控件自己的 hover ✅ verified

- **现象**：悬停说明加上后，设置页「记住/日志/导出」按钮不再高亮。
- **原因**：`Tooltip._bind` 用 `widget.bind("<Enter>", cb)` 不带 `add="+"`，
  把自绘 `Button` 自己的 `<Enter>`（hover 高亮）整条替换了。
- **解决**：四个事件全部 `add="+"` 追加。
- **预防**：给"别人的控件"绑事件一律 `add="+"`；只有自己独占的控件才替换。
- **相关**：`Tooltip._bind:5124`。

### P-23 · "补默认值"把用户已有的选择改成全选 ✅ verified

- **现象**：老配置（有 `monitors`、没有 `monitor_anchors`）首次跑新版，
  `_first_run_detect` 无条件 `list(range(len(monitors)))` → 用户只勾一块屏
  的选择被静默改成全选。
- **原因**：把"缺锚点"当成"没有选择"。
- **解决**：先 `resolve_monitors(cfg)` 解析原选择，返回 [] 才按全选兜底。
- **预防**：任何"补默认值"的分支，先问"用户是不是已经表达过偏好"。
- **相关**：`_first_run_detect:6680`。

### P-25 · 把"读得慢"当成"读不到" ✅ verified

- **现象**：新版首次启动，显示器只显示"显示器 0/1"，几秒后才变真名；
  虚拟显示器整条不见。用户报"打开没有刷新出虚拟显示器"。
- **原因**：① `monitor_model()` 走 DDC 读 EDID，**真机实测两块屏 6213ms**；
  旧配置有 `models` 缓存所以秒显，配置一重置就只能先显示"显示器 N"。
  ② `refresh_monitors` 只在 topology 模式才探测断开屏，默认 ddc 模式下
  `topo_inactive` 直接清空 → VDD 不列。
- **解决**：① `ccd_probe_topology()` 只要 0.5ms，改为**任何模式**都调，
  填 `_ccd_names`；`display_name_for_row` 在型号未到位时用 CCD friendly 兜底。
  ② ddc/system 模式也列 VDD（灰显、无按钮），物理断开屏仍只 topology 列。
- **预防**：界面上任何"看起来是空/默认值"的地方，先量一次真实耗时——
  6 秒的空窗在用户眼里就是 bug，不是"正在加载"。
- **相关**：`refresh_monitors:6664`、`display_name_for_row:3506`。

### P-26 · 换版本目录 = 悄悄丢配置 ✅ verified

- **现象**：每次发新版（新 `dist_v201xx` 目录）用户都要重新设置一遍；
  以为是"配置没保存"。
- **原因**：v2.01.17 配置便携化到程序同目录，而打包脚本每次建新目录 →
  新目录没有 config.json。
- **解决**：打包目录固定为 `dist`，覆盖 exe、配置与日志原地保留。
- **预防**：任何"数据跟着程序走"的设计，必须同时固定程序的**落地路径**；
  否则便携化反而制造了"每次都是新装"的体验。
- **相关**：`_build.py:14`。

## 第 6 类根因：同一个 Tk 机制坑踩了三次（v2.01.22 沉淀）

### P-27 · 滚轮靠父容器的 Enter 绑定 → 在子控件上失灵 ✅ verified
- **现象**：设置页滚动条能拖，但滚轮怎么滚都不动。
- **原因**：`canvas.bind("<Enter>", lambda e: canvas.bind_all("<MouseWheel>"))`
  —— 鼠标从窗口外直接进到 Label/Frame 上时，Canvas 收不到 `<Enter>`
  （Tk 事件不冒泡，和 P-20 同源），`bind_all` 从未执行。
- **解决**：`show()` 时直接 `bind_all`，`<Destroy>`/`close()` 解绑；
  无滚动条时不吞滚轮。
- **预防**：Tk 里"整块区域响应某事件"一律递归绑子树或 `bind_all`，
  不要指望父容器的 Enter。

### P-29 · 切换模式只重探状态、不重建列表 ✅ verified
- **现象**：熄灭方式从「单屏待机」切到「拓扑断开」，能接回的物理屏不出现；
  切回来断开的屏又不会消失。
- **原因**：`apply_off_method` 末尾只 `probe_screens()`，没 `refresh_monitors()`；
  而"列不列断开屏"取决于 `refresh_monitors` 里的模式分支。
- **解决**：切完补 `refresh_monitors(silent=True)` 再探测。
- **预防**：凡是"影响列表内容"的配置项，改完必须走 rebuild 入口。

### P-30 · 托盘唤起只显示窗口、不重读数据 ✅ verified
- **现象**：窗口最小化到托盘，期间拔插显示器或开关串流，从托盘打开还是旧列表。
- **原因**：`_tray_show_main` 只 `deiconify()+lift()`。
- **解决**：唤起时 `refresh_monitors(silent=True)` + `probe_screens()`。
- **预防**："窗口重新可见"是一个数据可能已过期的信号，要重读。

### P-28 · 驱动占位名被当显示器名 ✅ verified
- **现象**：CCD 查询失败时，行标题显示 "Generic PnP Monitor"。
- **原因**：`desc` 兜底，而它是 DDC 的通用描述。
- **解决**：`display_name_for_row` 过滤该占位名（VDD 分支同样处理）。
- **预防**：兜底值的"质量"要检查——占位名比"显示器 N"更糟。

### N-10 · 用"机制推理"代替"查文档"，把结论说反 ✅ verified

- **现象**：我告诉用户"默认 topology 与镜像式远控冲突，断开后可能黑屏；
  DDC 单屏待机不会"。用户要求先检索交叉验证，结果**结论是反的**。
- **查证结果**：
  - 微软 DXGI 文档：`DuplicateOutput` 是 **per-output**，显示器增删/模式变化
    会让 duplication 接口失效、需重建。
  - Sunshine 文档：`output_name` 可写死 `\\.\DISPLAY1`，但**默认选"默认显示器"**。
  - Sunshine issue #5673 + 24H2DummyFix：**Win 11 24H2 起，"当前选中的显示器"
    离线/断电会让 DXGI 整体初始化失败**。
  - ToDesk 帮助中心：虚拟屏开启后"**原显示器会显示黑屏**"，远程正常；
    官方明确"可以直接把物理显示器关掉，只靠虚拟屏运行"。
- **正确结论**：决定因素是"远控抓的那块输出还在不在线"，不是"物理/虚拟"。
  拓扑把主屏交给在线虚拟屏后，抓主屏的远控**正常**；只有写死 output 名才会失败。
  反而 DDC 待机在深度睡眠面板上可能触发 24H2 的 DXGI 回归。
  **默认 topology 恰好保证"总有一块在线屏"，确定性最高。**
- **本质**：我掌握的是"DXGI 是 per-output 抓取"这个正确机制，却用它推出
  "所以移除就黑屏"这个**没验证的结论**——忽略了"主屏可以交给另一块在线屏"。
- **规则**：涉及第三方软件行为的断言，必须找到**该软件的文档/issue/源码**；
  只有 API 机制时，只能说"机制上会失效，实际取决于对方如何处理"，
  不能直接下"会黑屏"的结论。

### N-09 · 段错误不一定是崩的那行代码 ✅ verified

- **现象**：端到端脚本 `finally` 里崩成 access violation，`faulthandler`
  指到一行 `print(...)`。差点去查打印。
- **真相**：几毫秒前 `memmove` 越界写了 44KB 到 384 字节的缓冲区，
  堆被踩坏，崩溃只是延后到下一次分配/IO 才出现。
- **根因**：`GetDisplayConfigBufferSizes` 给的是**上限**（modes 699 条），
  `QueryDisplayConfig` 只填实际用到的（6 条）并改回计数 6。快照存了 699 条，
  回滚按 6 条建数组 → 越界。
- **规则**：看到一个"不该崩的地方崩了"，先怀疑是**之前**某处越界；
  `faulthandler` 只告诉你"在哪里被发现"，不是"在哪里发生的"。
  凡是"按计数 memmove 到按计数分配的缓冲区"，先断言长度相等。



### P-31 · 「读不到亮度」被写成 0，到点执行真把屏调黑 ✅ fixed

- **现象**：v2.05 快照任务抓取时，某块屏 DDC 无响应（KVM 切走、刚唤醒、DDC/CI 被关），
  抓出来的 `level` 是 `0`；用户在编辑器里看到 0，不改就保存，到点执行把这块屏写到 0 亮度——
  表现是"屏幕瞎了"，不像软件问题。
- **原因**：`capture_snapshot` 里写的是 `bright.get(a, 50) or 0`。
  `_brightness_for` 在读取失败时把该锚点映射成 `None`，`None or 0` → `0`。
  本意是"读不到就用 50 兜底"，被 `or 0` 反向覆盖了。
- **解决**：改成 `50 if lvl is None else int(lvl)`；补两条回归
  （读不到 → 50、读到 30 → 30），见 `tests/cases_screen.py:SnapshotTaskTest`。
- **预防**：**兜底值和"合法的 0"必须在代码里分开**。凡是"读不到"用 `or` 给默认值的写法，
  都要先问一句：这个字段的 0 是不是有语义？有语义就不能用 `or`。
- **相关**：走查素材 S-10；报告 `report-v2.05.md`。

### P-32 · 启动自检失败弹模态框，开机就糊脸 ✅ fixed

- **现象**：v2.05.0 打开程序就可能弹「快照任务写入失败」；任务计划程序被组策略/安全软件
  拒绝的机器（`docs/问题记录/catchup-task-register-denied.md` 那类）**每次开机必弹**。
- **原因**：启动自检 `_start_snapshot_auto_checks` 复用了手动操作的完成回调
  `_finish_snapshot_register`，而后者失败就 `showerror`。旧自检 `_finish_auto_checks`
  的注释写得很清楚：自愈成功/失败都只写状态栏，不弹窗。
- **解决**：启动路径改走 `_finish_snapshot_autocheck`：状态栏 + `events.log`，零弹窗。
- **预防**：**“用户点出来的动作”和“程序自己发起的动作”必须用不同回调**。
  前者可以弹窗，后者一律静默 + 留痕，否则开机就是弹窗农场。

### P-33 · 两个序列按位置 zip，靠“恰好同序”成立 ✅ fixed

- **现象**：抓快照时把 A 屏的亮度记到 B 屏上（多屏、重插过线时）。
- **原因**：`_brightness_for` 写的是 `zip(anchors, topology_indices_for_anchors(anchors))`，
  但那个函数返回的是 `sorted(out)`——它只保证“是这几个下标”，不保证顺序与传入锚点一致。
- **解决**：新增 `topology_index_map(anchors)` 返回 `{锚点: 下标}`，逐锚点取，不依赖顺序。
- **预防**：一个函数如果内部 `sorted()`/`set()` 过，就**不能再假设返回顺序与输入对齐**；
  需要对应关系就返回映射，不要返回两个平行序列。

### P-34 · 开关写进配置、任务没建成功，界面照样说“已启用” ✅ fixed

- **现象**：点开「启用快照任务」，弹一句写入失败，但开关还在开、重开程序还是开着的，
  到点什么都不发生。
- **原因**：`toggle_snapshot_tasks` 先 `save_config(enabled=true)`，注册走异步，
  失败分支只弹框不回滚。
- **解决**：失败时 `_revert_enabled()` 把配置与界面开关一起恢复原位。
- **预防**：**配置里存的是“用户意图”，界面显示的是“已生效状态”**——两者不一致时，
  要么回滚，要么明确标“未生效”，不能只弹一个框就完事。

### P-35 · v2.17.3 走查的 8 个问题来自 4 类共同根因 ✅ verified（v2.17.4）

- **现象**：计划下一次时间按今天钟点自算、模态窗期间倒计时照跑、后台单槽覆盖丢操作、计划失败不回滚、无计划仍显示启用、显示器误触改名且同型号冲突、设置残留假开关/重复标题。
- **根因**：① 同一事实（系统 `NextRunTime`）在 UI 重复推算；② 模态循环与异步完成消息没有统一生命周期；③ 计划修改未走“校验-落盘-回滚”事务；④ 显示器名称键与命中区域来源不统一。补丁式逐点修复会继续分叉。
- **解决**：v2.17.4 按根因收口：系统时间单一来源、模态深度协调、FIFO+只读合并、同步事务回滚、anchor 身份与标签命中拆分，并删除重复标题/假开关/死 crate。
- **预防**：走查问题先按“哪份状态/事实有多个生产者或消费者”归并，再一次收口；修复后必须真实桌面构建复验并检查配置与系统任务无残留。
- **相关**：`report-v2.17.3.md`、`report-v2.17.4.md`；代码提交 `a41803f`。
