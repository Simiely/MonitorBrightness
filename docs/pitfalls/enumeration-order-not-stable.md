---
id: docs.pitfalls.enumeration-order-not-stable
title: 显示器枚举顺序不稳定，下标不能当身份
summary: 只存下标，重启或换排布后会操作到另一块屏。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 熄灭/调亮度作用到了另一块屏，或开机后目标屏变了。
symptoms:
  - 熄的是这块开机后点的是那块
cause: EnumDisplayMonitors 的返回顺序没有稳定承诺，随排布和热插拔变化。
detect: 同一份配置在重排或热插拔后重跑 resolve_monitors，看下标是否仍指向同一设备。
avoid: 配置存 monitor_ids 或设备锚点，执行前重算；不存裸下标。
recover: 重新枚举，把用户选择重新绑定到锚点。
triggers:
  - "when_writing: 写显示器选择或持久化配置时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#56
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 显示器枚举顺序不稳定，下标不能当身份

## 症状

同一份配置，有时熄的是这块屏，重启后点亮的却是另一块。

## 根因

`EnumDisplayMonitors` 的返回顺序由系统决定，文档没有稳定承诺；排布调整、热插拔都会改变顺序。

## 判据

重排显示器后重跑 `resolve_monitors()`，下标指向的设备是否变化；变化即证明下标不能当身份。

## 避免

- 配置同时存 `monitor_ids`（`DISPLAY1/2`）或设备锚点；
- 执行前用 `resolve_monitors()` 重算；
- 不把数组下标写进持久化配置。

## 恢复

重新枚举，把用户选择重新绑定到锚点。

## 证据

- 原记录：`rules/坑位.md` L56-57。
- 知识点：`[[K-0009]]`。
