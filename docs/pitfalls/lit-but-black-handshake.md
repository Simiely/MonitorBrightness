---
id: docs.pitfalls.lit-but-black-handshake
title: 「亮了但黑屏」按 GPU 与面板握手失败处理，用输出回收恢复
summary: 背光与枚举看起来都正常却仍黑屏时，需要切一次显示模式让输出重新上电。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 程序报告唤醒成功、显示器也通电，但画面仍然是黑的。
symptoms:
  - 亮了但画面全黑
cause: 输出口与面板之间的链路握手失败，像素没有被真正送出；DDC 与枚举状态不受影响，所以看不出来。
detect: 同时对比点亮步骤的返回值与屏幕实际亮度，返回值全成功而画面黑即命中。
avoid: 唤醒阶梯里保留一级 `_output_recycle()`（`SC_MONITORPOWER 2 → -1`），且只在屏幕本来就黑时执行。
recover: 先切一次显示模式让输出重新上电；仍无效时再重置显示驱动。
triggers:
  - "before_task: 排查「点亮了但黑屏」前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#58-60
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 「亮了但黑屏」按 GPU 与面板握手失败处理，用输出回收恢复

## 症状

程序报告唤醒成功、显示器也通电，但画面仍然是黑的。

## 根因

输出口与面板之间的链路握手失败，像素没有被真正送出；DDC 与枚举状态不受影响，所以看不出来。

## 判据

同时对比点亮步骤的返回值与屏幕实际亮度，返回值全成功而画面黑即命中。

## 避免

唤醒阶梯里保留一级 `_output_recycle()`（`SC_MONITORPOWER 2 → -1`），且只在屏幕本来就黑时执行。

## 恢复

先切一次显示模式让输出重新上电；仍无效时再重置显示驱动。

## 证据

- 原记录：`rules/坑位.md` L58-60。
