# AGENTS.md · 项目规则

> 📌 **文档基线**：2026-12-30（v2.16.9，代码 commit `a000014`）：架构治理完成——`core/config.py` 拆为 `config_schema/config_migrate/config_store/autostart/version` 门面、App 由 mixin 改为 9 个 Controller 组合装配、`service` 动作返回值收口为 `domain/result.py::OpResult`、更新器改就绪握手文件。**更早的逐版基线见 CHANGELOG，不再在此累积**（**487 tests OK**）。
> **更新文档/代码后，请更新此行**（日期 + 新 commit hash），并在 CHANGELOG 追加版本
> 🗂 阶段总结：`docs/阶段总结-2026-12-03.md`（v2.11.2 阶段；v2.12.x 为失效提示增量）
> 🧠 经验总结：`docs/经验总结-2026-12-30.md`（Rust v2.17.4 走查根因收口 / 模态异步生命周期 / 系统时间权威 / 事务回滚 / 不可变发版）；
> `docs/经验总结-2026-12-15.md`（onedir 分发 / 启动零写入 / 任务归属 / UI 微调与发版节奏，覆盖 2.15.1→2.16.9）；
> `docs/经验总结-2026-12-03.md`（持久标识 / Tk 布局 / MRO / 部署闭环等）
> 🏗 现行结构：`docs/架构.md`（文首标了核对版本；历史文档不代表现状，见 `docs/index.md` 的历史归档栏）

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

其余条目（UI 调度、圆角抗锯齿、截图核验、信号源切换、双线枚举等）见 [rules/坑位.md](rules/坑位.md)。

## 约定

- UI 文案、代码注释、文档统一用**中文**
- 独立入口：主脚本 `monitor_brightness.py` 独立可运行，逻辑按 `core/`/`domain/`/`hw/`/`ui/`/`app/` 分包（exe 默认 onedir，部署需带 `_internal/`）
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

- [rules/坑位.md](rules/坑位.md)：全部关键坑，`AGENTS.md` 只留最该先看的 5 条。
- 知识台账在 `数据/knowledge-base/知识台账/MonitorBrightness.md`：哪些内容已提炼成知识点、哪些判断不提炼、哪些待提炼——
  下次迭代先读它，只处理「待提炼」和新增内容，不要从头重扫仓库。单独 clone 本仓时忽略此条。
