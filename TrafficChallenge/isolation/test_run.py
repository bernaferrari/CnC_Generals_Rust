"""Exercise the host wrapper and image entry point without a Docker daemon."""
import contextlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from isolation import run


class IsolationTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.module = self.root / "sample.wasm"
        self.module.write_bytes(b"\0asm")
        self.out = self.root / "round.json"
        self.pack = self.root / "private.json"
        self.pack.write_bytes(b"{}")
        self.argv = [str(self.module), "--out", str(self.out), "--pack", str(self.pack),
                     "--scene", "quick", "--reference", self.module.name]

    def test_frozen_input_and_fixed_limits(self):
        def check(command, name, timeout):
            self.assertRegex(name, "^traffic-[a-f0-9]{24}$")
            self.assertEqual(timeout, 3600)
            self.assertEqual(command[:4], ["docker", "run", "--name", name])
            self.assertEqual(command.count("--mount"), 1)
            mount = command[command.index("--mount") + 1]
            self.assertTrue(mount.endswith(",dst=/input,readonly"))
            staged = Path(mount.split(",")[1].removeprefix("src="))
            self.module.write_bytes(b"changed")
            self.assertEqual((staged / "sample.wasm").read_bytes(), b"\0asm")
            self.assertEqual((staged / "pack.json").read_bytes(), b"{}")
            self.assertEqual(sorted(p.name for p in staged.iterdir()), ["pack.json", "sample.wasm"])
            for path in staged.iterdir():
                self.assertEqual(path.stat().st_mode & 0o777, 0o444)
            for flag in ["--network=none", "--user=65532:65532", "--cap-drop=ALL",
                         "--security-opt=no-new-privileges", "--read-only", "--pull=never",
                         "--cpus=1", "--memory=2g", "--memory-swap=2g", "--pids-limit=64",
                         "/tmp:rw,nosuid,nodev,noexec,size=256m,mode=1777"]:
                self.assertIn(flag, command)
            self.assertEqual(command[command.index(run.IMAGE) + 1:], [
                "/input/sample.wasm", "--pack", "/input/pack.json",
                "--reference", "sample.wasm", "--scene", "quick", "--repeat", "1"])
            return 1, b'{"contestants":[{"name":"sample.wasm","error":"failed"}]}'

        with patch.object(run, "run", side_effect=check), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(run.main(self.argv), 1)
        self.assertEqual(json.loads(self.out.read_bytes())["contestants"][0]["error"], "failed")
        self.assertEqual(self.out.stat().st_mode & 0o077, 0)

    def test_rejects_unsafe_inputs_before_launch(self):
        link = self.root / "link.wasm"
        link.symlink_to(self.module)
        fifo = self.root / "pipe.wasm"
        os.mkfifo(fifo)
        large = self.root / "large.wasm"
        with large.open("wb") as stream:
            stream.truncate(4 * run.MIB + 1)
        with patch.object(run, "run") as launch:
            for other in [link, fifo, large, self.module, self.root / "bad\nname.wasm"]:
                with self.subTest(other=other), self.assertRaises((ValueError, OSError)):
                    run.main([str(other), *self.argv])
            launch.assert_not_called()
        self.assertFalse(self.out.exists())

    def test_fixed_binary_and_report_channel(self):
        fake = self.root / "python3"
        fake.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\nexit 1\n')
        fake.chmod(0o755)
        entrypoint = Path(__file__).with_name("entrypoint.sh").read_text()
        path = self.root / "results.json"
        path.write_bytes(b'{"contestants":[]}')
        proc = subprocess.run(["sh", "-c", entrypoint.replace("/tmp/results.json", str(path)),
                               "entrypoint.sh", "/input/sample.wasm"],
                              env={"PATH": f"{self.root}:/bin:/usr/bin"}, capture_output=True)
        self.assertEqual(proc.returncode, 1)
        self.assertEqual(proc.stdout, path.read_bytes())
        self.assertEqual(proc.stderr.decode().splitlines(), [
            "-B", "/opt/traffic/scripts/bench.py", "judge", "/input/sample.wasm",
            "--binary", "/opt/traffic/judge", "--fixed-binary", "--out", str(path)])

    def test_outer_deadline_forces_container_removal(self):
        with patch.object(subprocess, "run") as cleanup, self.assertRaises(TimeoutError):
            run.run([sys.executable, "-c", "import time; time.sleep(10)"], "traffic-fake", .05)
        self.assertEqual(cleanup.call_args.args[0], ["docker", "rm", "-f", "traffic-fake"])

    def test_streams_diagnostics_without_terminal_commands(self):
        program = 'import sys;print("bad\\x1b[2J",file=sys.stderr);print("{}")'
        with contextlib.redirect_stderr(io.StringIO()) as errors:
            status, data = run.run([sys.executable, "-c", program], "traffic-fake", 5)
        self.assertEqual((status, data), (0, b"{}\n"))
        self.assertEqual(errors.getvalue(), "bad?[2J\n")


if __name__ == "__main__":
    unittest.main()
