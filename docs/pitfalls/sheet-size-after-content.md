---
id: docs.pitfalls.sheet-size-after-content
title: 弹层尺寸必须在内容搭完后设置，构造期测到的只是空 body
summary: 基类构造时 body 为空，`winfo_reqheight()` 只有 144，被 `resizable(False)` 锁死后内容被裁掉。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 设置窗只露出上方一小块，下面的选项被裁掉，而且窗口拉不大。
symptoms:
  - 弹窗被裁掉一半
cause: 构造期几何管理器还没算子控件尺寸，`winfo_reqheight()` 返回空 body 的高度；锁定尺寸后再填内容就超界。
detect: 在子类末尾打印 `winfo_reqheight()` 与 `winfo_height()`，两者差得远说明尺寸设早了。
avoid: 把尺寸计算放到子类最后一步 `show()`，先搭内容再 `geometry()` 与 `resizable(False)`。
recover: 把尺寸设置移到内容构建之后，必要时 `update_idletasks()` 后重设 height 并重启界面。
triggers:
  - "when_writing: 写 Toplevel 子类或调整弹层几何时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#11
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 弹层尺寸必须在内容搭完后设置，构造期测到的只是空 body

## 症状

设置窗只露出上方一小块，下面的选项被裁掉，而且窗口拉不大。

## 根因

构造期几何管理器还没算子控件尺寸，`winfo_reqheight()` 返回空 body 的高度；锁定尺寸后再填内容就超界。

## 判据

在子类末尾打印 `winfo_reqheight()` 与 `winfo_height()`，两者差得远说明尺寸设早了。

## 避免

把尺寸计算放到子类最后一步 `show()`，先搭内容再 `geometry()` 与 `resizable(False)`。

## 恢复

把尺寸设置移到内容构建之后，必要时 `update_idletasks()` 后重设 height 并重启界面。

## 证据

- 原记录：`rules/坑位.md` L11-12。

- 知识点：[[K-0024]]
