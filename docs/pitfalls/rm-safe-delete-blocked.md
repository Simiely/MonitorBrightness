---
id: docs.pitfalls.rm-safe-delete-blocked
title: rm 被 safe-delete 拦截会让构建链断在 && 之前
summary: "`rm -rf dist && pyinstaller` 里 rm 失败，后面的打包根本不执行。"
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: error
scope: project:monitorbrightness
symptom: 构建脚本跑完没有打包日志，产物还是上一次的。
symptoms:
  - 构建静默没执行
cause: safe-delete 把 `rm` 换成移到回收站，失败或被拒时返回非 0，`&&` 链随即短路。
detect: 检查构建脚本里是否有 `&&` 串联的删除动作；比较产物时间戳与本次构建时间。
avoid: 不要先删后建，改用全新输出目录（如 `--distpath dist_v110b`）。
recover: 手工确认产物目录，删掉半成品后换新目录重跑打包。
triggers:
  - "when_writing: 写构建脚本或清理产物目录时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#99
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# rm 被 safe-delete 拦截会让构建链断在 && 之前

## 症状

构建脚本跑完没有打包日志，产物还是上一次的。

## 根因

safe-delete 把 `rm` 换成移到回收站，失败或被拒时返回非 0，`&&` 链随即短路。

## 判据

检查构建脚本里是否有 `&&` 串联的删除动作；比较产物时间戳与本次构建时间。

## 避免

不要先删后建，改用全新输出目录（如 `--distpath dist_v110b`）。

## 恢复

手工确认产物目录，删掉半成品后换新目录重跑打包。

## 证据

- 原记录：`rules/坑位.md` L99-100。
