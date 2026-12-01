---
id: docs.pitfalls.one-panel-two-outputs
title: 同一台显示器插两根线会被枚举成两个输出
summary: DP 与 HDMI 同时接入时每个输出建一个 HMONITOR，切源可能切到没驱动的空口。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 列表里出现两个同名显示器，熄 A 点 B 的错位让唤醒打在没接线的输出上。
symptoms:
  - 列表里两个同名显示器
cause: Windows 按输出而非物理面板建 HMONITOR，一根线一个对象，序号与面板不是一一对应。
detect: 对比枚举出的显示器数量与物理面板数量；同型号出现两次即命中。
avoid: 序号用设备名锚点解析而不是下标；系统级熄灭天然没有这个问题，优先走它。
recover: 拔掉多余线缆或按设备名重新绑定目标，重跑一次枚举确认只剩一个对象。
triggers:
  - "when_writing: 解析显示器序号或绑定点亮目标时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#49
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 同一台显示器插两根线会被枚举成两个输出

## 症状

列表里出现两个同名显示器，熄 A 点 B 的错位让唤醒打在没接线的输出上。

## 根因

Windows 按输出而非物理面板建 HMONITOR，一根线一个对象，序号与面板不是一一对应。

## 判据

对比枚举出的显示器数量与物理面板数量；同型号出现两次即命中。

## 避免

序号用设备名锚点解析而不是下标；系统级熄灭天然没有这个问题，优先走它。

## 恢复

拔掉多余线缆或按设备名重新绑定目标，重跑一次枚举确认只剩一个对象。

## 证据

- 原记录：`rules/坑位.md` L49-51。

- 知识点：[[K-0019]]
