"""`./elaris doctor`: report what this machine is missing for UI-only or full-browser development."""

import argparse
import platform
import shutil
import subprocess
import sys
from dataclasses import dataclass
from typing import Callable, Optional

from . import clean, dependencies, engine, ui
from .common import ENGINE, ROOT, command_path

MIN_FREE_GIB = 20
# Cargo never removes an incremental cache whose build settings changed, so they grow without bound.
MAX_INCREMENTAL_GIB = 20
# Roles from ui.THEME, one per finding status.
ROLES = {"ok": "success", "warn": "warning", "fail": "error"}
SYMBOLS = {"ok": "ok", "warn": "warn", "fail": "FAIL"}


@dataclass
class Finding:
    name: str
    status: str  # "ok", "warn" or "fail"
    detail: str = ""
    fix: str = ""


def attempt(name: str, check: Callable[[], Optional[str]], fix: str, *, required: bool = True) -> Finding:
    """Run a check that reports trouble by raising SystemExit, as the setup verifiers do."""
    try:
        return Finding(name, "ok", check() or "")
    except (OSError, subprocess.CalledProcessError) as error:
        return Finding(name, "fail" if required else "warn", str(error), fix)
    except SystemExit as error:
        reason = error.code.removeprefix("elaris: ") if isinstance(error.code, str) else "check failed"
        return Finding(name, "fail" if required else "warn", reason, fix)


def _present(command: str, *, why: str = "") -> Callable[[], Optional[str]]:
    def check() -> Optional[str]:
        path = command_path(command)
        if path is None:
            raise SystemExit(f"{command} not found" + (f" ({why})" if why else ""))
        return path

    return check


def _pinned_toolchain() -> Optional[str]:
    channel = dependencies.pinned_rust_channel()
    if not command_path("rustup"):
        raise SystemExit("rustup is not installed")
    listed = subprocess.run(["rustup", "toolchain", "list"], capture_output=True, text=True, check=True).stdout
    names = [line.split()[0] for line in listed.splitlines() if line.split()]
    if channel and not any(name == channel or name.startswith(f"{channel}-") for name in names):
        raise SystemExit(f"Rust {channel} (rust-toolchain.toml) is not installed")
    if not command_path("cargo"):
        raise SystemExit("Cargo is missing from PATH")
    return channel


def _submodule() -> Optional[str]:
    if not (ENGINE / ".git").exists():
        raise SystemExit("vendor/ladybird is not checked out")
    result = subprocess.run(
        ["git", "submodule", "status", "vendor/ladybird"], cwd=ROOT, capture_output=True, text=True, check=False
    )
    if result.stdout.startswith("+"):
        raise SystemExit("vendor/ladybird is not at the pinned revision")
    if result.returncode or not result.stdout.startswith(" "):
        raise SystemExit("could not verify vendor/ladybird; check git submodule status")
    return "at the pinned revision"


def _engine_build() -> Optional[str]:
    if not engine.dependencies_are_current():
        raise SystemExit("dependencies are not built for the pinned revision; the next build compiles them")
    return "dependencies match the pinned revision"


def _disk() -> Optional[str]:
    free = shutil.disk_usage(ROOT).free / 2**30
    if free < MIN_FREE_GIB:
        raise SystemExit(f"{free:.0f} GiB free; a debug build and Ladybird together need about {MIN_FREE_GIB}")
    return f"{free:.0f} GiB free"


def _incremental_caches() -> Optional[str]:
    gib = sum(clean.directory_kib(path) for path in clean.target_directories()) / 2**20
    if gib > MAX_INCREMENTAL_GIB:
        raise SystemExit(f"{gib:.0f} GiB of incremental caches in target/, many of them unused")
    return f"{gib:.1f} GiB of incremental caches in target/"


def findings(*, ui_only: bool) -> list:
    setup = "./elaris setup --ui" if ui_only else "./elaris setup"
    apple = platform.system() == "Darwin"
    results = [
        attempt("git", _present("git"), "install Git"),
        attempt("pinned Rust toolchain", _pinned_toolchain, f"run {setup}"),
        attempt(
            "UI system libraries", dependencies.verify_ui_system_dependencies,
            "run xcode-select --install" if apple else f"run {setup}",
        ),
        attempt("disk space", _disk, "free some space or run ./elaris clean", required=False),
        attempt("build caches", _incremental_caches, "run ./elaris clean --stale --days 1", required=False),
    ]
    if not ui_only and platform.system() != "Windows":
        results += [
            attempt("Ladybird checkout", _submodule, "run git submodule update --init --recursive"),
            attempt(
                "engine system dependencies", dependencies.verify_system_dependencies,
                "select Xcode 26+, install Homebrew, then run ./elaris setup" if apple else "run ./elaris setup",
            ),
            attempt("engine build", _engine_build, "run ./elaris build --ladybird", required=False),
        ]
    results += [
        attempt("clang-format", _present("clang-format"), "needed for ./elaris check --ci", required=False),
        attempt("dx (hot reload)", _present("dx", why="Dioxus CLI 0.7.10"), "needed for ./elaris hot", required=False),
    ]
    return results


def doctor(args: argparse.Namespace) -> None:
    results = findings(ui_only=args.ui)
    ui.heading("Elaris development environment" + (" (UI only)" if args.ui else ""))
    for finding in results:
        mark = ui.paint(SYMBOLS[finding.status].ljust(4), ROLES[finding.status])
        print(f"  {mark} {finding.name}" + (f"  {ui.paint(finding.detail, 'muted')}" if finding.detail else ""))
        if finding.status != "ok" and finding.fix:
            print(f"       {ui.paint('fix: ' + finding.fix, 'accent')}")
    failed = [f for f in results if f.status == "fail"]
    if failed:
        command = "./elaris doctor --ui" if args.ui else "./elaris doctor"
        raise SystemExit(f"{len(failed)} required item(s) missing. Fix them, then run {command} again")
    ui.success("Ready to build")
    ui.next_steps([("./elaris run --ui" if args.ui else "./elaris run", "Build if needed, then launch")])


def register_commands(commands) -> None:
    command = commands.add_parser("doctor", help="Check this machine for what development needs")
    command.add_argument("--ui", action="store_true", help="Check only what the UI-only workflow needs")
    command.set_defaults(handler=doctor)
