---
id: docs.pitfalls.vcp-d6-standby-boundary
title: VCP 0xD6 写待机后回读仍为 1，不能用回读判断背光状态
summary: 写完 `0xD6=2` 读回来还是 1、亮度也照读，但背光真的灭了，回读与背光状态解耦。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 脚本认为屏幕还亮着（回读为 1、亮度可读），用户看到的却是黑屏。
symptoms:
  - 写完待机回读还是 1
cause: 面板对 `0xD6` 的写入不更新其回读寄存器，DDC 通道在背光关闭时仍能应答，两者与背光状态解耦。
detect: 写 `0xD6=2` 后立刻回读，若得到 1 而肉眼黑屏即确认回读不可用；同时对比熄灭时刻的 tick 与 `GetLastInputInfo` 的 idle。
avoid: 熄灭能力按本机实测基线走，唤醒用多级 DDC（`0xD6=1` → 写回亮度 → 系统输入注入 → 按能力串切源），不要用回读做判据。
recover: 按唤醒阶梯逐级执行；若只敢用一级，先走 `0xD6=1` 加写回亮度。
triggers:
  - "when_writing: 写待机（0xD6）相关熄灭或唤醒逻辑时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#38
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# VCP 0xD6 写待机后回读仍为 1，不能用回读判断背光状态

## 症状

脚本认为屏幕还亮着（回读为 1、亮度可读），用户看到的却是黑屏。

## 根因

面板对 `0xD6` 的写入不更新其回读寄存器，DDC 通道在背光关闭时仍能应答，两者与背光状态解耦。

## 判据

写 `0xD6=2` 后立刻回读，若得到 1 而肉眼黑屏即确认回读不可用；同时对比熄灭时刻的 tick 与 `GetLastInputInfo` 的 idle。

## 避免

熄灭能力按本机实测基线走，唤醒用多级 DDC（`0xD6=1` → 写回亮度 → 系统输入注入 → 按能力串切源），不要用回读做判据。

## 恢复

按唤醒阶梯逐级执行；若只敢用一级，先走 `0xD6=1` 加写回亮度。

## 证据

- 原记录：`rules/坑位.md` L38-40。
