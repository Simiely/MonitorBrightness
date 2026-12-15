# AGENTS.md · 项目规则

> 📌 **文档基线**：2026-12-15（commit `29834f0`）**v2.16.9**：文档口径对齐当前版本——`docs/架构.md` 最后核对改到 2.16.9（测试数 438）、README/CHANGELOG 的手动安装指引改为「最新版（当前 v2.16.9）」；代码基线仍为 `5605c6b`：模板下拉 `fill+expand` 吃掉标题行左侧 34px（91→125px，名称多露 1~2 字），右侧控件仍贴右、切反馈文本几何不变（**438 tests OK**）← 前序：2026-12-15（commit `60de75e`）**v2.16.8**：倒计时恢复标题行重排——实测可用宽 301px，提示改到数字右侧固定 60px 反馈位（「秒」/「已保存✓」51px 完整可见），下拉 16→10 字、秒数 4→3 位，整行 287px 不裁剪（**438 tests OK**）← 前序：2026-12-15（commit `1e796cb`）**v2.16.7**：保存倒计时秒数后标题行左侧显示「已保存 N 秒 ✓」（1.5s 自动消失、不挤动右侧控件、值未变不闪）；真 Tk 实测位移 0px（**437 tests OK**）← 前序：2026-12-15（commit `b8830eb`）**v2.16.6**：「倒计时恢复」秒数进配置 `restore_seconds`（0~60，默认 3），打字/箭头/回车/失焦即时落盘，重启保持；修复前写死 3 秒、改了不保存（**435 tests OK**）← 前序：2026-12-15（commit `972f2c0`）**v2.16.5**：「检查更新」入口从「设置 → 关于」挪到主界面右上角（说明旁边），确认/下载/替换/回滚流程不变；静默检查提示改为「点右上角『更新』」；源码级守卫用例锁住入口位置（**429 tests OK**）← 前序：2026-12-15（commit `13c71d5`）**v2.16.4**：在线更新——读 app-releases 的 `latest.json` → 数字分段比版本 → 下载并校验大小/sha256 → 退出后由 PowerShell 原地替换 `exe + _internal`（互斥体 / 等旧进程 / 启动观察 1.5s / 失败回滚）；tag `v*` 走 GitHub Actions 出 onedir 包并发 Release；新增只读 `--check-update`（0=最新 3=有新版 1=失败）与启动 8s 静默检查；演练 3 次原地升级 + 坏 sha / 坏 exe 两次失败演练，config SHA256 与 5 条任务不变（**428 tests OK**）← 前序：2026-12-15（commit `5da84de`，打包 `3583e30`）**v2.15.1**：启动自检先读任务 XML 对账（Command/Arguments/触发器/设置全一致则零 PowerShell 写入；另一份仍存在的安装不碰；旧路径已不存在仍静默重建）；打包默认改 onedir（`--diag-log` 冷启动 2426ms → 116ms）；**383 tests OK**）← 前序：2026-12-04（工作区）**v2.15.0**：模板编辑分辨率/刷新率分开选（物理屏首项「不变」），每块屏显示当前模式；编辑器按稳定锚点解析设备（`DISPLAYn` 换号/熄灭屏也能编辑全部模式）；`--set-refresh` 仍只改刷新率（**375 tests OK**）← 前序：2026-12-04 **v2.14.0**：模板编辑器按锚点解析设备、物理屏可选「分辨率+刷新率」或「不变」（373 tests OK）← 前序：2026-12-04 **v2.13.0**：物理屏刷新率——`--set-refresh`、模板/计划只写 `DM_DISPLAYFREQUENCY`（先枚举再写、写后回读），`--list`/`--diag` 回显当前 Hz（367 tests OK）← 前序：2026-12-03（commit `82c8143`）**v2.12.1**：模板失效只在模板行右侧显示「失效」（悬停列出缺失锚点，无横幅/弹窗）；设置页删除“熄灭方式：拓扑断开（固定）”静态行。v2.12.0 新增只读校验 `template_problems`（锚点按 connected 判定，inactive 不算失效），启动自检/保存/删除后异步重算。v2.11.2 修 `Card._resize` 用旧 `winfo_height()` 判重导致 render 后卡片停在中间高度（新建模板被裁、保存后错位）。更早：模板下拉 + 倒计时恢复、模板行执行、定时状态换行；删除未挂载的每日定时 UI 与死方法，保留 `schedule.py`/CLI；CCD 锚点去 adapter LUID；修状态刷新 MRO 覆盖；预设即存、滑块跟随；锁屏 rc=5 提示（**347 tests OK**，阶段/经验总结见 docs）← 前序：2026-12-01（commit `caacba9`）**v2.09.0**：双栏布局——左栏显示器/状态卡/亮度、右栏模板与计划，窗口从 523×1260（超出需滚动）改成 851×736（一屏放下），四个面板加可选 `parent`、回调与任务逻辑未动（**352 tests OK**）← 前序：2026-11-30（commit `2c703d5`）**v2.08.2**：删除前先验归属——读任务 `Actions[0].Execute`（源码态再比 `Arguments` 里的脚本路径），只删本安装建的任务；档位族 `_Schedule`/`_CatchUp` 移出快照清理名单；`ensure_snapshot_tasks` 拆成 `sync_snapshot_tasks`（只补）与 `apply_snapshot_tasks`（补齐+回收）；删除一律回传 `PRUNED=` 写 events.log（**349 tests OK，65%**）← 前序：**v2.08.1**（commit `2133546`）：启动自检不再注销任务——`sync_snapshot_tasks` 只补不缺；起因是空配置的便携拷贝一启动就把另一份安装的 5 条计划任务静默删光（**335 tests OK，65%**）← 前序：**v2.08.0**（commit `344256b`）：程序图标——`tools/make_icon.py` 用 pycairo 描述几何，直出 `assets/icon.svg` 与七档 ICO，exe PE 资源 / 窗口 `iconbitmap(default=…)` / 托盘共用同一份；≤24px 单独降级（去光线、太阳放大、支架加粗）；缺资源只降级但留 `icon.missing` dlog（**331 tests OK，65%**，`py -m coverage run -m unittest tests.test_core tests.test_architecture` + `.coveragerc` 口径）← 前序：**v2.07.1**（commit `3d18714`）：刷新即对账——每次刷新比「配置应有的任务 id」与「系统真实的集合」，一致则零写入，不一致才后台重写一次（实测常态追加≈0，异常一次性 7s）；启动自检前不对账、进行中不重复触发（**321 tests OK，63%**）← 前序：**v2.07.0**（commit `03d637f`）：计划可观测性——每条计划显示真实执行状态（上次/结果码翻译/下次）、每条计划「执行」按钮、失败一律留痕（events.log + error.log）、退出码区分 0/1/3、任务失败重试 3×1min、新增每日对账任务 `MonitorBrightness_SelfCheck`；**v2.06.1**（commit `7b6ea39`）：修非 UTF-8 代码页下 CLI 中文输出整行消失（入口固定 UTF-8 + `_out` 编码失败降级不丢行）；**v2.06.0**（commit `4b0cc62`）：布局模板与计划分开（模板可复用，schema 11，旧 snapshot_tasks 自动合并迁移）；一条计划一个 Windows 任务；虚拟屏全链路可控（接回/断开/分辨率/刷新率/主屏）；开关注册失败回滚、启动自检不弹窗（**298 tests OK，63%**）——单测禁止真实 PowerShell；主程序保持单一拓扑路径；发布主 zip 只含 exe　← 前序：**v2.04.6**（commit `69c54e6`）：逐屏亮度大字 + 恢复按钮上移（262 tests）　← 前序：**v2.04.5**（commit `d2455bd`）：恢复兜底收紧（262 tests）　← 前序：**v2.04.4**（commit `ebdb423`）：恢复流程收口 + 源码路径（262 tests）　← 前序：**v2.04.0**（commit `df3f0c5`）：移除 DDC 待机/系统级熄灭/唤醒阶梯，拓扑成为唯一路径（260 tests）　← 前序：**v2.03.1**（commit `1b472cc`）：滚轮改进程级路由，修 `unbind_all` 清空全局绑定（212 tests）　← 前序：**v2.01.25**（commit `a95fcea`）：交互修复 + 三轮走查 + 配置便携化 + 默认拓扑断开（170 tests）　← 前序：**v2.01.0**（commit `9250e97`）：**设计纠偏**——程序不再维护任何屏幕状态账（删 `screen_state` 三字段与全部读写点）；拓扑接回改为「现读当前拓扑 + 现算 mode」，不再恢复历史快照（94 tests）　← 更早：**v2.00.1**（commit `1c5c0de`）：E3/E4 + GUI 显示断开屏 + 场景走查第 1、2 轮（76 tests）　← 更早：`f24514b`（第 1 轮，69 tests）：2026-11-27（commit `7ea0b07`）按单项目规范 2.1.5 整理：README / DEVELOPMENT 拆分、13 篇问题记录、repo-kit 2.9.1、CI 接入回归测试　← 更早：2026-11-17（commit `9777404`）接入机器层并压缩 AGENTS
> **更新文档/代码后，请更新此行**（日期 + 新 commit hash），并在 CHANGELOG 追加版本
> 🗂 阶段总结：`docs/阶段总结-2026-12-03.md`（v2.11.2 阶段；v2.12.x 为失效提示增量）
> 🧠 经验总结：`docs/经验总结-2026-12-03.md`（持久标识 / Tk 布局 / MRO / 部署闭环等）；
> `docs/经验总结-2026-12-15.md`（onedir 分发 / 启动零写入 / 任务归属 / 部署清单）

