---
id: docs.pitfalls.windowed-callback-silent
title: --windowed 下回调异常完全静默，用户只看到点了没反应
summary: 无控制台，Tk 回调抛异常不会显示任何错误。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 点按钮没反应，日志里也没有记录。
symptoms:
  - 点了保存没反应
cause: 打包为 windowed 后没有 stderr，Tk 默认异常处理不可见。
detect: 装 report_callback_exception，把异常写 error.log 和状态栏。
avoid: 所有用户可触发回调包异常兜底。
recover: 查 error.log，修复属性名或解包错误。
triggers:
  - "when_writing: 写 Tk 回调或按钮命令时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#105
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# --windowed 下回调异常完全静默，用户只看到点了没反应

## 症状

点击按钮后界面没有任何变化，也没有错误弹窗或日志。

## 根因

打包为 `--windowed` 后进程没有控制台，Tk 回调抛出的异常默认不显示。

## 判据

人为在回调里抛一个异常，看是否落到 `error.log` 或状态栏。

## 避免

- 根窗口安装 `report_callback_exception`；
- 所有用户可触发的回调包异常兜底。

## 恢复

查 `error.log`，修复属性名拼错或解包错误。

## 证据

- 原记录：`rules/坑位.md` L105-108。
- 知识点：`[[K-0003]]`。
