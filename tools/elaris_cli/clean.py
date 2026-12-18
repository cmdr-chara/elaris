"""Remove build outputs so the next build starts from scratch."""

import argparse
import os
import random
import shutil
import subprocess
import time
from pathlib import Path
from typing import Optional

from . import ui
from .common import ENGINE, ROOT

RUST_OUTPUTS = (ROOT / "target",)
LADYBIRD_OUTPUTS = (ROOT / "build", ENGINE / "Build")


DEFAULT_STALE_DAYS = 7

# Commands that build with Cargo and so may trigger an automatic clean first.
AUTO_CLEAN_COMMANDS = frozenset({"build", "run", "bundle", "hot", "check"})
# Each is overridable from the environment; a chance of 0 turns automatic cleaning off.
AUTO_CLEAN_CHANCE_ENV, DEFAULT_AUTO_CLEAN_CHANCE = "ELARIS_AUTO_CLEAN_CHANCE", 0.1
AUTO_CLEAN_MIN_GIB_ENV, DEFAULT_AUTO_CLEAN_MIN_GIB = "ELARIS_AUTO_CLEAN_MIN_GIB", 50.0


def target_directories(root: Path = ROOT) -> list:
    """Cargo's incremental directories: one per profile, plus the build folders the CLI keeps under target/."""
    return sorted((root / "target").glob("*/incremental"))


def stale_incremental_caches(days: float, *, root: Path = ROOT, now: Optional[float] = None) -> list:
    """Per-crate incremental caches nothing has built into for `days` days.

    Cargo creates a new cache directory whenever a crate's build settings change (check, test, Clippy, features) and
    never removes the old one, so they pile up; a dev target folder reached 36 GiB this way. Removing one only costs
    that crate's next incremental build a full compile.
    """
    cutoff = (now if now is not None else time.time()) - days * 86400
    return [
        cache
        for directory in target_directories(root)
        for cache in sorted(directory.iterdir())
        if cache.is_dir() and cache.stat().st_mtime < cutoff
    ]


def directory_kib(path: Path) -> int:
    result = subprocess.run(("du", "-sk", str(path)), capture_output=True, text=True, check=False)
    return int(result.stdout.split()[0]) if result.returncode == 0 and result.stdout.split() else 0


def clean_stale(args: argparse.Namespace) -> None:
    caches = stale_incremental_caches(args.days)
    kib = sum(directory_kib(cache) for cache in caches)
    verb = "Would remove" if args.dry_run else "Removed"
    if not args.dry_run:
        for cache in caches:
            shutil.rmtree(cache, ignore_errors=True)
    ui.success(f"{verb} {len(caches)} incremental cache(s) unused for {args.days:g} days, {kib / 2**20:.1f} GiB")


def clean(args: argparse.Namespace) -> None:
    if args.stale:
        return clean_stale(args)
    neither = not (args.rust or args.ladybird)
    paths: list[Path] = []
    if args.rust or neither:
        paths.extend(RUST_OUTPUTS)
    if args.ladybird or neither:
        paths.extend(LADYBIRD_OUTPUTS)

    for path in paths:
        label = path.relative_to(ROOT)
        if path.is_dir() and not path.is_symlink():
            shutil.rmtree(path)
            ui.muted(f"Removed {label}")
        elif path.exists() or path.is_symlink():
            path.unlink()
            ui.muted(f"Removed {label}")
        else:
            ui.muted(f"Nothing to remove at {label}")
    ui.success("Clean complete")


def _env_float(name: str, default: float) -> float:
    try:
        return float(os.environ.get(name, default))
    except ValueError:
        return default


def maybe_auto_clean(command: str, *, roll: Optional[float] = None, root: Path = ROOT) -> bool:
    """Occasionally run `cargo clean` before a build so target/ cannot grow without bound.

    It fires with probability ELARIS_AUTO_CLEAN_CHANCE, and only once target/ is over ELARIS_AUTO_CLEAN_MIN_GIB, so a
    small folder is never thrown away for nothing. Ladybird's build/ folder is not touched. A failed clean is ignored.
    """
    chance = _env_float(AUTO_CLEAN_CHANCE_ENV, DEFAULT_AUTO_CLEAN_CHANCE)
    if command not in AUTO_CLEAN_COMMANDS or chance <= 0:
        return False
    if (random.random() if roll is None else roll) >= chance:
        return False
    target = root / "target"
    gib = directory_kib(target) / 2**20 if target.is_dir() else 0
    if gib < _env_float(AUTO_CLEAN_MIN_GIB_ENV, DEFAULT_AUTO_CLEAN_MIN_GIB):
        return False
    ui.warning(f"Randomly cleaning Cargo's target folder ({gib:.0f} GiB); set {AUTO_CLEAN_CHANCE_ENV}=0 to turn this off")
    return subprocess.run(("cargo", "clean"), cwd=root, check=False).returncode == 0


def register_commands(commands) -> None:
    subcommand = commands.add_parser(
        "clean", help="Remove build and target folders (--rust or --ladybird for one)"
    )
    subcommand.add_argument("--rust", action="store_true", help="Remove Cargo's target folder")
    subcommand.add_argument(
        "--ladybird", action="store_true", help="Remove build/ and Ladybird's build folder"
    )
    subcommand.add_argument(
        "--stale", action="store_true", help="Instead, remove only incremental caches unused for a while"
    )
    subcommand.add_argument(
        "--days", type=float, default=DEFAULT_STALE_DAYS, help=f"With --stale, how long unused (default {DEFAULT_STALE_DAYS})"
    )
    subcommand.add_argument("--dry-run", action="store_true", help="With --stale, only report what would go")
    subcommand.set_defaults(handler=clean)
