# -*- coding: utf-8 -*-
"""核心动作结果类型（P2c）：把裸元组收口成带字段名的 dataclass。

原来 `service.screen_*` 返回 `(ok, errs)`、`topology_on` 返回 `(ok, errs, restored)`，
调用方靠位置解包，字段含义只在注释里。`OpResult` 固定三个字段：
  - ok：成功作用的显示器序号（或锚点数量对应的下标）；
  - errs：[(序号, 错误文本), ...]，序号 -1 表示整体性错误；
  - restored：本次接回的锚点（仅点亮路径有，熄灭路径为空）。

纯数据、无逻辑、无外部依赖，放 domain 层供 service / ui / schedule 共用。
"""
from dataclasses import dataclass, field
from typing import List, Tuple


@dataclass
class OpResult:
    ok: List[int] = field(default_factory=list)
    errs: List[Tuple[int, str]] = field(default_factory=list)
    restored: List[str] = field(default_factory=list)


__all__ = ["OpResult"]
