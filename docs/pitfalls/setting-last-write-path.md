---
id: docs.pitfalls.setting-last-write-path
title: 设置改不动要修到最后一条写入路径
summary: 只补 `apply_setting` 分支不够，手打数字后点 × 关窗会让值静默丢失。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 手打数字改设置，点右上角 × 关窗后再打开，值还是旧的。
symptoms:
  - 改了设置又变回去
cause: Toplevel 直接销毁时 `FocusOut` 不派发，写在失焦回调里的保存逻辑根本不会执行。
detect: 手工改一项后点 × 关闭，重开该面板比对值，不一致即命中。
avoid: 用 `command` 加 `<KeyRelease>` 即时保存，清空途中不写，覆盖所有写入路径。
recover: 补上即时保存后逐条路径回归（回车、点 ×、点保存）。
triggers:
  - "after_change: 修完设置项保存分支后"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#151
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 设置改不动要修到最后一条写入路径

## 症状

手打数字改设置，点右上角 × 关窗后再打开，值还是旧的。

## 根因

Toplevel 直接销毁时 `FocusOut` 不派发，写在失焦回调里的保存逻辑根本不会执行。

## 判据

手工改一项后点 × 关闭，重开该面板比对值，不一致即命中。

## 避免

用 `command` 加 `<KeyRelease>` 即时保存，清空途中不写，覆盖所有写入路径。

## 恢复

补上即时保存后逐条路径回归（回车、点 ×、点保存）。

## 证据

- 原记录：`rules/坑位.md` L151-153。
- 关联知识：`[[K-0002]]`。
