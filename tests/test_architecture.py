# -*- coding: utf-8 -*-
"""R5 机器守卫：分层 import、文件行数、函数行数 ratchet。

只做 AST 静态检查，不 import 主程序（避免测试机上弹 Tk / 碰硬件）。
例外必须写进 `_FUNC_EXCEPTIONS` 并带理由，新增例外要在 review 里说明。
"""
import ast
import pathlib
import unittest
import warnings

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE_DIRS = ("core", "domain", "hw", "ui", "app")
SOURCE_FILES = [ROOT / n for n in (
    "service.py", "schedule.py", "schedule_report.py", "snapshots.py",
    "snapshot_schedule.py", "cli.py", "monitor_brightness.py",
)]

# 依赖只准向下：值 = 当前层禁止 import 的层
_FORBIDDEN = {
    "core": {"hw", "ui", "app", "service", "schedule", "cli", "entry", "tkinter"},
    "domain": {"core", "hw", "ui", "app", "service", "schedule", "cli", "entry", "tkinter"},
    "hw": {"ui", "app", "service", "schedule", "cli", "entry"},
    "service": {"ui", "app", "schedule", "cli", "entry"},
    "schedule": {"ui", "app", "cli", "entry"},
    "cli": {"ui", "app", "entry"},
    "ui": {"hw", "app", "service", "schedule", "cli", "entry"},
    "app": {"entry"},
    "entry": set(),
}

# >60 行登记例外：只保留确有状态机理由的 topology 时序壳。
# v2.04 移除已删除的 _wake_one 与已缩短的 screen_verdict 条目。
# 新增条目必须写理由；能用 helper 拆掉的不要往这里塞。
_FUNC_EXCEPTIONS = {
    "hw/topology.py::topology_off": "topology 状态机时序壳（P4 已拆 helper）",
    "hw/topology.py::topology_plan_off": "topology 状态机时序壳（P4 已拆 helper）",
    "hw/topology.py::topology_on": "topology 状态机时序壳（P4 已拆 helper）",
    "hw/topology.py::topology_plan_on": "topology 状态机时序壳（P4 已拆 helper）",
}


def _source_paths():
    files = []
    for sub in SOURCE_DIRS:
        files.extend(sorted((ROOT / sub).glob("*.py")))
    files.extend(SOURCE_FILES)
    return [p for p in files if p.exists()]


def _layer_of_path(path):
    rel = path.relative_to(ROOT).as_posix()
    for layer in SOURCE_DIRS:
        if rel.startswith(layer + "/"):
            return layer
    return {
        "service.py": "service", "schedule.py": "schedule",
        "schedule_report.py": "schedule", "snapshots.py": "schedule",
        "snapshot_schedule.py": "schedule", "cli.py": "cli",
        "monitor_brightness.py": "entry",
    }.get(rel)


def _layer_of_module(module):
    head = module.split(".")[0]
    if head == "tkinter":
        return "tkinter"
    return {
        "core": "core", "domain": "domain", "hw": "hw", "ui": "ui",
        "app": "app", "service": "service", "schedule": "schedule",
        "schedule_report": "schedule", "snapshots": "schedule",
        "snapshot_schedule": "schedule", "cli": "cli",
        "monitor_brightness": "entry",
    }.get(head)


def _iter_functions(nodes, prefix=""):
    for node in nodes:
        if isinstance(node, ast.ClassDef):
            yield from _iter_functions(node.body, prefix + node.name + ".")
        elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            yield prefix + node.name, node
            yield from _iter_functions(node.body, prefix + node.name + ".")


