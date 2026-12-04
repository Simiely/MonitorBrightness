---
id: docs.pitfalls.refresh-rate-enum-before-write
title: 刷新率/完整模式只能先枚举再写，按操作只写必要字段
summary: 只改刷新率只写频率；改完整模式必须同时写宽高+频率，且三者在枚举清单里是同一组。猜档位或混搭字段会被驱动拒绝，或顺手改掉分辨率。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: loud
scope: project:monitorbrightness
symptom: 设了 144Hz 没生效、屏幕闪一下，或分辨率被顺手改掉；模板切模式后黑屏。
symptoms:
  - 刷新率设置失败
  - 分辨率意外变化
  - 模板切模式失败
cause: 未按枚举档位校验；或 DEVMODE 的 dmFields 写多/写少——只改刷新率时多写宽高会改分辨率，改完整模式时只写频率或宽高不匹配会失败。
detect: 断言写入前枚举清单包含目标组合；只改刷新率时 dmFields 只有 DM_DISPLAYFREQUENCY，完整模式时 dmFields 同时含 DM_PELSWIDTH|DM_PELSHEIGHT|DM_DISPLAYFREQUENCY。
avoid: 只改刷新率用 list_refresh_rates + set_refresh；完整模式用 list_modes 找到精确 (w,h,hz) 三元组后 set_mode；写后回读实际值。
recover: 用当前宽高 + 原刷新率写回，或让用户在 --diag 清单里重选；模板旧值不可用时保留原值，不要猜。
triggers:
  - "when_calling: 修改物理屏刷新率或完整模式时"
applies_to: [docs.pitfalls.index]
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-04
confidence: high
---

# 刷新率/完整模式只能先枚举再写，按操作只写必要字段

## 症状

- 命令行选了 144Hz，系统仍停在 120Hz，或屏幕黑一下又恢复。
- 只想改刷新率，结果分辨率跟着变了。
- 模板切到某个「分辨率 + 刷新率」组合后失败，屏幕闪黑或回到原模式。

## 根因

刷新率和分辨率都由驱动 / 线材带宽 / DSC / 显示器 OSD 共同决定，不存在「相邻档位」
的通用规则；猜一个值会被 `ChangeDisplaySettingsExW` 拒绝（常见 rc=-1）。

真正要区分的是两种写入语义：

| 操作 | 目标 | `dmFields` | 枚举依据 |
|---|---|---|---|
| 只改刷新率（`--set-refresh`） | 保持当前分辨率，只换刷新率 | 只有 `DM_DISPLAYFREQUENCY` | `list_refresh_rates(dev, 当前宽, 当前高)` |
| 改完整模式（模板） | 同时换分辨率和刷新率 | `DM_PELSWIDTH \| DM_PELSHEIGHT \| DM_DISPLAYFREQUENCY` | `list_modes(dev)` 里的精确 `(w,h,hz)` 三元组 |

两类常见错误：

- 只改刷新率时多写了 `DM_PELSWIDTH/DM_PELSHEIGHT`，系统把这组宽高当成新分辨率
  提交，等于顺手改了分辨率。
- 改完整模式时只写频率，或宽高来自一个模式、刷新率来自另一个模式；驱动找不到
  这组组合，直接拒绝或回退。

## 判据

- 目标组合不在 `EnumDisplaySettingsW` 的枚举结果里时，**不调用**写入接口。
- 只改刷新率：`dmFields == DM_DISPLAYFREQUENCY`，宽高保持当前值。
- 完整模式：`dmFields` 同时包含 `DM_PELSWIDTH`、`DM_PELSHEIGHT`、
  `DM_DISPLAYFREQUENCY`，且 `(w,h,hz)` 必须是同一条枚举记录。
- 写后回读 `dmPelsWidth/dmPelsHeight/dmDisplayFrequency`；与请求不一致时如实上报，
  不假装成功。

## 避免

- 只改刷新率：先 `list_refresh_rates(dev, w, h)` 取当前分辨率的清单，再校验；
  `set_refresh` 只写 `DM_DISPLAYFREQUENCY`。个别驱动要求带宽高时，重试也只带
  **当前**宽高。
- 改完整模式：先 `list_modes(dev)`，按 `(w,h,hz)` 精确匹配后再调 `set_mode`；
  不要把一个模式的分辨率和另一个模式的刷新率拼在一起。
- 模板里的 `hz=0` 是「不动这块屏」的哨兵值；`w/h=0` 的旧数据才退回只改刷新率。
- CLI 非法参数退出码 2，并列出可选档位（`--diag` 也能看）。

## 恢复

- 用当前宽高 + 原刷新率写回；或让用户按 `--diag` 的清单重选。
- 模板写入失败时保留原模板值并上报，不要自动改成第一档。
- 若 DRR / 克隆模式接管了固定值，在界面上说明原因，不要反复重试。

## 证据

- v2.13.0：`--set-refresh` 真机 120Hz ↔ 144Hz 可逆验证；`set_refresh` 只写频率。
- v2.15.0：模板物理屏改完整模式，`set_mode(dev, w, h, hz)` 写宽高 + 频率；
  旧模板 `hz=0` 完全跳过。
- 回归测试：`SnapshotRefreshTest`（完整模式写入 / 跳过 / 无宽高回退 / 失败上报）。
