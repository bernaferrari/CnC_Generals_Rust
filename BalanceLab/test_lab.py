import io
import itertools
import json
import os
import tempfile
import time
import unittest
from pathlib import Path
from types import SimpleNamespace

from lab import GENERALS, Lab, schedule, simulate

CONFIG = dict(
    map="Lone Eagle", difficulty="Medium", seconds=6, seed=1, repeats=1, pair=None
)


class TournamentTests(unittest.TestCase):
    def test_two_starts_per_pair_per_seed(self):
        self.assertEqual(len({g[2] for g in GENERALS}), 9)
        games = schedule(dict(CONFIG, repeats=2))
        self.assertEqual(len(games), 144)
        for seed in [1, 2]:
            seats = [(m["left"], m["right"]) for m in games if m["seed"] == seed]
            self.assertCountEqual(seats, itertools.permutations(range(9), 2))
            self.assertEqual(seats[::2], [(b, a) for a, b in seats[1::2]])

    def test_single_pair_with_seed_wrap(self):
        games = schedule(dict(CONFIG, seed=4294967295, repeats=2, pair=[3, 1]))
        self.assertEqual([g["seed"] for g in games], [4294967295] * 2 + [1] * 2)
        self.assertEqual([g["left"] for g in games], [3, 1, 3, 1])

    def test_bad_config(self):
        for bad in (
            dict(seed=0),
            dict(seconds=-1),
            dict(repeats=True),
            dict(repeats=21),
            dict(pair=[1, 1]),
            dict(pair=[1, 9]),
            dict(map="../"),
            dict(difficulty="Unknown"),
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                schedule(dict(CONFIG, **bad))

    def test_worker_stream_and_exact_templates(self):
        worker = SimpleNamespace(
            stdin=io.StringIO(),
            stdout=io.StringIO(
                'info\nLAB {"result":"running","frame":1}\nLAB {"result":"timeout","frame":180}\n'
            ),
        )
        game = schedule(CONFIG)[0]
        events = list(simulate(worker, CONFIG, game))
        self.assertEqual([event["result"] for event in events], ["running", "timeout"])
        request = json.loads(worker.stdin.getvalue())
        self.assertEqual(
            request["templates"],
            ["FactionAmericaAirForceGeneral", "FactionAmericaLaserGeneral"],
        )
        self.assertEqual(request["frames"], 180)
        self.assertEqual(events[-1]["left"], game["left"])

    def test_restart_preserves_completed_games(self):
        with tempfile.TemporaryDirectory() as tmp:
            lab = Lab(Path(tmp))
            game = dict(schedule(CONFIG)[0], result="right")
            lab.current = dict(
                id="abc", status="running", matches=[game], live=schedule(CONFIG)[1]
            )
            lab.save()
            restored = json.loads(Lab(Path(tmp)).snapshot(""))
            self.assertIsNone(restored["active"])
            self.assertEqual(restored["run"]["status"], "interrupted")
            self.assertEqual(restored["run"]["matches"], [game])
            self.assertIsNone(restored["run"]["live"])


@unittest.skipUnless(
    os.getenv("BALANCE_LAB_RETAIL_TESTS") == "1",
    "requires built worker and installed retail assets",
)
class RetailRoundRobin(unittest.TestCase):
    def test_all_starts_and_parallel_persistence(self):
        with tempfile.TemporaryDirectory() as tmp:
            lab = Lab(Path(tmp), workers=2)
            lab.start(dict(CONFIG, map="Tournament Desert", seed=1234))
            try:
                with self.assertRaisesRegex(ValueError, "already running"):
                    lab.start(CONFIG)
                deadline = time.monotonic() + 600
                while json.loads(lab.snapshot(""))["active"]:
                    self.assertLess(time.monotonic(), deadline)
                    time.sleep(0.2)
            finally:
                lab.stop()

            run = json.loads(Lab(Path(tmp)).snapshot(""))["run"]
            self.assertEqual(run["status"], "complete", run.get("error"))
            self.assertCountEqual([m["number"] for m in run["matches"]], range(1, 73))
            self.assertCountEqual(
                [(m["left"], m["right"]) for m in run["matches"]],
                itertools.permutations(range(9), 2),
            )
            for match in run["matches"]:
                with self.subTest(game=match["number"]):
                    self.assertEqual(
                        (match["result"], match["frame"]), ("timeout", 180)
                    )
                    self.assertEqual(len(match["stats"]), 2)
                    for side in match["stats"]:
                        self.assertGreater(side["actions"], 0)
