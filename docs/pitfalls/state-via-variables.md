---
id: docs.pitfalls.state-via-variables
title: 状态用变量驱动，不要依赖控件的选择集
summary: "`Listbox.curselection()` 在重建时会被 Tk 虚拟事件同步派发误触发，导致目标集错乱。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 刷新列表后读到的目标显示器变了，或者回调被触发一串，亮度写到错误的屏。
symptoms:
  - 目标显示器读错
cause: 重建列表触发虚拟事件且同步派发，选择集在重建中途被读到中间态，回调因此连锁执行。
detect: 在重建前后打印选择集与回调次数，回调次数大于实际变更数即命中。
avoid: 显示器列表用 `ttk.Checkbutton` 加 `BooleanVar` 并以 `trace_add` 驱动，不读 `curselection()`。
recover: 改成变量驱动后重建一次列表，确认回调只按实际变更触发。
triggers:
  - "when_writing: 写列表选中状态读取时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#146
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 状态用变量驱动，不要依赖控件的选择集

## 症状

刷新列表后读到的目标显示器变了，或者回调被触发一串，亮度写到错误的屏。

## 根因

重建列表触发虚拟事件且同步派发，选择集在重建中途被读到中间态，回调因此连锁执行。

## 判据

在重建前后打印选择集与回调次数，回调次数大于实际变更数即命中。

## 避免

显示器列表用 `ttk.Checkbutton` 加 `BooleanVar` 并以 `trace_add` 驱动，不读 `curselection()`。

## 恢复

改成变量驱动后重建一次列表，确认回调只按实际变更触发。

## 证据

- 原记录：`rules/坑位.md` L146-148。

- 知识点：[[K-0027]]
