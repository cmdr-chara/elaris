#!/usr/bin/env python3
"""Fetch the pinned Sparkle SDK and configure an unsigned Elaris bundle."""

from __future__ import annotations

import argparse
import base64
import hashlib
import plistlib
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

VERSION = "2.11.1"
SHA256 = "d1ab0b72bb04127d1bc3c530a65521a69399149c772d18937e4b5a18a73ade98"
FRAMEWORK = "Sparkle.framework"
PRODUCTION_ID = "org.elarisbrowser.Elaris"
FIXTURE_ID = "org.elarisbrowser.Elaris.SparkleFixture"


def fetch(destination: Path, archive_cache: Path | None = None) -> None:
    """Extract the pinned SDK, verifying the archive's SHA-256 even when it comes from a cache."""
    if destination.exists():
        raise ValueError("Sparkle SDK destination must be new")
    with TemporaryDirectory() as temp:
        archive = (archive_cache or Path(temp)) / f"Sparkle-{VERSION}.tar.xz"
        if not archive.is_file():
            archive.parent.mkdir(parents=True, exist_ok=True)
            url = f"https://github.com/sparkle-project/Sparkle/releases/download/{VERSION}/Sparkle-{VERSION}.tar.xz"
            subprocess.run(
                ["curl", "--fail", "--silent", "--show-error", "--location", url, "-o", archive], check=True,
            )
        if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
            archive.unlink()
            raise ValueError("Sparkle archive SHA-256 mismatch")
        destination.mkdir(parents=True)
        subprocess.run(["tar", "-xf", archive, "-C", destination, FRAMEWORK, "bin", "LICENSE"], check=True)


def build_version(version: str) -> str:
    match = re.fullmatch(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-(alpha|beta)\.([1-9]\d*))?", version)
    if not match:
        raise ValueError("Expected a stable, alpha.N or beta.N Elaris version")
    major, minor, patch = map(int, match.groups()[:3])
    channel, number = match.groups()[3:]
    family = major * 100 + minor + 1
    if family > 9999 or minor > 99 or patch > 99 or (number and int(number) > 39):
        raise ValueError("Version exceeds the supported Sparkle bundle version range")
    stage = 99 if channel is None else int(number) + (40 if channel == "beta" else 0)
    return f"{family}.{patch}.{stage}"


def configure(app: Path, sdk: Path, version: str, feed: str, key: str, fixture: bool) -> None:
    if len(base64.b64decode(key, validate=True)) != 32:
        raise ValueError("Expected a 32-byte Sparkle public key")
    url = urlsplit(feed)
    if ((url.scheme, url.hostname) != ("http", "localhost") if fixture else
            url.scheme != "https" or not url.hostname or url.hostname in {"localhost", "127.0.0.1", "::1"}):
        raise ValueError("Invalid Sparkle feed origin")
    if url.username or url.password or url.fragment:
        raise ValueError("Unexpected URL credentials or fragment")
    framework = sdk / FRAMEWORK
    info = plistlib.loads((framework / "Resources/Info.plist").read_bytes())
    if info["CFBundleShortVersionString"] != VERSION or not (framework / "Versions/Current").is_symlink():
        raise ValueError("Unexpected Sparkle framework version or layout")
    plist = app / "Contents/Info.plist"
    settings = plistlib.loads(plist.read_bytes())
    binary = app / "Contents/MacOS" / settings["CFBundleExecutable"]
    linkage = subprocess.check_output(["otool", "-L", binary], text=True)
    if "@rpath/Sparkle.framework/Versions/B/Sparkle" not in linkage:
        raise ValueError("Elaris executable was built without the pinned Sparkle linkage")
    settings.update(
        CFBundleIdentifier=FIXTURE_ID if fixture else PRODUCTION_ID,
        CFBundleVersion=build_version(version),
        CFBundleShortVersionString=version,
        ElarisVersion=version,
        SUFeedURL=feed,
        SUPublicEDKey=key,
        SUVerifyUpdateBeforeExtraction=True,
        SURequireSignedFeed=True,
        SUSignedFeedFailureExpirationInterval=0,
        SUEnableAutomaticChecks=not fixture,
        SUScheduledCheckInterval=21600,
        SUAllowsAutomaticUpdates=False,
        SUEnableSystemProfiling=False,
    )
    if fixture:
        settings["NSAppTransportSecurity"] = {"NSAllowsLocalNetworking": True}
        settings.pop("CFBundleURLTypes", None)
    shutil.copytree(framework, app / "Contents/Frameworks" / FRAMEWORK, symlinks=True)
    resources = app / "Contents/Resources"
    resources.mkdir(exist_ok=True)
    shutil.copy2(sdk / "LICENSE", resources / "Sparkle-LICENSE.txt")
    plist.write_bytes(plistlib.dumps(settings))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    fetch_parser = commands.add_parser("fetch")
    fetch_parser.add_argument("destination", type=Path)
    fetch_parser.add_argument("--archive-cache", type=Path, help="directory that keeps the verified archive")
    configure_parser = commands.add_parser("configure")
    configure_parser.add_argument("app", type=Path)
    configure_parser.add_argument("--sdk", type=Path, required=True)
    configure_parser.add_argument("--version", required=True)
    configure_parser.add_argument("--feed", required=True)
    configure_parser.add_argument("--public-key", required=True)
    configure_parser.add_argument("--fixture", action="store_true")
    args = parser.parse_args()
    if args.command == "fetch":
        fetch(args.destination, args.archive_cache)
    else:
        configure(args.app, args.sdk, args.version, args.feed, args.public_key, args.fixture)


if __name__ == "__main__":
    main()
