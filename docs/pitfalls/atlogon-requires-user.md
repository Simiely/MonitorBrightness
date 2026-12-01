---
id: docs.pitfalls.atlogon-requires-user
title: New-ScheduledTaskTrigger -AtLogOn 必须带 -User
summary: 不带 `-User` 会被判成任意用户登录触发，非管理员注册直接「拒绝访问」。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: error
scope: project:monitorbrightness
symptom: 注册登录自启任务时报「拒绝访问」，或者任务注册成功却从不触发。
symptoms:
  - 注册任务拒绝访问
cause: 不带 `-User` 的 `-AtLogOn` 语义是任意用户登录，注册该触发器需要管理员权限，普通权限下直接失败。
detect: 读回任务的 XML 看触发器是否带用户 SID；或用非管理员身份复现一次注册动作。
avoid: 写成 `-AtLogOn -User $env.USERNAME`，并让每条 `Register-ScheduledTask` 单独 try/catch，避免 `$ErrorActionPreference='Stop'` 让后续语句全被跳过。
recover: 用带用户的形式重注册，并单独重跑一次回读校验，确认任务确实存在。
triggers:
  - "when_writing: 注册登录自启任务触发器时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#81
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# New-ScheduledTaskTrigger -AtLogOn 必须带 -User

## 症状

注册登录自启任务时报「拒绝访问」，或者任务注册成功却从不触发。

## 根因

不带 `-User` 的 `-AtLogOn` 语义是任意用户登录，注册该触发器需要管理员权限，普通权限下直接失败。

## 判据

读回任务的 XML 看触发器是否带用户 SID；或用非管理员身份复现一次注册动作。

## 避免

写成 `-AtLogOn -User $env.USERNAME`，并让每条 `Register-ScheduledTask` 单独 try/catch，避免 `$ErrorActionPreference='Stop'` 让后续语句全被跳过。

## 恢复

用带用户的形式重注册，并单独重跑一次回读校验，确认任务确实存在。

## 证据

- 原记录：`rules/坑位.md` L81-84。
