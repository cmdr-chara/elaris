#!/usr/bin/env python3
"""Validate a signed TUF generation and add it to a GitHub Pages site tree."""

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from tuf.api.metadata import Metadata

from tuf_generation import MAX_GENERATION, U64_MAX, validate_generation

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
from elaris_cli.release_channel import release_channel as classify_release

MAX_METADATA = 1024 * 1024
TARGET = re.compile(
    r"Elaris-(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-(alpha|beta)\.([1-9]\d*))?-linux-(x86_64|aarch64)\.AppImage"
)
ROOT_NAME = re.compile(r"(0|[1-9]\d*)\.root\.json")


def version_key(name):
    match = TARGET.fullmatch(name)
    if not match:
        raise ValueError("Unexpected target name")
    major, minor, patch, channel, ordinal, _ = match.groups()
    prerelease = {"alpha": 0, "beta": 1, None: 2}[channel]
    return int(major), int(minor), int(patch), prerelease, int(ordinal or 0)


def eligible(feed, release):
    return feed == release or (feed == "beta" and release == "stable")


def read_role(path, root, role, *, require_fresh):
    if path.stat().st_size > MAX_METADATA:
        raise ValueError(f"Oversized {role}")
    metadata = Metadata.from_file(str(path))
    root.verify_delegate(role, metadata)
    validate_generation(
        metadata.signed.version, f"{role} version", allow_refresh_headroom=True
    )
    if require_fresh and metadata.signed.is_expired(datetime.now(timezone.utc)):
        raise ValueError(f"Expired {role}")
    return metadata.signed


def latest_root(metadata):
    versions = []
    for path in metadata.glob("*.root.json"):
        match = ROOT_NAME.fullmatch(path.name)
        if match:
            version = int(match.group(1))
            validate_generation(version, "root version", allow_refresh_headroom=True)
            versions.append((version, path))
    return max(versions, default=(0, None), key=lambda item: item[0])


def verify_root_chain(metadata_dir, configured_root):
    current = Metadata.from_file(str(configured_root))
    current.verify_delegate("root", current)
    validate_generation(current.signed.version, "configured root version")
    if current.signed.is_expired(datetime.now(timezone.utc)):
        raise ValueError("Configured TUF root has expired")
    versions = []
    for path in metadata_dir.glob("*.root.json"):
        match = ROOT_NAME.fullmatch(path.name)
        if match:
            version = int(match.group(1))
            validate_generation(version, "root version", allow_refresh_headroom=True)
            versions.append((version, path))
    if versions and max(versions, key=lambda item: item[0])[0] > current.signed.version:
        raise ValueError("Refusing a TUF root downgrade")
    if versions:
        version, path = min(versions, key=lambda item: item[0])
        previous = Metadata.from_file(str(path))
        if previous.signed.version != version:
            raise ValueError("Invalid initial TUF root version")
        previous.verify_delegate("root", previous)
        for next_version in range(version + 1, current.signed.version + 1):
            next_path = metadata_dir / f"{next_version}.root.json"
            candidate = current if next_version == current.signed.version else Metadata.from_file(str(next_path))
            if candidate.signed.version != next_version:
                raise ValueError("Missing sequential TUF root for rotation")
            previous.verify_delegate("root", candidate)
            candidate.verify_delegate("root", candidate)
            previous = candidate
    return current


