---
id: docs.pitfalls.vcp-readback-lies
title: VCP 回读不能当作点亮成功的判据
summary: 写待机后回读仍是旧值，程序说成功、屏幕黑着。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 状态显示已点亮或已熄灭，实际面板状态相反。
symptoms:
  - 程序说成功屏幕黑着
cause: 回读来自面板缓存或未更新的寄存器，不反映实际背光状态。
detect: 同时对照「检测亮灭」或人眼，不能只看回读。
avoid: 回读只作为证据行；成功判据用可观察效果。
recover: 用系统级检测或输入事件判断真实亮灭。
triggers:
  - "when_calling: 读 GetVCPFeature 后判断结果时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#74
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# VCP 回读不能当作点亮成功的判据

## 症状

界面显示“已点亮”，屏幕却是黑的；或显示“已熄灭”，背光还亮着。

## 根因

`0xD6` 等寄存器可能返回缓存值，写入成功后回读仍是旧值，不能证明实际状态。

## 判据

对照「检测亮灭」或人眼；只有回读、没有第二条证据时不能判成功。

## 避免

- 回读降级为依据行；
- 成功判据用可观察效果（输入事件、亮灭检测）。

## 恢复

用系统级检测或输入事件重新判断真实亮灭。

## 证据

- 原记录：`rules/坑位.md` L74-77。
- 知识点：`[[K-0005]]`。
