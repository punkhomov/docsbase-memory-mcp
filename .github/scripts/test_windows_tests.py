import unittest

from windows_tests import commands


def target(kind, name, *, test=True, doctest=False):
    return {"kind": [kind], "name": name, "test": test, "doctest": doctest}


PACKAGE = {"targets": [
    target("lib", "memory", doctest=True),
    target("bin", "docsbase"),
    target("test", "ann_e2e"),
    target("test", "ann_recall"),
    target("test", "install"),
    target("test", "future"),
    target("test", "artifact", test=False),
    target("test", "perf_budget", test=False),
    target("bench", "search", test=False),
    target("custom-build", "build-script-build", test=False),
]}
TEST = ["cargo", "test", "--locked", "--features", "cli-full"]


class WindowsTests(unittest.TestCase):
    def test_every_phase_partitions_enabled_targets_and_preserves_doctests(self):
        for phase, flags in [
            ("prepare", ["--no-run", "--timings"]),
            ("inventory", ["--", "--list"]),
            ("execute", []),
        ]:
            with self.subTest(phase=phase):
                core = TEST + ["--lib", "--test", "ann_e2e", "--test", "ann_recall",
                               "--test", "install"]
                self.assertEqual(commands(PACKAGE, "core", phase), [("cli-full", core + flags)])
                other = TEST + ["--bin", "docsbase", "--test", "future"]
                limits = ["--", "--test-threads=2"] if phase == "execute" else flags
                expected = [("cli-full", other + limits)]
                if phase != "prepare":
                    expected.append(("doctests", TEST + ["--doc"] + flags))
                self.assertEqual(commands(PACKAGE, "remaining", phase), expected)

    def test_examples_keep_compile_only_and_test_modes_separate(self):
        package = {"targets": [
            target("bin", "install"),
            target("example", "usage", test=False),
            target("example", "tested"),
        ]}
        args = TEST + ["--bin", "install", "--example", "tested"]
        self.assertEqual(commands(package, "remaining", "prepare"), [
            ("examples", ["cargo", "build", "--locked", "--features", "cli-full",
                          "--profile", "test", "--example", "usage"]),
            ("cli-full", args + ["--no-run", "--timings"]),
        ])
        self.assertEqual(commands(package, "remaining", "execute"), [
            ("cli-full", args + ["--", "--test-threads=2"]),
        ])

    def test_empty_or_unknown_selection_cannot_fall_back_to_all_tests(self):
        for shard, targets in [
            ("remaining", [target("lib", "memory")]),
            ("core", [target("bin", "docsbase")]),
            ("remaining", [target("unknown", "future")]),
        ]:
            with self.subTest(shard=shard, targets=targets), self.assertRaises(ValueError):
                commands({"targets": targets}, shard, "execute")
