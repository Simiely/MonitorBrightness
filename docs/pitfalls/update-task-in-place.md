---
id: docs.pitfalls.update-task-in-place
title: 重建计划任务会重置用户可见状态，应优先原地更新
summary: 先删后建把 LastRunTime 重置成从未运行，用户以为定时没生效。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 每次重建任务后，运行历史显示从未运行。
symptoms:
  - 定时从来没跑过
cause: Unregister + Register 创建了新任务实例，历史状态不继承。
detect: 重建后读 LastRunTime，确认没有变成空。
avoid: 优先 Set-ScheduledTask 原地更新，失败才回退重注册。
recover: 重注册后重新触发一次，或向用户说明历史已重置。
triggers:
  - "before_task: 准备重建计划任务前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#130
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 重建计划任务会重置用户可见状态，应优先原地更新

## 症状

每次应用设置后，任务计划里的“上次运行时间”变空，用户以为定时从未生效。

## 根因

`Unregister + Register` 创建的是新任务实例，`LastRunTime` 等历史状态不会继承。

## 判据

重建后读任务 XML 的 `LastRunTime`，看是否被重置。

## 避免

- 优先用 `Set-ScheduledTask` 原地更新；
- 只有原地更新失败时才回退卸载重注册。

## 恢复

重注册后重新触发一次，或向用户说明历史已重置。

## 证据

- 原记录：`rules/坑位.md` L130-132。
- 知识点：`[[K-0004]]`。
