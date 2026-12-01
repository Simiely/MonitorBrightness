---
id: docs.pitfalls.pillow-import-guard
title: Pillow 必须守卫 import，CLI 不能因缺依赖而挂
summary: Pillow 只服务 GUI 的圆角贴图，缺它时命令行仍必须可用。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: error
scope: project:monitorbrightness
symptom: 没装 Pillow 时连命令行调亮度都起不来，直接报找不到模块。
symptoms:
  - 没装 Pillow 就跑不起来
cause: 模块顶层 import Pillow 会把可选依赖变成硬依赖，导入链一断整个程序都无法启动。
detect: 在无 Pillow 的环境里跑一次 CLI 命令，启动即报错即命中。
avoid: 把 Pillow 导入放进 try 块或延后到 GUI 初始化，缺依赖时 CLI 正常运行、GUI 明确报错退出。
recover: 补上守卫后验证两条路径都可用，并让 README 的依赖表与代码一致。
triggers:
  - "when_writing: 引入 GUI 专用依赖时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#131
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# Pillow 必须守卫 import，CLI 不能因缺依赖而挂

## 症状

没装 Pillow 时连命令行调亮度都起不来，直接报找不到模块。

## 根因

模块顶层 import Pillow 会把可选依赖变成硬依赖，导入链一断整个程序都无法启动。

## 判据

在无 Pillow 的环境里跑一次 CLI 命令，启动即报错即命中。

## 避免

把 Pillow 导入放进 try 块或延后到 GUI 初始化，缺依赖时 CLI 正常运行、GUI 明确报错退出。

## 恢复

补上守卫后验证两条路径都可用，并让 README 的依赖表与代码一致。

## 证据

- 原记录：`rules/坑位.md` L131-132。

- 知识点：[[K-0022]]
