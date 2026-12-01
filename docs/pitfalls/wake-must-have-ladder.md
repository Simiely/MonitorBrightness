---
id: docs.pitfalls.wake-must-have-ladder
title: 点亮必须有完整多级阶梯，不能只靠切信号源一招
summary: 只写死 `0x60` 切到 DVI-2 这类固定口，换台电脑就退化成「有时点不亮」。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 同一台机器上唤醒时灵时不灵，换电脑后经常点不亮，只能手动动鼠标。
symptoms:
  - 有时点不亮
cause: 唤醒依赖 GPU 与面板的链路重训练，单一手段在链路未就绪时无效；写死的固定输入口在现代显示器上往往不存在。
detect: 逐级打开唤醒步骤并记录每级结果，看失败是否总停在某一级；再 grep 有没有写死的口编号。
avoid: 按已验证基线顺序唤醒，即 `0xD6=1` → 写回亮度 → 系统输入注入（1px `mouse_event` 加 `SC_MONITORPOWER 2→-1`）→ 按能力串选口切源，且保留可关闭的入口。
recover: 先按阶梯手工补齐缺失的那一级唤回屏幕，再把这一级固化成唯一入口，不要临时加分支。
triggers:
  - "when_writing: 调整唤醒或点亮序列时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#44
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 点亮必须有完整多级阶梯，不能只靠切信号源一招

## 症状

同一台机器上唤醒时灵时不灵，换电脑后经常点不亮，只能手动动鼠标。

## 根因

唤醒依赖 GPU 与面板的链路重训练，单一手段在链路未就绪时无效；写死的固定输入口在现代显示器上往往不存在。

## 判据

逐级打开唤醒步骤并记录每级结果，看失败是否总停在某一级；再 grep 有没有写死的口编号。

## 避免

按已验证基线顺序唤醒，即 `0xD6=1` → 写回亮度 → 系统输入注入（1px `mouse_event` 加 `SC_MONITORPOWER 2→-1`）→ 按能力串选口切源，且保留可关闭的入口。

## 恢复

先按阶梯手工补齐缺失的那一级唤回屏幕，再把这一级固化成唯一入口，不要临时加分支。

## 证据

- 原记录：`rules/坑位.md` L44-48。

- 知识点：[[K-0014]]
