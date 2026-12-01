---
id: docs.pitfalls.postmessage-click-dropped
title: PostMessage 合成点击会被 Tk 静默丢弃，必须先伪造线程键盘状态
summary: PostMessage 返回成功但绑定不触发，因为 Tk 用 `GetKeyState(VK_LBUTTON)` 过滤合成鼠标消息。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 自动化点击返回成功，界面却是空的，按钮回调一次都没执行。
symptoms:
  - 自动化点击没生效
cause: Tk 的 Windows 端口收到鼠标消息时检查线程键盘状态里的左键标志，未置位就当作抖动丢弃。
detect: 在按钮回调里打日志，PostMessage 成功却无日志即命中；也可打印 `GetKeyState(VK_LBUTTON)` 的值。
avoid: "`WM_LBUTTONDOWN` 前用 `SetKeyboardState` 把 `VK_LBUTTON` 置成 `0x80`，`WM_LBUTTONUP` 前清掉，中间各自 `update()` 泵一次事件。"
recover: 补上键盘状态设置与事件泵后重跑自动化；该操作只影响本线程，不会污染系统状态。
triggers:
  - "when_calling: 用 PostMessage 给 Tk 控件发鼠标消息前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#31
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# PostMessage 合成点击会被 Tk 静默丢弃，必须先伪造线程键盘状态

## 症状

自动化点击返回成功，界面却是空的，按钮回调一次都没执行。

## 根因

Tk 的 Windows 端口收到鼠标消息时检查线程键盘状态里的左键标志，未置位就当作抖动丢弃。

## 判据

在按钮回调里打日志，PostMessage 成功却无日志即命中；也可打印 `GetKeyState(VK_LBUTTON)` 的值。

## 避免

`WM_LBUTTONDOWN` 前用 `SetKeyboardState` 把 `VK_LBUTTON` 置成 `0x80`，`WM_LBUTTONUP` 前清掉，中间各自 `update()` 泵一次事件。

## 恢复

补上键盘状态设置与事件泵后重跑自动化；该操作只影响本线程，不会污染系统状态。

## 证据

- 原记录：`rules/坑位.md` L31-34。
