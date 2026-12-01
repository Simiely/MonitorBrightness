---
id: docs.pitfalls.ps-script-newline-join
title: 拼 PowerShell 脚本只能用换行，分号拼接会产生语法错误
summary: "`if (...) {...}; else {...}` 这类分号拼接会让整段解析失败，退出码非 0。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: error
scope: project:monitorbrightness
symptom: 任务计划状态读取失败，日志里报「无法将 else 项识别为 cmdlet」。
symptoms:
  - 任务计划状态读取失败
cause: PowerShell 的分号不是换行的等价物，`};` 与 `{;` 这样的片段破坏语句结构，整段脚本无法解析。
detect: 把最终脚本文本打印出来，检查是否存在 `}; else`、`{;` 片段；或直接跑一次看退出码。
avoid: 统一走 `_ps_script(lines)` 逐行拼接并用换行分隔，不用 `'; '.join` 拼脚本。
recover: 改成换行拼接后重跑；已注册的任务用新脚本重新提交一次。
triggers:
  - "when_writing: 拼接 PowerShell 命令或脚本时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#67
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 拼 PowerShell 脚本只能用换行，分号拼接会产生语法错误

## 症状

任务计划状态读取失败，日志里报「无法将 else 项识别为 cmdlet」。

## 根因

PowerShell 的分号不是换行的等价物，`};` 与 `{;` 这样的片段破坏语句结构，整段脚本无法解析。

## 判据

把最终脚本文本打印出来，检查是否存在 `}; else`、`{;` 片段；或直接跑一次看退出码。

## 避免

统一走 `_ps_script(lines)` 逐行拼接并用换行分隔，不用 `'; '.join` 拼脚本。

## 恢复

改成换行拼接后重跑；已注册的任务用新脚本重新提交一次。

## 证据

- 原记录：`rules/坑位.md` L67-69。
