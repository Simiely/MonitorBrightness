---
id: docs.pitfalls.tk-widget-w-attribute
title: tkinter 控件的 _w 是控件路径，覆盖它会破坏子控件命名
summary: 把 `self._w` 当自定义字段存宽度，再建子控件就抛 TypeError，因为 `_w` 是 Tk 内部拼路径用的字段。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: error
scope: project:monitorbrightness
symptom: 新建子控件时抛 TypeError（unsupported operand type(s) for +），整个界面起不来。
symptoms:
  - 改了 _w 之后一建控件就崩
cause: "`Misc._w` 是 Tk 用来拼子控件路径的字段；覆盖成数字宽度后，拼控件名时出现 int 与 str 相加。"
detect: 对控件执行 `hasattr(w, '_w')` 并看类型；再 grep 代码里是否有 `self._w =` 的赋值。
avoid: 自定义字段统一加业务前缀（如 `_width`、`_card_w`），不要复用下划线开头的 Tk 内部名。
recover: 删掉该赋值并把宽度存到 `_width`，重建控件树后重启界面。
triggers:
  - "when_writing: 写 tkinter 控件子类或给控件挂自定义字段时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#7
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# tkinter 控件的 _w 是控件路径，覆盖它会破坏子控件命名

## 症状

新建子控件时抛 TypeError（unsupported operand type(s) for +），整个界面起不来。

## 根因

`Misc._w` 是 Tk 用来拼子控件路径的字段；覆盖成数字宽度后，拼控件名时出现 int 与 str 相加。

## 判据

对控件执行 `hasattr(w, '_w')` 并看类型；再 grep 代码里是否有 `self._w =` 的赋值。

## 避免

自定义字段统一加业务前缀（如 `_width`、`_card_w`），不要复用下划线开头的 Tk 内部名。

## 恢复

删掉该赋值并把宽度存到 `_width`，重建控件树后重启界面。

## 证据

- 原记录：`rules/坑位.md` L7-8。

- 知识点：[[K-0025]]
