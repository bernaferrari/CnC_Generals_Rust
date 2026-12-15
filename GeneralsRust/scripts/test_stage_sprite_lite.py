import struct
import tempfile
import unittest
from pathlib import Path

from stage_sprite_lite import keep, observed, subset


class LiteStageTest(unittest.TestCase):
    def test_rebuilds_offsets_and_keeps_only_requested_graphics(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            trace = root / "log"
            trace.write_text("[TRACE sprite_lite_assets] BIG member Art\\Rock.W3D\n")
            seen = observed([trace])
            self.assertTrue(keep("data/ini/object.ini", seen))
            self.assertTrue(keep("art/rock_a4s.w3d", seen))
            self.assertFalse(keep("art/other_a4s.w3d", seen))
            self.assertTrue(keep("art/unit_sta.w3d", {"art/unit_skl.w3d"}))
            self.assertFalse(keep("audio/sample.wav", {"audio/sample.wav"}))
            self.assertFalse(keep("maps/unused/map.ini", seen))
            archive = root / "input.big"
            out = root / "output.big"
            index = (struct.pack(">II", 80, 4) + b"Unused.w3d\0"
                     + struct.pack(">II", 84, 5) + b"Art\\Rock.W3D\0")
            header = 16 + len(index) + 8
            prefix = b"BIGF" + struct.pack("<I", 89) + struct.pack(">II", 2, header)
            archive.write_bytes((prefix + index + b"L219\0\0\0\0").ljust(80, b"\0") + b"skipabcde")
            subset(archive, out, seen)
            result = out.read_bytes()
            self.assertEqual(struct.unpack_from("<I", result, 4)[0], len(result))
            count, end, start, size = struct.unpack_from(">IIII", result, 8)
            self.assertEqual(count, 1)
            self.assertGreaterEqual(start, end)
            self.assertEqual(result[start:start + size], b"abcde")
            self.assertNotIn(b"Unused", result)
            self.assertNotIn(b"skip", result)

    def test_mission_sidecars_follow_the_map_without_media(self):
        seen = {"maps/md_usa01/md_usa01.map", "maps/md_usa01/intro.bik"}
        self.assertTrue(keep("maps/md_usa01/map.ini", seen))
        self.assertTrue(keep("maps/md_usa01/map.str", seen))
        self.assertFalse(keep("maps/md_usa02/map.str", seen))
        self.assertFalse(keep("maps/md_usa01/intro.bik", seen))
        self.assertFalse(keep("maps/md_usa01/voice.wav", seen))

    def test_rejects_empty_trace(self):
        with self.assertRaises(ValueError):
            observed([])


if __name__ == "__main__":
    unittest.main()
