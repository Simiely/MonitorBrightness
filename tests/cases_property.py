# -*- coding: utf-8 -*-
"""P4：property-based 风格测试（零第三方依赖，固定种子确定性多组输入）。

覆盖三组纯函数的不变量：
  - domain/timeutil：时间规整合法且幂等、位移可逆回绕、星期规整幂等与按天过滤；
  - domain/slots：档位选择必落在输入内、与字典版同口径、排序与值域；
  - core/config_schema：各类 coerce_setting 幂等、字段值域与排序去重、默认值与声明表同构。
失败信息会带出触发反例（seed 固定可复现）。
"""
import random
import re
from datetime import datetime

import core.config_schema as schema
import domain.slots as slots_mod
import domain.timeutil as timeutil
import unittest

from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上

SEED = 20261229
ROUNDS = 150
HHMM_RE = re.compile(r"^\d{2}:\d{2}$")


def _valid_hhmm(text):
    return (isinstance(text, str) and HHMM_RE.match(text) is not None
            and 0 <= int(text[:2]) <= 23 and 0 <= int(text[3:]) <= 59)


class TimeUtilPropertyTest(unittest.TestCase):
    def test_normalize_time_input_valid_output_is_idempotent(self):
        rng = random.Random(SEED)
        for _ in range(ROUNDS):
            h, m = rng.randrange(0, 30), rng.randrange(0, 75)
            text = rng.choice(["%d:%d", "%02d:%02d", "%02d：%02d", "%02d%02d"]) % (h, m)
            got = timeutil.normalize_time_input(text)
            if 0 <= h <= 23 and 0 <= m <= 59:
                self.assertEqual(got, "%02d:%02d" % (h, m), text)
                self.assertEqual(timeutil.normalize_time_input(got), got)
            else:
                if got is not None:
                    self.assertTrue(_valid_hhmm(got), (text, got))

    def test_normalize_time_input_rejects_garbage_and_out_of_range(self):
        rng = random.Random(SEED + 1)
        garbage = ["", "abc", ":", "12:60", "24:00", "12345", "-1:00", "1:2:3"]
        for _ in range(ROUNDS):
            garbage.append("".join(rng.choice("0123456789:：.- ") for _ in range(rng.randrange(0, 7))))
        for text in garbage:
            got = timeutil.normalize_time_input(text)
            if got is not None:
                self.assertTrue(_valid_hhmm(got), (text, got))
        for text in ("", "abc", ":", "12:60", "24:00", "12345", "-1:00", "1:2:3"):
            self.assertIsNone(timeutil.normalize_time_input(text), text)

    def test_shift_time_is_reversible_modulo_day(self):
        rng = random.Random(SEED + 2)
        for _ in range(ROUNDS):
            h, m = rng.randrange(24), rng.randrange(60)
            base = "%02d:%02d" % (h, m)
            delta = rng.randrange(-3000, 3001)
            moved = timeutil.shift_time(base, delta)
            self.assertTrue(_valid_hhmm(moved), (base, delta, moved))
            back = timeutil.shift_time(moved, -delta)
            self.assertEqual(back, base, (base, delta))
            total = (h * 60 + m + delta) % 1440
            self.assertEqual(moved, "%02d:%02d" % (total // 60, total % 60))

    def test_parse_hhmm_roundtrip_and_default(self):
        rng = random.Random(SEED + 3)
        for _ in range(ROUNDS):
            h, m = rng.randrange(24), rng.randrange(60)
            self.assertEqual(timeutil.parse_hhmm("%02d:%02d" % (h, m)),
                             h * 60 + m)
        default = (rng.randrange(24), rng.randrange(60))
        for bad in (None, "", "x", "25:00", "12"):
            self.assertEqual(timeutil.parse_hhmm(bad, default),
                             default[0] * 60 + default[1], bad)

    def test_normalize_days_invariants(self):
        rng = random.Random(SEED + 4)
        for _ in range(ROUNDS):
            raw = [rng.randrange(-2, 10) for _ in range(rng.randrange(0, 12))]
            got = timeutil.normalize_days(raw)
            if len(set(d for d in raw if 1 <= d <= 7)) >= 7:
                self.assertEqual(got, [])
            else:
                self.assertEqual(got, sorted(set(d for d in raw if 1 <= d <= 7)))
            self.assertEqual(timeutil.normalize_days(got), got, "规整必须幂等")
            self.assertEqual(timeutil.days_label(got), timeutil.days_label(got))

    def test_slot_weekday_filter_partition(self):
        rng = random.Random(SEED + 5)
        for _ in range(ROUNDS):
            slots = []
            for i in range(rng.randrange(1, 6)):
                days = [rng.randrange(1, 8) for _ in range(rng.randrange(0, 4))]
                slots.append({"time": "%02d:%02d" % (rng.randrange(24), rng.randrange(60)),
                              "level": 50, "days": days})
            for weekday in range(1, 8):
                kept = timeutil.slots_for_weekday(slots, weekday)
                matching = [s for s in slots
                            if timeutil.slot_matches_weekday(s, weekday)]
                if matching:
                    self.assertEqual(kept, matching, (slots, weekday))
                else:
                    self.assertEqual(kept, slots, "当天没有生效档位时退回全部档位")


class SlotsPropertyTest(unittest.TestCase):
    def test_active_slot_always_returns_an_input_slot(self):
        rng = random.Random(SEED + 10)
        for _ in range(ROUNDS):
            minutes = rng.sample(range(1440), rng.randrange(1, 8))
            slots = sorted((m, rng.randrange(0, 101)) for m in minutes)
            now_min = rng.randrange(-120, 1560)
            got = slots_mod.active_slot(slots, now_min)
            self.assertIn(got, slots)
            just_before_or_at = [x for x in slots if x[0] <= now_min]
            if just_before_or_at:
                self.assertEqual(got, just_before_or_at[-1], (slots, now_min))
            else:
                self.assertEqual(got, slots[-1], "全都没到点时回绕到最后一档")
            self.assertEqual(slots_mod.active_slot(slots, got[0]), got)

    def test_active_slot_dict_matches_tuple_version(self):
        rng = random.Random(SEED + 11)
        for _ in range(ROUNDS):
            minutes = sorted(rng.sample(range(1440), rng.randrange(1, 8)))
            raw = [{"time": "%02d:%02d" % divmod(m, 60)[0:2],
                    "level": rng.randrange(0, 101)} for m in minutes]
            pairs = slots_mod.slot_minutes({"slots": raw})
            for _ in range(5):
                now_min = rng.randrange(0, 1440)
                picked = slots_mod.active_slot_dict(raw, now_min)
                self.assertEqual(timeutil.parse_hhmm(picked["time"]),
                                 slots_mod.active_slot(pairs, now_min)[0],
                                 (raw, now_min))

    def test_slot_minutes_sorted_and_clamped(self):
        rng = random.Random(SEED + 12)
        for _ in range(ROUNDS):
            raw = [{"time": "%02d:%02d" % (rng.randrange(24), rng.randrange(60)),
                    "level": rng.randrange(-50, 160)} for _ in range(rng.randrange(1, 8))]
            got = slots_mod.slot_minutes({"slots": raw})
            self.assertEqual(got, sorted(got), "必须按时间升序")
            self.assertEqual(len(got), len(raw))
            self.assertTrue(all(0 <= lv <= 100 for _m, lv in got))

    def test_minutes_of_day_bounds(self):
        rng = random.Random(SEED + 13)
        for _ in range(ROUNDS):
            dt = datetime(2026, 1, 1, rng.randrange(24), rng.randrange(60))
            self.assertEqual(slots_mod.minutes_of_day(dt),
                             dt.hour * 60 + dt.minute)


class ConfigCoercionPropertyTest(unittest.TestCase):
    def test_coerce_slots_normal_form_and_idempotent(self):
        rng = random.Random(SEED + 20)
        times = ["9:5", "09：05", "0905", "21:00", "6:70", "abc", "", "23:59", "00:00"]
        for _ in range(ROUNDS):
            junk = []
            for _ in range(rng.randrange(0, 7)):
                junk.append(rng.choice([
                    {"time": rng.choice(times),
                     "level": rng.choice([-10, 0, 50, 100, 250, "abc", 33.7]),
                     "screen": rng.choice(["", "on", "off", "x", None]),
                     "days": [rng.randrange(-1, 9) for _ in range(rng.randrange(0, 9))]},
                    "not-a-dict", None, 5,
                ]))
            got = schema.coerce_slots(junk)
            self.assertTrue(got, "至少保留一档")
            stamps = [s["time"] for s in got]
            self.assertEqual(stamps, sorted(stamps), junk)
            self.assertEqual(len(stamps), len(set(stamps)), "时间必须去重")
            for s in got:
                self.assertTrue(_valid_hhmm(s["time"]), s)
                self.assertTrue(isinstance(s["level"], int) and 0 <= s["level"] <= 100, s)
                self.assertIn(s["screen"], ("", "on", "off"))
                self.assertEqual(s["days"], sorted(set(s["days"])))
                self.assertTrue(all(1 <= d <= 7 for d in s["days"]))
            self.assertEqual(schema.coerce_slots(got), got, "coerce_slots 必须幂等")

    def test_normalize_indices_normal_form_and_idempotent(self):
        rng = random.Random(SEED + 21)
        for _ in range(ROUNDS):
            raw = rng.choice([
                None, "", "all", "0, 2", [1, 1, 3, -1, "2", "x", 2.0],
                rng.randrange(-5, 10),
                [rng.choice([rng.randrange(-2, 8), "3", "bad", None, 1.5])
                 for _ in range(rng.randrange(0, 8))],
            ])
            got = schema.normalize_indices(raw)
            self.assertTrue(all(isinstance(i, int) and i >= 0 for i in got), raw)
            self.assertEqual(got, sorted(set(got)), raw)
            self.assertEqual(schema.normalize_indices(got), got)

    def test_coerce_positions_drops_bad_and_caps(self):
        rng = random.Random(SEED + 22)
        for _ in range(ROUNDS):
            raw = {}
            for i in range(rng.randrange(0, 24)):
                raw["k%d" % i] = rng.choice([
                    [10, 20, 1920, 1080], [1, 2, 0, 10], [1, 2, 10, -3],
                    [1, 2, 3], "bad", [1.4, 2.6, 100.2, 50.9], None,
                ])
            got = schema.coerce_positions(raw)
            self.assertLessEqual(len(got), 16)
            for v in got.values():
                self.assertEqual(len(v), 4)
                self.assertTrue(all(isinstance(n, int) for n in v))
                self.assertGreater(v[2], 0)
                self.assertGreater(v[3], 0)
            self.assertEqual(schema.coerce_positions(got), got)

    def test_coerce_setting_idempotent_for_every_declared_key(self):
        rng = random.Random(SEED + 23)
        junk_pool = [
            None, "", "abc", 0, -5, 123, 3.7, True, [],
            [1, 2, 2, "3", -1], ["07:30", "bad"],
            {"a": [1, 2, 3, 4], "b": "x"}, "all",
            [{"time": "9:5", "level": 60, "days": [1, 1, 8]},
             {"time": "21:00", "level": -4, "screen": "off"}],
            [{"id": "ABCDEF01", "name": "布局", "screens": [
                {"anchor": "A1", "level": 70, "primary": True},
                {"anchor": "A2", "level": 0, "primary": True}]}],
            [{"id": "abcdef02", "template": "ABCDEF01", "time": "7:5",
              "days": [6, 7]}],
        ]
        keys = list(schema.SETTING_BY_KEY)
        self.assertTrue(keys)
        for key in keys:
            for _ in range(40):
                value = rng.choice(junk_pool)
                once = schema.coerce_setting(key, value)
                twice = schema.coerce_setting(key, once)
                self.assertEqual(twice, once, "key=%s value=%r" % (key, value))
        self.assertEqual(schema.coerce_setting("no_such_key", {"x": 1}), {"x": 1})

    def test_default_config_matches_declaration_table(self):
        default = schema.default_config()
        self.assertEqual(set(default), set(schema.SETTING_BY_KEY))
        for key, value in default.items():
            spec = schema.SETTING_BY_KEY[key]
            self.assertEqual(value, spec["default"], key)
            self.assertEqual(schema.coerce_setting(key, value), value,
                             "默认值必须过规整且保持不变：%s" % key)

    def test_snapshot_coercion_enforces_single_active_primary(self):
        rng = random.Random(SEED + 24)
        for _ in range(ROUNDS):
            screens = [{"anchor": rng.choice(["A1", "A2", "", "B1"]),
                        "active": rng.choice([True, False]),
                        "primary": rng.choice([True, False]),
                        "level": rng.randrange(-20, 130)}
                       for _ in range(rng.randrange(1, 5))]
            got = schema.coerce_snapshot_templates(
                [{"id": "abcdef01", "name": rng.choice(["", "布局模板"]),
                  "screens": screens}])
            for tpl in got:
                prim = [s for s in tpl["screens"] if s["primary"] and s["active"]]
                self.assertLessEqual(len(prim), 1, tpl)
                self.assertTrue(all(s["anchor"] for s in tpl["screens"]))
                active = [s for s in tpl["screens"] if s["active"]]
                if active:
                    self.assertTrue(any(s["primary"] for s in active), tpl)
            self.assertEqual(schema.coerce_snapshot_templates(got), got)
