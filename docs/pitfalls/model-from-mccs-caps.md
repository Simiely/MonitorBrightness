---
id: docs.pitfalls.model-from-mccs-caps
title: 显示器型号只能从 MCCS 能力串里取，且必须放后台
summary: 取型号走 `GetCapabilitiesStringLength` 加正则解析，实测约 3 秒每台。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 界面在列显示器时卡住几秒，或者型号显示成设备对象的内存地址。
symptoms:
  - 型号显示成对象地址
cause: 型号不在枚举结果里，只能读能力串后用正则取 `model(...)`；该调用同步耗时约 3 秒。
detect: 对单台显示器计时读取型号，接近 3 秒说明在主线程同步调用。
avoid: 型号统一从 MCCS 能力串解析，并放到后台线程，不要与亮度读取串行。
recover: 把型号读取移出主线程，界面先显示占位再回填。
triggers:
  - "when_writing: 写显示器型号读取时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#137
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 显示器型号只能从 MCCS 能力串里取，且必须放后台

## 症状

界面在列显示器时卡住几秒，或者型号显示成设备对象的内存地址。

## 根因

型号不在枚举结果里，只能读能力串后用正则取 `model(...)`；该调用同步耗时约 3 秒。

## 判据

对单台显示器计时读取型号，接近 3 秒说明在主线程同步调用。

## 避免

型号统一从 MCCS 能力串解析，并放到后台线程，不要与亮度读取串行。

## 恢复

把型号读取移出主线程，界面先显示占位再回填。

## 证据

- 原记录：`rules/坑位.md` L137-139。