## 最高优先级硬约束（v1.9.3 起，高于其它一切规则）

**只修被复现的 bug、只做用户明确要求的改动。**

- 任何**默认值、操作流程、交互顺序**的变更，必须先向用户说明并得到同意，才能写代码。
- 不允许把「理论上的风险」当成 bug 顺手修掉。没有用户可复现现象的问题，只能记录，不能改。
- 改动前先问两句：「这是被用户报告过的 bug 吗？」「这是用户点名要的吗？」两者都不是 → 不动。
- 用户已验收的路径（尤其是熄灭/唤醒）是**基线**，不是"待优化代码"。要改先说服用户，不许先改后解释。
- **反例（v1.9.0）**：未经要求把 `screen_off_method` 默认从 `ddc` 改成 `system`、把点亮
  `mouse_event` 改成 `SetThreadExecutionState`、把句柄生命周期改成"谁用谁销毁"、
  加"启动补执行"——都不是用户报告的 bug，也不是用户点名的改动，直接改变了用户已经
  验证过的熄灭/唤醒行为。v1.9.3 已把这些全部回滚。**这就是"没有 bug 却改操作逻辑"的代价。**

## 架构红线（v2.01.0 用户纠偏）

**程序只读取当前状态、调整当前状态；不维护任何自己的状态。**

