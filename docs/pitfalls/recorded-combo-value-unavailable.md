---
id: docs.pitfalls.recorded-combo-value-unavailable
title: 下拉框加载记录值时，值不在清单里不能默认选第一项
summary: `ttk.Combobox.current()` 对不可用文本返回 -1；当成 0 会把用户记录静默改成第一档。
type: how-to
kind: pitfall
status: active
owner: "@simiely"
severity: high
silence: silent
scope: project:monitorbrightness
symptom: 打开旧模板什么都没改就保存，分辨率或刷新率却变成了清单第一项。
symptoms:
  - 保存后模式自己变了
  - 记录值被第一项覆盖
cause: 对不在 `values` 里的记录文本调用 `set()` 后，`current()` 返回 -1；代码用 `current(0)` 或 `max(0, ...)` 兜底，保存时就写成了第一项。
detect: 造一个记录值不在当前清单里的模板，打开后直接保存，对比保存前后的分辨率/刷新率。
avoid: 把 `current() == -1` 当作「保留原值」信号；界面显示「记录值 X（不可用）」，保存时原样写回，只有用户显式选择才覆盖。
recover: 从模板备份恢复记录值；无法恢复时让用户明确重选，不要保存猜测值。
triggers:
  - "when_writing: 用 Combobox 回显持久化配置时"
applies_to: [docs.pitfalls.index]
source_type: doc
source: rules/坑位.md
last_reviewed: 2026-12-04
confidence: high
---

# 下拉框加载记录值时，值不在清单里不能默认选第一项

## 症状

- 模板记录的是 `2560×1440 @165Hz`，当前显示器/驱动只支持到 144Hz；打开模板后下拉
  自动显示第一项（例如 `1920×1080 @60Hz`），用户直接点保存，记录值就被覆盖了。
- 用户反馈「我没改过它，怎么自己变了」，日志里也找不到显式选择动作。

## 根因

- `ttk.Combobox.set("不在 values 里的文本")` 不会报错，但 `current()` 返回 `-1`。
- 加载代码常用 `current(0)` 或 `max(0, current())` 兜底，把「不可用」误当成「选中
  第一项」；保存时再按 `current()` 取值，就静默写入了错误值。
- 这类记录值往往来自旧显示器、旧驱动或旧模板，恰好是用户最不想被改掉的数据。

## 判据

1. 构造一个记录值不在 `values` 里的下拉框，`set(记录值)` 后断言 `current() == -1`。
2. 不做任何选择，直接调用保存，断言原记录值未被改写。
3. `current(0)` 会返回 0，可作为反例证明兜底写法会覆盖。

## 避免

- 加载时先判断 `current_items` / `values` 是否包含记录值；不包含就显示
  「记录值 X（不可用）」并把 `current()` 留在 `-1`。
- 保存时先看 `current()`：`-1` 表示保留原值，不要参与索引换算。
- 依赖刷新率的分辨率下拉同理：分辨率变了才重建刷新率清单；分辨率没变且记录
  刷新率不可用时，保留原刷新率。
- 如果字段确实必须让用户重选，就禁用保存并明确提示，而不是替用户选一个值。

## 恢复

- 从模板备份/原配置恢复记录值；无法恢复时让用户显式重选并保存。
- 不要为了消除「不可用」提示而批量把旧模板改成当前第一档。

## 证据

- v2.15.0 模板编辑器：记录值不可用时显示「记录值 X（不可用）」，保存保留原值。
- 回归测试：`SnapshotEditorModeSaveTest` 覆盖「记录值不可用且分辨率未变 → 保留原 hz」。
