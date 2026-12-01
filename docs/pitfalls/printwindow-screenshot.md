---
id: docs.pitfalls.printwindow-screenshot
title: 截图核验必须用 PrintWindow 抓窗口自身内容
summary: 屏幕抓取读的是合成后的桌面像素，会被别的窗口挡住，抓到别人的界面。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 核验脚本截到的图是别的窗口内容，于是误判成目标界面渲染错误。
symptoms:
  - 截图抓到别的窗口
cause: 屏幕抓取读的是合成后的桌面像素，被遮挡区域的像素属于遮挡者，与被测窗口无关。
detect: 在目标窗口前面盖一个别的窗口再截图，若图片内容跟着变就说明用的是屏幕抓取。
avoid: 统一调用 `PrintWindow(hwnd, hdc, 2)` 让窗口自己渲染到内存 DC，再保存为图片。
recover: 改成 PrintWindow 后重新截图对比，之前基于屏幕截图的结论全部作废重验。
triggers:
  - "when_calling: 调用截图或界面核验逻辑前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#29
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 截图核验必须用 PrintWindow 抓窗口自身内容

## 症状

核验脚本截到的图是别的窗口内容，于是误判成目标界面渲染错误。

## 根因

屏幕抓取读的是合成后的桌面像素，被遮挡区域的像素属于遮挡者，与被测窗口无关。

## 判据

在目标窗口前面盖一个别的窗口再截图，若图片内容跟着变就说明用的是屏幕抓取。

## 避免

统一调用 `PrintWindow(hwnd, hdc, 2)` 让窗口自己渲染到内存 DC，再保存为图片。

## 恢复

改成 PrintWindow 后重新截图对比，之前基于屏幕截图的结论全部作废重验。

## 证据

- 原记录：`rules/坑位.md` L29-30。
