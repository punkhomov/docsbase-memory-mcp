"""Emit the GitHub Actions job output for the tested checkout and event base."""

import os
from pathlib import PurePosixPath
import subprocess
import sys


ROOT_DOCS = {"AGENTS.md", "README.md", "README.ru.md", "CHANGELOG.md", "SECURITY.md"}


def is_prose(name):
    path = PurePosixPath(name)
    return name in ROOT_DOCS or (
        path.suffix == ".md"
        and (path.parent == PurePosixPath("docs") or path.is_relative_to("docs/specs"))
    )


if __name__ == "__main__":
    # Treat renames as delete/add so moving code into docs still runs native CI.
    diff = subprocess.run(
        ["git", "diff", "--name-only", "-z", "--no-renames", "--no-ext-diff",
         "--ignore-submodules=none", sys.argv[1], "HEAD", "--"],
        stdout=subprocess.PIPE,
    )
    docs_only = diff.returncode == 0 and all(
        is_prose(os.fsdecode(name)) for name in diff.stdout.split(b"\0") if name
    )
    print("docs_only=true" if docs_only else "docs_only=false")
