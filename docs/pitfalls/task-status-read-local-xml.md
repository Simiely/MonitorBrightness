---
id: docs.pitfalls.task-status-read-local-xml
title: 查任务计划状态优先读本地任务 XML，不要为此启动 PowerShell
summary: "`C:\\Windows\\System32\\Tasks\\<任务名>` 里有 Enabled 与 StartWhenAvailable，毫秒级就能读到。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 打开设置页要等两三秒才出状态，而实际只需要读一个开关。
symptoms:
  - 设置页出结果很慢
cause: 为读状态启动一次 PowerShell 冷启动约 2.7 秒，而同样的信息在本地任务 XML 里直接可取。
detect: 给状态读取路径计时，耗时接近 3 秒说明走的是 PowerShell。
avoid: 状态优先解析任务 XML（UTF-16 LE），PowerShell 只留作兜底。
recover: 改成本地 XML 解析后复核状态行与 `schtasks` 输出一致。
triggers:
  - "when_writing: 写任务计划状态读取时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#76
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 查任务计划状态优先读本地任务 XML，不要为此启动 PowerShell

## 症状

打开设置页要等两三秒才出状态，而实际只需要读一个开关。

## 根因

为读状态启动一次 PowerShell 冷启动约 2.7 秒，而同样的信息在本地任务 XML 里直接可取。

## 判据

给状态读取路径计时，耗时接近 3 秒说明走的是 PowerShell。

## 避免

状态优先解析任务 XML（UTF-16 LE），PowerShell 只留作兜底。

## 恢复

改成本地 XML 解析后复核状态行与 `schtasks` 输出一致。

## 证据

- 原记录：`rules/坑位.md` L76-78。
