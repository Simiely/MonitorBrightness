---
id: docs.pitfalls.ddc-ci-prerequisite
title: DDC/CI 前提是 OSD 里开启且走直连数字口
summary: 显示器 OSD 关了 DDC/CI，或经转接器接入，枚举结果就是空列表。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 程序找不到任何显示器，界面列表为空，也不报错。
symptoms:
  - 枚举不到显示器
cause: DDC/CI 通道需要在显示器 OSD 里显式开启，且 HDMI、DP、DVI 直连才有该通道；经 KVM 或转接后常被裁掉。
detect: 用系统工具或最小 DDC 探针独立枚举一次，仍为空即可判定为环境前提不满足。
avoid: 先确认 OSD 里 DDC/CI 已开启且线缆直连，再排查代码；空列表优先当环境问题。
recover: 开启 OSD 的 DDC/CI，或换直连线缆后重新枚举。
triggers:
  - "before_task: 排查「枚举不到显示器」前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#103
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# DDC/CI 前提是 OSD 里开启且走直连数字口

## 症状

程序找不到任何显示器，界面列表为空，也不报错。

## 根因

DDC/CI 通道需要在显示器 OSD 里显式开启，且 HDMI、DP、DVI 直连才有该通道；经 KVM 或转接后常被裁掉。

## 判据

用系统工具或最小 DDC 探针独立枚举一次，仍为空即可判定为环境前提不满足。

## 避免

先确认 OSD 里 DDC/CI 已开启且线缆直连，再排查代码；空列表优先当环境问题。

## 恢复

开启 OSD 的 DDC/CI，或换直连线缆后重新枚举。

## 证据

- 原记录：`rules/坑位.md` L103。
