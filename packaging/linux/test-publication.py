#!/usr/bin/env python3
"""Exercise GitHub Pages TUF publication with disposable signing keys."""

import base64
from datetime import datetime, timedelta, timezone
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import tempfile
from types import SimpleNamespace
from unittest.mock import patch
import unittest

from securesystemslib.signer import CryptoSigner
from tuf.api.metadata import Metadata

ROOT = Path(__file__).resolve().parents[2]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


init_root = load("init_tuf_root", ROOT / "packaging/linux/init-tuf-root.py")
stage_tuf = load("stage_tuf", ROOT / "packaging/linux/stage-tuf.py")
publish_tuf = load("publish_tuf", ROOT / "packaging/linux/publish-tuf.py")
publish_sparkle = load("publish_sparkle", ROOT / "packaging/macos/publish-sparkle.py")
tuf_fixture = load("tuf_fixture", ROOT / "packaging/linux/tuf-fixture.py")


class PublicationTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.keys = self.directory / "keys"
        init_root.initialise(self.keys)
        self.root = self.keys / "root.json"
        self.site = self.directory / "site"
        self.site.mkdir()
        self.release_assets = {}

    def artifact(self, version, arch="x86_64", machine=None):
        name = f"Elaris-{version}-linux-{arch}.AppImage"
        path = self.directory / name
        header = bytearray(64)
        header[:7] = b"\x7fELF\x02\x01\x01"
        header[8:11] = b"AI\x02"
        header[18:20] = {"x86_64": 62, "aarch64": 183}[machine or arch].to_bytes(2, "little")
        path.write_bytes(header + b"disposable non-executable fixture")
        self.release_assets[name] = (hashlib.sha256(path.read_bytes()).hexdigest(), path.stat().st_size)
        return path

    def stage(
        self, destination, artifact=None, previous=None, arch="x86_64", channel="beta",
        generation=1, root=None, targets_key=True,
    ):
        stage_tuf.stage(SimpleNamespace(
            destination=destination,
            root=root or self.root,
            targets=self.keys / "targets.pem" if targets_key else None,
            snapshot=self.keys / "snapshot.pem",
            timestamp=self.keys / "timestamp.pem",
            previous=previous,
            artifact=artifact,
            arch=arch,
            channel=channel,
            minimum_generation=generation,
        ))
        return destination

    def verify_release(self, name, digest, length):
        self.assertIn(name, self.release_assets)
        self.assertEqual(self.release_assets[name], (digest, length))

    def publish(self, repository, arch="x86_64", channel="beta", root=None):
        publish_tuf.publish(
            self.site, repository, root or self.root, arch, channel, self.verify_release
        )

    def timestamp(self, arch="x86_64", channel="beta"):
        path = self.site / "updates/linux" / channel / arch / "metadata/timestamp.json"
        return path.read_bytes()

    def test_local_fixture_labels_a_bare_pre_one_appimage_as_beta(self):
        artifact = self.artifact("0.1.0")
        repository = self.directory / "fixture"
        tuf_fixture.prepare(repository, artifact)
        targets = Metadata.from_file(str(repository / "metadata" / "1.targets.json")).signed
        custom = targets.targets[artifact.name].unrecognized_fields["custom"]
        self.assertEqual(custom["channel"], "beta")

    def test_release_order_uses_semver_prerelease_precedence(self):
        alpha = publish_tuf.version_key("Elaris-0.1.0-alpha.5-linux-x86_64.AppImage")
        beta = publish_tuf.version_key("Elaris-0.1.0-beta.1-linux-x86_64.AppImage")
        bare_beta = publish_tuf.version_key("Elaris-0.1.0-linux-x86_64.AppImage")
        stable = publish_tuf.version_key("Elaris-1.0.0-linux-x86_64.AppImage")
        self.assertLess(alpha, beta)
        self.assertLess(beta, bare_beta)
        self.assertLess(bare_beta, stable)
        self.assertTrue(publish_tuf.eligible("beta", "stable"))
        self.assertFalse(publish_tuf.eligible("stable", "beta"))
        self.assertFalse(publish_tuf.eligible("beta", "alpha"))

    def test_stage_rejects_generation_without_tuf_compatible_headroom(self):
        destination = self.directory / "unsupported-generation"
        with self.assertRaisesRegex(ValueError, "leaving room for metadata refreshes"):
            self.stage(
                destination,
                self.artifact("0.1.0-beta.1"),
                generation=stage_tuf.MAX_GENERATION + 1,
            )
        self.assertFalse(destination.exists())

    def test_refresh_can_increment_into_reserved_generation_headroom(self):
        first = self.stage(
            self.directory / "headroom-first",
            self.artifact("0.1.0-beta.1"),
            generation=stage_tuf.MAX_GENERATION,
        )
        second = self.stage(
            self.directory / "headroom-refresh",
            self.artifact("0.1.0-beta.2"),
            previous=first,
            generation=1,
        )
        timestamp = Metadata.from_file(str(second / "metadata/timestamp.json"))
        self.assertEqual(timestamp.signed.version, stage_tuf.MAX_GENERATION + 1)
        publish_tuf.verify_generation(second, self.root, "x86_64", "beta")
        self.publish(second)

        refreshed = self.stage(
            self.directory / "headroom-refresh-again",
            previous=second,
            generation=1,
        )
        refreshed_timestamp = Metadata.from_file(
            str(refreshed / "metadata/timestamp.json")
        )
        self.assertEqual(refreshed_timestamp.signed.version, stage_tuf.MAX_GENERATION + 2)
        self.publish(refreshed)

    def test_stage_rejects_previous_root_version_without_refresh_headroom(self):
        previous = self.stage(
            self.directory / "previous-generation", self.artifact("0.1.0-beta.1")
        )
        metadata = previous / "metadata"
        shutil.copyfile(self.root, metadata / "2.root.json")
        destination = self.directory / "invalid-root-generation"
        with self.assertRaisesRegex(ValueError, "filename does not match"):
            self.stage(destination, previous=previous, generation=2)
        self.assertFalse(destination.exists())

    def test_publisher_rejects_tuf_role_version_outside_supported_generation_range(self):
        repository = self.stage(
            self.directory / "unsupported-live-version", self.artifact("0.1.0-beta.1")
        )
        timestamp_path = repository / "metadata" / "timestamp.json"
        timestamp = Metadata.from_file(str(timestamp_path))
        timestamp.signed.version = publish_tuf.U64_MAX + 1
        root = Metadata.from_file(str(self.root))
        key_id = next(iter(root.signed.roles["timestamp"].keyids))
        signer = CryptoSigner.from_priv_key_uri(
            f"file2:{self.keys / 'timestamp.pem'}", root.signed.keys[key_id]
        )
        timestamp.sign(signer)
        timestamp.to_file(str(timestamp_path))

        with self.assertRaisesRegex(ValueError, "timestamp version"):
            publish_tuf.verify_generation(repository, self.root, "x86_64", "beta")

    def test_publisher_rejects_root_filename_outside_supported_generation_range(self):
        repository = self.stage(
            self.directory / "invalid-root-filename", self.artifact("0.1.0-beta.1")
        )
        metadata = repository / "metadata"
        shutil.copyfile(
            self.root,
            metadata / f"{publish_tuf.U64_MAX + 1}.root.json",
        )
        with self.assertRaisesRegex(ValueError, "root version"):
            publish_tuf.verify_root_chain(metadata, self.root)

    def test_github_asset_verification_requires_an_immutable_published_release(self):
        release = {
            "draft": False,
            "immutable": True,
            "assets": [{
                "name": "Elaris-0.1.0-beta.1-linux-x86_64.AppImage",
                "digest": "sha256:" + "a" * 64,
                "size": 123,
            }],
        }
        with patch.object(publish_tuf.subprocess, "check_output", return_value=json.dumps(release)):
            publish_tuf.verify_release(
                release["assets"][0]["name"], "a" * 64, 123, "obliqueco/elaris"
            )

        for invalid in [
            {**release, "draft": True},
            {**release, "immutable": False},
            {**release, "assets": []},
            {**release, "assets": [{**release["assets"][0], "digest": "sha256:" + "b" * 64}]},
            {**release, "assets": [{**release["assets"][0], "size": 124}]},
        ]:
            with self.subTest(invalid=invalid), patch.object(
                publish_tuf.subprocess, "check_output", return_value=json.dumps(invalid)
            ), self.assertRaises(ValueError):
                publish_tuf.verify_release(
                    release["assets"][0]["name"], "a" * 64, 123, "obliqueco/elaris"
                )

    def test_stage_rejects_noncanonical_release_filename_before_creating_destination(self):
        artifact = self.artifact("1.2.3")
        noncanonical = self.directory / "Elaris-01.2.3-linux-x86_64.AppImage"
        shutil.copyfile(artifact, noncanonical)
        destination = self.directory / "noncanonical-stage"
        with self.assertRaisesRegex(ValueError, "Unexpected AppImage name"):
            self.stage(destination, noncanonical)
        self.assertFalse(destination.exists())

    def test_beta_feed_accepts_beta_and_stable_but_never_alpha(self):
        beta = self.stage(self.directory / "beta", self.artifact("0.1.0"))
        self.publish(beta)
        stable = self.stage(
            self.directory / "stable-for-beta", self.artifact("1.0.0"), beta, generation=2
        )
        self.publish(stable)
        targets = Metadata.from_file(
            str(stable / "metadata" / "2.targets.json")
        ).signed.targets
        self.assertEqual(targets["Elaris-0.1.0-linux-x86_64.AppImage"].unrecognized_fields["custom"]["channel"], "beta")
        self.assertEqual(targets["Elaris-1.0.0-linux-x86_64.AppImage"].unrecognized_fields["custom"]["channel"], "stable")
        with self.assertRaisesRegex(ValueError, "not eligible"):
            self.stage(
                self.directory / "alpha-for-beta", self.artifact("0.1.0-alpha.1"), stable,
                generation=3,
            )

    def test_bootstrap_and_expiry_refresh_publish_timestamp_last(self):
        first = self.stage(self.directory / "first", self.artifact("0.1.0-beta.1"))
        self.publish(first)
        metadata = self.site / "updates/linux/beta/x86_64/metadata"
        initial_timestamp = (metadata / "timestamp.json").read_bytes()
        self.assertTrue((metadata / "1.root.json").is_file())
        self.assertTrue(any(metadata.glob("*.targets.json")))
        self.assertFalse((self.site / "updates/linux/beta/x86_64/targets").exists())

        refresh = self.stage(self.directory / "refresh", previous=first, generation=2)
        self.publish(refresh)
        current = (metadata / "timestamp.json").read_bytes()
        self.assertNotEqual(initial_timestamp, current)
        signed = Metadata.from_bytes(current).signed
        self.assertGreater(signed.version, 1)
        self.assertTrue((metadata / f"{signed.snapshot_meta.version}.snapshot.json").is_file())

    def test_refresh_without_targets_key_keeps_the_signed_targets_role(self):
        first = self.stage(self.directory / "first", self.artifact("0.1.0-beta.1"))
        self.publish(first)
        metadata = self.site / "updates/linux/beta/x86_64/metadata"
        targets = (first / "metadata/targets.json").read_bytes()

        refresh = self.stage(self.directory / "refresh", previous=first, generation=2, targets_key=False)
        self.publish(refresh)
        self.assertEqual((refresh / "metadata/targets.json").read_bytes(), targets)
        timestamp = Metadata.from_bytes((metadata / "timestamp.json").read_bytes()).signed
        snapshot = Metadata.from_file(str(metadata / f"{timestamp.snapshot_meta.version}.snapshot.json")).signed
        self.assertGreater(timestamp.version, 1)
        self.assertEqual(snapshot.meta["targets.json"].version, Metadata.from_bytes(targets).signed.version)
        publish_tuf.verify_fresh_generation(self.site / "updates/linux/beta/x86_64", Metadata.from_file(str(self.root)))

        release = self.stage(
            self.directory / "release", self.artifact("0.1.0-beta.2"), previous=refresh, generation=3,
        )
        self.publish(release)
        self.assertIn(
            "Elaris-0.1.0-beta.2-linux-x86_64.AppImage",
            Metadata.from_file(str(release / "metadata/targets.json")).signed.targets,
        )
        timestamp = Metadata.from_bytes((metadata / "timestamp.json").read_bytes()).signed
        self.assertEqual(timestamp.version, 3)

    def test_release_and_bootstrap_require_the_targets_key(self):
        with self.assertRaisesRegex(ValueError, "requires the targets key"):
            self.stage(self.directory / "bootstrap", self.artifact("0.1.0-beta.1"), targets_key=False)
        first = self.stage(self.directory / "first", self.artifact("0.1.0-beta.1"))
        with self.assertRaisesRegex(ValueError, "requires the targets key"):
            self.stage(
                self.directory / "release", self.artifact("0.1.0-beta.2"), previous=first,
                generation=2, targets_key=False,
            )

    def test_expired_live_timestamp_refreshes_after_versioned_roles_are_installed(self):
        first = self.stage(self.directory / "expired-live", self.artifact("0.1.0-beta.1"))
        self.publish(first)
        live_metadata = self.site / "updates/linux/beta/x86_64/metadata"
        live_timestamp_path = live_metadata / "timestamp.json"
        expired_timestamp = Metadata.from_file(str(live_timestamp_path))
        expired_timestamp.signed.expires = datetime.now(timezone.utc) - timedelta(seconds=1)
        root = Metadata.from_file(str(self.root))
        key_id = next(iter(root.signed.roles["timestamp"].keyids))
        signer = CryptoSigner.from_priv_key_uri(
            f"file2:{self.keys / 'timestamp.pem'}", root.signed.keys[key_id]
        )
        expired_timestamp.sign(signer)
        expired_timestamp.to_file(str(live_timestamp_path))
        self.assertTrue(expired_timestamp.signed.is_expired(datetime.now(timezone.utc)))

        candidate = self.stage(
            self.directory / "expired-live-refresh", previous=first, generation=2
        )
        write_timestamp = publish_tuf._write_timestamp

        def assert_roles_precede_pointer(path, source):
            self.assertTrue(Metadata.from_file(str(path)).signed.is_expired(datetime.now(timezone.utc)))
            timestamp = Metadata.from_file(str(source)).signed
            snapshot_path = path.parent / f"{timestamp.snapshot_meta.version}.snapshot.json"
            self.assertTrue(snapshot_path.is_file())
            snapshot = Metadata.from_file(str(snapshot_path)).signed
            targets_path = path.parent / f"{snapshot.meta['targets.json'].version}.targets.json"
            self.assertTrue(targets_path.is_file())
            write_timestamp(path, source)

        with patch.object(
            publish_tuf, "_write_timestamp", side_effect=assert_roles_precede_pointer
        ):
            self.publish(candidate)
        self.assertFalse(Metadata.from_file(str(live_timestamp_path)).signed.is_expired(datetime.now(timezone.utc)))

    def test_corrupt_target_is_rejected_without_publishing_metadata(self):
        repository = self.stage(self.directory / "corrupt", self.artifact("0.1.0-beta.1"))
        target = next((repository / "targets").iterdir())
        target.write_bytes(target.read_bytes() + b"corruption")
        with self.assertRaises(Exception):
            self.publish(repository)
        self.assertFalse(any((self.site / "updates").rglob("timestamp.json")))

    def test_pages_symlink_cannot_redirect_metadata_writes(self):
        repository = self.stage(self.directory / "symlink", self.artifact("0.1.0-beta.1"))
        outside = self.directory / "outside"
        outside.mkdir()
        (self.site / "updates").symlink_to(outside, target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "symlinks"):
            self.publish(repository)
        self.assertFalse(any(outside.rglob("timestamp.json")))

    def test_sparkle_publisher_rejects_symlinked_pages_tree(self):
        outside = self.directory / "outside-sparkle"
        outside.mkdir()
        (self.site / "updates").symlink_to(outside, target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "symlinks"):
            publish_sparkle.reject_update_symlinks(self.site)

    def test_sparkle_signing_key_matches_the_configured_appcast_public_key(self):
        private_key = self.directory / "sparkle-test-private-key"
        seed = bytes(range(32))
        private_key.write_text(base64.b64encode(seed).decode("ascii"), encoding="ascii")
        expected = publish_sparkle.public_key_for_private_key(private_key)
        self.assertEqual(len(base64.b64decode(expected, validate=True)), 32)

        wrong_public_key = base64.b64encode(bytes(reversed(range(32)))).decode("ascii")
        destination = self.site / "updates/macos/arm64/beta/appcast.xml"
        with self.assertRaisesRegex(ValueError, "does not match"):
            publish_sparkle.publish(
                self.site,
                self.directory / "not-read-appcast.xml",
                self.directory / "not-read.dmg",
                self.directory / "not-used-sdk",
                private_key,
                wrong_public_key,
                "https://obliqueco.github.io/elaris/updates/macos/arm64/beta/appcast.xml",
                expected,
                "https://obliqueco.github.io/elaris/updates/macos/arm64/beta/appcast.xml",
                "beta",
                "obliqueco/elaris",
            )
        self.assertFalse(destination.exists())

    def test_github_release_digest_mismatch_is_rejected_before_publication(self):
        repository = self.stage(self.directory / "tampered-release", self.artifact("0.1.0-beta.1"))
        name, (digest, length) = next(iter(self.release_assets.items()))
        self.release_assets[name] = ("0" * 64 if digest != "0" * 64 else "1" * 64, length)
        with self.assertRaises(AssertionError):
            self.publish(repository)
        self.assertFalse(any((self.site / "updates").rglob("timestamp.json")))

    def test_immutable_metadata_write_failure_never_leaves_a_partial_final_file(self):
        source = self.directory / "source.json"
        source.write_bytes(b"complete signed metadata")
        destination = self.site / "updates/linux/beta/x86_64/metadata/1.targets.json"

        def fail_after_partial_write(file, data):
            file.write(data[:5])
            raise OSError("injected short write")

        with patch.object(publish_tuf, "_write_and_sync", side_effect=fail_after_partial_write):
            with self.assertRaisesRegex(OSError, "short write"):
                publish_tuf._write_immutable(destination, source)
        self.assertFalse(destination.exists())
        self.assertEqual(list(destination.parent.glob(f".{destination.name}-*")), [])

    def test_expiry_at_the_final_timestamp_step_preserves_the_live_pointer(self):
        first = self.stage(self.directory / "expiry-first", self.artifact("0.1.0-beta.1"))
        self.publish(first)
        live_timestamp = self.timestamp()
        candidate = self.stage(
            self.directory / "expiry-refresh", previous=first, generation=2
        )
        original_check = publish_tuf.verify_fresh_generation
        expired = datetime.now(timezone.utc) + timedelta(days=2)

        def expired_at_commit(repository, root, now=None):
            return original_check(repository, root, expired)

        with patch.object(publish_tuf, "verify_fresh_generation", side_effect=expired_at_commit):
            with self.assertRaisesRegex(ValueError, "Expired timestamp"):
                self.publish(candidate)
        self.assertEqual(self.timestamp(), live_timestamp)

    def test_wrong_architecture_cannot_be_staged_or_published(self):
        artifact = self.artifact("0.1.0-beta.1", "aarch64", machine="x86_64")
        with self.assertRaisesRegex(ValueError, "wrong architecture"):
            self.stage(self.directory / "wrong-arch", artifact, arch="aarch64")

    def test_stable_feed_rejects_beta_release(self):
        with self.assertRaisesRegex(ValueError, "not eligible"):
            self.stage(
                self.directory / "beta-on-stable",
                self.artifact("0.1.0-beta.1"),
                channel="stable",
            )

    def test_equal_generation_cannot_replace_published_metadata(self):
        repository = self.stage(self.directory / "same", self.artifact("0.1.0-beta.1"))
        self.publish(repository)
        with self.assertRaisesRegex(ValueError, "newer or equal"):
            self.publish(repository)

    def test_stale_concurrent_generation_cannot_remove_a_published_target(self):
        baseline = self.stage(self.directory / "baseline", self.artifact("0.1.0-beta.1"))
        self.publish(baseline)
        candidate = self.stage(
            self.directory / "candidate", self.artifact("0.1.0-beta.2"), baseline, generation=10
        )
        stale_rival = self.stage(
            self.directory / "stale-rival", self.artifact("0.1.0-beta.3"), baseline, generation=11
        )
        self.publish(candidate)
        current_timestamp = self.timestamp()
        with self.assertRaisesRegex(ValueError, "removes or substitutes"):
            self.publish(stale_rival)
        self.assertEqual(self.timestamp(), current_timestamp)

    def test_tuf_root_rotation_keeps_sequential_root_chain(self):
        first = self.stage(self.directory / "root-one", self.artifact("0.1.0-beta.1"))
        self.publish(first)
        current = Metadata.from_file(str(self.root))
        current.signed.version += 1
        key = current.signed.keys[next(iter(current.signed.roles["root"].keyids))]
        signer = CryptoSigner.from_priv_key_uri(f"file2:{self.keys / 'root.pem'}", key)
        rotated = Metadata(current.signed)
        rotated.sign(signer)
        rotated.verify_delegate("root", rotated)
        root_two = self.directory / "root-two.json"
        rotated.to_file(str(root_two))
        next_repo = self.stage(
            self.directory / "root-two", self.artifact("0.1.0-beta.2"), first,
            generation=2, root=root_two,
        )
        self.publish(next_repo, root=root_two)
        metadata = self.site / "updates/linux/beta/x86_64/metadata"
        self.assertTrue((metadata / "1.root.json").is_file())
        self.assertTrue((metadata / "2.root.json").is_file())

    def test_multi_step_root_rotation_publishes_staged_intermediate_roots(self):
        first = self.stage(self.directory / "multi-root-one", self.artifact("0.1.0-beta.1"))
        self.publish(first)

        def rotate(source, version, destination):
            current = Metadata.from_file(str(source))
            current.signed.version = version
            key_id = next(iter(current.signed.roles["root"].keyids))
            signer = CryptoSigner.from_priv_key_uri(
                f"file2:{self.keys / 'root.pem'}", current.signed.keys[key_id]
            )
            rotated = Metadata(current.signed)
            rotated.sign(signer)
            rotated.verify_delegate("root", rotated)
            rotated.to_file(str(destination))
            return destination

        previous_metadata = first / "metadata"
        root_two = rotate(
            previous_metadata / "1.root.json", 2, self.directory / "multi-root-two.json"
        )
        shutil.copyfile(root_two, previous_metadata / "2.root.json")
        root_three = rotate(root_two, 3, self.directory / "multi-root-three.json")
        candidate = self.stage(
            self.directory / "multi-root-candidate",
            self.artifact("0.1.0-beta.2"),
            previous=first,
            generation=2,
            root=root_three,
        )

        self.publish(candidate, root=root_three)
        live_metadata = self.site / "updates/linux/beta/x86_64/metadata"
        for version in (1, 2, 3):
            self.assertEqual(
                (live_metadata / f"{version}.root.json").read_bytes(),
                (candidate / "metadata" / f"{version}.root.json").read_bytes(),
            )

    def test_root_rollback_after_a_valid_rotation_is_rejected(self):
        first = self.stage(self.directory / "rollback-first", self.artifact("0.1.0-beta.1"))
        self.publish(first)
        current = Metadata.from_file(str(self.root))
        current.signed.version += 1
        key = current.signed.keys[next(iter(current.signed.roles["root"].keyids))]
        signer = CryptoSigner.from_priv_key_uri(f"file2:{self.keys / 'root.pem'}", key)
        rotated = Metadata(current.signed)
        rotated.sign(signer)
        root_two = self.directory / "rollback-root-two.json"
        rotated.to_file(str(root_two))
        second = self.stage(
            self.directory / "rollback-second", self.artifact("0.1.0-beta.2"), first,
            generation=2, root=root_two,
        )
        self.publish(second, root=root_two)
        live_timestamp = self.timestamp()

        rollback = self.stage(
            self.directory / "rollback-attempt", self.artifact("0.1.0-beta.3"),
            generation=10, root=self.root,
        )
        with self.assertRaisesRegex(ValueError, "root rollback"):
            self.publish(rollback, root=self.root)
        self.assertEqual(self.timestamp(), live_timestamp)

    def test_expired_intermediate_root_does_not_block_a_fresh_rotated_root(self):
        metadata = self.directory / "root-chain"
        metadata.mkdir()
        root_one = Metadata.from_file(str(self.root))
        root_key = root_one.signed.keys[next(iter(root_one.signed.roles["root"].keyids))]
        signer = CryptoSigner.from_priv_key_uri(f"file2:{self.keys / 'root.pem'}", root_key)
        root_one.signed.expires = datetime.now(timezone.utc) - timedelta(days=1)
        root_one.sign(signer)
        root_one.to_file(str(metadata / "1.root.json"))

        root_two = Metadata.from_file(str(self.root))
        root_two.signed.version = 2
        root_two.signed.expires = datetime.now(timezone.utc) + timedelta(days=30)
        root_two.sign(signer)
        root_two_path = self.directory / "root-two-fresh.json"
        root_two.to_file(str(root_two_path))

        verified = publish_tuf.verify_root_chain(metadata, root_two_path)
        self.assertEqual(verified.signed.version, 2)


if __name__ == "__main__":
    unittest.main()
