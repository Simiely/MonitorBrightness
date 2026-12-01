---
id: docs.pitfalls.destructive-device-test
title: 对真实面板做不可逆写入，失败后没有软件侧退路
summary: 用真机验证熄灭/点亮，可能把面板写到软件无法恢复。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: critical
silence: silent
scope: project:monitorbrightness
symptom: 执行验证命令后屏幕黑掉，切源、重连都无效，只能按物理电源键。
symptoms:
  - 屏幕黑了救不回来
  - 调亮度把屏调黑
cause: DDC/CI 写入直接落到显示器固件；部分面板对未声明值没有保护，写坏后不再响应恢复命令。
detect: 在打桩层断言 `screen_off_system` / `_write_vcp` 的调用序列；真机不跑破坏性用例。
avoid: 破坏性验证只在 monkeypatch 层做；真机只跑可逆的亮度读写，且先问用户。
recover: 1. 断电重连；2. 换输入源再切回；3. 仍无效时按物理电源键。
triggers:
  - "before_task: 准备验证熄灭/点亮或写 VCP 前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#37
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 对真实面板做不可逆写入，失败后没有软件侧退路

## 症状

执行「熄灭屏幕」验证后，面板黑掉；所有软件恢复手段（切信号源、重放亮度、重新枚举）都无效，只能按物理电源键。

## 根因

DDC/CI 的 `SetVCPFeature` 直接作用于显示器固件。部分面板对能力串未声明的值没有保护，写入后进入不可恢复状态，之后的恢复命令也不会被响应。

## 判据

打桩层：`monkeypatch` 掉 `screen_off_system` / `_write_vcp`，断言调用序列；真机上只允许可逆的亮度读写。

## 避免

- 破坏性验证只在打桩层做；
- 真机测试交给用户，或先问一句；
- 点亮/熄灭走已验证的多级 DDC 顺序，不临时改。

## 恢复

1. 断电重连；
2. 换输入源再切回；
3. 仍无效时按物理电源键。

## 证据

- 事故：v1.7.0 写 `0xD6=2` 验证唤醒，面板黑掉，只能物理断电。
- 原记录：`rules/坑位.md` L37-41。

- 知识点：[[K-0005]]
