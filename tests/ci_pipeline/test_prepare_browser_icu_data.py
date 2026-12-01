from __future__ import annotations

from pathlib import Path
import struct
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "ci"))

import prepare_browser_icu_data as icu_tool


def _make_header(size: int = 144) -> bytes:
    assert size >= 24 and size % 16 == 0
    buf = bytearray(size)
    struct.pack_into("<HBB", buf, 0, size, 0xDA, 0x27)
    struct.pack_into("<HHBBBB", buf, 4, 20, 0, 0, 0, 2, 0)
    buf[12:16] = b"CmnD"
    buf[16:20] = bytes([1, 0, 0, 0])
    buf[20:24] = bytes([3, 0, 0, 0])
    return bytes(buf)


class PrepareBrowserIcuDataTests(unittest.TestCase):
    def test_filter_rules_keep_collation_and_numbers_and_drop_bloat(self) -> None:
        self.assertTrue(icu_tool.should_keep_entry("icudt68l/coll/ucadata.icu"))
        self.assertTrue(icu_tool.should_keep_entry("icudt68l/coll/root.res"))
        self.assertTrue(icu_tool.should_keep_entry("icudt68l/coll/en.res"))
        self.assertTrue(icu_tool.should_keep_entry("icudt68l/coll/pl.res"))
        self.assertTrue(icu_tool.should_keep_entry("icudt68l/en_US.res"))
        self.assertTrue(icu_tool.should_keep_entry("icudt68l/numberingSystems.res"))
        self.assertTrue(icu_tool.should_keep_entry("icudt68l/nfkc.nrm"))
        self.assertTrue(icu_tool.should_keep_entry("icudt68l/uprops.icu"))

        self.assertFalse(icu_tool.should_keep_entry("icudt68l/ibm-1390_P110-2003.cnv"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/brkitr/cjdict.dict"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/zone/en.res"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/curr/en.res"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/lang/en.res"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/unit/en.res"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/region/en.res"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/translit/root.res"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/rbnf/en.res"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/unames.icu"))
        self.assertFalse(icu_tool.should_keep_entry("icudt68l/coll/zh.res"))

    def test_build_parse_and_filter_round_trip(self) -> None:
        header = _make_header()
        entries = [
            ("icudt68l/zone/en.res", b"ZONE_BLOAT" * 20),
            ("icudt68l/coll/ucadata.icu", b"UCA_DATA_1234567"),
            ("icudt68l/en_US.res", b"EN_US_RES"),
            ("icudt68l/legacy.cnv", b"CNV_BLOAT" * 50),
            ("icudt68l/root.res", b"ROOT_RES_DATA"),
        ]
        packed = icu_tool.build_icu_dat(header, entries)
        parsed_header, parsed_entries = icu_tool.parse_icu_dat(packed)
        self.assertEqual(parsed_header, header)
        self.assertEqual([n for n, _ in parsed_entries], sorted(n for n, _ in entries))

        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "src.dat"
            dst = Path(tmp) / "dst.dat"
            src.write_bytes(packed)
            before_sz, after_sz, before_cnt, after_cnt = icu_tool.filter_icu_dat_file(src, dst)
            self.assertEqual(before_cnt, 5)
            self.assertEqual(after_cnt, 3)
            self.assertLess(after_sz, before_sz)

            _, filtered_entries = icu_tool.parse_icu_dat(dst.read_bytes())
            names = [n for n, _ in filtered_entries]
            self.assertEqual(
                names,
                ["icudt68l/coll/ucadata.icu", "icudt68l/en_US.res", "icudt68l/root.res"],
            )
            payload_map = dict(filtered_entries)
            self.assertTrue(payload_map["icudt68l/coll/ucadata.icu"].startswith(b"UCA_DATA_1234567"))
            self.assertTrue(payload_map["icudt68l/en_US.res"].startswith(b"EN_US_RES"))
            self.assertTrue(payload_map["icudt68l/root.res"].startswith(b"ROOT_RES_DATA"))

    def test_rejects_invalid_magic(self) -> None:
        with self.assertRaises(ValueError):
            icu_tool.parse_icu_dat(b"NOT_AN_ICU_DATA_FILE_AT_ALL_0000")


if __name__ == "__main__":
    unittest.main()
