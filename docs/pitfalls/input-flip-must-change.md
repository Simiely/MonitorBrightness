---
id: docs.pitfalls.input-flip-must-change
title: 0x60 翻转必须保证写入值真的变了，否则不构成边沿
summary: 当前源已经是 17 时再写 17 不产生切换，显示器不会重新握手。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 日志显示切源成功，屏幕却没有任何变化，唤醒失败但没有任何报错。
symptoms:
  - 切源没变化
cause: 输入源切换依赖值变化产生的边沿，写入相同值会被面板当作空操作忽略。
detect: 写前读取当前源并与候选值比较，相等即说明没有边沿；写后必须回读校验。
avoid: 从能力串里另选一个不同的声明值再写，写回后回读校验，失败按回退处理。
recover: 换另一个声明值重试一次；仍失败就走完整阶梯唤醒。
triggers:
  - "when_writing: 写 0x60 输入源翻转逻辑时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#121
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 0x60 翻转必须保证写入值真的变了，否则不构成边沿

## 症状

日志显示切源成功，屏幕却没有任何变化，唤醒失败但没有任何报错。

## 根因

输入源切换依赖值变化产生的边沿，写入相同值会被面板当作空操作忽略。

## 判据

写前读取当前源并与候选值比较，相等即说明没有边沿；写后必须回读校验。

## 避免

从能力串里另选一个不同的声明值再写，写回后回读校验，失败按回退处理。

## 恢复

换另一个声明值重试一次；仍失败就走完整阶梯唤醒。

## 证据

- 原记录：`rules/坑位.md` L121-122。

- 知识点：[[K-0020]]
