"""Pin the Ladybird submodule to its current checkout or to an upstream ref."""

import argparse
import subprocess
from typing import Optional

from . import patches, ui
from .common import ENGINE, ROOT


def git(*command: str, cwd=ENGINE) -> str:
    result = subprocess.run(("git", *command), cwd=cwd, capture_output=True, text=True, check=False)
    if result.returncode:
        raise SystemExit(f"elaris: git {' '.join(command)} failed:\n{result.stderr.strip()}")
    return result.stdout.strip()


def pin_ladybird(ref: Optional[str]) -> None:
    """Stage the Ladybird submodule at `ref` (fetched from upstream) or at its current checkout."""
    if not (ENGINE / ".git").exists():
        raise SystemExit("elaris: Ladybird submodule is missing; run ./elaris setup")
    if git("status", "--porcelain"):
        raise SystemExit(f"elaris: {ENGINE} has local changes; commit or discard them before pinning")
    previous = git("ls-tree", "HEAD", "vendor/ladybird", cwd=ROOT).split()[2]
    if ref:
        git("fetch", "--quiet", "origin", ref)
        git("checkout", "--quiet", "--detach", "FETCH_HEAD")
    revision = git("rev-parse", "HEAD")
    results = patches.check_all()
    if not patches.report(results, revision[:12]):
        raise SystemExit("elaris: Ladybird patches conflict; fix them by hand in bridge/patches, then run ./elaris pin again")
    git("add", "vendor/ladybird", cwd=ROOT)
    ui.success(f"Ladybird is pinned to {revision} (was {previous})")
    steps = [
        ("./elaris build --ladybird", "Rebuild the engine against the new pin (dependencies rebuild automatically)"),
        ("./elaris check --ci", "Run the same checks CI will"),
    ]
    if any(result.status == "fuzzy" for result in results):
        steps.insert(0, ("./elaris patches refresh", "Regenerate the patches that apply with offset or fuzz"))
    ui.next_steps(steps)


def pin(args: argparse.Namespace) -> None:
    pin_ladybird(args.ladybird)


def register_commands(commands) -> None:
    command = commands.add_parser("pin", help="Pin Ladybird to its checkout or an upstream ref")
    command.add_argument(
        "--ladybird",
        metavar="REF",
        help="Upstream Ladybird branch, tag or commit to pin (default: the submodule's current checkout)",
    )
    command.set_defaults(handler=pin)
