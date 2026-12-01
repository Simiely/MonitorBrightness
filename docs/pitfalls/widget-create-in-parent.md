---
id: docs.pitfalls.widget-create-in-parent
title: 控件必须在目标父容器内创建，pack 只认自己的 master
summary: 先建在卡片上再 `row.pack(...)`，控件会留在卡片别处，而不是你以为的那一行。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 布局里那个开关跑到卡片角落或另一行，和代码里写的层级对不上。
symptoms:
  - 开关跑到别的位置
cause: Tk 的几何归属在创建时由 master 决定，之后的 `pack()` 只作用于原 master，不会迁移父容器。
detect: 断言 `widget.master is expected_parent`，或比对 `winfo_parent()` 与预期的行容器。
avoid: 统一用工厂函数传父容器，例如 `row(..., builder=...)`，让控件在目标父容器内创建。
recover: 把构造调用改成传入目标父容器，销毁旧控件后重排一次。
triggers:
  - "when_writing: 写布局工厂或给 self 挂控件时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#13
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 控件必须在目标父容器内创建，pack 只认自己的 master

## 症状

布局里那个开关跑到卡片角落或另一行，和代码里写的层级对不上。

## 根因

Tk 的几何归属在创建时由 master 决定，之后的 `pack()` 只作用于原 master，不会迁移父容器。

## 判据

断言 `widget.master is expected_parent`，或比对 `winfo_parent()` 与预期的行容器。

## 避免

统一用工厂函数传父容器，例如 `row(..., builder=...)`，让控件在目标父容器内创建。

## 恢复

把构造调用改成传入目标父容器，销毁旧控件后重排一次。

## 证据

- 原记录：`rules/坑位.md` L13-14。
