"""Hang guards for functional checks of the built artifacts."""

import os


def watchdog_seconds(local: int) -> int:
    if any(os.getenv(key, "").lower() in ("true", "1") for key in ("CI", "GITHUB_ACTIONS")):
        return max(local, 5 * 60)
    return local
