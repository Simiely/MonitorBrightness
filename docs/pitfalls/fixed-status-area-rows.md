---
id: docs.pitfalls.fixed-status-area-rows
title: 异步结果会撑大窗口，状态区必须预留固定行数
summary: 启动时不写占位行，结果回来时行数增加，窗口高度会跳、布局整体上移。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: low
silence: silent
scope: project:monitorbrightness
symptom: 程序打开后过一会儿窗口突然变高，或者内容整体跳动一下。
symptoms:
  - 窗口高度突然跳
cause: Tk 按需计算容器高度，异步结果第一次写入时行数增加，窗口按新内容重新布局。
detect: 在结果返回前后各打印一次 `winfo_height()`，数值变化即命中。
avoid: 启动时就写入占位行占满固定行数，结果只替换文本不改变行数。
recover: 补上占位行并固定行数，重启后确认窗口高度不随结果变化。
triggers:
  - "when_writing: 写异步结果回填的状态区时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#79
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 异步结果会撑大窗口，状态区必须预留固定行数

## 症状

程序打开后过一会儿窗口突然变高，或者内容整体跳动一下。

## 根因

Tk 按需计算容器高度，异步结果第一次写入时行数增加，窗口按新内容重新布局。

## 判据

在结果返回前后各打印一次 `winfo_height()`，数值变化即命中。

## 避免

启动时就写入占位行占满固定行数，结果只替换文本不改变行数。

## 恢复

补上占位行并固定行数，重启后确认窗口高度不随结果变化。

## 证据

- 原记录：`rules/坑位.md` L79。
