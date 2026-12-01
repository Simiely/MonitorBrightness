---
id: docs.pitfalls.frozen-exe-missing-tkinter
title: 打包必须用带 tkinter 的完整 Python，否则 exe 启动即报找不到模块
summary: 用不含 tkinter 的解释器打包，产物启动就 ModuleNotFoundError。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: error
scope: project:monitorbrightness
symptom: 双击 exe 立刻报找不到 tkinter，窗口根本没有出现。
symptoms:
  - exe 报没有 tkinter
cause: 打包环境的解释器本身缺 tkinter（如托管版精简安装），PyInstaller 只能打包它自己看得到的东西。
detect: 打包前在该解释器里执行 `import tkinter`；打包后检查 warn 文件是否列了 tkinter missing。
avoid: 固定用含 tkinter 的完整版解释器打包，并在构建脚本里先做一次 `import tkinter` 自检。
recover: 换解释器重新打包，用新的输出目录生成产物后手工启动验证。
triggers:
  - "before_task: 准备选定打包解释器前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#96
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 打包必须用带 tkinter 的完整 Python，否则 exe 启动即报找不到模块

## 症状

双击 exe 立刻报找不到 tkinter，窗口根本没有出现。

## 根因

打包环境的解释器本身缺 tkinter（如托管版精简安装），PyInstaller 只能打包它自己看得到的东西。

## 判据

打包前在该解释器里执行 `import tkinter`；打包后检查 warn 文件是否列了 tkinter missing。

## 避免

固定用含 tkinter 的完整版解释器打包，并在构建脚本里先做一次 `import tkinter` 自检。

## 恢复

换解释器重新打包，用新的输出目录生成产物后手工启动验证。

## 证据

- 原记录：`rules/坑位.md` L96-98。
