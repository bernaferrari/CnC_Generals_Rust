import json
from pathlib import Path
import tempfile
import unittest
import zipfile

import bench
import publish


class Publication(unittest.TestCase):
    def test_memory_limit_is_visible_without_publishing_private_backtraces(self):
        suite, courses, seeds, orders, _ = publish.PUBLIC["scale"]
        hybrid = dict(name="hybrid.wasm", error="private path: forcing trap when growing memory to 67371008 bytes")
        starter = dict(name="starter.wasm")
        data = dict(scene=suite, courses=courses, pack=bench.pack(seeds, orders),
                    contestants=[starter, hybrid])
        for _ in range(2):
            entries = publish.check_public(data, "scale")
            self.assertEqual(entries["hybrid"]["error"], publish.MEMORY_LIMIT)
            self.assertNotIn("private", json.dumps(data))
        for reason in ("timeout", "forcing trap when growing memory to 2048 bytes"):
            hybrid["error"] = reason
            with self.assertRaises(ValueError):
                publish.check_public(data, "scale")
        hybrid["error"] = starter["error"] = publish.MEMORY_LIMIT
        with self.assertRaises(ValueError):
            publish.check_public(data, "scale")

    def test_only_public_manifests(self):
        for name, (suite, courses, seeds, orders, solvers) in dict(publish.PUBLIC, armor=publish.ARMOR).items():
            data = dict(scene=suite, courses=courses, pack=bench.pack(seeds, orders),
                        contestants=[dict(name=s + ".wasm") for s in solvers])
            self.assertEqual(set(publish.check_public(data, name)), solvers)
            for pack in (bench.pack([239847], orders), bench.pack(seeds, [88])):
                with self.assertRaises(ValueError):
                    publish.check_public(dict(data, pack=pack), name)
            with self.assertRaises(ValueError):
                publish.check_public(dict(data, courses=courses[:-1]), name)

    def test_archive_rejects_work_files_and_seed_packs(self):
        with tempfile.TemporaryDirectory() as tmp:
            archive = Path(tmp) / "source.zip"
            for extra in ("", "runs/private.txt", "scripts/pack.json", "../pack", "src/x.wasm",
                          "web/private.json", "web/dist/site/app.js", "web/node_modules/test.ts"):
                with zipfile.ZipFile(archive, "w") as z:
                    for name in ("Cargo.toml", "src/solver.rs", "README.md", "PROTOCOL.md",
                                 "CONTROL.md", "BATTLEFIELD.md", "LOGISTICS.md", "TRACES.md",
                                 "PERFORMANCE.md", "web/package-lock.json", "web/src/App.tsx", extra):
                        if name:
                            z.writestr("TrafficChallenge/" + name, "")
                if extra:
                    with self.assertRaises(ValueError):
                        publish.check_archive(archive)
                else:
                    publish.check_archive(archive)

    def test_thumbnail_keeps_map_rows_and_sampled_pose_aligned(self):
        grid = dict(width=3, height=2, cell=10, blocked=[False, True, True, True, False, False],
                    ground=["Exposed"] + ["Road"] * 5)
        scene = dict(grid=grid, agents=[dict(group=2, kind="Tank")], rules=dict(capture=None), ticks=60)
        recording = dict(scene=scene, hz=30, actors=[[6, 3]],
                         frames=[dict(poses=[10*x, 50, 1571]) for x in range(6)])
        thumbnail = publish.preview("hybrid", recording)
        self.assertEqual(thumbnail["walls"], "M10 0h20v10h-20ZM0 10h10v10h-10Z")
        self.assertEqual(thumbnail["danger"], "M0 0h10v10h-10Z")
        self.assertEqual(thumbnail["seconds"], 2)
        track, = thumbnail["tracks"]
        self.assertEqual(track["kind"], "Tank")
        self.assertEqual(track["points"], "0,5 1,5 2,5 3,5 4,5")
        self.assertEqual((track["x"], track["y"], track["angle"]), (4, 5, 90))

    def test_preview_keeps_dynamic_cell_scale_and_respects_unsampled_boarding(self):
        grid = dict(width=3, height=1, cell=10, blocked=[False]*3, ground=["Firm"]*3)
        rules = dict(capture=None, ground_changes=[dict(tick=39, cells=[2], ground="Exposed")])
        scene = dict(grid=grid, agents=[dict(group=2, kind="Tank"), dict(group=3, kind="Car")], rules=rules, ticks=60)
        hidden = -(2**31)
        frames = [dict(tick=t, poses=[hidden if t == 37 else 10*t, 50, 0, hidden, 0, 0])
                  for t in range(60)]
        recording = dict(scene=scene, hz=30, actors=[[6, 3]]*2, frames=frames)
        thumbnail = publish.preview("artillery", recording)
        self.assertEqual(thumbnail["danger"], "M20 0h10v10h-10Z")
        track, = thumbnail["tracks"]
        self.assertEqual(track["points"], "38,5 40,5")
        self.assertEqual(grid["ground"], ["Firm"]*3)

    def test_replays_must_match_reference_and_use_the_local_viewer(self):
        case = dict(benchmark=bench.VERSION, scene="parking", seed=137, order=0,
                    outcome={"settled": 24})
        sample = dict(report=case, scene={"name": "parking"}, seed="137", order="0")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "hybrid.replay.html"
            path.write_text(publish.MARKER + json.dumps(sample) + "</script><script>foreign()</script>")
            data = publish.replay(path, {"cases": [{"result": case}]})
            self.assertNotIn("foreign()", publish.player(data))
            case["outcome"]["settled"] = 0
            with self.assertRaises(ValueError):
                publish.replay(path, {"cases": [{"result": case}]})

    def test_paired_viewer_only_inserts_inert_data_once(self):
        peers = {"hybrid": {"label": "</script><script>foreign()</script>"}}
        html = publish.player({"label": "starter"}, peers)
        marker = '<script id="peers" type="application/json">'
        self.assertEqual(html.count(marker), 1)
        self.assertNotIn("<script>foreign()", html)
        self.assertEqual(json.loads(html.partition(marker)[2].partition("</script>")[0]), peers)
        self.assertIn("const marker = '" + publish.MARKER + "'", html)
        self.assertEqual(json.loads(html.partition(publish.MARKER)[2].partition("</script>")[0]),
                         {"label": "starter"})

    def test_never_overwrite_a_site_or_leave_partial_results(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(ValueError):
                publish.publish(root, root, root / "missing.zip")
            with self.assertRaises(OSError):
                publish.publish(root, root / "site", root / "missing.zip")
            self.assertFalse((root / "site").exists())


class PracticeCheckout(unittest.TestCase):
    def test_first_commit_contains_only_the_practice_workload(self):
        import arena
        import subprocess

        with tempfile.TemporaryDirectory() as tmp:
            practice = Path(tmp) / "practice"
            arena.split([practice], blind=True)
            files = subprocess.check_output(
                ["git", "-C", str(practice), "ls-tree", "-r", "--name-only", "HEAD"],
                text=True).splitlines()
            for private in ("PILOT.md", "scripts/publish.py", "scripts/test_publish.py",
                            "tests/logistics.rs", "tests/trace.rs"):
                self.assertNotIn(private, files)
            self.assertFalse(any(name.startswith(("src/hybrid/", "src/scenarios/battlefield/",
                                                 "runs/", "web/")) for name in files))
            self.assertNotIn("regroup", (practice / "src/evaluation/demo.rs").read_text())
            for name in ("baselines", "hybrid"):
                self.assertTrue((practice / f"src/{name}.rs").read_text().startswith("compile_error!"))
            for name in ("field", "tactics", "battlefield", "logistics", "workloads", "armor"):
                path = f"src/scenarios/{name}.rs"
                self.assertIn(path, files)
                self.assertIn("= &[]", (practice / path).read_text())
            self.assertEqual((practice / "src/solver.rs").read_bytes(),
                             (bench.ROOT / "src/solver.rs").read_bytes())
