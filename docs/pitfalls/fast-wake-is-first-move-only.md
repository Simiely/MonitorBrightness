---
id: docs.pitfalls.fast-wake-is-first-move-only
title: 快速点亮只是先手，不能替代完整唤醒阶梯
summary: "`0x60` 翻转只在特定组合下启用，失败或短时间重复必须回退完整阶梯。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 快速路径生效一阵后突然点不亮，用户以为唤醒功能整体坏了。
symptoms:
  - 先手路径突然失效
cause: 翻转切源依赖当前链路状态，若落到无信号口或短时间内第二次触发，边沿效应消失，快速路径就失效。
detect: 记录每次点亮走的路径与耗时，若快速路径失败后没有回退记录即命中。
avoid: 只在 `wake_fast_flip` 开、熄灭方式为 ddc、允许切源、且记账为熄屏时启用；同一台 8 秒内第二次点亮或翻转失败必须回退 `_wake_one` 并写明原因。
recover: 手工走一次完整阶梯唤回屏幕，再把路由只加在统一入口 `screen_wake_entry`，不动 `_wake_one` 基线。
triggers:
  - "when_writing: 往唤醒路径里加快速通道时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#116
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 快速点亮只是先手，不能替代完整唤醒阶梯

## 症状

快速路径生效一阵后突然点不亮，用户以为唤醒功能整体坏了。

## 根因

翻转切源依赖当前链路状态，若落到无信号口或短时间内第二次触发，边沿效应消失，快速路径就失效。

## 判据

记录每次点亮走的路径与耗时，若快速路径失败后没有回退记录即命中。

## 避免

只在 `wake_fast_flip` 开、熄灭方式为 ddc、允许切源、且记账为熄屏时启用；同一台 8 秒内第二次点亮或翻转失败必须回退 `_wake_one` 并写明原因。

## 恢复

手工走一次完整阶梯唤回屏幕，再把路由只加在统一入口 `screen_wake_entry`，不动 `_wake_one` 基线。

## 证据

- 原记录：`rules/坑位.md` L116-120。

- 知识点：[[K-0014]]
