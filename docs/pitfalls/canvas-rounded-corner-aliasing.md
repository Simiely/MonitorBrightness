---
id: docs.pitfalls.canvas-rounded-corner-aliasing
title: Windows 下 Tk Canvas 画不出抗锯齿圆角，只能靠超采样贴图
summary: CustomTkinter 的圆角抗锯齿只在 macOS 有，Windows 上 `smooth=True` 的多边形仍是硬边。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: low
silence: silent
scope: project:monitorbrightness
symptom: 设计稿的圆角在 Windows 界面上是锯齿状，放大看边缘有明显台阶。
symptoms:
  - 圆角有锯齿
cause: Tk 8.6 的 Canvas 多边形走 GDI 绘制且不做抗锯齿，平滑只在 macOS 的实现里存在。
detect: 截图放大圆角区域看边缘台阶；或对比 Pillow 超采样前后的同名区域像素。
avoid: 需要设计稿级圆角时用 Pillow 4x 超采样加 LANCZOS 缩小成带 alpha 的 PhotoImage 贴 Canvas，并全局持引用、按参数缓存。
recover: 退回纯色直角或改位图贴图，不要在 Canvas 上继续调 `smooth`。
triggers:
  - "when_writing: 写 Canvas 圆角或贴图渲染时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#22
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# Windows 下 Tk Canvas 画不出抗锯齿圆角，只能靠超采样贴图

## 症状

设计稿的圆角在 Windows 界面上是锯齿状，放大看边缘有明显台阶。

## 根因

Tk 8.6 的 Canvas 多边形走 GDI 绘制且不做抗锯齿，平滑只在 macOS 的实现里存在。

## 判据

截图放大圆角区域看边缘台阶；或对比 Pillow 超采样前后的同名区域像素。

## 避免

需要设计稿级圆角时用 Pillow 4x 超采样加 LANCZOS 缩小成带 alpha 的 PhotoImage 贴 Canvas，并全局持引用、按参数缓存。

## 恢复

退回纯色直角或改位图贴图，不要在 Canvas 上继续调 `smooth`。

## 证据

- 原记录：`rules/坑位.md` L22-25。
