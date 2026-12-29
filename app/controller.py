# -*- coding: utf-8 -*-
"""动作控制器基类（P3：App 组合化）。

原 9 个动作 mixin 改成控制器对象，由 App 装配时注入自己：
  - 读属性：控制器自己没有的，落回所属 App（`self.cfg` / `self.status_var` …）；
  - 写属性：直接写进 App 的状态字典 —— 全程序仍只有一份共享状态；
  - 跨控制器方法互调：经 App.__getattr__ 统一分派到定义它的那个控制器。

因此各控制器的方法体逐字保留（`self.xxx` 语义不变），变化的只是
「方法挂在哪、状态放在哪」：App 不再多重继承任何动作类。
"""


class Controller:
    """动作控制器基类：注入所属 App，读写都落在 App 的状态字典。"""

    def __init__(self, app=None):
        if app is not None:
            object.__setattr__(self, "_app", app)

    def __getattr__(self, name):
        app = self.__dict__.get("_app")
        if app is None:
            raise AttributeError(name)
        return getattr(app, name)

    def __setattr__(self, name, value):
        if name == "_app":
            object.__setattr__(self, name, value)
            return
        app = self.__dict__.get("_app")
        if app is None:            # 单测里没走 __init__ 的子类假对象：写回自身
            object.__setattr__(self, name, value)
            return
        setattr(app, name, value)