def verify_generation(repository, root_path, arch, channel):
    if root_path.stat().st_size > MAX_METADATA:
        raise ValueError("Oversized trusted root")
    directory = repository / "metadata"
    root = verify_root_chain(directory, root_path)
    root_name = f"{root.signed.version}.root.json"
    if (directory / root_name).read_bytes() != root_path.read_bytes():
        raise ValueError("Staged root differs from configured trust root")
    timestamp_path = directory / "timestamp.json"
    timestamp = read_role(timestamp_path, root, "timestamp", require_fresh=True)
    snapshot_path = directory / f"{timestamp.snapshot_meta.version}.snapshot.json"
    with snapshot_path.open("rb") as file:
        timestamp.snapshot_meta.verify_length_and_hashes(file)
    snapshot = read_role(snapshot_path, root, "snapshot", require_fresh=True)
    target_role = snapshot.meta["targets.json"]
    targets_path = directory / f"{target_role.version}.targets.json"
    with targets_path.open("rb") as file:
        target_role.verify_length_and_hashes(file)
    targets = read_role(targets_path, root, "targets", require_fresh=True)
    if snapshot.version != timestamp.snapshot_meta.version or targets.version != target_role.version:
        raise ValueError("Staged role versions disagree")
    if not targets.targets:
        raise ValueError("An update feed must contain an authenticated release")

    files = {}
    for path in sorted(directory.glob("*.root.json")):
        if ROOT_NAME.fullmatch(path.name):
            files[f"metadata/{path.name}"] = path
    versions = {}
    missing = {}
    for name, target in targets.targets.items():
        match = TARGET.fullmatch(name)
        custom = target.unrecognized_fields.get("custom", {})
        if not match:
            raise ValueError("Unexpected target name")
        major, minor, patch, prerelease, ordinal, cpu = match.groups()
        version = f"{major}.{minor}.{patch}" + (f"-{prerelease}.{ordinal}" if prerelease else "")
        release_channel = classify_release(version)
        if cpu != arch or not eligible(channel, release_channel) or custom != {
            "platform": "linux", "architecture": arch,
            "channel": release_channel, "version": version,
        }:
            raise ValueError("Target metadata does not match the destination repository")
        if not 0 < target.length <= 2 * 1024 * 1024 * 1024:
            raise ValueError("Invalid target length")
        for stored in target.get_prefixed_paths():
            if Path(stored).name != stored:
                raise ValueError("Invalid target path")
            path = repository / "targets" / stored
            if not path.is_file():
                missing[stored] = (name, target.length, target.hashes["sha256"])
                continue
            with path.open("rb") as file:
                target.verify_length_and_hashes(file)
                file.seek(0)
                header = file.read(20)
            machine = {"x86_64": 62, "aarch64": 183}[arch]
            if (header[:7] != b"\x7fELF\x02\x01\x01" or header[8:11] != b"AI\x02"
                    or int.from_bytes(header[18:20], "little") != machine):
                raise ValueError("Artifact architecture does not match its metadata")
        versions[name] = (target.length, target.hashes["sha256"])

    for path in (snapshot_path, targets_path):
        files[f"metadata/{path.name}"] = path
    return root, timestamp, timestamp_path, files, versions, missing


def verify_prior(current_dir, root):
    metadata = current_dir / "metadata"
    timestamp_path = metadata / "timestamp.json"
    if not timestamp_path.exists():
        return None
    old_root_version, old_root_path = latest_root(metadata)
    if old_root_path is None:
        raise ValueError("Published TUF repository is missing its root")
    old_root = Metadata.from_file(str(old_root_path))
    old_root.verify_delegate("root", old_root)
    if old_root.signed.version != old_root_version:
        raise ValueError("Published root filename does not match its signed version")
    old_timestamp = read_role(timestamp_path, old_root, "timestamp", require_fresh=False)
    old_snapshot_path = metadata / f"{old_timestamp.snapshot_meta.version}.snapshot.json"
    old_snapshot_raw = old_snapshot_path.read_bytes()
    old_timestamp.snapshot_meta.verify_length_and_hashes(old_snapshot_raw)
    old_snapshot = read_role(old_snapshot_path, old_root, "snapshot", require_fresh=False)
    old_targets_ref = old_snapshot.meta["targets.json"]
    old_targets_path = metadata / f"{old_targets_ref.version}.targets.json"
    old_targets_raw = old_targets_path.read_bytes()
    old_targets_ref.verify_length_and_hashes(old_targets_raw)
    old_targets = read_role(old_targets_path, old_root, "targets", require_fresh=False)
    if old_targets.version != old_targets_ref.version:
        raise ValueError("Published TUF target version is inconsistent")
    return old_root_version, old_root, old_timestamp, old_snapshot, old_targets


