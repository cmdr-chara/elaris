#!/usr/bin/env python3
"""Stage one signed Linux TUF generation. This command never publishes."""

import argparse
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
import fcntl
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile

from securesystemslib.signer import CryptoSigner
from tuf.api.metadata import MetaFile, Metadata, Snapshot, TargetFile, Targets, Timestamp

from tuf_generation import MAX_GENERATION, validate_generation

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
from elaris_cli.release_channel import release_channel as classify_release

ROLES = ("targets", "snapshot", "timestamp")
TARGETS_LIFETIME = timedelta(days=180)
TARGETS_RENEWAL_NOTICE = timedelta(days=30)
NAME = re.compile(
    r"Elaris-((?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)"
    r"(?:-(?:alpha|beta)\.[1-9]\d*)?)-linux-(x86_64|aarch64)\.AppImage"
)


def version_key(version):
    match = re.fullmatch(
        r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
        r"(?:-(alpha|beta)\.([1-9]\d*))?",
        version,
    )
    if not match:
        raise ValueError("Unsupported semantic release version")
    major, minor, patch, pre, ordinal = match.groups()
    return int(major), int(minor), int(patch), {"alpha": 0, "beta": 1, None: 2}[pre], int(ordinal or 0)


def eligible(feed_channel, release_channel):
    return release_channel == feed_channel or (feed_channel == "beta" and release_channel == "stable")


@contextmanager
def workspace_lock(previous, destination):
    directory = (previous if previous else destination).parent
    fd = os.open(directory / ".elaris-tuf.lock", os.O_CREAT | os.O_NOFOLLOW | os.O_RDWR, 0o600)
    with os.fdopen(fd):
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


