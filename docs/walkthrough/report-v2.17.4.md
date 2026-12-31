---
id: docs.walkthrough.report-v2.17.4
title: 场景走查与根因收口报告 · Rust 原生 v2.17.4（2026-12-30）
summary: v2.17.3 走查发现的 P-01..P-11 按根因收口，真实桌面构建复验后发布 v2.17.4。
type: explanation
kind: report
status: archived
owner: "@simiely"
source_type: code
source: docs/walkthrough/scenarios.md
last_reviewed: 2026-12-30
---

# 场景走查与根因收口报告 · Rust 原生 v2.17.4（2026-12-30）

> 方法：`scenario-walkthrough`（Simiely/workbuddy-skills）。
> 基线：`rust-native` @ `a41803f`；前一轮报告：[report-v2.17.3.md](report-v2.17.3.md)。
> 范围：v2.17.3 走查发现的 P-01..P-11 及同类入口/死代码的根因收口，随后真实桌面构建走查复验并发布 v2.17.4。

## 结论三问

1. **用户能不能走通？** 能。设置、场景调整、新建计划、启停定时恢复、倒计时跨模态、显示器重命名、在线更新确认框均在实际桌面构建中复验通过；v2.17.3 发现的 8 个功能/状态问题及 3 个补充观察全部收口。
2. **有没有会黑屏/丢配置的断链？** 没有新增致命断链。走查后桌面 `config.json` 与备份逐字节一致（SHA256 `2972b6f7…`），`schtasks /Query` 无遗留 `MonitorBrightness_*` 任务。
3. **版本有没有正常迭代？** 是：`APP_VERSION=2.17.4`，正式 Release `v2.17.4`，CI success，兼容 zip 含 `MonitorBrightness.exe` + `_internal/placeholder.txt`；`latest.json` 与 `latest-rust.json` 均指向 2.17.4。

## 根因归并与修复

| 根因 | 覆盖问题 | 修复方式 |
|---|---|---|
| 定时下一次时间存在多套推算 | P-01 | 计划表与卡片顶行统一只读 Windows Task Scheduler 的 `NextRunTime`；删除自算星期/钟点及其死代码；CLI 无 id 回退补星期匹配与重复时间测试 |
| 模态窗与异步操作生命周期未统一管理 | P-03/P-04/P-09 | `run_modal`/`run_popup_loop` 标记模态深度；模态期间主窗口暂停定时器并延后处理后台完成消息；待办改 FIFO 并合并只读刷新；更新流程收敛为单一 `UpdatePhase` 状态机 |
| 计划修改缺少统一事务与回滚 | P-05/P-06 | 启用/停用/增删计划统一走同步事务：成功才落盘，失败按 `last_synced_plan` 回滚；无计划拒绝开启，删除最后一条计划自动停用并清理任务 |
| 显示器身份与 UI 入口来源不一致 | P-08/P-10 | `MonitorRow` 携带稳定 anchor，名称优先按 anchor 存取并兼容旧短名键；命中区域拆分本体/标签，仅双击标签触发重命名 |
| 冗余/无效果 UI 与死 crate | P-02/P-07/P-11 | 设置「检查更新」并入统一在线更新；删除无写入的诊断日志开关；删除弹窗内容区重复标题；移除无生产调用的 `mb-schedule` 与任务调度死函数；加宽计划状态列避免截断 |

## 走查复验（实际桌面构建）

- 设置：无重复标题、无诊断日志开关；「检查更新」进入统一更新流程。
- 新建计划 / 调整当前场景 / 更新消息框：无重复标题、布局无截断。
- 无计划时开启定时恢复：提示且保持停用；启用计划后卡片顶行显示系统下一次时间，计划行状态完整显示；删除最后一条计划自动停用并清理任务。
- 倒计时跨模态：3 秒倒计时期间打开设置等待超过 4 秒保持 3 秒不动，关闭设置后恢复并触发切换（虚拟屏无法写 DDC 亮度属既有环境限制）。
- 显示器重命名：双击本体不触发，双击标签稳定弹窗。
- 走查期间发现并修复：消息框重复标题、计划状态列 228px 截断（调为 300px），复验通过。

## 发布与部署一致性

| 项 | 结果 |
|---|---|
| 版本 / 提交 | `APP_VERSION=2.17.4`；代码提交 `a41803f`，tag `v2.17.4` |
| 测试 | `cargo test --workspace --locked --offline`：161 passed / 0 failed / 1 ignored |
| 静态检查 | `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`：0 警告 |
| CI | `release.yml` run `52727905883` success |
| Release 资产 | `MonitorBrightness-2.17.4-win-x64.zip`，492,119 B，SHA256 `01d70f1b6579e670b390e97b7e41f922faed2e92498f81e7a991fb1880874609` |
| 包内条目 | `MonitorBrightness.exe` 883,200 B（SHA256 `b34d9ab86973ab081f4de5eafb069eef95665056a13f8ca194e41d0b7e2ab794`）+ `_internal/placeholder.txt` 193 B |
| 更新清单 | `latest.json` commit `7e6f1a1`、`latest-rust.json` commit `f05d447`（app-releases）均指向 2.17.4 |
| 桌面部署 | 已替换为标准 Release exe（同 SHA256 `b34d9ab8…`），PID 13288；界面显示 v2.17.4；`--check-update` exit 0「已是最新版本 v2.17.4」；旧 v2.17.3 返回 exit 3「发现新版本 v2.17.4」 |
| 配置/任务 | 桌面 `config.json` SHA256 `2972b6f7…` 未变；无遗留计划任务 |

## 关联知识点与可复用经验

- 知识点：[[K-0137]]（Win32 模态消息循环隔离）、[[K-0138]]（系统调度器时间是权威事实）、[[K-0139]]（配置与系统任务同步事务化）；已有原则复用 [[K-0009]]（稳定 anchor）、[[K-0120]]（单一实现）、[[K-0002]]/[[K-0003]]（最后写入路径与回执）。
- 复用模式：`用户库/复用模式/走查问题按根因归并收口.md`、`用户库/复用模式/桌面应用不可变发版与在线更新清单验收.md`（已同步 `Simiely/knowledge-base` 与本地知识库）。
- 仓库内经验汇总：[经验总结-2026-12-30.md](../经验总结-2026-12-30.md)。

## 未覆盖 / 限制

- 虚拟显示器环境无法完成真实 DDC 亮度写回与真机多屏断开/接回；相关判断以既有单测与代码核对为准。
- Rust CLI 仍仅保留合同 §13.4 列出的无界面分支，旧 Python 的 `--get/--set/--list/--diag*` 等未迁入。
- 自动更新未在本轮重新执行端到端替换器流程；清单解析、版本比较与旧版检测已通过 `--check-update` 实测，替换器流程沿用 v2.17.0 已验证路径。
