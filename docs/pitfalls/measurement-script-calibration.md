---
id: docs.pitfalls.measurement-script-calibration
title: 度量脚本不先校验口径，输出的数字只会强化错误结论
summary: 口径错了，圈复杂度和命中数都会虚高。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 指标异常高或低，和人工抽样对不上。
symptoms:
  - 复杂度虚高
  - 审计误命中相似名字
cause: 静态分析把闭包算进外层，子串匹配误命中相似函数名。
detect: 用已知样本反向对照，或人工抽查 3 个命中点。
avoid: 先定义数字的语义边界，再做正反例对照。
recover: 修正口径后重跑，并记录旧口径为什么错。
triggers:
  - "when_writing: 写审计或度量脚本时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#98
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 度量脚本不先校验口径，输出的数字只会强化错误结论

## 症状

圈复杂度虚高；`unregister_tasks` 被 `register_tasks` 的子串匹配误命中。

## 根因

`ast.walk` 把闭包算进外层函数；子串匹配没有词边界。

## 判据

用已知样本反向对照：同一脚本对人工确认的样本必须算出已知值。

## 避免

- 先写清“这个数字量的是什么”；
- 做一组正例和一组反例对照。

## 恢复

修正口径后重跑，并记录旧口径为什么错。

## 证据

- 原记录：`rules/坑位.md` L98-100。
- 知识点：`[[K-0008]]`。
