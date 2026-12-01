---
id: docs.pitfalls.default-off-method-ddc
title: 默认熄灭方式保持 ddc，这是已验证基线不是优化对象
summary: 未经用户同意改默认熄灭方式，会让唤醒链路与既有验收结果脱钩。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 升级后默认熄灭行为变了，唤醒不再稳定，用户感知为「新版本变差」。
symptoms:
  - 默认熄灭行为变了
cause: 熄灭方式决定唤醒时要跨过的状态（DDC 待机与系统关机差异很大），换默认值等于换掉整条验证过的路径。
detect: 读配置默认值与 `screen_off_cfg` 并与基线比对，改默认值却没有迁移即命中。
avoid: 默认保持 `ddc`，`system` 只作为可选方式；改默认值必须先经用户确认并配一次配置迁移。
recover: 把默认值改回 `ddc`，并对已写入旧值的配置做一次迁移。
triggers:
  - "before_task: 准备修改默认熄灭方式前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#127
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 默认熄灭方式保持 ddc，这是已验证基线不是优化对象

## 症状

升级后默认熄灭行为变了，唤醒不再稳定，用户感知为「新版本变差」。

## 根因

熄灭方式决定唤醒时要跨过的状态（DDC 待机与系统关机差异很大），换默认值等于换掉整条验证过的路径。

## 判据

读配置默认值与 `screen_off_cfg` 并与基线比对，改默认值却没有迁移即命中。

## 避免

默认保持 `ddc`，`system` 只作为可选方式；改默认值必须先经用户确认并配一次配置迁移。

## 恢复

把默认值改回 `ddc`，并对已写入旧值的配置做一次迁移。

## 证据

- 原记录：`rules/坑位.md` L127-128。
- 关联知识：`[[K-0007]]`。
