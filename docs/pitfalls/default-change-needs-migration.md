---
id: docs.pitfalls.default-change-needs-migration
title: 改默认值必须配一次配置迁移
summary: 旧版本已把默认值写进 config.json，只改代码里的 default 对老用户无效。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 新版本宣称改了默认行为，老用户升级后毫无变化，还以为是没生效。
symptoms:
  - 升级后默认值没变
cause: 配置项一旦落盘就不再读默认值，代码里的 default 只影响新装用户。
detect: 用旧版本配置文件启动新版本，比对实际生效值与新默认值，不一致即命中。
avoid: 迁移只搬「`version < N` 且值等于旧默认」的项，搬完写新版本号。
recover: 为受影响用户补跑迁移，或在设置页提示一次性重置该项。
triggers:
  - "after_change: 修改任何默认值时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#154
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 改默认值必须配一次配置迁移

## 症状

新版本宣称改了默认行为，老用户升级后毫无变化，还以为是没生效。

## 根因

配置项一旦落盘就不再读默认值，代码里的 default 只影响新装用户。

## 判据

用旧版本配置文件启动新版本，比对实际生效值与新默认值，不一致即命中。

## 避免

迁移只搬「`version < N` 且值等于旧默认」的项，搬完写新版本号。

## 恢复

为受影响用户补跑迁移，或在设置页提示一次性重置该项。

## 证据

- 原记录：`rules/坑位.md` L154-156。
- 关联知识：`[[K-0007]]`。
