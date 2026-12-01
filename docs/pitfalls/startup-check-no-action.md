---
id: docs.pitfalls.startup-check-no-action
title: 启动自检只做检查，绝不执行补跑、熄屏或改亮度
summary: 启动时顺手补执行档位或熄屏，会在每次开机时静默改变用户环境。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 每次开机屏幕亮度被改掉或屏幕被熄掉，而用户没有做任何操作。
symptoms:
  - 开机亮度被改掉
cause: 自检路径复用了业务动作，把一次性的人为修复变成了每次开机都会发生的副作用。
detect: 对启动自检打桩，断言没有调用写亮度、熄灭、补执行的入口。
avoid: 配置一致时只在状态行写「定时任务已就绪，下次运行 X」，不弹窗也不执行动作；已删除的 in-app 补执行与阈值逻辑不要加回来。
recover: 移除自检里的执行分支，重启确认开机后亮度与熄灭状态不变。
triggers:
  - "when_writing: 写启动自检或状态判定时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#108
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 启动自检只做检查，绝不执行补跑、熄屏或改亮度

## 症状

每次开机屏幕亮度被改掉或屏幕被熄掉，而用户没有做任何操作。

## 根因

自检路径复用了业务动作，把一次性的人为修复变成了每次开机都会发生的副作用。

## 判据

对启动自检打桩，断言没有调用写亮度、熄灭、补执行的入口。

## 避免

配置一致时只在状态行写「定时任务已就绪，下次运行 X」，不弹窗也不执行动作；已删除的 in-app 补执行与阈值逻辑不要加回来。

## 恢复

移除自检里的执行分支，重启确认开机后亮度与熄灭状态不变。

## 证据

- 原记录：`rules/坑位.md` L108-110。

- 知识点：[[K-0017]]
