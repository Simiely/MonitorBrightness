---
id: docs.pitfalls.ui-test-scheduler-trap
title: UI 流程测试只能有一个调度入口，双调度会让后跑的结果覆盖前一步
summary: 链式 after 加顶层 after 各推一遍，同一步执行两次，制造出「按钮没反应」的假象。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 测试里点按钮没反应，或者断言读到的是上一轮的状态，同一用例反复失败。
symptoms:
  - 按钮没反应的假象
cause: 两套调度各自推进同一状态机，后触发的步骤覆盖先完成的结果，观测到的中间态与真实执行顺序不符。
detect: 在每条 `after` 回调入口打日志，同一 step 出现两次即说明存在双调度。
avoid: 写测试前先确认调度入口唯一，只用链式 after 或只用顶层 after，不混用。
recover: 删掉多余的那一套调度，重跑用例确认每步只执行一次。
triggers:
  - "when_writing: 写 UI 流程测试的调度代码时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#20
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# UI 流程测试只能有一个调度入口，双调度会让后跑的结果覆盖前一步

## 症状

测试里点按钮没反应，或者断言读到的是上一轮的状态，同一用例反复失败。

## 根因

两套调度各自推进同一状态机，后触发的步骤覆盖先完成的结果，观测到的中间态与真实执行顺序不符。

## 判据

在每条 `after` 回调入口打日志，同一 step 出现两次即说明存在双调度。

## 避免

写测试前先确认调度入口唯一，只用链式 after 或只用顶层 after，不混用。

## 恢复

删掉多余的那一套调度，重跑用例确认每步只执行一次。

## 证据

- 原记录：`rules/坑位.md` L20-21。

- 知识点：[[K-0023]]
