---
id: docs.index
title: 文档索引
summary: MonitorBrightness 文档入口：门面、规则、开发、细节四层；细节层分「现行」与「历史归档」。
type: reference
kind: index
status: active
owner: "@simiely"
source_type: code
source: README.md
last_reviewed: 2026-12-30
---

# 文档索引

本仓库的文档分四层：**门面**（README）→ **规则**（AGENTS + rules/）→ **开发**（DEVELOPMENT）→
**细节**（docs/）。细节层再分**现行**（描述当前实现）与**历史归档**（只读快照，不代表现状）。

## 四件套

- [README](../README.md) — 项目简介、安装、快速开始、高频 FAQ
- [AGENTS](../AGENTS.md) — AI / 维护者入口：硬约束、技术栈、最该先看的 5 条坑
- [DEVELOPMENT](../DEVELOPMENT.md) — 架构总览 + 问题索引
- [CHANGELOG](../CHANGELOG.md) — 版本变更记录（唯一的逐版事实来源）

## 规则

- [rules/坑位.md](../rules/坑位.md) — 全部 65 条关键坑（AGENTS 只留 5 条）
- 知识台账 — 在 `数据/knowledge-base/知识台账/MonitorBrightness.md`；下次迭代先读它，不要从头重扫（单独 clone 本仓时忽略）
- [坑位索引](pitfalls/index.md) — 已拆成 `kind: pitfall` 的独立坑位页面

## 现行文档（描述当前实现）

| 文档 | 内容 |
|---|---|
| [架构](架构.md) | 分层与依赖方向、App 的 9 个动作控制器（组合装配）、四条数据流、持久化、健康度（**文首标了核对版本**） |
| [使用指南](使用指南.md) | 定时机制、完整 CLI、完整 FAQ（DDC 风险 / 远程 / 唤醒阶梯）、备选方案 |
| [经验总结-2026-12-30](经验总结-2026-12-30.md) | 可复用经验：走查根因归并、模态/异步生命周期、系统时间权威、同步事务回滚、anchor 身份与不可变发版（v2.17.4） |
| [经验总结-2026-12-15](经验总结-2026-12-15.md) | 可复用经验：onedir 分发、启动零写入、UI 微调与发版节奏（覆盖 2.15.1→2.16.9） |
| [拓扑探针](拓扑探针.md) | 只读调研：CCD path / 稳定锚点 / VDD 识别 / DDC 可及性 / 声明式接回实证 |
| [问题记录](问题记录/) | 16 篇一坑一篇（模板与 knowledge-base 完全一致，可直接提炼） |
| [走查](walkthrough/) | 场景走查：能力清单 / 素材剧本 / 走查报告 / 坑库（scenario-walkthrough v3） |
| [计划任务生命周期设计](计划任务生命周期设计.md) | 任务归属判据、补齐/回收分离（规则已落地，细节以代码与 tests 为准） |
| [Rust原生重构合同](Rust原生重构合同.md) | Rust 原生重写的行为基线、兼容边界、资源硬门槛与 Go/No-Go 阶段门槛（2026-12-30） |

## 历史归档（只读快照）

判定规则：文中数字或「现状」结论已与当前代码不符，**只作过程记录**；现行实现一律看 [架构](架构.md)。

| 文档 | 截止版本 / 说明 |
|---|---|
| [交接文档](交接文档.md) | v2.04（R1~R5 单文件期结构） |
| [交接清单](交接清单.md) | v2.04 |
| [内核技术路径](内核技术路径.md) | v2.02.0（单文件 7860 行 / 178 单测） |
| [代码审核报告](代码审核报告.md) | v2.04（文件:行号已随包化失效） |
| [重构计划](重构计划.md) / [UI重构计划](UI重构计划.md) | v2.03.0 已收口 |
| [architecture-review](architecture-review.md) | v1.9.3 |
| [rollback-classification](rollback-classification.md) | v1.9.0–1.9.2 |
| [rootcause-latency](rootcause-latency.md) | v1.9.4（ddc/system 熄灭已删除） |
| [阶段总结-2026-12-03](阶段总结-2026-12-03.md) / [经验总结-2026-12-03](经验总结-2026-12-03.md) / [知识总结-2026-12-03](知识总结-2026-12-03.md) | v2.11.2–v2.12.1 |

## 边界

本仓库采用 repo-kit 的 `link-only` profile：机器层只查链接、锚点与入口，不要求
frontmatter。语义正确性靠人审 —— `REPO CHECK: PASS` 只证明结构与链接，不证明内容为真。
