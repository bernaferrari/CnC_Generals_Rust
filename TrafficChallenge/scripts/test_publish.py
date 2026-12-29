from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

import bench
import publish


class Publication(unittest.TestCase):
    def test_offline_guides_include_linked_material(self):
        with tempfile.TemporaryDirectory() as tmp:
            site = Path(tmp)
            publish.copy_guides(site)
            for name in ("PILOT.md", "isolation/README.md", "src/physics.rs"):
                self.assertEqual((site / name).read_bytes(), (bench.ROOT / name).read_bytes())
            self.assertFalse((site / "runs").exists())

    def test_memory_limit_is_visible_without_publishing_private_backtraces(self):
        suite, courses, seeds, orders, _ = publish.PUBLIC["scale"]
        hybrid = dict(name="hybrid.wasm", sha256="a" * 64,
                      error="private path: forcing trap when growing memory to 67371008 bytes")
        starter = dict(name="starter.wasm", sha256="b" * 64)
        data = dict(scene=suite, courses=courses, pack=bench.pack(seeds, orders), judge_sha256="1" * 64,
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
            data = dict(scene=suite, courses=courses, pack=bench.pack(seeds, orders), judge_sha256="1" * 64,
                        contestants=[dict(name=s + ".wasm", sha256="a" * 64) for s in solvers])
            self.assertEqual(set(publish.check_public(data, name)), solvers)
            for pack in (bench.pack([239847], orders), bench.pack(seeds, [88])):
                with self.assertRaises(ValueError):
                    publish.check_public(dict(data, pack=pack), name)
            with self.assertRaises(ValueError):
                publish.check_public(dict(data, courses=courses[:-1]), name)
            with self.assertRaises(ValueError):
                publish.check_public(dict(data, judge_sha256=""), name)
            data["contestants"][0]["sha256"] = None
            with self.assertRaises(ValueError):
                publish.check_public(data, name)

    def test_archive_requires_complete_public_sources_from_this_checkout(self):
        sources = {name: (bench.ROOT / name).read_bytes() for name in publish.source_files()}
        with tempfile.TemporaryDirectory() as tmp:
            archive = Path(tmp) / "source.zip"

            def check(files):
                with zipfile.ZipFile(archive, "w") as z:
                    for name, content in files.items():
                        z.writestr("TrafficChallenge/" + name, content)
                publish.check_archive(archive)

            check(sources)
            for extra in ("runs/private.txt", "scripts/pack.json", "../pack", "src/x.wasm",
                          "web/private.json", "web/dist/site/app.js", "web/node_modules/test.ts"):
                with self.subTest(extra=extra), self.assertRaises(ValueError):
                    check({**sources, extra: b""})
            for name in ("Cargo.lock", "src/lib.rs", "src/replay/model.js", "scripts/bench.py",
                         "web/src/App.tsx", "web/package-lock.json"):
                with self.subTest(missing=name), self.assertRaisesRegex(ValueError, "missing"):
                    check({k: v for k, v in sources.items() if k != name})
            with self.assertRaisesRegex(ValueError, "differs"):
                check({**sources, "src/solver.rs": b""})
            with self.assertRaisesRegex(ValueError, "differs"):
                check({**sources, "Cargo.toml": bytes(len(sources["Cargo.toml"]))})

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
        objective = dict(capture=None, facility=None, independent=None, priority=None,
                         rally_radius=None, deadline=None, escort=None, shuttle=False)
        case = dict(benchmark=bench.VERSION, scene="parking", seed=137, order=0, ticks=16,
                    outcome=dict(settled=1, final_overlaps=0, overlap_pair_s=0), objective=objective)
        grid = dict(width=1, height=1, cell=100, blocked=[False], ground=["Firm"], objective=objective)
        agent = dict(group=0, kind="Tank", pos=[15, 25], heading=0, goal=[50, 50])
        rules = dict(objective, ground_changes=[], changes=[], lifetimes=[], orders=[], releases=[])
        scene = dict(name="parking", ticks=16, grid=grid, rules=rules, agents=[agent])
        timing = dict(mean_ms=1, p50_ms=1, p95_ms=1, p99_ms=1, peak_ms=1, late_ticks=0,
                      longest_late_streak=0, first_decile_p95_ms=1, last_decile_p95_ms=1)
        sample = dict(version=3, hz=30, report=dict(case, tick=timing, planner=timing),
                      scene=scene, seed="137", order="0", actors=[[16, 10, 10, 48]],
                      measurements=[[1000, 1000, 0] for _ in range(16)],
                      frames=[dict(tick=t, poses=[150, 250, 0]) for t in (3, 6, 9, 12, 15, 16)],
                      orders=[[0, 0, [35, 55]], [8, 0, None]], tiles=[[4, [0], []]])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "hybrid.replay.html"

            def read(data):
                path.write_text(publish.MARKER + json.dumps(data) + "</script><script>foreign()</script>")
                return publish.replay(path, {"cases": [{"result": case}]})

            self.assertNotIn("foreign()", publish.player(read(sample)))
            for field, value in (
                (("version",), 2), (("hz",), 60), (("seed",), "138"),
                (("report", "outcome", "settled"), 0), (("scene", "ticks"), 15),
                (("scene", "grid", "ground"), []), (("actors", 0, 2), -1),
                (("scene", "rules", "lifetimes"), {}), (("scene", "agents", 0, "pos"), [-1, 0]),
                (("measurements",), []), (("measurements", 0, 0), 1200),
                (("measurements", 15, 2), 1), (("frames", 0, "poses"), [150, 0]),
                (("frames", 0, "poses", 0), 123456789), (("frames", 0, "poses", 1), True),
                (("frames", -1, "tick"), 15), (("orders", 0, 1), 1),
                (("orders", 0, 0), 9), (("orders", 0, 2), [12, None]),
                (("tiles", 0, 2), [-1]), (("tiles", 0, 1), [1]),
            ):
                with self.subTest(field=field), self.assertRaisesRegex(ValueError, "invalid recording"):
                    data = deepcopy(sample)
                    target = data
                    for key in field[:-1]:
                        target = target[key]
                    target[field[-1]] = value
                    read(data)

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
                            "scripts/release_validation.py", "scripts/test_trials.py",
                            "tests/logistics.rs", "tests/trace.rs"):
                self.assertNotIn(private, files)
            self.assertFalse(any(name.startswith(("src/hybrid/", "src/scenarios/battlefield/",
                                                 "runs/", "web/")) for name in files))
            self.assertNotIn("regroup", (practice / "src/evaluation/demo.rs").read_text())
            self.assertNotIn('"marathon"', (practice / "src/scenarios.rs").read_text())
            self.assertIn("LOGISTICS.md", files)
            self.assertNotIn("tests/logistics.rs", (practice / "LOGISTICS.md").read_text())
            self.assertIn("runs/your-name.wasm", (practice / "README.md").read_text())
            bench_source = (practice / "scripts/bench.py").read_text()
            self.assertIn("STANDARD = PRACTICE\n", bench_source)
            for course in set(bench.STANDARD) - set(bench.PRACTICE):
                self.assertNotIn(course, bench_source)
            for name in ("baselines", "hybrid"):
                self.assertTrue((practice / f"src/{name}.rs").read_text().startswith("compile_error!"))
            for name in ("field", "tactics", "battlefield", "logistics", "workloads", "armor"):
                path = f"src/scenarios/{name}.rs"
                self.assertIn(path, files)
                self.assertIn("= &[]", (practice / path).read_text())
            self.assertEqual((practice / "src/solver.rs").read_bytes(),
                             (bench.ROOT / "src/solver.rs").read_bytes())
