---
id: docs.pitfalls.cache-key-with-edid
title: 能力串与亮度上限缓存必须带上 EDID 指纹
summary: 输出口名换面板后不变，只按 dev 缓存会把旧面板的上限套到新面板。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 换了新显示器后亮度只能调到旧面板的上限，或者熄灭直接失败。
symptoms:
  - 换面板后上限不对
cause: DISPLAY1、DISPLAY2 这类输出口标识属于显卡侧，与面板无关；面板替换后缓存键没变，旧能力被复用。
detect: 对比缓存键与当前 EDID 短哈希，不一致即陈旧缓存；也可看缓存命中后面板能力是否与实际能力串一致。
avoid: 缓存 key 用 `DEV#EDID` 加短哈希组合，换面板后自然失效。
recover: 清掉缓存文件后重新探测一次能力串与上限。
triggers:
  - "when_writing: 写能力串或亮度上限的缓存时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#114
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 能力串与亮度上限缓存必须带上 EDID 指纹

## 症状

换了新显示器后亮度只能调到旧面板的上限，或者熄灭直接失败。

## 根因

DISPLAY1、DISPLAY2 这类输出口标识属于显卡侧，与面板无关；面板替换后缓存键没变，旧能力被复用。

## 判据

对比缓存键与当前 EDID 短哈希，不一致即陈旧缓存；也可看缓存命中后面板能力是否与实际能力串一致。

## 避免

缓存 key 用 `DEV#EDID` 加短哈希组合，换面板后自然失效。

## 恢复

清掉缓存文件后重新探测一次能力串与上限。

## 证据

- 原记录：`rules/坑位.md` L114-115。

- 知识点：[[K-0015]]
