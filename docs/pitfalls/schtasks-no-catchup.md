---
id: docs.pitfalls.schtasks-no-catchup
title: schtasks 注册的每日任务没有错过补跑，必须用 StartWhenAvailable
summary: 关机或睡眠错过时间点后永远不补跑，定时功能等于从未生效。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 设了每日定时，但电脑关机过夜后第二天一次都没有执行。
symptoms:
  - 关机过夜后不补跑
cause: "`schtasks.exe` 没有「错过就补跑」开关，它注册出来的任务缺 StartWhenAvailable 设置。"
detect: 读任务 XML 确认 `StartWhenAvailable` 是否出现，缺失即命中。
avoid: 改用 `Register-ScheduledTask` 加 `New-ScheduledTaskSettingsSet -StartWhenAvailable` 注册。
recover: 用新方式重注册任务，再制造一次错过的场景验证会补跑。
triggers:
  - "when_writing: 注册或重注册计划任务时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#91
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# schtasks 注册的每日任务没有错过补跑，必须用 StartWhenAvailable

## 症状

设了每日定时，但电脑关机过夜后第二天一次都没有执行。

## 根因

`schtasks.exe` 没有「错过就补跑」开关，它注册出来的任务缺 StartWhenAvailable 设置。

## 判据

读任务 XML 确认 `StartWhenAvailable` 是否出现，缺失即命中。

## 避免

改用 `Register-ScheduledTask` 加 `New-ScheduledTaskSettingsSet -StartWhenAvailable` 注册。

## 恢复

用新方式重注册任务，再制造一次错过的场景验证会补跑。

## 证据

- 原记录：`rules/坑位.md` L91-93。