- 拓扑（CCD）与系统是**唯一事实源**，每次需要结论就现场读，不缓存、不落盘、不记账。
- 判断一个字段该不该存在，先问：它存的是"系统当前事实"还是"我上次做了什么"？
  后者一律不能用来回答"现在是什么"。
- 读不到就如实说 `unknown`。给假结论比说不知道更糟——v1.5.0 的事故就是
  "程序说亮着、屏幕其实黑着"。
- 定时任务 = 到点执行一次动作，**不是**维持一个状态机，因此也不需要跨进程协调运行态。
- 详见 [docs/walkthrough/pitfalls.md](docs/walkthrough/pitfalls.md) 的 N-01~N-04
  与三个自问句。

## 技术栈

- **Python 3.10+**（打包用**完整版**，**必须含 tkinter**）
- GUI：**tkinter**（内置，主用）/ **PySide6**（可选变体，体积大）
- 显示器控制：**Windows `dxva2` 原生 DDC/CI**（VCP `0x10` 亮度 / `0x60` 输入源 /
  `0xD6` 电源模式）。v1.7.0 起**不再使用 `monitorcontrol`**（它在 Python 3.14 上枚举会崩，
  且与自己的枚举各排一次序）
- 打包：**PyInstaller**，`_build.py` 默认 `--onedir --windowed`；`MB_BUILD_ONEFILE=1` 出单文件便携版
- 定时：Windows **任务计划程序**，v1.1.0 起改用 **PowerShell `Register-ScheduledTask`**
  （**不再用 `schtasks.exe`**，原因见下方关键坑）

