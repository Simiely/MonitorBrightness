---
id: docs.pitfalls.refresh-rate-enum-before-write
title: 刷新率只能先枚举再写，且只写 DM_DISPLAYFREQUENCY
summary: 猜档位会被驱动拒绝；顺手带宽高可能把分辨率一起改掉。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: loud
scope: project:monitorbrightness
symptom: 设了 144Hz 没生效、屏幕闪一下，或分辨率被顺手改掉。
symptoms:
  - 刷新率设置失败
  - 分辨率意外变化
cause: 未按枚举档位校验，或 DEVMODE 里多写了宽高字段。
detect: 断言 dmFields 只有 DM_DISPLAYFREQUENCY，且未命中档位时不调用 ChangeDisplaySettingsEx。
avoid: list_refresh_rates 先取清单，set_refresh 校验后只写频率；写后回读实际值。
recover: 用当前宽高 + 原刷新率写回，或让用户在 --diag 清单里重选。
triggers:
  - "when_calling: 修改物理屏刷新率时"
applies_to: [docs.pitfalls.index]
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-04
confidence: high
---

# 刷新率只能先枚举再写，且只写 DM_DISPLAYFREQUENCY

## 症状

- 命令行选了 144Hz，系统仍停在 120Hz，或屏幕黑一下又恢复。
- 只想改刷新率，结果分辨率跟着变了。

## 根因

- 可用刷新率由驱动 / 线材带宽 / DSC / 显示器 OSD 决定，不存在"相邻档位"的
  通用规则；猜一个值会被 `ChangeDisplaySettingsExW` 拒绝（常见 rc=-1）。
- `DEVMODE.dmFields` 里多写 `DM_PELSWIDTH/DM_PELSHEIGHT`，系统会把这组宽高
  当成新分辨率提交，等于顺手改了分辨率。

## 判据

- 目标刷新率不在 `EnumDisplaySettingsW` 的枚举结果里时，**不调用**写入接口。
- 写入时 `dmFields == DM_DISPLAYFREQUENCY`。
- 写后回读 `dmDisplayFrequency`；与请求不一致时如实上报，不假装成功。

## 避免

- 先 `list_refresh_rates(dev, w, h)` 取当前分辨率的清单，再校验。
- `set_refresh` 只写 `DM_DISPLAYFREQUENCY`；个别驱动要求带宽高时，重试也只带
  **当前**宽高。
- CLI 非法参数退出码 2，并列出可选档位（`--diag` 也能看）。

## 恢复

- 用当前宽高 + 原刷新率写回；或让用户按 `--diag` 的清单重选。
- 若 DRR / 克隆模式接管了固定值，在界面上说明原因，不要反复重试。
