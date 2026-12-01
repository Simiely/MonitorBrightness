---
id: docs.pitfalls.index
title: 坑位索引
summary: 已从 rules/坑位.md 拆出的独立坑位页面。
type: reference
kind: index
status: active
owner: "@simiely"
source_type: code
source: rules/坑位.md
last_reviewed: 2026-12-01
---

# 坑位索引

- [对真实面板做不可逆写入，失败后没有软件侧退路](destructive-device-test.md)
- [显示器枚举顺序不稳定，下标不能当身份](enumeration-order-not-stable.md)
- [取到的物理显示器句柄必须配对释放](physical-monitor-handle-pairing.md)
- [写 VCP 前必须查能力串，未声明的值不能盲写](vcp-capability-check.md)
- [VCP 回读不能当作点亮成功的判据](vcp-readback-lies.md)
- [把被测函数本身打桩，测试只证明桩被调用](stubbing-sut.md)
- [度量脚本不先校验口径，输出的数字只会强化错误结论](measurement-script-calibration.md)
- [--windowed 下回调异常完全静默，用户只看到点了没反应](windowed-callback-silent.md)
- [--windowed 打包后 stdout/stderr 可能是 None](windowed-stdout-none.md)
- [非法参数不能猜，猜出来的合法值会放大成破坏性动作](never-guess-invalid-args.md)
- [重建计划任务会重置用户可见状态，应优先原地更新](update-task-in-place.md)
