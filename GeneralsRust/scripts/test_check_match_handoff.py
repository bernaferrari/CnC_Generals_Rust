import unittest

from check_match_handoff import check_continuation, check_frames


class HandoffFramesTest(unittest.TestCase):
    def test_matches_every_restore_in_order(self):
        log = "DEBUG match_handoff handoff saved=12\nother frame=15\n"
        self.assertEqual(check_frames(log + "handoff restored=12\n" * 3, 3), 12)

    def test_rejects_wrong_missing_extra_or_reordered_evidence(self):
        for events in ["", "saved=0 restored=0", "saved=12", "saved=12 restored=11",
                       "restored=12 saved=12", "saved=12 restored=12 restored=12",
                       "saved=12 saved=12 restored=12"]:
            with self.subTest(events=events), self.assertRaises(RuntimeError):
                check_frames("".join(f"handoff {event}\n" for event in events.split()), 1)


class HandoffContinuationTest(unittest.TestCase):
    rng = "[00000001, 00000002, 00000003, 00000004, 00000005, 00000006]"
    first = f"handoff tick=13 crc=12345678 rng={rng}\n"
    second = f"handoff tick=14 crc=87654321 rng={rng}\n".replace("00000006", "00000008")
    control = f"handoff saved=12\n{first}{second}"
    restored = f"handoff restored=12\n{first}{second}"

    def test_ignores_startup_and_extra_steps_outside_the_compared_window(self):
        log = self.first + self.control + self.first.replace("13 ", "15 ") + self.restored * 3
        self.assertEqual(check_continuation(log, 3, 2), (12, 2, 2))

    def test_static_run_cannot_establish_continuation(self):
        log = self.control + self.restored
        for before, after in [("00000008", "00000006"), ("87654321", "12345678")]:
            with self.subTest(before=before), self.assertRaisesRegex(RuntimeError, "variation"):
                check_continuation(log.replace(before, after), 1, 2)

    def test_each_branch_must_match_uninterrupted_run(self):
        for wrong in [self.restored.replace("12345678", "12345679"),
                      self.restored.replace("00000006", "00000007"),
                      self.restored.replace("14 ", "13 "),
                      self.restored.replace(self.first, ""),
                      self.restored.replace(self.second, "")]:
            with self.subTest(wrong=wrong), self.assertRaises(RuntimeError):
                check_continuation(self.control + self.restored + wrong + self.restored, 3, 2)
