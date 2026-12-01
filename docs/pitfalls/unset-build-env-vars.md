---
id: docs.pitfalls.unset-build-env-vars
title: 打包时 TCL/TK 环境变量必须真 unset，空字符串会被判成 missing
summary: "`TCL_LIBRARY=` 这样的空值让 PyInstaller 认不出 tkinter，产出缺 tkinter 的废 exe。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 打出来的 exe 启动即报找不到 tkinter，而源码态运行完全正常。
symptoms:
  - exe 起来就报找不到 tkinter
cause: PyInstaller 以变量是否存在判断 tkinter 是否可用，空字符串仍算已设置但路径无效，于是跳过打包 tkinter 数据。
detect: 打包前打印 `os.environ.get('TCL_LIBRARY')`，应为 None 而不是空串；打包后看 warn 文件里有无 tkinter missing。
avoid: 用 `env -u TCL_LIBRARY -u TK_LIBRARY` 启动打包；若 shell 的 `env -u` 失效（别名的 py 会静默退出），就在 Python 进程内 `os.environ.pop(...)` 后调 `PyInstaller.__main__.run(...)`。
recover: 在干净环境里重新打包并手工启动产物，不要复用已生成的 dist。
triggers:
  - "before_task: 准备跑 PyInstaller 打包前"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#15
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 打包时 TCL/TK 环境变量必须真 unset，空字符串会被判成 missing

## 症状

打出来的 exe 启动即报找不到 tkinter，而源码态运行完全正常。

## 根因

PyInstaller 以变量是否存在判断 tkinter 是否可用，空字符串仍算已设置但路径无效，于是跳过打包 tkinter 数据。

## 判据

打包前打印 `os.environ.get('TCL_LIBRARY')`，应为 None 而不是空串；打包后看 warn 文件里有无 tkinter missing。

## 避免

用 `env -u TCL_LIBRARY -u TK_LIBRARY` 启动打包；若 shell 的 `env -u` 失效（别名的 py 会静默退出），就在 Python 进程内 `os.environ.pop(...)` 后调 `PyInstaller.__main__.run(...)`。

## 恢复

在干净环境里重新打包并手工启动产物，不要复用已生成的 dist。

## 证据

- 原记录：`rules/坑位.md` L15-19。

- 知识点：[[K-0021]]
