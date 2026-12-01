---
id: docs.pitfalls.toplevel-must-be-referenced
title: Toplevel 弹层必须被实例持有引用，否则建完即被回收
summary: 只调用 `SettingsSheet(self)` 而不保存返回值，对象被 GC 后窗口连同内容一起消失。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 点了「设置」没有任何反应，界面上看不到弹窗，日志也不报错。
symptoms:
  - 点设置没反应
cause: Toplevel 的存活靠 Python 对象引用；构造后没有变量持有，引用计数归零时对象销毁，Tk 窗口随之消失。
detect: grep 弹层构造调用，确认结果赋给了 `self._xxx`；或断言打开的弹层 `winfo_exists()` 为真。
avoid: 一律写成 `self._sheet = SettingsSheet(self)`，在关闭回调里再把它置 `None`。
recover: 补上成员引用后重新打开弹层；已漏掉引用的那一版只能改代码后重启。
triggers:
  - "when_writing: 写 Toplevel 弹层构造代码时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#9
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# Toplevel 弹层必须被实例持有引用，否则建完即被回收

## 症状

点了「设置」没有任何反应，界面上看不到弹窗，日志也不报错。

## 根因

Toplevel 的存活靠 Python 对象引用；构造后没有变量持有，引用计数归零时对象销毁，Tk 窗口随之消失。

## 判据

grep 弹层构造调用，确认结果赋给了 `self._xxx`；或断言打开的弹层 `winfo_exists()` 为真。

## 避免

一律写成 `self._sheet = SettingsSheet(self)`，在关闭回调里再把它置 `None`。

## 恢复

补上成员引用后重新打开弹层；已漏掉引用的那一版只能改代码后重启。

## 证据

- 原记录：`rules/坑位.md` L9-10。

- 知识点：[[K-0012]]
