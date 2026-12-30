# -*- coding: utf-8 -*-
"""忙时动作的单一串行队列（P3）。

原来「忙时最后一次点击补执行」散在三处：`_pending_screen` / `_pending_anchor`
两个并行字段、`_queue_screen_action` 直接写字段、`_poll_read_queue_inner`
末尾特判调用 `_dispatch_pending_screen`。现在收敛成一个队列对象：
  - 入队只保留最后一条（连点多次只补执行最后一次，v1.9.5 语义不变）；
  - 出队由主线程在忙任务结束后驱动，`take()` 取出即清空，保证只补执行一次；
  - 元素是 (动作, 锚点) 负载，锚点等细节随负载走，不再另存散字段。
"""


class SerialQueue:
    """容量为 1 的覆盖式串行队列：新入队覆盖未执行的旧项，取出一次即空。"""

    def __init__(self):
        self._item = None

    def put(self, item):
        self._item = item

    def peek(self):
        return self._item

    def take(self):
        item, self._item = self._item, None
        return item

    def clear(self):
        self._item = None

    def __bool__(self):
        return self._item is not None
