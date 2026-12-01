---
id: docs.pitfalls.task-program-path-source-mode
title: 计划任务的程序路径在源码态必须带上脚本路径
summary: "`sys.executable` 是 python.exe 而不是目标脚本，直接写进去任务会跑错程序。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 注册出来的任务一执行就弹出 Python 用法错误，或者什么都没发生。
symptoms:
  - 任务执行弹 Python 用法
cause: 打包态可执行文件就是程序本身；源码态可执行文件是解释器，必须再把脚本路径作为第一个参数。
detect: 读任务 XML 的 Exec 与 Arguments，源码态应出现脚本路径，缺失即命中。
avoid: 统一走 `task_target()`，打包态用自身 exe，源码态带上脚本路径参数。
recover: 用 `task_target()` 重注册任务，手工触发一次确认能正常执行。
triggers:
  - "when_writing: 生成计划任务目标路径时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#135
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 计划任务的程序路径在源码态必须带上脚本路径

## 症状

注册出来的任务一执行就弹出 Python 用法错误，或者什么都没发生。

## 根因

打包态可执行文件就是程序本身；源码态可执行文件是解释器，必须再把脚本路径作为第一个参数。

## 判据

读任务 XML 的 Exec 与 Arguments，源码态应出现脚本路径，缺失即命中。

## 避免

统一走 `task_target()`，打包态用自身 exe，源码态带上脚本路径参数。

## 恢复

用 `task_target()` 重注册任务，手工触发一次确认能正常执行。

## 证据

- 原记录：`rules/坑位.md` L135-136。