class ArchitectureContractTest(unittest.TestCase):
    def test_all_runtime_modules_are_classified(self):
        """元测试：所有运行时模块都必须归入某一层，新增模块漏网即失败。

        以前 SOURCE_FILES 只列了 5 个顶层文件，snapshots.py / snapshot_schedule.py
        不在名单里，层映射也查不到它们 —— 越层 import 不会被发现。
        """
        unclassified = []
        for path in _source_paths():
            if _layer_of_path(path) is None:
                unclassified.append("%s（未归层）" % path.relative_to(ROOT).as_posix())
        for path in sorted(ROOT.glob("*.py")):
            if path.name.startswith("_"):
                continue  # _build.py 等构建脚本不属于运行时分层
            stem = path.stem
            layer = _layer_of_module(stem)
            if layer is None:
                unclassified.append("%s（未进 _layer_of_module）" % path.name)
            elif layer not in _FORBIDDEN:
                unclassified.append("%s（层 %s 未在 _FORBIDDEN 登记）" % (path.name, layer))
            if path not in _source_paths() and _layer_of_path(path) is None:
                unclassified.append("%s（未进 SOURCE_FILES / _layer_of_path）" % path.name)
        self.assertEqual(unclassified, [], "运行时模块未纳入架构守卫：\n" + "\n".join(unclassified))

    def test_layering_has_no_reverse_imports(self):
        violations = []
        for path in _source_paths():
            src_layer = _layer_of_path(path)
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            for node in ast.walk(tree):
                if isinstance(node, ast.Import):
                    modules = [a.name for a in node.names]
                elif isinstance(node, ast.ImportFrom):
                    modules = [node.module or ""]
                else:
                    continue
                for module in modules:
                    dst = _layer_of_module(module)
                    if dst and dst in _FORBIDDEN[src_layer]:
                        violations.append("%s:%d %s -> %s" % (
                            path.relative_to(ROOT).as_posix(), node.lineno,
                            src_layer, dst))
        self.assertEqual(violations, [], "反向/越层 import：\n" + "\n".join(violations))

    def test_no_private_cross_module_imports(self):
        """P2a：项目内跨模块只准 import 公开名，禁止 `from x import _y`。

        被跨模块使用的下划线函数已公开化（core.util / logging / paths、
        domain.slots / decisions、hw.*、ui.theme、task_scheduler、app.* 等），
        入口 shim 的旧私有再导出已清理。新代码若再跨模块引私有名，这里会失败。
        """
        violations = []
        for path in _source_paths():
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            for node in ast.walk(tree):
                if not isinstance(node, ast.ImportFrom) or not node.module:
                    continue
                if _layer_of_module(node.module) is None:
                    continue  # 标准库 / 第三方
                for alias in node.names:
                    if alias.name.startswith("_") and not alias.name.startswith("__"):
                        violations.append("%s:%d from %s import %s" % (
                            path.relative_to(ROOT).as_posix(), node.lineno,
                            node.module, alias.name))
        self.assertEqual(violations, [], "跨模块私有 import：\n" + "\n".join(violations))

    def test_declared_all_names_are_public_and_defined(self):
        """声明了 __all__ 的模块：名字必须公开且在本模块有定义/导入，防止清单漂移。"""
        bad = []
        for path in _source_paths():
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            names = None
            for node in tree.body:
                if (isinstance(node, ast.Assign) and len(node.targets) == 1
                        and isinstance(node.targets[0], ast.Name)
                        and node.targets[0].id == "__all__"
                        and isinstance(node.value, (ast.List, ast.Tuple))):
                    names = [e.value for e in node.value.elts
                             if isinstance(e, ast.Constant) and isinstance(e.value, str)]
            if names is None:
                continue
            defined = set()
            for node in tree.body:
                if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                    defined.add(node.name)
                elif isinstance(node, ast.Assign):
                    for t in node.targets:
                        if isinstance(t, ast.Name):
                            defined.add(t.id)
                elif isinstance(node, ast.ImportFrom):
                    for a in node.names:
                        defined.add(a.asname or a.name)
            for name in names:
                if name.startswith("_"):
                    bad.append("%s: __all__ 含私有名 %s" % (
                        path.relative_to(ROOT).as_posix(), name))
                elif name not in defined:
                    bad.append("%s: __all__ 含未定义名 %s" % (
                        path.relative_to(ROOT).as_posix(), name))
        self.assertEqual(bad, [], "__all__ 清单不一致：\n" + "\n".join(bad))

    def test_snapshot_modules_are_guarded(self):
        """快照族两模块必须纳入分层与依赖方向检查（此前是盲区）。"""
        for name in ("snapshots.py", "snapshot_schedule.py"):
            path = ROOT / name
            self.assertIn(path, _source_paths(), name)
            self.assertEqual(_layer_of_path(path), "schedule", name)
            self.assertEqual(_layer_of_module(path.stem), "schedule", name)
        # ui/core 反向 import 快照族必须被拦截
        self.assertIn("schedule", _FORBIDDEN["ui"])
        self.assertIn("schedule", _FORBIDDEN["core"])

    def test_app_composes_controllers_instead_of_mixins(self):
        """P3 ratchet：App 只装配不继承；动作一律由 Controller 子类组合。"""
        src = (ROOT / "app" / "base.py").read_text(encoding="utf-8")
        tree = ast.parse(src)
        app_cls = next(n for n in tree.body
                       if isinstance(n, ast.ClassDef) and n.name == "App")
        self.assertEqual(app_cls.bases, [], "App 不得再继承动作 mixin（P3 已改组合）")
        body = ast.get_source_segment(src, app_cls) or ""
        for cls in ("BrightnessActions", "ScreenPowerActions", "ScheduleActions",
                    "SnapshotActions", "LayoutActions", "TopologyActions",
                    "SettingsActions", "DiagActions", "UpdateActions"):
            self.assertIn("%s(self)" % cls, body, "控制器 %s 必须被 App 装配" % cls)
        non_controllers = ("base.py", "controller.py", "serial_queue.py",
                           "cli_entry.py", "common.py", "runtime_state.py",
                           "__init__.py")
        offenders = []
        for path in sorted((ROOT / "app").glob("*.py")):
            if path.name in non_controllers:
                continue
            tree = ast.parse(path.read_text(encoding="utf-8"))
            for node in tree.body:
                if not isinstance(node, ast.ClassDef):
                    continue
                bases = [getattr(b, "id", "") for b in node.bases]
                if "Controller" not in bases:
                    offenders.append("%s::%s" % (path.name, node.name))
        self.assertEqual(offenders, [], "动作类必须继承 Controller：\n" + "\n".join(offenders))

    def test_legacy_qt_does_not_share_main_config(self):
        """P0-1：旧 Qt 变体必须用自己的配置名，绝不能覆盖新版 config.json。"""
        legacy = ROOT / "legacy" / "monitor_brightness_qt.py"
        text = legacy.read_text(encoding="utf-8")
        self.assertIn('config_qt_legacy.json', text)
        self.assertNotIn('os.path.join(CONFIG_DIR, "config.json")', text)

    def test_no_source_file_over_700_lines(self):
        bad = []
        for path in _source_paths():
            lines = len(path.read_text(encoding="utf-8").splitlines())
            if lines > 700:
                bad.append("%s: %d 行" % (path.relative_to(ROOT).as_posix(), lines))
        self.assertEqual(bad, [], "文件超过 700 行：\n" + "\n".join(bad))

    def test_function_length_ratchet(self):
        over, warn = [], []
        for path in _source_paths():
            rel = path.relative_to(ROOT).as_posix()
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            for name, node in _iter_functions(tree.body):
                length = node.end_lineno - node.lineno + 1
                key = "%s::%s" % (rel, name)
                if length > 60:
                    if key not in _FUNC_EXCEPTIONS:
                        over.append("%s: %d 行" % (key, length))
                elif length > 40:
                    warn.append("%s: %d 行" % (key, length))
        self.assertEqual(over, [], "函数超过 60 行且未登记例外：\n" + "\n".join(over))
        if warn:
            warnings.warn("函数进入 41–60 行警戒区（不失败）：\n" + "\n".join(warn),
                          stacklevel=2)


if __name__ == "__main__":
    unittest.main()
