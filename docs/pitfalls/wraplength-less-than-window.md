---
id: docs.pitfalls.wraplength-less-than-window
title: 文本控件 wraplength 必须小于窗口可用宽度
summary: "`wraplength` 设成 560 而窗口只有 504，文字顶到右边界被切掉。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: low
silence: silent
scope: project:monitorbrightness
symptom: 依据行右侧被切掉几个字，用户以为输出被截断了。
symptoms:
  - 文字右边被切
cause: "`wraplength` 是换行阈值而不是容器宽度，超过可用宽度时文字仍按该宽度排版，超出部分被裁掉。"
detect: 对比 `winfo_width()` 与控件的 `wraplength`，后者大于等于前者即命中。
avoid: "`wraplength` 留出内边距余量（如 450），或按 `winfo_width()` 动态设置。"
recover: 把 `wraplength` 改小后重启界面，并让已有文本重新排一次版。
triggers:
  - "when_writing: 给 Label 或 Text 设 wraplength 时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#62
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 文本控件 wraplength 必须小于窗口可用宽度

## 症状

依据行右侧被切掉几个字，用户以为输出被截断了。

## 根因

`wraplength` 是换行阈值而不是容器宽度，超过可用宽度时文字仍按该宽度排版，超出部分被裁掉。

## 判据

对比 `winfo_width()` 与控件的 `wraplength`，后者大于等于前者即命中。

## 避免

`wraplength` 留出内边距余量（如 450），或按 `winfo_width()` 动态设置。

## 恢复

把 `wraplength` 改小后重启界面，并让已有文本重新排一次版。

## 证据

- 原记录：`rules/坑位.md` L62-63。