def stage(args):
    validate_generation(args.minimum_generation, "minimum generation")
    if args.destination.exists():
        raise ValueError("The staging destination must be new")
    root = Metadata.from_file(str(args.root))
    root.verify_delegate("root", root)
    validate_generation(root.signed.version, "trusted root version")
    now = datetime.now(timezone.utc)
    if root.signed.is_expired(now):
        raise ValueError("Trusted root has expired")
    renew_targets = args.targets is not None
    if not renew_targets and (args.artifact or not args.previous):
        raise ValueError("Signing a release or a new repository requires the targets key")
    keys = {}
    for role in ROLES:
        if role == "targets" and not renew_targets:
            continue
        public_ids = root.signed.roles[role].keyids
        if len(public_ids) != 1 or root.signed.roles[role].threshold != 1:
            raise ValueError(f"The staging tool requires one signing key for {role}")
        keys[role] = CryptoSigner.from_priv_key_uri(
            f"file2:{getattr(args, role).resolve()}", root.signed.keys[public_ids[0]]
        )

    def signed(role, metadata):
        wrapper = Metadata(metadata)
        wrapper.sign(keys[role])
        root.verify_delegate(role, wrapper)
        return wrapper.to_bytes()

    with workspace_lock(args.previous, args.destination):
        versions = dict.fromkeys(ROLES, 0)
        targets = {}
        prior_root = None
        prior_targets = None
        if args.previous:
            metadata = args.previous / "metadata"
            root_files = []
            for path in metadata.glob("*.root.json"):
                version = int(path.name.split(".", 1)[0])
                validate_generation(
                    version, "previous root version", allow_refresh_headroom=True
                )
                root_files.append((version, path))
            root_files.sort(key=lambda item: item[0])
            if not root_files:
                raise ValueError("Previous repository is missing its trusted root")
            previous_root = Metadata.from_file(str(root_files[-1][1]))
            previous_root.verify_delegate("root", previous_root)
            if previous_root.signed.version != root_files[-1][0]:
                raise ValueError("Previous root filename does not match its signed version")
            if previous_root.signed.version > root.signed.version:
                raise ValueError("Refusing a TUF root downgrade")
            if previous_root.signed.version == root.signed.version:
                if previous_root.to_bytes() != root.to_bytes():
                    raise ValueError("TUF root bytes changed without a version increment")
            else:
                rotation_root = previous_root
                for next_version in range(previous_root.signed.version + 1, root.signed.version + 1):
                    next_path = metadata / f"{next_version}.root.json"
                    candidate = root if next_version == root.signed.version else Metadata.from_file(str(next_path))
                    if candidate.signed.version != next_version:
                        raise ValueError("Missing sequential TUF root for rotation")
                    rotation_root.verify_delegate("root", candidate)
                    candidate.verify_delegate("root", candidate)
                    rotation_root = candidate
            prior_roles = {}
            reference = None
            for role in reversed(ROLES):
                if reference and root.signed.consistent_snapshot:
                    path = metadata / f"{reference.version}.{role}.json"
                else:
                    path = metadata / f"{role}.json"
                if reference:
                    with path.open("rb") as stream:
                        reference.verify_length_and_hashes(stream)
                prior = Metadata.from_file(str(path))
                previous_root.verify_delegate(role, prior)
                if role == "targets":
                    prior_targets = path.read_bytes()
                if reference and reference.version != prior.signed.version:
                    raise ValueError(f"Previous {role} version does not match its signed reference")
                validate_generation(
                    prior.signed.version,
                    f"previous {role} version",
                    allow_refresh_headroom=True,
                )
                prior_roles[role] = prior.signed
                versions[role] = prior.signed.version
                if role == "timestamp":
                    reference = prior.signed.snapshot_meta
                elif role == "snapshot":
                    reference = prior.signed.meta["targets.json"]
            targets = dict(prior_roles["targets"].targets)
            for name, item in targets.items():
                custom = item.unrecognized_fields.get("custom", {})
                if custom.get("architecture") != args.arch or not eligible(args.channel, custom.get("channel")):
                    raise ValueError(f"Previous repository has a foreign target: {name}")
        artifact = args.artifact
        if artifact:
            match = NAME.fullmatch(artifact.name)
            if not match:
                raise ValueError("Unexpected AppImage name")
            version, arch = match.groups()
            release_channel = classify_release(version)
            if not eligible(args.channel, release_channel) or arch != args.arch:
                raise ValueError("Artifact is not eligible for the requested channel and architecture")
            with artifact.open("rb") as stream:
                header = stream.read(20)
            if (not header.startswith(b"\x7fELF\x02\x01\x01") or header[8:11] != b"AI\x02"
                    or int.from_bytes(header[18:20], "little") != {"x86_64": 62, "aarch64": 183}[arch]):
                raise ValueError("Artifact runtime has the wrong architecture or format")
            if targets and version_key(version) <= max(
                version_key(target.unrecognized_fields["custom"]["version"]) for target in targets.values()
            ):
                raise ValueError("Artifact version is not newer than the previous generation")
            target = TargetFile.from_file(artifact.name, str(artifact), ["sha256"])
            if not 0 < target.length <= 2 * 1024 * 1024 * 1024:
                raise ValueError("Artifact exceeds the updater size limit")
            target.unrecognized_fields["custom"] = {
                "platform": "linux", "architecture": arch, "channel": release_channel, "version": version,
            }
            targets[artifact.name] = target
        elif not targets:
            raise ValueError("A refresh requires an existing signed repository")
        if versions["targets"] == 0 and args.previous:
            raise ValueError("A previous repository must have a versioned targets role")

        generation = max(max(versions.values()) + 1, args.minimum_generation)
        validate_generation(generation, allow_refresh_headroom=True)
        with tempfile.TemporaryDirectory(dir=args.destination.parent) as directory:
            output = Path(directory) / "repository"
            metadata = output / "metadata"
            metadata.mkdir(parents=True)
            if args.previous:
                for item in (args.previous / "metadata").glob("*.json"):
                    shutil.copy2(item, metadata)
            (output / "targets").mkdir()
            if artifact:
                names = target.get_prefixed_paths() if root.signed.consistent_snapshot else [target.path]
                for name in names:
                    shutil.copyfile(artifact, output / "targets" / name)
                    with (output / "targets" / name).open("rb") as stream:
                        target.verify_length_and_hashes(stream)
            for entry in targets.values():
                names = entry.get_prefixed_paths() if root.signed.consistent_snapshot else [entry.path]
                for name in names:
                    if Path(name).name != name:
                        raise ValueError("Expected a single-component AppImage name")
                    path = output / "targets" / name
                    if not path.is_file():
                        continue
                    with path.open("rb") as stream:
                        entry.verify_length_and_hashes(stream)
            shutil.copyfile(args.root, metadata / f"{root.signed.version}.root.json")
            if renew_targets:
                targets_version = generation
                target_role = signed("targets", Targets(
                    version=generation, expires=now + TARGETS_LIFETIME, targets=targets,
                ))
            else:
                # Without the targets key, a refresh keeps the signed targets role and re-signs the roles above it.
                prior = prior_roles["targets"]
                if prior.is_expired(now):
                    raise ValueError("Previous targets metadata has expired; renew it with the targets key")
                if prior.expires - now < TARGETS_RENEWAL_NOTICE:
                    print(
                        f"::warning::{args.channel}/{args.arch} targets metadata expires {prior.expires:%Y-%m-%d}; "
                        "renew it from a reviewed publication run.",
                        file=sys.stderr,
                    )
                targets_version = prior.version
                target_role = prior_targets
            snapshot = signed("snapshot", Snapshot(
                version=generation, expires=now + timedelta(days=7),
                meta={"targets.json": MetaFile.from_data(targets_version, target_role, ["sha256"])},
            ))
            timestamp = signed("timestamp", Timestamp(
                version=generation, expires=now + timedelta(days=1),
                snapshot_meta=MetaFile.from_data(generation, snapshot, ["sha256"]),
            ))
            for role, data in zip(ROLES, (target_role, snapshot, timestamp)):
                (metadata / f"{role}.json").write_bytes(data)
                if role == "targets" and not renew_targets:
                    continue
                if root.signed.consistent_snapshot and role != "timestamp":
                    (metadata / f"{generation}.{role}.json").write_bytes(data)
            output.rename(args.destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--channel", required=True, choices=["alpha", "beta", "stable"])
    parser.add_argument("--arch", required=True, choices=["x86_64", "aarch64"])
    parser.add_argument("--artifact", type=Path)
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--minimum-generation", type=int, default=1)
    parser.add_argument("--targets", type=Path, help="private PEM file; omit to refresh without re-signing targets")
    for name in ROLES[1:]:
        parser.add_argument(f"--{name}", type=Path, required=True, help="private PEM file")
    stage(parser.parse_args())
