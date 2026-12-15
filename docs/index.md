---
id: docs.index
title: 文档索引
summary: MonitorBrightness 文档入口：门面、规则、开发、细节四层。
type: reference
kind: index
status: active
owner: "@simiely"
source_type: code
source: README.md
last_reviewed: 2026-12-01
---

# 文档索引

本仓库的文档分四层：**门面**（README）→ **规则**（AGENTS + rules/）→ **开发**（DEVELOPMENT）→
**细节**（docs/）。

## 四件套

- [README](../README.md) — 项目简介、安装、快速开始、高频 FAQ
- [AGENTS](../AGENTS.md) — AI / 维护者入口：硬约束、技术栈、最该先看的 5 条坑
- [DEVELOPMENT](../DEVELOPMENT.md) — 架构总览 + 问题索引
- [CHANGELOG](../CHANGELOG.md) — 版本变更记录

## 规则

- [rules/坑位.md](../rules/坑位.md) — 全部 65 条关键坑（AGENTS 只留 5 条）
- 知识台账 — 在 `数据/knowledge-base/知识台账/MonitorBrightness.md`；下次迭代先读它，不要从头重扫（单独 clone 本仓时忽略）
- [坑位索引](pitfalls/index.md) — 已拆成 `kind: pitfall` 的独立坑位页面

## 深入阅读

| 文档 | 内容 |
|---|---|
| [使用指南](使用指南.md) | 定时机制、完整 CLI、完整 FAQ（DDC 风险 / 远程 / 唤醒阶梯）、备选方案 |
| [拓扑探针](拓扑探针.md) | 只读调研：CCD path / 稳定锚点 / VDD 识别 / DDC 可及性 / **声明式接回实证** |
| [架构](架构.md) | 数据流、分层与真实函数名、GUI 结构、持久化、健康度与已知债务 |
| [问题记录](问题记录/) | 16 篇一坑一篇（模板与 knowledge-base 完全一致，可直接提炼） |
| [计划任务生命周期设计](计划任务生命周期设计.md) | 计划任务的归属判据、补齐/回收分离、9 条缺陷与 P0/P1/P2 改造方案（含初审复核附录） |
| [经验总结-2026-12-15](经验总结-2026-12-15.md) | onedir 分发与启动零写入的可复用经验：测量口径、任务归属、部署核对清单 |
| [architecture-review.md](architecture-review.md) | 架构复盘：模块边界与耦合点 |
| [rollback-classification.md](rollback-classification.md) | 回滚分类：哪些改动可回滚、哪些不可 |
| [rootcause-latency.md](rootcause-latency.md) | 延迟根因分析：从测量到定位 |
| [走查](walkthrough/) | 场景走查：能力清单 / 素材剧本 / 走查报告 / 坑库（scenario-walkthrough v3） |

## 边界

本仓库采用 repo-kit 的 `link-only` profile：机器层只查链接、锚点与入口，不要求
frontmatter。语义正确性靠人审 —— `REPO CHECK: PASS` 只证明结构与链接，不证明内容为真。
