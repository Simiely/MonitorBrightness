---
id: docs.pitfalls.screen-on-judgement-not-ddc
title: 判断屏幕是否亮着不能只看 DDC 回读，要看过输入时间
summary: "`0xD6` 会撒谎，可靠判据是熄灭时刻的 tick 与 `GetLastInputInfo` 的 idle 对比。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 结论行说屏幕已点亮或仍熄灭，与肉眼看到的相反。
symptoms:
  - 结论和肉眼相反
cause: 系统级熄灭下显示器 DDC 状态不随背光变化，回读与真实亮度脱钩；而输入事件时间戳能反映是否被唤醒。
detect: 比较熄灭时刻的 tick 与 `GetLastInputInfo` 的 idle，熄灭后出现过输入即判为已唤醒。
avoid: 结论行只给人话，原始回读降级为依据行；判据统一走 tick 与 idle 的对比。
recover: 判错时先看依据行的原始值，再手工确认屏幕状态，不要反复依赖 DDC 回读。
triggers:
  - "when_writing: 写「屏幕亮没亮」的判定逻辑时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#64
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 判断屏幕是否亮着不能只看 DDC 回读，要看过输入时间

## 症状

结论行说屏幕已点亮或仍熄灭，与肉眼看到的相反。

## 根因

系统级熄灭下显示器 DDC 状态不随背光变化，回读与真实亮度脱钩；而输入事件时间戳能反映是否被唤醒。

## 判据

比较熄灭时刻的 tick 与 `GetLastInputInfo` 的 idle，熄灭后出现过输入即判为已唤醒。

## 避免

结论行只给人话，原始回读降级为依据行；判据统一走 tick 与 idle 的对比。

## 恢复

判错时先看依据行的原始值，再手工确认屏幕状态，不要反复依赖 DDC 回读。

## 证据

- 原记录：`rules/坑位.md` L64-66。
