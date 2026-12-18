"""C++ bridge formatting, configuration, and analysis commands."""

import argparse
import hashlib
import json
import os
import platform
import re
import shlex
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from . import ui
from .version import application_version
from .common import (
    CPP_BUILD_DIR,
    ENGINE,
    ROOT,
    VCPKG_INSTALLED,
    bridge_files,
    command_path,
    prepare_ladybird_paths,
    require,
    run,
    run_step,
    toolchain_identity,
    vcpkg_triplet,
)


def cpp_format(_args: argparse.Namespace) -> None:
    require("clang-format")
    # `.clang-format` configures C++ only; clang-format refuses the Objective-C blocks in `*_macos.*` files.
    files = [path for path in bridge_files() if "_macos." not in path.name]
    if files:
        run("clang-format", "--dry-run", "--Werror", *(str(path) for path in files))


# Written after a successful configure. While it matches, CMake is not run again: a repeat configure takes seconds
# and makes Ninja regenerate its generated headers, so a build with nothing to do took about 25 seconds instead of one.
CONFIGURE_STAMP = CPP_BUILD_DIR / "elaris-configure.stamp"


def configure_fingerprint(command: list) -> str:
    """The CMake command line, the C++ toolchain, the bridge's file list, the Ladybird pin and Elaris's patches to it.

    Ninja re-runs CMake itself when a CMakeLists file changes, but not for these.
    """
    digest = hashlib.sha256("\0".join(command).encode())
    digest.update(toolchain_identity().encode())
    for path in sorted(bridge_files()):
        digest.update(path.relative_to(ROOT).as_posix().encode())
    pin = subprocess.run(
        ["git", "ls-tree", "HEAD", "vendor/ladybird"], cwd=ROOT, capture_output=True, text=True, check=False
    )
    digest.update(pin.stdout.encode())
    for patch in sorted((ROOT / "bridge" / "patches").glob("*.patch")):
        digest.update(patch.read_bytes())
    return digest.hexdigest()


def configure_is_current(command: list) -> bool:
    return (
        (CPP_BUILD_DIR / "build.ninja").is_file()
        and CONFIGURE_STAMP.is_file()
        and CONFIGURE_STAMP.read_text() == configure_fingerprint(command)
    )


def configured_version_is_current() -> bool:
    """Cargo.toml supplies a native compile definition but UI-only edits do not change it."""
    try:
        commands = json.loads((CPP_BUILD_DIR / "compile_commands.json").read_text())
        expected = f'-DELARIS_APPLICATION_VERSION="{application_version(ROOT / "Cargo.toml")}"'
        for entry in commands:
            if Path(entry["file"]).name == "ReportSubmission.cpp":
                return expected in shlex.split(entry["command"])
    except (KeyError, OSError, RuntimeError, TypeError, ValueError):
        pass
    return False


def configure_command() -> list[str]:
    """Resolve the same native build inputs for setup and the read-only freshness check."""
    triplet = vcpkg_triplet()
    if triplet is None:
        raise SystemExit(f"elaris: unsupported Ladybird bridge host: {platform.system()}/{platform.machine()}")
    library_suffix = "dylib" if platform.system() == "Darwin" else "so"

    prefix = VCPKG_INSTALLED / triplet
    if not prefix.is_dir():
        raise SystemExit(f"elaris: Ladybird vcpkg dependencies are not installed at {prefix}")
    toolchain_file = (ENGINE / "rust-toolchain.toml").read_text()
    toolchain_match = re.search(r'^channel\s*=\s*"([^"]+)"', toolchain_file, re.MULTILINE)
    if not toolchain_match:
        raise SystemExit(f"elaris: could not read Ladybird's Rust toolchain from {ENGINE / 'rust-toolchain.toml'}")
    rust_toolchain = toolchain_match.group(1)
    rustc = subprocess.run(
        ["rustup", "which", "--toolchain", rust_toolchain, "rustc"],
        check=False,
        capture_output=True,
        text=True,
    )
    if rustc.returncode:
        raise SystemExit(f"elaris: install Ladybird's pinned Rust toolchain {rust_toolchain}")

    harfbuzz = prefix / "lib" / f"libharfbuzz.{library_suffix}"
    harfbuzz_subset = prefix / "lib" / f"libharfbuzz-subset.{library_suffix}"
    if not harfbuzz.is_file() or not harfbuzz_subset.is_file():
        raise SystemExit(f"elaris: HarfBuzz libraries are missing from {prefix}")
    cmake_prefixes = [str(prefix)]
    cmake_prefixes.extend(path for path in os.environ.get("CMAKE_PREFIX_PATH", "").split(os.pathsep) if path)
    # Release bundles run on other machines, so they use Ladybird's common CPU baseline instead of the build host's CPU.
    # Otherwise Rust crates compile for `native`, which differs on each CI runner.
    baseline = ["-DLADYBIRD_BASELINE_CPU_TARGET=ON"] if os.environ.get("ELARIS_BASELINE_CPU") == "1" else []
    # A release cache keys the exact mutable Chromium preload data it prepared ahead of time.
    hsts = os.environ.get("ELARIS_RELEASE_HSTS_DIR")
    hsts_input = [f"-DHSTS_PRELOAD_PATH={hsts}"] if hsts else []
    return [
        "cmake", "-S", str(ENGINE), "-B", str(CPP_BUILD_DIR), "-G", "Ninja",
        # Ladybird's own Release preset; without a build type everything compiles unoptimised.
        "-DCMAKE_BUILD_TYPE=RelWithDebInfo",
        "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON", "-DENABLE_GUI_TARGETS=ON",
        "-DELARIS_BUILD_SMOKE_TESTS=ON",
        *baseline, *hsts_input,
        f"-DVCPKG_INSTALLED_DIR={VCPKG_INSTALLED}",
        f"-DVCPKG_TARGET_TRIPLET={triplet}",
        f"-DELARIS_VCPKG_PREFIX={prefix}",
        f"-DCMAKE_PREFIX_PATH={';'.join(cmake_prefixes)}",
        f"-DCMAKE_PROJECT_ladybird_INCLUDE={ROOT / 'bridge' / 'CMakeLists.txt'}",
        f"-DRUST_RUSTC={rustc.stdout.strip()}",
        f"-DHARFBUZZ_INCLUDE_DIR={prefix / 'include' / 'harfbuzz'}",
        f"-DHARFBUZZ_LIBRARY_RELEASE={harfbuzz}",
        f"-DHARFBUZZ_SUBSET_LIBRARY_RELEASE={harfbuzz_subset}",
    ]


