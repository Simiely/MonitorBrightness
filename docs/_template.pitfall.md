---
id: domain.pitfall-slug
title: 机制陈述句（不是症状）
summary: 一句话说明会踩什么。
type: how-to
kind: pitfall
status: active
owner: "@team"
severity: high            # low / medium / high / critical
silence: silent           # 可选：silent / error / crash
scope: project:repo-name  # 可选：general / version:X / project:Y；默认本工程
symptom: 用户看到的现象，写成可观察的句子。
symptoms:                 # 可选：别名，用于搜索与开工清单
  - 另一种说法
cause: 机制层解释，不要重复症状。
detect: 怎么确认它成立或失效，写成可执行断言。
avoid: 怎么避免。
recover: 已经踩了怎么退出来。
triggers:                 # 可选：before_task / when_writing / when_calling / after_change
  - when_calling: 调用某 API 前
  - when_writing: 写某类代码时
applies_to: [docs.usage]  # 目标页面 id 或技能 name
legacy_ref: 坑库#0        # 可选：迁移溯源
source_type: doc
source: docs/usage.md
last_reviewed: 2026-11-30
review_days: 90           # 可选：critical 默认 90，normal 默认 365
confidence: medium
related: []
---

# 机制陈述句（不是症状）

## 症状

用户能观察到的现象。多条时用 `symptoms` 别名表达，不要在这里堆成散文。

## 根因

机制层解释。写清“为什么会这样”，不要重复症状。

## 判据

一条可执行的检查：改前/改后各读一次、强制刷新后重读、或对照基线。判据必须能证伪。

## 避免

写进编码/操作规范的具体动作，不要写“注意一下”。

## 恢复

已经踩了怎么退出来，按步骤编号。

## 证据

- 实验：命令、输入、输出
- 文档：`docs/...` 或外部链接
- 事故：问题记录页 id

## 计数与复核

计数器不在本页，写进 `metrics/pitfalls.json`：
`{"<本页 id>": {"exposure": 0, "adopted": 0, "incidents": 0, "false_positives": 0}}`
