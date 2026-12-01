---
id: docs.pitfalls.windowed-stdout-none
title: --windowed 打包后 stdout/stderr 可能是 None
summary: print 或 stderr.write 在无控制台时直接抛异常。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: crash
scope: project:monitorbrightness
symptom: 源码态正常，打包后某些分支崩溃且没有输出。
symptoms:
  - 打包后 print 报错
cause: windowed 进程没有标准流，sys.stdout 为 None。
detect: 在打包产物里跑一次输出路径，确认不抛异常。
avoid: 输出统一走 _out() / _err() 包装，判空。
recover: 替换所有直接的 print / sys.stderr.write。
triggers:
  - "when_writing: 在 CLI 或异常处理里输出文本时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#124
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# --windowed 打包后 stdout/stderr 可能是 None

## 症状

同一段代码源码态正常，打包成 exe 后在某条分支崩溃，且没有任何输出。

## 根因

`--windowed` 进程没有控制台，`sys.stdout` / `sys.stderr` 为 `None`，直接调用会抛异常。

## 判据

在打包产物里执行一次输出路径，观察是否抛 `AttributeError`。

## 避免

- CLI 输出统一走 `_out()` / `_err()`；
- 包装内部先判空。

## 恢复

替换所有直接的 `print` / `sys.stderr.write`。

## 证据

- 原记录：`rules/坑位.md` L124-125。
- 知识点：`[[K-0003]]`。