def verify_live_root_transition(metadata_dir, old_root, candidate_root):
    old_version = old_root.signed.version
    new_version = candidate_root.signed.version
    if new_version < old_version:
        raise ValueError("Refusing a TUF root rollback")
    if new_version == old_version:
        if candidate_root.to_bytes() != old_root.to_bytes():
            raise ValueError("TUF root bytes changed without a version increment")
        return

    previous = old_root
    for version in range(old_version + 1, new_version + 1):
        path = metadata_dir / f"{version}.root.json"
        candidate = (
            candidate_root
            if version == new_version
            else Metadata.from_file(str(path))
        )
        if candidate.signed.version != version:
            raise ValueError("Missing sequential TUF root for rotation")
        previous.verify_delegate("root", candidate)
        candidate.verify_delegate("root", candidate)
        previous = candidate


def verify_fresh_generation(repository, root, now=None):
    now = now or datetime.now(timezone.utc)
    metadata = repository / "metadata"
    timestamp = read_role(metadata / "timestamp.json", root, "timestamp", require_fresh=False)
    if timestamp.is_expired(now):
        raise ValueError("Expired timestamp")
    snapshot_path = metadata / f"{timestamp.snapshot_meta.version}.snapshot.json"
    with snapshot_path.open("rb") as file:
        timestamp.snapshot_meta.verify_length_and_hashes(file)
    snapshot = read_role(snapshot_path, root, "snapshot", require_fresh=False)
    if snapshot.is_expired(now):
        raise ValueError("Expired snapshot")
    targets_ref = snapshot.meta["targets.json"]
    targets_path = metadata / f"{targets_ref.version}.targets.json"
    with targets_path.open("rb") as file:
        targets_ref.verify_length_and_hashes(file)
    targets = read_role(targets_path, root, "targets", require_fresh=False)
    if targets.is_expired(now):
        raise ValueError("Expired targets")


def _write_and_sync(file, data):
    file.write(data)
    file.flush()
    os.fsync(file.fileno())


def _sync_directory(path):
    directory = os.open(path, os.O_RDONLY)
    try:
        os.fsync(directory)
    finally:
        os.close(directory)


def _write_immutable(path, source):
    path.parent.mkdir(parents=True, exist_ok=True)
    data = source.read_bytes()
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(
            dir=path.parent, prefix=f".{path.name}-", delete=False
        ) as file:
            temporary = Path(file.name)
            _write_and_sync(file, data)
        try:
            os.link(temporary, path)
            _sync_directory(path.parent)
        except FileExistsError:
            if path.read_bytes() != data:
                raise ValueError(
                    f"Immutable metadata already exists with different bytes: {path.name}"
                )
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def _write_timestamp(path, source):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(
            dir=path.parent, prefix=".timestamp-", delete=False
        ) as file:
            temporary = Path(file.name)
            file.write(source.read_bytes())
            file.flush()
            os.fsync(file.fileno())
        os.replace(temporary, path)
        _sync_directory(path.parent)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def reject_update_symlinks(site):
    updates = site / "updates"
    if updates.is_symlink():
        raise ValueError("The Pages update tree cannot contain symlinks")
    if updates.exists():
        for path in updates.rglob("*"):
            if path.is_symlink():
                raise ValueError("The Pages update tree cannot contain symlinks")


