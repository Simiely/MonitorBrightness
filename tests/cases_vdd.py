# -*- coding: utf-8 -*-
"""MTT VDD 只读检测（不碰注册表/真机）。"""
import codecs
import os

from tests.support import TempConfigCase, mb, unittest


ROWS_MTT = [{
    "anchor": "V1", "active": True, "connected": True, "vdd": True,
    "friendly": "VDD by MTT", "gdi": "\\\\.\\DISPLAY36",
}]


class VddDetectTest(TempConfigCase):
    def _cfg(self, xml=None, bom=False):
        path = os.path.join(self.tmp, "vdd_settings.xml")
        if xml is not None:
            data = xml.encode("utf-8")
            if bom:
                data = codecs.BOM_UTF8 + data
            with open(path, "wb") as f:
                f.write(data)
        return path

    def _inst(self, status="OK", flags=0):
        return [{"instance_id": "ROOT\\DISPLAY\\0001",
                 "friendly": "Virtual Display Driver",
                 "config_flags": flags, "status": status,
                 "driver_version": "31.0.0.0"}]

    def test_not_installed(self):
        st = mb.detect_vdd(rows=[], instances=[], base_dirs=[self.tmp],
                           config_path=self._cfg())
        self.assertFalse(st["installed"])
        self.assertIn("not_installed", st["issues"])
        self.assertFalse(st["ready"])

    def test_installed_but_config_missing(self):
        st = mb.detect_vdd(rows=ROWS_MTT, instances=self._inst(),
                           base_dirs=[self.tmp], config_path=self._cfg())
        self.assertTrue(st["installed"])
        self.assertIn("config_missing", st["issues"])
        self.assertTrue(st["attached"])

    def test_installed_not_attached(self):
        path = self._cfg("<vdd_settings><resolutions/></vdd_settings>")
        st = mb.detect_vdd(rows=[], instances=self._inst(),
                           base_dirs=[self.tmp], config_path=path)
        self.assertTrue(st["installed"])
        self.assertFalse(st["attached"])
        self.assertIn("not_attached", st["issues"])

    def test_package_and_helper_found(self):
        self._cfg("<vdd_settings><resolutions/></vdd_settings>")
        with open(os.path.join(self.tmp, "VDD.Control.25.7.23.zip"), "wb") as f:
            f.write(b"x")
        os.makedirs(os.path.join(self.tmp, "vdd"))
        with open(os.path.join(self.tmp, "vdd", "vdd-install.ps1"), "wb") as f:
            f.write(b"#")
        st = mb.detect_vdd(rows=ROWS_MTT, instances=self._inst(),
                           base_dirs=[self.tmp], config_path=self._cfg())
        self.assertTrue(st["package_path"].endswith("25.7.23.zip"))
        self.assertTrue(st["helper_path"].endswith("vdd-install.ps1"))

    def test_bom_and_resolutions(self):
        xml = ("<vdd_settings><resolutions>"
               "<resolution><width>1920</width><height>1080</height>"
               "<refresh_rate>60</refresh_rate></resolution>"
               "<resolution><width>2560</width><height>1440</height>"
               "<refresh_rate>60</refresh_rate></resolution>"
               "</resolutions></vdd_settings>")
        path = self._cfg(xml, bom=True)
        st = mb.detect_vdd(rows=ROWS_MTT, instances=self._inst(),
                           base_dirs=[self.tmp], config_path=path)
        self.assertTrue(st["config_present"])
        self.assertTrue(st["config_bom"])
        self.assertIn("config_bom", st["issues"])
        self.assertEqual(st["resolutions"], ["1920x1080@60", "2560x1440@60"])
        self.assertFalse(st["ready"])

    def test_third_party_idd_is_not_mtt(self):
        rows = [{"anchor": "R1", "active": True, "connected": True, "vdd": True,
                 "friendly": "RayLink Virtual Display", "gdi": "\\\\.\\DISPLAY9"}]
        st = mb.detect_vdd(rows=rows, instances=[], base_dirs=[self.tmp],
                           config_path=self._cfg())
        self.assertFalse(st["installed"])
        self.assertIn("third_party_idd", st["issues"])

    def test_find_package_prefers_highest(self):
        for name in ("VDD.Control.25.7.9.zip", "VDD.Control.25.7.23.zip"):
            with open(os.path.join(self.tmp, name), "wb") as f:
                f.write(b"x")
        self.assertTrue(mb.find_package([self.tmp]).endswith("25.7.23.zip"))


if __name__ == "__main__":
    unittest.main()
