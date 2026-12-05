import json
import os
import stat
import struct
import tempfile
import unittest
from pathlib import Path

from prepare_browser_skirmish_assets import ARCHIVE_NAME, SCRIPT_PATHS, prepare, write_atomically


class BrowserSkirmishAssetsTests(unittest.TestCase):
    def test_pack_preserves_exact_virtual_paths_and_repeated_runs(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "generals-assets.json"
            stock = [{"name": "INIZH.big", "url": "retail/INIZH.big"}]
            manifest.write_text(json.dumps(stock), encoding="utf-8")
            scripts = (b"CkMpskirmish", b"CkMpmultiplayer")
            for virtual, data in zip(SCRIPT_PATHS, scripts, strict=True):
                path = root / virtual
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)

            prepare(root, manifest)
            final_manifest = manifest.read_bytes()
            self.assertEqual(
                json.loads(final_manifest),
                stock + [{"name": ARCHIVE_NAME, "url": ARCHIVE_NAME}],
            )
            archive_path = manifest.with_name(ARCHIVE_NAME)
            archive = archive_path.read_bytes()
            self.assertEqual(archive[:4], b"BIGF")
            self.assertEqual(struct.unpack_from("<I", archive, 4)[0], len(archive))
            count, first_file = struct.unpack_from(">II", archive, 8)
            self.assertEqual(count, 2)
            cursor = 16
            expected_offset = first_file
            for virtual, data in zip(SCRIPT_PATHS, scripts, strict=True):
                offset, length = struct.unpack_from(">II", archive, cursor)
                end_of_name = archive.index(0, cursor + 8)
                self.assertEqual(archive[cursor + 8 : end_of_name], virtual.replace("/", "\\").encode())
                self.assertEqual(offset, expected_offset)
                self.assertEqual(length, len(data))
                self.assertEqual(archive[offset : offset + length], data)
                cursor = end_of_name + 1
                expected_offset += length
            self.assertEqual(cursor, first_file)

            prepare(root, manifest)
            self.assertEqual(manifest.read_bytes(), final_manifest)
            self.assertEqual(archive_path.read_bytes(), archive)

    @unittest.skipUnless(os.name == "posix", "requires POSIX file permissions")
    def test_atomic_output_preserves_existing_permissions(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / ARCHIVE_NAME
            write_atomically(output, b"first")
            self.assertEqual(stat.S_IMODE(output.stat().st_mode), 0o644)

            output.chmod(0o640)
            write_atomically(output, b"second")
            self.assertEqual(stat.S_IMODE(output.stat().st_mode), 0o640)
            self.assertEqual(output.read_bytes(), b"second")

    def test_missing_scripts_do_not_change_manifest_or_publish_archive(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "generals-assets.json"
            manifest.write_text("[]", encoding="utf-8")

            with self.assertRaises(FileNotFoundError):
                prepare(root, manifest)

            self.assertEqual(manifest.read_text(encoding="utf-8"), "[]")
            self.assertFalse(manifest.with_name(ARCHIVE_NAME).exists())


if __name__ == "__main__":
    unittest.main()