def cpp_configure(args: argparse.Namespace) -> None:
    """Configure the bridge. A caller that passes `force=False` skips this while nothing it depends on changed."""
    if not ENGINE.is_dir():
        raise SystemExit("elaris: Ladybird submodule is missing; run ./elaris setup")
    prepare_ladybird_paths()
    require("cmake", "ninja", "rustup")
    CPP_BUILD_DIR.parent.mkdir(parents=True, exist_ok=True)
    command = configure_command()
    if not getattr(args, "force", True) and configure_is_current(command) and configured_version_is_current():
        ui.muted("Bridge configuration is unchanged; skipping CMake.")
        return
    CONFIGURE_STAMP.unlink(missing_ok=True)
    run_step("Bridge configuration", *command)
    CONFIGURE_STAMP.write_text(configure_fingerprint(command))


def cpp_tidy(_args: argparse.Namespace) -> None:
    require("clang-tidy")
    database = CPP_BUILD_DIR / "compile_commands.json"
    if not database.is_file():
        cpp_configure(_args)
    if not database.is_file():
        raise SystemExit(f"elaris: CMake did not generate {database}")
    # A file the configuration does not compile (a Linux GPU file without Vulkan, an Apple file on Linux) is in no
    # database entry, and tidy would guess its flags from another file's and report errors the real build never has.
    compiled = {Path(entry["file"]).resolve() for entry in json.loads(database.read_text())}
    sources = [path for path in bridge_files() if path.suffix in {".c", ".cc", ".cpp"} and path.resolve() in compiled]
    if sources:
        tidy_sources(sources)


def tidy_sources(sources: list[Path]) -> None:
    """Runs one clang-tidy per source, in parallel.

    A single invocation checks the files one after another and took 12 to 14 minutes on a CI runner, which a
    10-minute step limit turned into an intermittent failure. Each file is independent, so the wall time is the
    slowest file's, spread over the cores. Output is printed per file, whole, so lines from two files never mix.
    """

    executable = command_path("clang-tidy") or "clang-tidy"

    def tidy(source: Path) -> tuple[Path, subprocess.CompletedProcess]:
        done = subprocess.run(
            (executable, "-p", str(CPP_BUILD_DIR), str(source)),
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        return source, done

    failed = []
    with ThreadPoolExecutor(max_workers=os.cpu_count() or 2) as pool:
        for source, done in pool.map(tidy, sources):
            print(f"== {source.relative_to(ROOT)}", flush=True)
            print(done.stdout, end="")
            print(done.stderr, end="")
            if done.returncode != 0:
                failed.append(source)
    if failed:
        raise SystemExit(
            f"elaris: clang-tidy failed for {len(failed)} file(s): "
            + ", ".join(str(path.relative_to(ROOT)) for path in failed)
        )


def register_commands(commands) -> None:
    for name, handler, help_text in (
        ("cpp-format", cpp_format, "Check formatting of Elaris-owned C++ files"),
        ("cpp-configure", cpp_configure, "Configure the bridge and export its compile database"),
        ("cpp-tidy", cpp_tidy, "Run clang-tidy on the bridge"),
    ):
        subcommand = commands.add_parser(name, help=help_text)
        subcommand.set_defaults(handler=handler)
