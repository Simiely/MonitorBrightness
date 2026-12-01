---
id: docs.pitfalls.dark-tickbox-native-element
title: 深色勾选框别自己造，用元素替换保留原生控件
summary: "`selectcolor` 与 ttk 的 `indicatorcolor` 都改不动，实测选中态没有白色像素。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: low
silence: silent
scope: project:monitorbrightness
symptom: 深色主题下勾选框看不见，或者未勾选也带色，用户分不清当前状态。
symptoms:
  - 勾选框看不见
cause: "`tk.Checkbutton` 的 `selectcolor` 作用于整块背景；clam 主题的 ttk 选中图形不吃 `indicatorcolor`。"
detect: 截图取选中区域像素，检查是否有预期的白色像素，没有即命中。
avoid: 用 `install_dark_tickbox()`，通过 ttk 官方 `element_create` 加 `layout` 换掉 `Checkbutton.indicator`，图片用 `PhotoImage` 纯代码画。
recover: 换回原生 ttk 勾选框加自定义元素，重启后截图复核像素。
triggers:
  - "when_writing: 调整深色主题勾选框样式时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#142
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 深色勾选框别自己造，用元素替换保留原生控件

## 症状

深色主题下勾选框看不见，或者未勾选也带色，用户分不清当前状态。

## 根因

`tk.Checkbutton` 的 `selectcolor` 作用于整块背景；clam 主题的 ttk 选中图形不吃 `indicatorcolor`。

## 判据

截图取选中区域像素，检查是否有预期的白色像素，没有即命中。

## 避免

用 `install_dark_tickbox()`，通过 ttk 官方 `element_create` 加 `layout` 换掉 `Checkbutton.indicator`，图片用 `PhotoImage` 纯代码画。

## 恢复

换回原生 ttk 勾选框加自定义元素，重启后截图复核像素。

## 证据

- 原记录：`rules/坑位.md` L142-145。
