---
id: docs.pitfalls.keep-mouse-event-1px
title: 唤醒必须保留 1px mouse_event，别用显示空闲计时器替代
summary: 移一像素鼠标是最小可用的输入注入，`ES_DISPLAY_REQUIRED` 并不产生输入事件。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 删掉鼠标注入后点亮成功率明显下降，尤其是刚从长空闲唤醒时。
symptoms:
  - 去掉鼠标注入点不亮
cause: 系统唤醒链路需要真实输入事件参与；`ES_DISPLAY_REQUIRED` 只重置显示空闲计时器，不走输入路径。
detect: 对比保留与删除该步骤的点亮成功率，只改计时器时失败率上升即命中。
avoid: 保留 1px `mouse_event` 注入作为阶梯中的固定一步，不要为了简化而删掉。
recover: 把这步加回唤醒阶梯，然后重跑点亮验证。
triggers:
  - "when_writing: 调整唤醒阶梯里的输入注入时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#123
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 唤醒必须保留 1px mouse_event，别用显示空闲计时器替代

## 症状

删掉鼠标注入后点亮成功率明显下降，尤其是刚从长空闲唤醒时。

## 根因

系统唤醒链路需要真实输入事件参与；`ES_DISPLAY_REQUIRED` 只重置显示空闲计时器，不走输入路径。

## 判据

对比保留与删除该步骤的点亮成功率，只改计时器时失败率上升即命中。

## 避免

保留 1px `mouse_event` 注入作为阶梯中的固定一步，不要为了简化而删掉。

## 恢复

把这步加回唤醒阶梯，然后重跑点亮验证。

## 证据

- 原记录：`rules/坑位.md` L123-124。
