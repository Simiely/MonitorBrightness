---
id: docs.pitfalls.capability-token-hex
title: 能力串里的输入口编号是十六进制且不带 0x 前缀
summary: 把 `60(11 12 0F)` 按十进制解析会得到不存在的口，切过去画面直接黑。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 程序切到一个不存在的信号源，屏幕无信号进省电，用户以为程序把显示器弄坏了。
symptoms:
  - 切到不存在的输入口
cause: MCCS 能力串用不带前缀的十六进制书写输入口编号，十进制解析会把 11、12、0F 读成 11、12、0 三个口。
detect: 对同一台显示器打印解析结果与设备名，再与 OSD 里的输入口列表逐一对照。
avoid: 解析一律用 `int(tok, 16)`，例如 `_caps_inputs()`；写死口编号的地方全部改走能力串。
recover: 切回原来的输入口，修正解析后重跑一次枚举对照。
triggers:
  - "when_writing: 解析 MCCS 能力串或选择输入源时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#41
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 能力串里的输入口编号是十六进制且不带 0x 前缀

## 症状

程序切到一个不存在的信号源，屏幕无信号进省电，用户以为程序把显示器弄坏了。

## 根因

MCCS 能力串用不带前缀的十六进制书写输入口编号，十进制解析会把 11、12、0F 读成 11、12、0 三个口。

## 判据

对同一台显示器打印解析结果与设备名，再与 OSD 里的输入口列表逐一对照。

## 避免

解析一律用 `int(tok, 16)`，例如 `_caps_inputs()`；写死口编号的地方全部改走能力串。

## 恢复

切回原来的输入口，修正解析后重跑一次枚举对照。

## 证据

- 原记录：`rules/坑位.md` L41-43。
