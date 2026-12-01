---
id: docs.pitfalls.stubbing-sut
title: 把被测函数本身打桩，测试只证明桩被调用
summary: 待验函数被 mock 后从未真正执行，bug 一直藏着。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 测试全绿，但该函数在真机上第一次运行就出错。
symptoms:
  - 唯一没被执行过的函数
cause: 打桩替换了被测对象，测试覆盖的是桩而不是真实实现。
detect: 查调用记录，确认被测函数至少有一条真实执行路径。
avoid: 只 mock 依赖；被测函数留一条不打桩的用例。
recover: 补一条真机或集成用例覆盖返回解析。
triggers:
  - "when_writing: 写截图核验或 UI 流程测试时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#86
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# 把被测函数本身打桩，测试只证明桩被调用

## 症状

测试全绿，但 `query_task_status` 在真机上第一次运行就暴露 bug。

## 根因

打桩把被测函数替换成了桩，测试验证的是“桩被调用了”，不是真实实现。

## 判据

查调用记录或覆盖率：被测函数是否有至少一条真实执行路径。

## 避免

- 只 mock 依赖，不 mock 被测对象本身；
- 被打桩的路径必须有另一条覆盖手段。

## 恢复

补一条真机或集成用例，覆盖返回解析。

## 证据

- 原记录：`rules/坑位.md` L86-88。
- 知识点：`[[K-0006]]`。
