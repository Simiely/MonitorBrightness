---
id: docs.pitfalls.success-dialog-only-on-success
title: 成功提示只在成功路径弹出，失败一律走错误提示与状态栏
summary: 失败也弹成功窗、或启动自愈时弹窗，会让用户分不清结果，且每次开机都被糊脸。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 操作失败却弹了成功提示；或者每次开机都弹一个窗，只能手动点掉。
symptoms:
  - 失败也弹成功
cause: 提示逻辑写在校验之前，或启动自愈复用了交互提示；成功与失败没有分叉，UI 反馈就不再是结果的真源。
detect: 对失败路径打桩，断言调用的是 `showerror` 且没有信息提示框；再检查启动自愈路径不创建任何对话框。
avoid: 成功才弹提示；失败一律 `showerror` 加状态栏；启动自动自愈只写状态卡与事件日志，后台回调先 `after(0, ...)` 再碰 UI。
recover: 把提示调用从公共路径拆到成功分支，重跑失败用例确认不再弹成功窗。
triggers:
  - "when_writing: 写操作结果提示或启动自愈反馈时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#35
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 成功提示只在成功路径弹出，失败一律走错误提示与状态栏

## 症状

操作失败却弹了成功提示；或者每次开机都弹一个窗，只能手动点掉。

## 根因

提示逻辑写在校验之前，或启动自愈复用了交互提示；成功与失败没有分叉，UI 反馈就不再是结果的真源。

## 判据

对失败路径打桩，断言调用的是 `showerror` 且没有信息提示框；再检查启动自愈路径不创建任何对话框。

## 避免

成功才弹提示；失败一律 `showerror` 加状态栏；启动自动自愈只写状态卡与事件日志，后台回调先 `after(0, ...)` 再碰 UI。

## 恢复

把提示调用从公共路径拆到成功分支，重跑失败用例确认不再弹成功窗。

## 证据

- 原记录：`rules/坑位.md` L35-36。

- 知识点：[[K-0026]]
