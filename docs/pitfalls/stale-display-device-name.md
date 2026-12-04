---
id: docs.pitfalls.stale-display-device-name
title: 模板里存的 \\.\DISPLAYn 会换号，使用前必须按锚点重解析
summary: 存了锚点不等于用了锚点；拿旧 dev 枚举模式会得到空清单，或把参数写到另一块屏。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: loud
scope: project:monitorbrightness
symptom: 模板编辑器显示「无可用模式」；或重启、换驱动后执行模板改到了另一块屏。
symptoms:
  - 模板里只有一块屏能编辑
  - 记录的分辨率/刷新率突然不可用
cause: 模板持久化了当时的 `\\.\DISPLAYn`，但该名字由 GDI/驱动分配，重启、驱动重装、热插拔后可能换号；代码直接拿旧名字枚举或写入。
detect: 对比模板里的 `dev` 与当前拓扑按 `anchor` 解析出的 `dev`；不一致时检查代码是否仍使用旧 `dev`。
avoid: 打开、执行、保存模板前都用稳定锚点从当前拓扑解析 `dev`，并回写自愈；只有锚点缺失时才回退到旧 `dev`。
recover: 按锚点重新解析并更新模板；解析不到就提示重新抓取模板，不要拿旧 `dev` 猜。
triggers:
  - "when_calling: 使用模板里持久化的显示器设备名时"
  - "when_writing: 读写模板/计划里的 dev 字段时"
applies_to: [docs.pitfalls.index]
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-04
confidence: high
---

# 模板里存的 \\.\DISPLAYn 会换号，使用前必须按锚点重解析

## 症状

- 旧模板里的虚拟显示器存的是 `\\.\DISPLAY103`，当前系统已经是 `\\.\DISPLAY19`，
  打开模板时模式下拉是空的，保存按钮也被禁用。
- 只有一块屏点亮时，另一块屏的模板参数看起来「没有可用模式」，无法提前编辑。
- 更隐蔽的情况：旧 `dev` 恰好被另一块屏复用，执行模板会把模式写到错误的屏幕。

## 根因

- `\\.\DISPLAYn` 是 GDI 设备名，由驱动在会话/设备启动时分配；重启、驱动重装、
  热插拔、显示器换口都可能让它换号。
- 稳定标识是 CCD 锚点（`EDID 厂商/产品/连接器实例`）。模板同时存了 `anchor` 和
  `dev`，但代码如果直接读 `dev`，等于没有用锚点。
- `active=false` 只表示「当前没点亮」，不表示「没有可用模式」。熄屏的物理屏仍可用
  `EnumDisplaySettingsW` 枚举完整模式清单，编辑能力不应以点亮状态为门槛。

## 判据

1. 打印模板的 `anchor`、`dev`，再用 `ccd_probe_topology()` 按 `anchor` 找当前 `gdi`；
   两者不一致即证明 `dev` 已过期。
2. 用旧 `dev` 调 `list_modes()` 返回空，而新 `dev` 返回完整清单，即可复现编辑被禁用。
3. 执行一次模板，回读实际模式；若改到别的屏，说明旧 `dev` 被复用，属于同一根因的
   高危变体。

## 避免

- 打开编辑器、执行模板、保存模板三条路径都先做 `resolve_dev(anchor)`，不要在入口
  只解析一次就到处传旧值。
- 解析成功后顺手自愈 `s["dev"]` 与 `s["label"]`，下次打开不再依赖旧名字。
- 熄屏/未连接的屏也照常枚举模式；把「当前未点亮」作为提示，不作为禁用编辑的理由。
- 只有锚点在当前拓扑里完全找不到时，才回退到模板里的旧 `dev`（兼容旧模板）；
  此时要明确提示「记录值不可用」，不要默认选第一项。

## 恢复

- 按锚点重新解析并写回模板；锚点找不到时，让用户确认显示器已连接后重新抓取模板。
- 不要为了「让下拉有值」而把旧 `dev` 换成枚举到的第一个设备，那会把模板绑定到
  另一块屏。

## 证据

- v2.14.0 / v2.15.0 真机案例：模板存 `\\.\DISPLAY103`，当前解析为
  `\\.\DISPLAY19` / `\\.\DISPLAY2`；按锚点解析后编辑与保存恢复正常。
- 回归测试：`SnapshotEditorDeviceTest`（旧 dev + anchor 命中、anchor 缺失回退）、
  `SnapshotEditorModeSaveTest`（记录值不可用仍保留）。
