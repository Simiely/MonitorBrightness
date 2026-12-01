---
id: docs.pitfalls.no-dpi-awareness
title: 不要声明 DPI 感知，限高沿用基线算法
summary: v1.9.4 已撤销 DPI 感知声明，用户确认现有显示可接受。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: low
silence: silent
scope: project:monitorbrightness
symptom: 加了 DPI 感知后界面被放大或缩得过小，滚动区高度也算错。
symptoms:
  - 界面整体缩放异常
cause: 声明 DPI 感知会改变 Tk 的坐标换算基准，所有按像素写死的尺寸与限高都跟着失真。
detect: 检查是否有 SetProcessDpiAwareness 调用；对比撤销前后的窗口尺寸与滚动区高度。
avoid: 不要声明 DPI 感知；`ScrollArea` 限高沿用 `winfo_screenheight() - 180`，不要改用 `rcWork`。
recover: 移除 DPI 声明与相关适配，恢复基线限高后重启对比。
triggers:
  - "when_writing: 初始化 GUI 主窗口时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#133
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 不要声明 DPI 感知，限高沿用基线算法

## 症状

加了 DPI 感知后界面被放大或缩得过小，滚动区高度也算错。

## 根因

声明 DPI 感知会改变 Tk 的坐标换算基准，所有按像素写死的尺寸与限高都跟着失真。

## 判据

检查是否有 SetProcessDpiAwareness 调用；对比撤销前后的窗口尺寸与滚动区高度。

## 避免

不要声明 DPI 感知；`ScrollArea` 限高沿用 `winfo_screenheight() - 180`，不要改用 `rcWork`。

## 恢复

移除 DPI 声明与相关适配，恢复基线限高后重启对比。

## 证据

- 原记录：`rules/坑位.md` L133-134。
