#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Package an already-built Linux Elaris prefix for Ubuntu 24.04."""

from __future__ import annotations

import argparse
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

ASSETS = Path(__file__).resolve().parent
ROOT = ASSETS.parents[1]
APPLICATION = "org.elarisbrowser.Elaris"
ARCHES = {"x86_64": "amd64", "aarch64": "arm64"}
PART = r"(?:0|[1-9][0-9]*)"
VERSION = re.compile(rf"({PART}\.{PART}\.{PART})(?:-(alpha|beta)\.([1-9][0-9]*))?")


def debian_version(version: str) -> str:
    match = VERSION.fullmatch(version)
    if not match:
        raise ValueError("use a release version such as 0.1.0-beta.1 (without the tag's leading v)")
    core, channel, number = match.groups()
    upstream = f"{core}~{channel}.{number}" if channel else core
    return f"{upstream}-1"


def validate_prefix(prefix: Path, arch: str) -> None:
    # The release builder creates regular files; do not follow links into the build host
    # or pass through special files or privileged modes.
    for path in prefix.rglob("*"):
        mode = path.lstat().st_mode
        if not (stat.S_ISREG(mode) or stat.S_ISDIR(mode)) or mode & 0o7000:
            raise ValueError(f"unexpected file or mode in Linux prefix: {path.relative_to(prefix)}")
    for name in ("bin/elaris", "libexec/ladybird-render"):
        path = prefix / name
        if not path.is_file() or not path.stat().st_mode & stat.S_IXUSR:
            raise ValueError(f"missing executable in Linux prefix: {name}")
    for name in ("lib", "share/Lagom", "share/icons/hicolor"):
        path = prefix / name
        if not path.is_dir() or not any(path.iterdir()):
            raise ValueError(f"missing runtime content in Linux prefix: {name}")

    for name in (
        f"share/applications/{APPLICATION}.desktop",
        f"share/icons/hicolor/512x512/apps/{APPLICATION}.png",
    ):
        if not (prefix / name).is_file():
            raise ValueError(f"missing desktop integration in Linux prefix: {name}")

    for script, args in (
        ("verify-architecture.py", (arch, prefix)),
        ("check-glibc-baseline.py", (prefix, "2.39")),
    ):
        subprocess.run([sys.executable, ASSETS / script, *args], check=True)


def stage_prefix(prefix: Path, package: Path) -> Path:
    private = package / "usr/lib/elaris"
    private.mkdir(parents=True)
    for directory in ("bin", "lib", "libexec", "share/Lagom", "share/licenses"):
        source = prefix / directory
        if source.exists():
            shutil.copytree(source, private / directory)

    launcher = package / "usr/bin/elaris"
    launcher.parent.mkdir()
    launcher.symlink_to("../lib/elaris/bin/elaris")
    desktop = package / f"usr/share/applications/{APPLICATION}.desktop"
    desktop.parent.mkdir(parents=True)
    shutil.copy2(prefix / f"share/applications/{APPLICATION}.desktop", desktop)
    icons = prefix / "share/icons/hicolor"
    for icon in sorted(icons.glob(f"*/apps/{APPLICATION}.*")):
        if icon.suffix in (".png", ".svg"):
            destination = package / "usr/share/icons/hicolor" / icon.relative_to(icons)
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(icon, destination)
    docs = package / "usr/share/doc/elaris"
    docs.mkdir(parents=True)
    shutil.copy2(ROOT / "LICENSE", docs / "copyright")
    shutil.copy2(ROOT / "THIRD_PARTY_NOTICES.md", docs / "THIRD_PARTY_NOTICES.md")

    # Package-owned content should be readable by all users and writable only by root.
    package.chmod(0o755)
    for path in package.rglob("*"):
        if not path.is_symlink():
            path.chmod(0o755 if path.is_dir() or path.stat().st_mode & 0o111 else 0o644)
    return private


def shared_library_dependencies(work: Path, private: Path) -> str:
    # Let Debian map system SONAMEs and symbol versions to actual runtime packages. Scan the
    # helpers and libraries too (including dlopen-loaded bundled FFmpeg), not just the browser.
    (work / "debian/control").write_text("Source: elaris\n\nPackage: elaris\nArchitecture: any\n", encoding="utf-8")
    elfs = []
    for path in sorted(private.rglob("*")):
        if path.is_file():
            with path.open("rb") as file:
                if file.read(4) == b"\x7fELF":
                    elfs.append(str(path.relative_to(work)))
    env = os.environ.copy()
    env.pop("LD_LIBRARY_PATH", None)
    output = subprocess.check_output(
        ["dpkg-shlibdeps", "-O", "-xelaris", f"-l{private / 'lib'}", *elfs],
        cwd=work, env=env, text=True,
    )
    # A static fixture may have no shared dependencies. Real bundles must never ignore an
    # unresolved library; dpkg-shlibdeps errors fail packaging rather than emitting a bad .deb.
    if not output.strip():
        return ""
    dependencies = output.strip().removeprefix("shlibs:Depends=")
    if "\n" in dependencies or dependencies == output.strip():
        raise ValueError(f"unexpected output from dpkg-shlibdeps: {output.strip()}")
    return dependencies


def build(prefix: Path, output: Path, version: str, arch: str) -> Path:
    package_version = debian_version(version)
    deb_arch = ARCHES[arch]
    host_arch = subprocess.check_output(["dpkg-architecture", "-qDEB_HOST_ARCH"], text=True).strip()
    if host_arch != deb_arch:
        raise ValueError(f"run packaging on {deb_arch}, not {host_arch}; dependency metadata is architecture-specific")

    validate_prefix(prefix, arch)
    filename = f"Elaris-{version}-linux-{arch}.deb"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".elaris-deb-", dir=output) as temporary:
        work = Path(temporary)
        package = work / "debian/elaris"
        private = stage_prefix(prefix, package)
        metadata = package / "DEBIAN"
        metadata.mkdir()
        metadata.chmod(0o755)
        linked = shared_library_dependencies(work, private)
        # The Vulkan loader can be dlopen'd, and roots for HTTPS are data, not ELF dependencies.
        deps = [dependency.strip() for dependency in linked.split(",") if dependency.strip()]
        for dependency in ("ca-certificates", "libvulkan1"):
            if not any(re.match(rf"{dependency}(?:[\s:]|$)", clause) for clause in deps):
                deps.append(dependency)
        (metadata / "control").write_text(
            f"Package: elaris\nVersion: {package_version}\nArchitecture: {deb_arch}\n"
            "Section: web\nPriority: optional\nMaintainer: Elaris Browser <info@elarisbrowser.com>\n"
            f"Depends: {', '.join(deps)}\nHomepage: https://elarisbrowser.com\n"
            "Description: Elaris web browser\n A desktop web browser powered by Ladybird.\n",
            encoding="utf-8",
        )
        (metadata / "control").chmod(0o644)
        result = work / filename
        subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "-z3", "--build", package, result], check=True)
        result.replace(output / filename)
    return output / filename


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prefix", type=Path)
    parser.add_argument("version")
    parser.add_argument("arch", choices=ARCHES)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        print(build(args.prefix.resolve(strict=True), args.output.resolve(), args.version, args.arch))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
