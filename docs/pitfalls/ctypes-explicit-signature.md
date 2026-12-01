---
id: docs.pitfalls.ctypes-explicit-signature
title: ctypes 调 Win32 必须显式声明签名，否则 64 位下句柄被截断
summary: 不声明 `restype` 与 `argtypes` 时 HANDLE 按 C int 截断，新版 Python 还会直接抛参数类型错。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: medium
silence: silent
scope: project:monitorbrightness
symptom: 调用显示器相关接口抛 expected LP_PHYSICAL_MONITOR instance，或拿到 0 与负数的句柄。
symptoms:
  - 参数类型不匹配
cause: ctypes 默认按 C int 解释返回值与参数，64 位句柄超出 32 位后被截断；数组参数需要 `c_void_p` 加 `byref` 传递。
detect: 打印句柄值并看 `hex()` 结果，超过 32 位或为负即命中；再核对 `argtypes` 是否齐全。
avoid: 所有 Win32 调用先设 `restype` 与 `argtypes`，数组参数用 `c_void_p` 加 `byref`，不依赖默认推断。
recover: 补齐签名后重跑；已被截断的句柄无法修补，必须重新枚举获取。
triggers:
  - "when_writing: 用 ctypes 声明新的 Win32 接口时"
applies_to: [docs.pitfalls.index]
legacy_ref: 坑位#54
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-01
confidence: high
---

# ctypes 调 Win32 必须显式声明签名，否则 64 位下句柄被截断

## 症状

调用显示器相关接口抛 expected LP_PHYSICAL_MONITOR instance，或拿到 0 与负数的句柄。

## 根因

ctypes 默认按 C int 解释返回值与参数，64 位句柄超出 32 位后被截断；数组参数需要 `c_void_p` 加 `byref` 传递。

## 判据

打印句柄值并看 `hex()` 结果，超过 32 位或为负即命中；再核对 `argtypes` 是否齐全。

## 避免

所有 Win32 调用先设 `restype` 与 `argtypes`，数组参数用 `c_void_p` 加 `byref`，不依赖默认推断。

## 恢复

补齐签名后重跑；已被截断的句柄无法修补，必须重新枚举获取。

## 证据

- 原记录：`rules/坑位.md` L54-56。

- 知识点：[[K-0013]]
