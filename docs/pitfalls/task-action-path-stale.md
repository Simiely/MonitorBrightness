---
id: docs.pitfalls.task-action-path-stale
title: 任务 action 里的程序路径会随构建目录过期
summary: 每版构建目录都在变，只靠用户点应用重建必然滞后，任务会一直指向旧 exe。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 升级到新版本后任务照旧执行旧目录的 exe，新功能完全没有生效。
symptoms:
  - 任务还在跑旧路径
cause: 任务的 Exec 路径在注册时固化，构建目录名（如 `dist_vXXX`）每版不同，旧路径不会自动跟随。
detect: 读任务 XML 里的 Exec 路径，与当前程序路径比对，不一致即命中。
avoid: 启动时读本地任务 XML 比对程序路径、参数、全部触发点与 `StartWhenAvailable`，不一致就静默重建。
recover: 手动触发一次重建，或改掉任务 action 的路径后回读确认。
triggers:
  - "after_change: 换构建目录或发新版后"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#105-107
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 任务 action 里的程序路径会随构建目录过期

## 症状

升级到新版本后任务照旧执行旧目录的 exe，新功能完全没有生效。

## 根因

任务的 Exec 路径在注册时固化，构建目录名（如 `dist_vXXX`）每版不同，旧路径不会自动跟随。

## 判据

读任务 XML 里的 Exec 路径，与当前程序路径比对，不一致即命中。

## 避免

启动时读本地任务 XML 比对程序路径、参数、全部触发点与 `StartWhenAvailable`，不一致就静默重建。

## 恢复

手动触发一次重建，或改掉任务 action 的路径后回读确认。

## 证据

- 原记录：`rules/坑位.md` L105-107。
