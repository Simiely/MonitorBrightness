---
id: docs.pitfalls.never-guess-invalid-args
title: 非法参数不能猜，猜出来的合法值会放大成破坏性动作
summary: clamp_level("abc") 静默变成 0，直接跑就是把屏幕调黑。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 传错参数后程序照常执行，结果动了不该动的东西。
symptoms:
  - 参数写错把屏调黑
cause: 宽恕式解析把非法输入折叠成一个合法值。
detect: 对非法输入断言退出码 2，且不产生副作用。
avoid: parse_level_arg / parse_index_arg 严格校验，不合法退出 2。
recover: 回滚被改的值，补非法输入测试。
triggers:
  - "when_calling: 解析 CLI 数值参数时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#126
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 非法参数不能猜，猜出来的合法值会放大成破坏性动作

## 症状

`--level abc` 没有报错，程序按 0 执行，把屏幕调黑。

## 根因

`clamp_level("abc")` 吞掉了解析失败，返回 0；0 是一个合法值，于是非法输入变成了破坏性动作。

## 判据

传非法值，断言退出码为 2，且没有任何设备写入。

## 避免

- 用 `parse_level_arg()` / `parse_index_arg()` 严格校验；
- 不合法一律退出码 2。

## 恢复

回滚被改的值，补非法输入回归。

## 证据

- 原记录：`rules/坑位.md` L126-128。
- 知识点：`[[K-0010]]`。
