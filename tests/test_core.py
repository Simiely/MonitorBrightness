# -*- coding: utf-8 -*-
"""测试入口聚合（P1-8）。实际用例已按域拆到 tests/cases_*.py。

保留本文件是为了 `py -m unittest tests.test_core` 仍然可用；
不要把 cases 文件命名成 test_*.py，否则 discover 会重复收集。
显式导入各用例类，不用星号导入（check_missing_names 无法检查星号导入）。
"""
# 模块级夹具（隔离配置/日志路径 + 禁止真实 PowerShell）由 tests/support.py 提供，
# 但 unittest 只调用**被加载模块**的同名钩子，所以必须在本模块显式再导出一次。
from tests.support import setUpModule, tearDownModule  # noqa: F401

from tests.cases_config import (  # noqa: F401
    ConfigTest,
    TimeTest,
    StartupCheckTest,
    DiagLogTest,
    DiagExportTest,
    SessionEventsTest,
    AnchorMigrationTest,
    CacheSplitTest,
    ConfigModuleSplitTest,
)

from tests.cases_schedule import (  # noqa: F401
    TaskTest,
    RegisterScriptTest,
    PowerShellGuardTest,
    ScheduleSubprocessTest,
    WeekdayScheduleTest,
    MainDispatchTest,
    CliSmokeTest,
)

from tests.cases_schedule_snapshot import (  # noqa: F401
    SnapshotScheduleTest,
    SnapshotTaskStatusTest,
    SnapshotStatusGlueTest,
    SnapshotAutoReconcileTest,
    SnapshotTaskMatchTest,
    SnapshotStartupNoWipeTest,
    SnapshotOwnershipTest,
    SharedTaskAdapterTest,
)

from tests.cases_screen import (  # noqa: F401
    BusyQueueTest,
    TopologyVerdictTest,
    MonitorIdentityTest,
    TopologyGuiTest,
    SelectionAnchorsTest,
    WindowFollowTest,
    RestoreSelectionTest,
    SnapshotPositionVerifyTest,
    CcdRcHintTest,
    RestoreCountdownTest,
    TemplateHealthTest,
)

from tests.cases_snapshot import (  # noqa: F401
    VddNameTest,
    SnapshotTaskTest,
    SnapshotIdentityTest,
    SnapshotRegisterCallbackTest,
    SnapshotVirtualScreenTest,
    SnapshotRefreshTest,
    SnapshotEditorDeviceTest,
    SnapshotEditorModeSaveTest,
    SnapshotEditorTitleTest,
    SnapshotMigrationTest,
)

from tests.cases_ui import (  # noqa: F401
    UiDecisionTest,
    UiSmokeTest,
    WheelRouterTest,
    TooltipTest,
    AppMethodTest,
    ApplyCallbackTest,
)

from tests.cases_ui_panels import (  # noqa: F401
    SnapshotPanelStatusTest,
    BrightnessSliderSyncTest,
    SingleInstanceStateTest,
    ProgramIconTest,
    TwoColumnLayoutTest,
)

from tests.cases_topology import (  # noqa: F401
    TopologyActionTest,
    TopologySubmitShapeTest,
    TopologySourceModeSynthesisTest,
    TopologySnapshotShapeTest,
)

from tests.cases_topology_plan import (  # noqa: F401
    TopologyPositionTest,
    TopologyScheduleTest,
    TopologyPlanOnTest,
    TopologyVddTargetTest,
    ScreenOnVddBrightnessTest,
    SelectionAnchorsVddTest,
)

from tests.cases_regression import (  # noqa: F401
    OpResultContractTest,
    WalkthroughRound2Test,
    WalkthroughFixTest,
    CliOutputEncodingTest,
)

from tests.cases_coverage_cli import (  # noqa: F401
    CliParserTest,
    CliDiagLinesTest,
    CliExitCodeTest,
    CliRefreshTest,
    SelftestJsonTest,
    SnapshotCliExitCodeTest,
)

from tests.cases_coverage_app import (  # noqa: F401
    TopologyActionsTest,
    BrightnessActionsTest,
    MonitorOffVddTest,
)

from tests.cases_coverage_hw_base import (  # noqa: F401
    DdcParsingTest,
    DisplayModeTest,
    BasePureFunctionTest,
)

from tests.cases_golden import (  # noqa: F401
    TaskScriptGoldenTest,
)

from tests.cases_property import (  # noqa: F401
    TimeUtilPropertyTest,
    SlotsPropertyTest,
    ConfigCoercionPropertyTest,
)

from tests.cases_update import (  # noqa: F401
    VersionCompareTest,
    ManifestParseTest,
    DownloadTest,
    ExtractTest,
    ApplyScriptTest,
    CheckUpdateCliTest,
    UpdateActionsTest,
    UpdateSheetTest,
    UpdateHandshakeTest,
)
