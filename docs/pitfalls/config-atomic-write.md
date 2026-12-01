---
id: docs.pitfalls.config-atomic-write
title: 配置文件必须原子写，读失败不能静默回默认值
summary: 写一半被读到会得到损坏 JSON，静默回默认值又会让用户设置悄悄消失。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 某次启动后所有设置变回默认，用户的档位与开关全都丢了。
symptoms:
  - 设置全变回默认
cause: 原地覆盖写在中途被其他进程读到就是半个文件；读失败直接回默认且不提示，坏文件里的设置就没人救。
detect: 在写入过程中并发读一次，出现解析失败即命中；也可检查是否有 `config.json.bad-*.json` 却没提示。
avoid: 同目录 `mkstemp` 加 `os.replace` 原子替换；读失败留 `config.json.bad-*.json` 副本并提示用户。
recover: 从 `.bad` 副本或历史备份恢复设置，删除损坏文件后重写。
triggers:
  - "when_writing: 写配置文件读写逻辑时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#111
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 配置文件必须原子写，读失败不能静默回默认值

## 症状

某次启动后所有设置变回默认，用户的档位与开关全都丢了。

## 根因

原地覆盖写在中途被其他进程读到就是半个文件；读失败直接回默认且不提示，坏文件里的设置就没人救。

## 判据

在写入过程中并发读一次，出现解析失败即命中；也可检查是否有 `config.json.bad-*.json` 却没提示。

## 避免

同目录 `mkstemp` 加 `os.replace` 原子替换；读失败留 `config.json.bad-*.json` 副本并提示用户。

## 恢复

从 `.bad` 副本或历史备份恢复设置，删除损坏文件后重写。

## 证据

- 原记录：`rules/坑位.md` L111-113。

- 知识点：[[K-0016]]
