---
id: docs.pitfalls.vcp-capability-check
title: 写 VCP 前必须查能力串，未声明的值不能盲写
summary: 盲写面板不支持的值，可能把背光写灭且软件唤不回。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: critical
silence: silent
scope: project:monitorbrightness
symptom: 写完后屏幕黑掉，读回值却仍显示正常。
symptoms:
  - 写完待机屏黑了
cause: 很多显示器未完整实现 DDC/CI 标准，未声明值的写入行为未定义。
detect: 写前读能力串，确认目标值在声明范围内；读不到就跳过。
avoid: 用 _caps_power() 过滤；能力串不含目标值时绝不盲写。
recover: 断电重连、切输入源；仍无效时按物理电源键。
triggers:
  - "when_calling: 调用 SetVCPFeature 前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#65
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 写 VCP 前必须查能力串，未声明的值不能盲写

## 症状

执行待机或亮度写入后屏幕黑掉，回读仍返回旧值。

## 根因

DDC/CI 只保证“包收到了”，不保证“执行了”；面板未声明的值可能触发未定义行为。

## 判据

写前读能力串，确认目标值在声明列表中；不在列表还写就是盲写。

## 避免

- `screen_off_many()` 用 `_caps_power()` 过滤；
- 读不到能力串时跳过，不猜默认值。

## 恢复

断电重连、切输入源；仍无效时按物理电源键。

## 证据

- 原记录：`rules/坑位.md` L65-70。
- 知识点：`[[K-0005]]`。
