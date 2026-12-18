# SPDX-License-Identifier: GPL-3.0-only

"""Check the workspace's architectural boundaries (see "Boundaries" in docs/architecture.md).

Three rules, driven by the tables below:

1. Domain crates (settings, session, commands, ...) never depend on Elaris UI or on a windowing or graphics crate.
2. Elaris UI crates never depend on a browser crate. The framework knows nothing about tabs or history.
3. Operating-system framework crates (objc2, wayland, x11rb, ...) are used only in `src/platform/` and the engine's
   graphics code. Shared browser logic reaches the OS through a facade in `src/platform/`. Where a file uses
   `cfg(target_os)` is deliberately not checked: a conditional that selects a facade or a field is fine,
   and counting them rewards hiding them.

Dependencies come from `cargo metadata --no-deps`, so this needs no network and runs in a second.
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Crates that hold browser behaviour without a UI. They build and test on any host.
DOMAIN_CRATES = (
    "elaris-core",
    "elaris-session",
    "elaris-commands",
    "elaris-bookmark-import",
    "elaris-memory-saver",
    "elaris-migrator",
    "elaris-updater",
)
FRAMEWORK_PREFIX = "elaris-ui"
# Browser crates the framework must not reach, including the application itself.
BROWSER_CRATES = (*DOMAIN_CRATES, "elaris")
# Third-party crates that mean "this crate draws or talks to a window".
PRESENTATION_EXTERNALS = re.compile(r"^(winit|wgpu(-.*)?|naga|accesskit(_.*)?|objc2(-.*)?|windows(-.*)?|raw-window-.*)$")
# Crates that bind an operating system's windowing, graphics or UI framework directly.
OS_CRATE_USE = re.compile(
    r"\b(objc2[a-z_0-9]*|block2|x11rb|wayland_[a-z]+|windows_sys|windows_core|core_foundation|dispatch2?)::"
)
# Where those crates belong: the platform layer, and the engine's graphics presentation (Metal, dmabuf, Wayland).
OS_CODE_HOMES = ("src/platform/", "src/engine/gpu.rs", "src/engine/wayland.rs", "src/engine/wayland/")
SCANNED_ROOTS = ("src", *(f"crates/{name}/src" for name in DOMAIN_CRATES))


def workspace_packages() -> dict:
    output = subprocess.run(
        ("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"),
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout
    return {package["name"]: package for package in json.loads(output)["packages"]}


def workspace_closure(packages: dict, name: str) -> set:
    """Every workspace crate `name` depends on, directly or not, counting dev and build dependencies."""
    seen, pending = set(), [name]
    while pending:
        for dependency in packages[pending.pop()]["dependencies"]:
            if dependency["name"] in packages and dependency["name"] not in seen:
                seen.add(dependency["name"])
                pending.append(dependency["name"])
    return seen


def dependency_violations(packages: dict) -> list:
    problems = []
    for name in DOMAIN_CRATES:
        if name not in packages:
            problems.append(f"{name} is listed as a domain crate but is not in the workspace")
            continue
        reached = sorted(c for c in workspace_closure(packages, name) if c.startswith(FRAMEWORK_PREFIX))
        if reached:
            problems.append(f"{name} must not depend on the UI framework, but reaches {', '.join(reached)}")
        direct = sorted(d["name"] for d in packages[name]["dependencies"] if PRESENTATION_EXTERNALS.match(d["name"]))
        if direct:
            problems.append(f"{name} must not depend on windowing or graphics crates: {', '.join(direct)}")
    for name in sorted(n for n in packages if n.startswith(FRAMEWORK_PREFIX)):
        reached = sorted(set(workspace_closure(packages, name)) & set(BROWSER_CRATES))
        if reached:
            problems.append(f"{name} is framework code and must not depend on browser crates: {', '.join(reached)}")
    return problems


def os_framework_users(root: Path = ROOT) -> list:
    """Source files, relative to `root`, that use an operating-system framework crate."""
    users = []
    for directory in SCANNED_ROOTS:
        for path in sorted((root / directory).rglob("*.rs")):
            text = path.read_text(encoding="utf-8", errors="replace")
            if OS_CRATE_USE.search(text):
                users.append(path.relative_to(root).as_posix())
    return users


def os_framework_violations(users: list) -> list:
    return [
        f"{user} uses an operating-system framework crate; put that code behind a facade in src/platform/"
        for user in users
        if not user.startswith(OS_CODE_HOMES)
    ]


def main() -> int:
    argparse.ArgumentParser(description=__doc__.split("\n\n")[0]).parse_args()
    try:
        problems = dependency_violations(workspace_packages()) + os_framework_violations(os_framework_users())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"architecture check could not run: {error}", file=sys.stderr)
        return 1
    if problems:
        print("Architecture boundaries broken:", file=sys.stderr)
        print("\n".join(f"  {problem}" for problem in problems), file=sys.stderr)
        return 1
    print("Architecture boundaries hold.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
