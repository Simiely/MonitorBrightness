---
id: docs.pitfalls.parse-hhmm-minutes-int
title: parse_hhmm 返回的是当天分钟数 int，不是时分元组
summary: 要递增就直接对分钟数取模，按 `(时, 分)` 解包会拿到 int 而崩。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: error
scope: project:monitorbrightness
symptom: 时间递增后弹窗没出现、列表没更新，或者解包时抛 TypeError。
symptoms:
  - 时间递增后弹窗没出现
cause: 解析函数返回 `HH * 60 + MM` 的单个整数，调用方按 `(时, 分)` 解包就会拿到 int。
detect: 断言返回类型是 int 且落在 0 到 1439；弹窗相关回归必须断言 Toplevel 的 `winfo_ismapped()` 且宽高大于 0。
avoid: 递增写成 `m = (m + 60) % 1440`；回归只断言「列表加一」会漏掉「弹窗根本没出现」。
recover: 把调用处改成整数运算，重跑弹窗回归确认窗口真的映射出来。
triggers:
  - "when_calling: 调用 parse_hhmm 或做时间递增前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#86-88
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# parse_hhmm 返回的是当天分钟数 int，不是时分元组

## 症状

时间递增后弹窗没出现、列表没更新，或者解包时抛 TypeError。

## 根因

解析函数返回 `HH * 60 + MM` 的单个整数，调用方按 `(时, 分)` 解包就会拿到 int。

## 判据

断言返回类型是 int 且落在 0 到 1439；弹窗相关回归必须断言 Toplevel 的 `winfo_ismapped()` 且宽高大于 0。

## 避免

递增写成 `m = (m + 60) % 1440`；回归只断言「列表加一」会漏掉「弹窗根本没出现」。

## 恢复

把调用处改成整数运算，重跑弹窗回归确认窗口真的映射出来。

## 证据

- 原记录：`rules/坑位.md` L86-88。
