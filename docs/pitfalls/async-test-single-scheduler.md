---
id: docs.pitfalls.async-test-single-scheduler
title: 异步流程测试只允许一个调度入口，否则每一步都会跑两遍
summary: 链式 after 加顶层 after 各推一遍，结果互相覆盖，做出「滑块下发错值」的假阴性。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 测试报告说滑块值错、预设被吞，人工复查却发现代码完全正确。
symptoms:
  - 滑块下发错值
cause: 两条调度都在推进同一个步骤序列，同一步用不同入参跑两次，第二次覆盖第一次写入的值。
detect: 统计每个 step 的执行次数，出现 2 次即为双调度；也可对下发值加唯一性断言。
avoid: UI 流程测试只用一种调度方式，链式或顶层二选一，并在用例开头显式检查。
recover: 去掉多余调度后重跑，确认每个 step 只落一次值。
triggers:
  - "when_writing: 写异步 UI 流程测试时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#26
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 异步流程测试只允许一个调度入口，否则每一步都会跑两遍

## 症状

测试报告说滑块值错、预设被吞，人工复查却发现代码完全正确。

## 根因

两条调度都在推进同一个步骤序列，同一步用不同入参跑两次，第二次覆盖第一次写入的值。

## 判据

统计每个 step 的执行次数，出现 2 次即为双调度；也可对下发值加唯一性断言。

## 避免

UI 流程测试只用一种调度方式，链式或顶层二选一，并在用例开头显式检查。

## 恢复

去掉多余调度后重跑，确认每个 step 只落一次值。

## 证据

- 原记录：`rules/坑位.md` L26-28。

- 知识点：[[K-0023]]
