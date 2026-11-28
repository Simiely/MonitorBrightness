# v2.04 能力清单（场景走查 · 步骤 1）

> 基线：HEAD `f512d54` + 本轮走查修复（定时 on noop 亮度）  
> 范围：生产源码 `monitor_brightness.py` / `app/` / `service.py` / `schedule.py` / `hw/` / `ui/` / `cli.py`  
> 铁律：素材里出现本清单外的功能 = 素材错误。

| C-ID | 能力 | 真实入口 | 关键约束 |
|---|---|---|---|
| C-01 | 主界面亮度调节 | `app/brightness.py` / `ui/panels.py` | 滑杆松手才回调；`0–100` 夹紧 |
| C-02 | 亮度预设三档 | `app/brightness.py:apply_preset`、`settings.py` | 预设值来自配置；整体下发 |
| C-03 | 显示器列表与勾选 | `ui/panels.py:MonitorPanel` | 活动屏 + 断开屏灰显；空勾选=全部 |
| C-04 | 逐台熄灭 | `app/screen_power.py:monitor_off` → `screen_off_cfg` → `topology_off` | 主屏先交接；VDD 不给按钮 |
| C-05 | 逐台点亮 | `app/screen_power.py:monitor_on` → `screen_on_row` | 只接回这一块；接回后写亮度 |
| C-06 | 全局熄灭 | `app/screen_power.py:screen_off` → `screen_off_cfg` | 选中集为空则提示先勾选 |
| C-07 | 全局点亮 | `app/screen_power.py:screen_on` → `screen_on_cfg` | 拓扑接回 + 写亮度；noop 也写亮度 |
| C-08 | 主屏交接 | `app/topology_actions.py:_ask_heir` + `HeirSheet` | 候选来自当前拓扑；无候选拒绝 |
| C-09 | 检测亮灭/亮度 | `app/brightness.py:probe_screens`、`cli.py:cli_probe` | 结论只认 CCD ACTIVE；DDC 仅证据 |
| C-10 | 自动复亮 | `app/screen_power.py:_finish_screen_off` | 0=关；再次动作取消旧 timer |
| C-11 | 定时档位 | `schedule.py:apply_schedule` | off/on 档位亮度由拓扑路径写 |
| C-12 | 计划任务注册/自检/重建 | `schedule.py`、`app/schedule.py` | 启动校验 + 登录校准 |
| C-13 | CLI | `cli.py` | `--set/--list/--probe/--diag/--screen/--selftest/--apply-schedule/--ensure-schedule` |
| C-14 | 配置读写与迁移 | `core/config.py` | v7；旧方式键丢弃不回写 |
| C-15 | 拓扑判定 | `hw/ccd.py:screen_verdict`、`hw/topology.py` | 只认 ACTIVE；读不到 unknown |
| C-16 | 单实例互斥 | `app/base.py:acquire_single_instance` | 互斥体句柄由 `app/runtime_state.py` 保活 |
| C-17 | 托盘 | `app/settings.py` | 熄灭/点亮/切换定时/退出 |
| C-18 | 开机自启 | `app/settings.py:apply_autostart` | 计划任务/注册表路径 |
| C-19 | 布局快照/窗口跟随 | `app/layout.py`、`hw/winfollow.py` | 断开前记位置；接回摆回 |
| C-20 | 诊断日志/导出 | `core/logging.py`、`app/diag.py` | `--diag-log` / `--diag-export` |

## 明确不适用

- **多角色权限矩阵（L7）**：单机单用户，无账号/协作者。
- **离线重放（L6）**：无云端队列，动作是本地同步调用。
- **多端并发（L5 的跨端形态）**：只有本进程 GUI/托盘/CLI 三个本地触发源；用 `_busy` 排队覆盖。
