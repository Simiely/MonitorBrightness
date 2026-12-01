---
id: docs.pitfalls.task-xml-utf16le
title: 任务计划 XML 是 UTF-16 LE，ASCII 模式 grep 永远匹配不到
summary: 按 ASCII 读会看到字符间夹杂空字节，所有文本匹配都失效。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 任务明明存在，脚本却报找不到任务名或读不出 Enabled。
symptoms:
  - 任务 XML 读不出来
cause: "`C:\\Windows\\System32\\Tasks\\<任务名>` 以 UTF-16 LE 存储，ASCII 模式把每个字符后的 0x00 当成普通字节。"
detect: 读前 16 字节，若呈现「字符加 0x00」交替即为 UTF-16 LE。
avoid: 显式指定 `encoding='utf-16-le'` 解码；该目录列表被权限挡，但按文件名直接访问可以。
recover: 改编码后重新读取，并把解析结果与 `schtasks` 输出对照。
triggers:
  - "when_writing: 读取任务计划 XML 时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#89
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 任务计划 XML 是 UTF-16 LE，ASCII 模式 grep 永远匹配不到

## 症状

任务明明存在，脚本却报找不到任务名或读不出 Enabled。

## 根因

`C:\Windows\System32\Tasks\<任务名>` 以 UTF-16 LE 存储，ASCII 模式把每个字符后的 0x00 当成普通字节。

## 判据

读前 16 字节，若呈现「字符加 0x00」交替即为 UTF-16 LE。

## 避免

显式指定 `encoding='utf-16-le'` 解码；该目录列表被权限挡，但按文件名直接访问可以。

## 恢复

改编码后重新读取，并把解析结果与 `schtasks` 输出对照。

## 证据

- 原记录：`rules/坑位.md` L89-90。
