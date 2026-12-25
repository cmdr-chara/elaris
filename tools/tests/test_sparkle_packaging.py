"""Tests for the Sparkle bundle-version allocator."""

import hashlib
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "packaging/macos"))
import sparkle
from sparkle import build_version


class SparkleVersionTests(unittest.TestCase):
    def test_versions_increase_across_channels_and_core_versions(self):
        ordered = [
            "0.1.0-alpha.5", "0.1.0-alpha.6", "0.1.0-alpha.10", "0.1.0-beta.1",
            "0.1.0", "0.1.1-alpha.1", "0.2.0-alpha.1", "1.0.0-alpha.1",
        ]
        mapped = [tuple(map(int, build_version(version).split("."))) for version in ordered]
        self.assertEqual(mapped, sorted(set(mapped)))

    def test_invalid_or_exhausted_version_components_are_rejected(self):
        for version in ("0.1.0-nightly.1", "0.1.0-alpha.0", "0.1.0-beta.40", "0.100.0", "99.99.0", "0.1.0+local"):
            with self.subTest(version=version), self.assertRaises(ValueError):
                build_version(version)


class SparkleFetchTests(unittest.TestCase):
    def test_cached_archive_with_the_wrong_digest_is_discarded_before_extraction(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(sparkle.subprocess, "run") as run:
            cache = Path(directory) / "cache"
            cache.mkdir()
            archive = cache / f"Sparkle-{sparkle.VERSION}.tar.xz"
            archive.write_bytes(b"modified archive")
            destination = Path(directory) / "sdk"
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                sparkle.fetch(destination, cache)
            run.assert_not_called()
            self.assertFalse(archive.exists())
            self.assertFalse(destination.exists())

    def test_verified_cached_archive_is_extracted_without_downloading(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(sparkle.subprocess, "run") as run:
            cache = Path(directory) / "cache"
            cache.mkdir()
            archive = cache / f"Sparkle-{sparkle.VERSION}.tar.xz"
            archive.write_bytes(b"pinned archive")
            digest = hashlib.sha256(b"pinned archive").hexdigest()
            with patch.object(sparkle, "SHA256", digest):
                sparkle.fetch(Path(directory) / "sdk", cache)
            self.assertEqual([call.args[0][0] for call in run.call_args_list], ["tar"])
