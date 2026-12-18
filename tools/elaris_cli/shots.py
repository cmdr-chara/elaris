"""`./elaris shots`: capture the browser's surfaces and the component gallery to PNG, and compare them with a baseline."""

import argparse
import os
from pathlib import Path

from . import ui
from .common import ROOT, run_step

DEFAULT_OUTPUT = ROOT / "target" / "shots" / "current"


def shots_environment(args: argparse.Namespace) -> dict:
    """The variables the capture test (src/app/tests/settings_shots.rs) reads."""
    environment = {"ELARIS_SETTINGS_SHOTS": str(args.out.resolve())}
    only = "gallery" if args.gallery else args.only
    for name, value in (
        ("ELARIS_SETTINGS_ONLY", only),
        ("ELARIS_SHOTS_BASELINE", args.baseline.resolve() if args.baseline else None),
        ("ELARIS_SETTINGS_SCALE", args.scale),
        ("ELARIS_SHOTS_TOLERANCE", args.tolerance),
    ):
        if value is not None:
            environment[name] = str(value)
    return environment


def shots(args: argparse.Namespace) -> None:
    if args.baseline and not args.baseline.is_dir():
        raise SystemExit(f"elaris: baseline folder {args.baseline} does not exist; capture one first with --out")
    args.out.mkdir(parents=True, exist_ok=True)
    # A diff from an earlier run would look like this run's mismatch.
    for stale in args.out.glob("*.diff.png"):
        stale.unlink()
    os.environ.update(shots_environment(args))
    run_step(
        "Screenshots",
        "cargo", "test", "--locked", "--bin", "elaris", "settings_screenshots", "--", "--ignored", "--nocapture",
    )
    count = len([path for path in args.out.glob("*.png") if not path.name.endswith(".diff.png")])
    ui.success(f"Captured {count} image(s) in {args.out}")
    if args.baseline:
        ui.success(f"Every capture matches {args.baseline}")
    else:
        ui.next_steps([
            (f"./elaris shots --baseline {args.out}", "After a change, compare against these captures"),
        ])


def register_commands(commands) -> None:
    command = commands.add_parser(
        "shots",
        help="Capture UI screenshots and compare them with a baseline",
        description=(
            "Renders each surface in light and dark at several sizes without a window or the web engine. "
            "Capture a baseline, change the UI, then capture again with --baseline to see which images moved; "
            "each mismatch also gets a .diff.png beside it."
        ),
    )
    command.add_argument("--only", help="Only surfaces whose name contains this text, such as 'tabs' or 'folders'")
    command.add_argument("--gallery", action="store_true", help="Only the component gallery (all states)")
    command.add_argument("--out", type=Path, default=DEFAULT_OUTPUT, help=f"Where to write captures (default {DEFAULT_OUTPUT.relative_to(ROOT)})")
    command.add_argument("--baseline", type=Path, help="Folder of earlier captures to compare with")
    command.add_argument("--scale", type=float, help="Device scale; fractional values such as 1.25 test pixel snapping")
    command.add_argument("--tolerance", type=int, help="Per-channel difference to ignore, 0-255 (default 2)")
    command.set_defaults(handler=shots)
