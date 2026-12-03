import unittest

from run_rust_unit_sweep import suite_result


class SuiteResultTests(unittest.TestCase):
    def test_uses_the_parent_failure_list(self):
        output = (
            "running 2 tests\n"
            "failures:\n    inner::test\n\n"
            "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; "
            "10 filtered out; finished in 0.00s\n"
            "failures:\n    outer::test\n\n"
            "test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; "
            "0 filtered out; finished in 0.01s\n"
        )
        counts, failures = suite_result(output)
        self.assertEqual({"passed": 1, "failed": 1, "ignored": 0, "filtered": 0}, counts)
        self.assertEqual(["outer::test"], failures)

    def test_incomplete_output_has_no_result(self):
        with self.assertRaisesRegex(ValueError, "did not complete"):
            suite_result("running 2 tests\ntest first ... ok\n")

    def test_missing_failure_names_are_an_error(self):
        output = (
            "failures:\n    one::test\n\n"
            "test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; "
            "0 filtered out; finished in 0.00s\n"
        )
        with self.assertRaisesRegex(ValueError, "disagree"):
            suite_result(output)
