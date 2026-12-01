---
id: docs.pitfalls.no-blocking-main-thread
title: 耗时调用必须离开主线程，否则 Tk 界面按耗时长度冻结
summary: PowerShell 冷启动约 2.7 秒、写 DDC 约 370 毫秒都放在主线程，界面就会卡住。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 点刷新后窗口白屏几秒、拖不动，用户以为程序卡死并反复点击。
symptoms:
  - 界面卡死几秒
cause: Tkinter 的事件循环与渲染共用主线程，任何同步阻塞都会停止事件处理与重绘。
detect: 对待测方法计时并观察界面响应；或用静态检查确认调用耗时 API 的方法同时调用了 `_bg_start()`。
avoid: 耗时一律走后台线程加 `queue`，由主线程 `_poll_read_queue` 轮询，并在耗时期间禁用相关按钮防连点。
recover: 把阻塞调用挪到后台线程并禁用按钮，再用 `_audit_perf.py` 的静态检查复核。
triggers:
  - "when_writing: 在 UI 回调里调耗时 API 时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#71
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 耗时调用必须离开主线程，否则 Tk 界面按耗时长度冻结

## 症状

点刷新后窗口白屏几秒、拖不动，用户以为程序卡死并反复点击。

## 根因

Tkinter 的事件循环与渲染共用主线程，任何同步阻塞都会停止事件处理与重绘。

## 判据

对待测方法计时并观察界面响应；或用静态检查确认调用耗时 API 的方法同时调用了 `_bg_start()`。

## 避免

耗时一律走后台线程加 `queue`，由主线程 `_poll_read_queue` 轮询，并在耗时期间禁用相关按钮防连点。

## 恢复

把阻塞调用挪到后台线程并禁用按钮，再用 `_audit_perf.py` 的静态检查复核。

## 证据

- 原记录：`rules/坑位.md` L71-75。

- 知识点：[[K-0011]]
