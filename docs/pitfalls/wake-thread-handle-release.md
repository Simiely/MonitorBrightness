---
id: docs.pitfalls.wake-thread-handle-release
title: 唤醒线程句柄按基线管理，join 之后统一释放目标
summary: 改成线程自毁加全局 deadline 会让句柄生命周期失控，出现重复关闭或泄漏。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 长时间反复唤醒后出现句柄泄漏，或者偶发在已释放的对象上操作。
symptoms:
  - 反复唤醒后句柄泄漏
cause: 目标句柄的生命周期属于调用方而不是工作线程，线程提前释放就会与其他使用者竞争。
detect: 统计进程句柄数随唤醒次数增长；或断言线程结束后目标仍被显式释放一次。
avoid: 线程 `join(30)` 后统一 `release_targets(targets)`，不要让线程自己销毁目标。
recover: 恢复成 join 加统一释放的顺序，重启程序确认句柄数稳定。
triggers:
  - "when_writing: 写唤醒线程的启动与收尾时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#125
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 唤醒线程句柄按基线管理，join 之后统一释放目标

## 症状

长时间反复唤醒后出现句柄泄漏，或者偶发在已释放的对象上操作。

## 根因

目标句柄的生命周期属于调用方而不是工作线程，线程提前释放就会与其他使用者竞争。

## 判据

统计进程句柄数随唤醒次数增长；或断言线程结束后目标仍被显式释放一次。

## 避免

线程 `join(30)` 后统一 `release_targets(targets)`，不要让线程自己销毁目标。

## 恢复

恢复成 join 加统一释放的顺序，重启程序确认句柄数稳定。

## 证据

- 原记录：`rules/坑位.md` L125-126。