def publish(site, repository, root_path, arch, channel, verify_release):
    reject_update_symlinks(site)
    root, timestamp, timestamp_path, files, versions, _missing = verify_generation(
        repository, root_path, arch, channel
    )
    current = site / "updates" / "linux" / channel / arch
    metadata = current / "metadata"
    previous = verify_prior(current, root)
    if previous is not None:
        old_root_version, old_root, old_timestamp, old_snapshot, old_targets = previous
        if old_root_version != old_root.signed.version:
            raise ValueError("Published root version is inconsistent")
        verify_live_root_transition(repository / "metadata", old_root, root)
        if timestamp.version <= old_timestamp.version:
            raise ValueError("Refusing to overwrite newer or equal live metadata")
        targets_version = snapshot_targets_version(repository, timestamp)
        # A refresh without the targets key keeps the published targets role byte for byte.
        unchanged_targets = targets_version == old_targets.version and (
            (repository / "metadata" / f"{targets_version}.targets.json").read_bytes()
            == (metadata / f"{targets_version}.targets.json").read_bytes()
        )
        if (timestamp.snapshot_meta.version <= old_snapshot.version
                or (targets_version <= old_targets.version and not unchanged_targets)):
            raise ValueError("Refusing to overwrite newer or equal snapshot and targets metadata")
        prior_versions = {
            name: (target.length, target.hashes["sha256"])
            for name, target in old_targets.targets.items()
        }
        if any(versions.get(name) != identity for name, identity in prior_versions.items()):
            raise ValueError("The generation removes or substitutes a previously published binary")
        new_names = set(versions) - set(prior_versions)
        if new_names and min(map(version_key, new_names)) <= max(map(version_key, prior_versions)):
            raise ValueError("A new target is not newer than the current feed")
    for name, (length, sha256) in versions.items():
        verify_release(name, sha256, length)

    for name, source in files.items():
        if name == "metadata/timestamp.json":
            continue
        _write_immutable(metadata / Path(name).name, source)
    # The Pages deployment uploads a complete repository snapshot after all channels pass.
    # Timestamp is written last within the prepared snapshot; TUF clients fail closed on a
    # mixed CDN generation because every versioned role is hash-bound from this pointer.
    verify_fresh_generation(repository, root)
    _write_timestamp(metadata / "timestamp.json", timestamp_path)
    (site / ".nojekyll").touch(exist_ok=True)


def snapshot_targets_version(repository, timestamp):
    path = repository / "metadata" / f"{timestamp.snapshot_meta.version}.snapshot.json"
    return Metadata.from_file(str(path)).signed.meta["targets.json"].version


def verify_release(name, sha256, length, repo):
    version = name.removeprefix("Elaris-").rsplit("-linux-", 1)[0]
    tag = "v" + version
    release = json.loads(subprocess.check_output([
        "gh", "api", f"repos/{repo}/releases/tags/{tag}"
    ], text=True))
    if release.get("draft") or not release.get("immutable"):
        raise ValueError("The target must be in a published immutable GitHub Release")
    asset = next((item for item in release.get("assets", []) if item.get("name") == name), None)
    if not asset or asset.get("digest") != f"sha256:{sha256}" or asset.get("size") != length:
        raise ValueError("GitHub Release asset digest or size differs from signed TUF metadata")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repository", type=Path)
    parser.add_argument("site", type=Path)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--arch", choices=["x86_64", "aarch64"], required=True)
    parser.add_argument("--channel", choices=["beta", "stable"], required=True)
    parser.add_argument("--github-repository", default="obliqueco/elaris")
    parser.add_argument("--publish", action="store_true")
    args = parser.parse_args()
    if args.publish:
        if os.environ.get("ELARIS_ENABLE_PUBLIC_UPDATES") != "approved":
            parser.error("publication requires the protected public-update opt-in")
        publish(
            args.site, args.repository, args.root, args.arch, args.channel,
            lambda name, sha, length: verify_release(name, sha, length, args.github_repository),
        )
    else:
        result = verify_generation(args.repository, args.root, args.arch, args.channel)
        print("Verified the signed TUF generation. No files were published.")
