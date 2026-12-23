"""Split Windows Cargo tests by target, keeping the existing CI observer."""

import argparse
import json
from pathlib import Path
import subprocess
import sys


COMMON = ["--locked", "--features", "cli-full"]
# Balance long tests against the cost of linking many small binaries.
CORE_TESTS = {"ann_e2e", "ann_recall", "install"}
PHASE_FLAGS = {"prepare": ["--no-run", "--timings"], "inventory": ["--", "--list"], "execute": []}


def commands(package, shard, phase):
    selection = []
    examples = []
    doctests = False
    for target in package["targets"]:
        kind, = target["kind"]
        name = target["name"]
        # Cargo's default test selection also checks examples and library docs.
        # Explicit --test/--example bypass test=false, so filter before naming them.
        if kind == "lib" and target["doctest"]:
            doctests = True
        if not target["test"]:
            if kind == "example":
                examples.extend(["--example", name])
            continue
        if kind not in ("lib", "bin", "test", "example", "bench"):
            raise ValueError(f"Unsupported test target {kind}: {name}")
        core = kind == "lib" or (kind == "test" and name in CORE_TESTS)
        if core == (shard == "core"):
            selection.append("--" + kind)
            if kind != "lib":
                selection.append(name)
    if not selection:
        raise ValueError(f"Empty Windows test shard: {shard}")

    plan = []
    if shard == "remaining" and examples and phase == "prepare":
        plan.append(("examples", ["cargo", "build", *COMMON, "--profile", "test", *examples]))
    test = ["cargo", "test", *COMMON]
    flags = PHASE_FLAGS[phase]
    # This shard runs many independent daemons. Limit competing test cases
    # on the same VM without changing concurrency inside each test.
    suite_flags = flags
    if shard == "remaining" and phase == "execute":
        suite_flags = ["--", "--test-threads=2"]
    plan.append(("cli-full", [*test, *selection, *suite_flags]))
    # --doc cannot be combined with target selectors or --no-run.
    if shard == "remaining" and doctests and phase != "prepare":
        plan.append(("doctests", [*test, "--doc", *flags]))
    return plan


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("shard", choices=("core", "remaining"))
    parser.add_argument("phase", choices=PHASE_FLAGS)
    args = parser.parse_args()
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version=1", "--no-deps", *COMMON]))
    # This repository has one package. Never silently omit a new workspace member.
    package, = metadata["packages"]
    observer = Path(__file__).with_name("observe-tests.py")
    for suite, command in commands(package, args.shard, args.phase):
        status = subprocess.call([sys.executable, observer, "--suite", suite,
                                  "--phase", args.phase, "--", *command])
        if status:
            return status
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
