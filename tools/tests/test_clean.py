# SPDX-License-Identifier: GPL-3.0-only

import os
import tempfile
import time
import unittest
from pathlib import Path
from typing import Optional
from unittest import mock

from elaris_cli import clean


class StaleCacheTests(unittest.TestCase):
    def test_only_caches_older_than_the_cutoff_are_reported(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            incremental = root / "target" / "debug" / "incremental"
            old, fresh = incremental / "elaris-old", incremental / "elaris-fresh"
            old.mkdir(parents=True)
            fresh.mkdir()
            (incremental / "stray-file").write_text("")
            ten_days_ago = time.time() - 10 * 86400
            os.utime(old, (ten_days_ago, ten_days_ago))
            self.assertEqual(clean.stale_incremental_caches(7, root=root), [old])
            self.assertEqual(clean.stale_incremental_caches(30, root=root), [])

    def test_no_target_folder_means_nothing_to_remove(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(clean.stale_incremental_caches(7, root=Path(tmp)), [])


class AutoCleanTests(unittest.TestCase):
    def run_auto_clean(self, command: str, roll: float, gib: float, env: Optional[dict] = None) -> mock.Mock:
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "target").mkdir()
            with mock.patch.dict(os.environ, env or {}), \
                    mock.patch.object(clean, "directory_kib", return_value=int(gib * 2**20)), \
                    mock.patch.object(clean.subprocess, "run", return_value=mock.Mock(returncode=0)) as run:
                clean.maybe_auto_clean(command, roll=roll, root=Path(tmp))
                return run

    def test_a_winning_roll_on_a_big_target_runs_cargo_clean(self) -> None:
        run = self.run_auto_clean("build", roll=0.0, gib=100)
        self.assertEqual(run.call_args.args[0], ("cargo", "clean"))

    def test_a_losing_roll_never_cleans(self) -> None:
        self.run_auto_clean("build", roll=0.99, gib=100).assert_not_called()

    def test_a_small_target_is_left_alone(self) -> None:
        self.run_auto_clean("build", roll=0.0, gib=1).assert_not_called()

    def test_commands_that_do_not_build_are_skipped(self) -> None:
        self.run_auto_clean("clean", roll=0.0, gib=100).assert_not_called()

    def test_zero_chance_turns_it_off(self) -> None:
        env = {clean.AUTO_CLEAN_CHANCE_ENV: "0"}
        self.run_auto_clean("build", roll=0.0, gib=100, env=env).assert_not_called()


if __name__ == "__main__":
    unittest.main()
