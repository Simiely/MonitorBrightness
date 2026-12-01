# 问题：非 UTF-8 代码页下 CLI 输出整行消失

**TL;DR**：`_out` 的兜底 `except Exception: pass` 把 `UnicodeEncodeError` 吞了，含中文的行不是降级成 `?`，而是**整行不打印**。

- **现象**：
  - GitHub Actions 的 `repo-check` 从 v2.04.6 起一直是红，两个用例 `CliSmokeTest.test_selftest_runs` / `test_diag_runs` 断言 `'配置：' not found`。
  - CI 日志里 `--selftest` 只剩档位表：`00:00 -> 0%`、`08:28 -> 0%`…；`--diag` 只剩几行英文，报告标题「诊断报告」也没了。
  - 本地同一条命令输出完整，298 条测试全绿 —— 典型的"跨机器才挂"。
  - 任何代码页不是 UTF-8 的机器都能复现（英文版 Windows、`chcp 437`、CI runner）：CLI 输出重定向到文件或管道时，中文行全部不见。
- **根因**：
  1. 输出被 `capture_output=True` 或 `>` 重定向时，子进程 `sys.stdout` 的编码取自系统代码页，GitHub Windows runner 上是 **cp1252**，编不了中文；
  2. `sys.stdout.write()` 因此抛 `UnicodeEncodeError`；
  3. `core/util.py:_out()` 的兜底是 `except Exception: pass` —— 本意是保护「`--windowed` 打包后 `sys.stdout is None`」这一种情况，结果把所有编码失败也一起吞了，**整行被丢弃且无声**。
- **复现**（本地即可，不必等 CI）：
  ```bash
  PYTHONIOENCODING=cp1252 py monitor_brightness.py --selftest
  ```
  修复前输出只剩 `  00:00 -> 0%` 这样的 ASCII 行，与 CI 日志逐字一致。
- **解决**（v2.06.1）：
  1. `core/util.py` 新增 `_ensure_utf8_stdio()`：入口 `app/base.py:main()` 第一件事把
     `stdout`/`stderr` `reconfigure(encoding="utf-8", errors="replace")`，
     管道、重定向、CI 捕获都拿到完整 UTF-8；`--windowed` 下 `stdout` 为 `None` 时跳过。
  2. `_out`/`_err` 改为走 `_write_line()`：先照常写，遇 `UnicodeEncodeError` 就用
     目标编码的 `errors="replace"` 重写一次 —— 字符降级成 `?`，**行一定还在**。
  3. 兜底 `except Exception: pass` 保留，只负责"没有控制台"这一种情况。
- **预防**：
  - `tests/cases_schedule.py::CliSmokeTest.test_selftest_survives_non_utf8_code_page`
    —— 带 `PYTHONIOENCODING=cp1252` 跑子进程，断言中文行仍在。这条测试在本地就能
    抓住 CI 的失败，不用等 push。
  - `tests/cases_regression.py::CliOutputEncodingTest` —— 直接验证 `_out` 在
    cp1252 流上写出 `??????` 而不是什么都不写，以及 `_ensure_utf8_stdio` 真把编码切成 UTF-8。
  - 教训：**`except Exception: pass` 包住整段输出逻辑，会把"写不出去"和"没有输出设备"
    混为一谈**。以后这类兜底要只兜具体异常，或至少在兜底层重试一次。

- 知识点：[[K-0029]]
