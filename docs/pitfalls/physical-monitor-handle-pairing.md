---
id: docs.pitfalls.physical-monitor-handle-pairing
title: 取到的物理显示器句柄必须配对释放
summary: 只取不还会耗尽句柄，表现为越用越不灵。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 反复操作后枚举或读写开始失败，重启程序才恢复。
symptoms:
  - 用久了枚举不到显示器
cause: GetPhysicalMonitorsFromHMONITOR 返回的句柄由调用方拥有，不释放会泄漏。
detect: 每个 enumerate_targets() 分支都必须有配对的 release_targets()。
avoid: 用封装或 with 保证配对释放；走查所有分支。
recover: 重启进程释放句柄，补上缺失的释放逻辑。
triggers:
  - "when_writing: 调用 enumerate_targets 或取物理句柄时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#58
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 取到的物理显示器句柄必须配对释放

## 症状

程序运行久了，枚举开始返回空或读写失败，重启后恢复。

## 根因

`GetPhysicalMonitorsFromHMONITOR` 返回的句柄由调用方拥有，不调用 `DestroyPhysicalMonitor` 就会持续泄漏。

## 判据

搜索所有 `enumerate_targets()` 调用点，每个分支是否都有配对的 `release_targets()`。

## 避免

- 取用与释放放在同一个函数或 with 块里；
- 走查 `resolve_monitors`、`selection_payload` 等分支。

## 恢复

重启进程释放句柄，补上缺失的释放。

## 证据

- 原记录：`rules/坑位.md` L58-61。
- 知识点：`[[K-0005]]`。
