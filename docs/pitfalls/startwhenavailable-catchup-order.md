---
id: docs.pitfalls.startwhenavailable-catchup-order
title: StartWhenAvailable 的补跑不保证顺序，动作必须写成幂等的
summary: 错过的几条会一起补跑且顺序不定，写死档位的动作会让白天与晚上互相覆盖。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 开机后连续跑了好几次设置，最终亮度是错的档位，也看不出是哪一次生效。
symptoms:
  - 开机连续跑好几次
cause: 补跑按队列重放历史触发点，先后顺序不确定，每次动作都执行完整写入，最后一次覆盖前一次。
detect: 在动作入口记录执行时刻与档位，若同一分钟内出现多次不同档位即命中。
avoid: 任务动作统一写 `--apply-schedule`，让程序按执行时刻自己算该用哪一档，保证幂等。
recover: 手工执行一次 `--apply-schedule`，让状态回到当前时刻对应的档位。
triggers:
  - "when_writing: 写计划任务动作或档位应用逻辑时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#94
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# StartWhenAvailable 的补跑不保证顺序，动作必须写成幂等的

## 症状

开机后连续跑了好几次设置，最终亮度是错的档位，也看不出是哪一次生效。

## 根因

补跑按队列重放历史触发点，先后顺序不确定，每次动作都执行完整写入，最后一次覆盖前一次。

## 判据

在动作入口记录执行时刻与档位，若同一分钟内出现多次不同档位即命中。

## 避免

任务动作统一写 `--apply-schedule`，让程序按执行时刻自己算该用哪一档，保证幂等。

## 恢复

手工执行一次 `--apply-schedule`，让状态回到当前时刻对应的档位。

## 证据

- 原记录：`rules/坑位.md` L94-95。

- 知识点：[[K-0018]]