## 关键坑（先看这 5 条，其余见 rules/）

- **别给 tkinter 控件赋 `self._w`** → 那是控件路径，覆盖后建子控件会 `TypeError`。存宽度用 `_width`。
- **Toplevel 弹层必须被持有引用** → 不存变量会在 GC 时连同内容消失，表现是「点了设置没反应」。
- **打包环境变量必须是「真 unset」** → `TCL_LIBRARY=`（空串）会让 PyInstaller 判 tkinter missing，产出废 exe。
- **🔴 绝不能用真机屏幕做「熄灭」类破坏性测试** → v1.7.0 干过一次，面板黑了只能按电源键。要验就 monkeypatch 命令下发。
- **能力串里的数值是不带 0x 的十六进制** → 按十进制解析会切到不存在的口（画面进黑洞），用 `int(tok, 16)`。

其余条目（UI 调度、圆角抗锯齿、截图核验、信号源切换、双线枚举等，共 65 条）见 [rules/坑位.md](rules/坑位.md)。

## 约定

- UI 文案、代码注释、文档统一用**中文**
- 源码单文件：主脚本独立可运行，无外部资源依赖（exe 默认 onedir，部署需带 `_internal/`）
- **公开仓库红线**：禁止提交 token / 密码 / API Key / 本地绝对路径 / 个人信息

## 常用命令

```bash
python monitor_brightness.py                    # 运行 GUI
python monitor_brightness.py --list             # 列出显示器（含当前输入源）
python monitor_brightness.py --probe            # 实测每台显示器的亮灭（只读）
python monitor_brightness.py --diag             # 只读诊断报告（排查点不亮）
python monitor_brightness.py --selftest         # 打印档位判定自检表（不碰显示器）
python monitor_brightness.py --check-update     # 只读检查更新（0=最新 3=有新版 1=失败）
python monitor_brightness.py --apply-schedule   # 按当前时间套用档位
python monitor_brightness.py --ensure-schedule  # 按当前配置/当前 exe 重建计划任务
python monitor_brightness.py --set 0,1 50       # 命令行设亮度（all 也可）
python monitor_brightness.py --set-refresh 0 144  # 只改刷新率（支持档位见 --diag）
python -m unittest discover -s tests -v         # 不碰硬件的回归测试
```

- 打包：`py _build.py`（默认 onedir，产物 `dist/MonitorBrightness/`；`MB_BUILD_ONEFILE=1` 出单文件）；见 [README](README.md)「从源码运行」
- 验证 exe（**无副作用**）：`dist/MonitorBrightness/MonitorBrightness.exe --set 0 abc` → 应退出码 `2` 并报参数错误；
  `--selftest` 应打印档位表且退出码 `0`。
  ⚠️ **不要**拿真参数试跑（`--set 0 50` 会真的改显示器的亮度）。

## 边界

本仓库采用 repo-kit 的 `link-only` profile：机器层只查**本地链接、锚点与入口**，
不要求 frontmatter（`schema/taxonomy.json` 已把 `**/*.md` 全部豁免）。
内容真源由本仓库自己的文档管线保证，**语义正确性靠人审**——
`REPO CHECK: PASS` 只能证明"结构整齐、链接可达"，不能证明文档说的是真的。

## 详细规则（按需 @引用）

- [rules/坑位.md](rules/坑位.md)：全部关键坑（65 条），`AGENTS.md` 只留最该先看的 5 条。
- 知识台账在 `数据/knowledge-base/知识台账/MonitorBrightness.md`：哪些内容已提炼成知识点、哪些判断不提炼、哪些待提炼——
  下次迭代先读它，只处理「待提炼」和新增内容，不要从头重扫仓库。单独 clone 本仓时忽略此条。
