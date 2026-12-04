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
- [刷新率只能先枚举再写，且只写 DM_DISPLAYFREQUENCY](refresh-rate-enum-before-write.md)
- [重建计划任务会重置用户可见状态，应优先原地更新](update-task-in-place.md)
- [tkinter 控件的 _w 是控件路径，覆盖它会破坏子控件命名](tk-widget-w-attribute.md)
- [Toplevel 弹层必须被实例持有引用，否则建完即被回收](toplevel-must-be-referenced.md)
- [弹层尺寸必须在内容搭完后设置，构造期测到的只是空 body](sheet-size-after-content.md)
- [控件必须在目标父容器内创建，pack 只认自己的 master](widget-create-in-parent.md)
- [打包时 TCL/TK 环境变量必须真 unset，空字符串会被判成 missing](unset-build-env-vars.md)
- [UI 流程测试只能有一个调度入口，双调度会让后跑的结果覆盖前一步](ui-test-scheduler-trap.md)
- [Windows 下 Tk Canvas 画不出抗锯齿圆角，只能靠超采样贴图](canvas-rounded-corner-aliasing.md)
- [异步流程测试只允许一个调度入口，否则每一步都会跑两遍](async-test-single-scheduler.md)
- [截图核验必须用 PrintWindow 抓窗口自身内容](printwindow-screenshot.md)
- [PostMessage 合成点击会被 Tk 静默丢弃，必须先伪造线程键盘状态](postmessage-click-dropped.md)
- [成功提示只在成功路径弹出，失败一律走错误提示与状态栏](success-dialog-only-on-success.md)
- [VCP 0xD6 写待机后回读仍为 1，不能用回读判断背光状态](vcp-d6-standby-boundary.md)
- [能力串里的输入口编号是十六进制且不带 0x 前缀](capability-token-hex.md)
- [点亮必须有完整多级阶梯，不能只靠切信号源一招](wake-must-have-ladder.md)
- [同一台显示器插两根线会被枚举成两个输出](one-panel-two-outputs.md)
- [ctypes 调 Win32 必须显式声明签名，否则 64 位下句柄被截断](ctypes-explicit-signature.md)
- [「亮了但黑屏」按 GPU 与面板握手失败处理，用输出回收恢复](lit-but-black-handshake.md)
- [文本控件 wraplength 必须小于窗口可用宽度](wraplength-less-than-window.md)
- [判断屏幕是否亮着不能只看 DDC 回读，要看过输入时间](screen-on-judgement-not-ddc.md)
- [拼 PowerShell 脚本只能用换行，分号拼接会产生语法错误](ps-script-newline-join.md)
- [耗时调用必须离开主线程，否则 Tk 界面按耗时长度冻结](no-blocking-main-thread.md)
- [查任务计划状态优先读本地任务 XML，不要为此启动 PowerShell](task-status-read-local-xml.md)
- [异步结果会撑大窗口，状态区必须预留固定行数](fixed-status-area-rows.md)
- [New-ScheduledTaskTrigger -AtLogOn 必须带 -User](atlogon-requires-user.md)
- [parse_hhmm 返回的是当天分钟数 int，不是时分元组](parse-hhmm-minutes-int.md)
- [任务计划 XML 是 UTF-16 LE，ASCII 模式 grep 永远匹配不到](task-xml-utf16le.md)
- [schtasks 注册的每日任务没有错过补跑，必须用 StartWhenAvailable](schtasks-no-catchup.md)
- [StartWhenAvailable 的补跑不保证顺序，动作必须写成幂等的](startwhenavailable-catchup-order.md)
- [打包必须用带 tkinter 的完整 Python，否则 exe 启动即报找不到模块](frozen-exe-missing-tkinter.md)
- [rm 被 safe-delete 拦截会让构建链断在 && 之前](rm-safe-delete-blocked.md)
- [DDC/CI 前提是 OSD 里开启且走直连数字口](ddc-ci-prerequisite.md)
- [任务 action 里的程序路径会随构建目录过期](task-action-path-stale.md)
- [启动自检只做检查，绝不执行补跑、熄屏或改亮度](startup-check-no-action.md)
- [配置文件必须原子写，读失败不能静默回默认值](config-atomic-write.md)
- [能力串与亮度上限缓存必须带上 EDID 指纹](cache-key-with-edid.md)
- [快速点亮只是先手，不能替代完整唤醒阶梯](fast-wake-is-first-move-only.md)
- [0x60 翻转必须保证写入值真的变了，否则不构成边沿](input-flip-must-change.md)
- [唤醒必须保留 1px mouse_event，别用显示空闲计时器替代](keep-mouse-event-1px.md)
- [唤醒线程句柄按基线管理，join 之后统一释放目标](wake-thread-handle-release.md)
- [默认熄灭方式保持 ddc，这是已验证基线不是优化对象](default-off-method-ddc.md)
- [时间控件不要再做成左右拖动](time-control-no-drag.md)
- [Pillow 必须守卫 import，CLI 不能因缺依赖而挂](pillow-import-guard.md)
- [不要声明 DPI 感知，限高沿用基线算法](no-dpi-awareness.md)
- [计划任务的程序路径在源码态必须带上脚本路径](task-program-path-source-mode.md)
- [显示器型号只能从 MCCS 能力串里取，且必须放后台](model-from-mccs-caps.md)
- [tkinter 不是线程安全的，后台线程不能直接碰 UI](tkinter-not-thread-safe.md)
- [深色勾选框别自己造，用元素替换保留原生控件](dark-tickbox-native-element.md)
- [状态用变量驱动，不要依赖控件的选择集](state-via-variables.md)
- [style.layout 里给 Checkbutton.label 传 padding 会抛 TclError](style-layout-no-label-padding.md)
- [设置改不动要修到最后一条写入路径](setting-last-write-path.md)
- [改默认值必须配一次配置迁移](default-change-needs-migration.md)
