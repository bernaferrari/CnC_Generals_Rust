import unittest

from check_match_handoff import check_frames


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
