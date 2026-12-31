---
id: docs.index
title: 文档索引
summary: MonitorBrightness 文档入口：门面、规则、开发、细节四层；现行只有 Rust 原生实现，旧 Python 文档随 v2.16.9 tag 冻结。
type: reference
kind: index
status: active
owner: "@simiely"
source_type: code
source: README.md
last_reviewed: 2026-12-31
---

# 文档索引

本仓库的文档分四层：**门面**（README）→ **规则**（AGENTS）→ **开发**（DEVELOPMENT）→
**细节**（docs/）。main 只保留 Rust 原生实现（`rust-native/`）的现行文档；
旧 Python 版（v2.16.9 及更早）的源码、测试与文档已从 main 移除，需要时在 GitHub 的 `v2.16.9` tag 查看。

## 四件套

- [README](../README.md) — 项目简介、下载与快速开始、命令行、高频 FAQ、测试
- [AGENTS](../AGENTS.md) — AI / 维护者入口：硬约束、架构红线、技术栈、关键坑、常用命令
- [DEVELOPMENT](../DEVELOPMENT.md) — Rust 工作区架构总览、守卫、数据流、持久化与发版
- [CHANGELOG](../CHANGELOG.md) — 版本变更记录（唯一的逐版事实来源）

## 现行文档（描述当前实现）

| 文档 | 内容 |
|---|---|
| [架构](架构.md) | crate 分层与依赖方向、五条数据流、计划任务命名与归属、持久化、守卫与健康度（**文首标了核对版本**） |
| [Rust原生重构合同](Rust原生重构合同.md) | Rust 版行为基线、命令与退出码合同（§1.1 / §1.2）、兼容边界与阶段门槛 |
| [经验总结-2026-12-30](经验总结-2026-12-30.md) | 可复用经验：走查根因归并、模态 / 异步生命周期、系统时间权威、同步事务回滚、anchor 身份与不可变发版（v2.17.4） |
| [走查能力清单](walkthrough/capabilities.md) | Rust 原生 v2.17.4 能力清单（C-46..C-73） |
| [走查场景剧本](walkthrough/scenarios.md) | 场景走查剧本（S-01..S-17） |
| [走查报告 v2.17.3](walkthrough/report-v2.17.3.md) | 场景弹窗 / 倒计时 / 文案走查记录 |
| [走查报告 v2.17.4](walkthrough/report-v2.17.4.md) | 走查根因收口与发版记录 |

## 历史归档（只读快照）

判定规则：文中数字或「现状」结论已与当前代码不符，**只作过程记录**；现行实现一律看 [架构](架构.md)。

| 文档 | 截止版本 / 说明 |
|---|---|
| Python 版全部源码、测试与文档（使用指南、问题记录、坑位、阶段总结等） | v2.16.9（GitHub tag `v2.16.9`，main 不再保留） |
| 旧版逐版变更记录 | 仍在 [CHANGELOG](../CHANGELOG.md) 中保留 |

## 边界

本仓库采用 repo-kit 的 `link-only` profile：机器层只查链接、锚点与入口，不要求
frontmatter。语义正确性靠人审 —— `REPO CHECK: PASS` 只证明结构与链接，不证明内容为真。
