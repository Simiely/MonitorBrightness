---
id: docs.pitfalls.time-control-no-drag
title: 时间控件不要再做成左右拖动
summary: 用户明确反馈左右拖动不好用，现在是可键入 HH:MM 加步进按钮。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: low
silence: silent
scope: project:monitorbrightness
symptom: 调时间要点着拖很久，拖不准还会误触，用户干脆放弃使用定时。
symptoms:
  - 时间拖不准
cause: 拖动交互在小控件上精度差且不做键盘可达，输入成本高于直接键入。
detect: 看控件是否提供键盘输入与 ▲▼ 按钮，只有拖动条即命中。
avoid: 保留可键入 `HH:MM`（兼容 `9:5`、全角冒号、`0905`）加 ▲▼ 15 分钟步进与常用预设。
recover: 把拖动交互换回键入加步进，并在回归里断言键盘输入路径可用。
triggers:
  - "when_writing: 写时间输入控件时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#129
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 时间控件不要再做成左右拖动

## 症状

调时间要点着拖很久，拖不准还会误触，用户干脆放弃使用定时。

## 根因

拖动交互在小控件上精度差且不做键盘可达，输入成本高于直接键入。

## 判据

看控件是否提供键盘输入与 ▲▼ 按钮，只有拖动条即命中。

## 避免

保留可键入 `HH:MM`（兼容 `9:5`、全角冒号、`0905`）加 ▲▼ 15 分钟步进与常用预设。

## 恢复

把拖动交互换回键入加步进，并在回归里断言键盘输入路径可用。

## 证据

- 原记录：`rules/坑位.md` L129-130。
