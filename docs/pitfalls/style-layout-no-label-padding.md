---
id: docs.pitfalls.style-layout-no-label-padding
title: style.layout 里给 Checkbutton.label 传 padding 会抛 TclError
summary: 报 Invalid -children value，整个主题布局直接失效。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: low
silence: error
scope: project:monitorbrightness
symptom: 启动即抛 TclError，界面不出来，提示 Invalid -children value。
symptoms:
  - 启动抛 TclError
cause: layout 描述只接受元素名序列，`padding` 不是合法的子元素声明，Tcl 侧解析时直接报错。
detect: 搜索 `style.layout(` 调用里是否出现 `padding` 键；或启动一次看是否抛 TclError。
avoid: 间距改用 `-indicatormargin` 按左上右下四值传，不要往 layout 里塞 padding。
recover: 把 padding 从 layout 移出，删除后重启确认主题正常。
triggers:
  - "when_writing: 自定义 ttk 元素布局时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#149
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# style.layout 里给 Checkbutton.label 传 padding 会抛 TclError

## 症状

启动即抛 TclError，界面不出来，提示 Invalid -children value。

## 根因

layout 描述只接受元素名序列，`padding` 不是合法的子元素声明，Tcl 侧解析时直接报错。

## 判据

搜索 `style.layout(` 调用里是否出现 `padding` 键；或启动一次看是否抛 TclError。

## 避免

间距改用 `-indicatormargin` 按左上右下四值传，不要往 layout 里塞 padding。

## 恢复

把 padding 从 layout 移出，删除后重启确认主题正常。

## 证据

- 原记录：`rules/坑位.md` L149-150。
