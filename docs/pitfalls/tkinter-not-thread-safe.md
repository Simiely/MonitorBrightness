---
id: docs.pitfalls.tkinter-not-thread-safe
title: tkinter 不是线程安全的，后台线程不能直接碰 UI
summary: 后台线程调 `root.after()` 会抛 RuntimeError（main thread is not in main loop）。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: error
scope: project:monitorbrightness
symptom: 后台任务完成后偶发抛 RuntimeError，或者界面更新干脆丢失。
symptoms:
  - 后台线程抛 RuntimeError
cause: Tcl 解释器绑定在创建它的线程上，从其他线程调用会因不属于主循环而失败。
detect: 在后台线程里直接调 UI 方法，看是否抛 RuntimeError；或用线程名断言调用方。
avoid: 统一走「后台线程 → `queue` → 主线程轮询」的通道，不在后台线程触碰任何控件。
recover: 把 UI 调用搬进主线程的队列处理函数，重跑后台流程确认无异常。
triggers:
  - "when_writing: 在后台线程里更新界面时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#140
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# tkinter 不是线程安全的，后台线程不能直接碰 UI

## 症状

后台任务完成后偶发抛 RuntimeError，或者界面更新干脆丢失。

## 根因

Tcl 解释器绑定在创建它的线程上，从其他线程调用会因不属于主循环而失败。

## 判据

在后台线程里直接调 UI 方法，看是否抛 RuntimeError；或用线程名断言调用方。

## 避免

统一走「后台线程 → `queue` → 主线程轮询」的通道，不在后台线程触碰任何控件。

## 恢复

把 UI 调用搬进主线程的队列处理函数，重跑后台流程确认无异常。

## 证据

- 原记录：`rules/坑位.md` L140-141。

- 知识点：[[K-0011]]
