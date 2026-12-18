"""Describe setup before requesting privileges or touching the toolchain."""

import argparse
import platform
import shlex

from . import dependencies, ui


def _system_packages(ui_only: bool) -> None:
    system = platform.system()
    if system == "Windows":
        ui.info("Verify the Visual Studio C++ build tools and Windows SDK.")
        if not ui_only:
            ui.info("Install the Microsoft Edge WebView2 Runtime before launching the browser.")
        return
    if system == "Darwin":
        if ui_only:
            ui.info("Verify the Apple command-line tools (xcode-select --install). No Homebrew required.")
        else:
            ui.info("Verify full Xcode 26+ and install Homebrew packages: " + " ".join(dependencies.MACOS_PACKAGES))
        return
    if ui_only and dependencies.linux_ui_ready():
        ui.info("Linux UI prerequisites found. No system package installation needed.")
        return
    manager = dependencies.linux_package_manager()
    packages = dependencies.UI_LINUX_PACKAGES if ui_only else dependencies.LINUX_PACKAGES
    ui.info(f"Install via {manager} (may require sudo): " + " ".join(packages[manager]))
    if manager == "apt-get" and not ui_only:
        ui.info("Add the LLVM 22 apt repository and tools; Ubuntu may also need the Kitware repository for CMake.")


def show(args: argparse.Namespace) -> None:
    if platform.system() not in {"Darwin", "Linux", "Windows"}:
        raise SystemExit("elaris: setup is supported on macOS, Linux and Windows; see SETUP.md")
    route = "UI only (no web pages)" if args.ui else "Full browser"
    ui.heading(f"{route} - setup preview")
    windows = platform.system() == "Windows"
    needs_bridge = not args.ui and not windows
    command = ["python", "tools/cli.py", "setup"] if windows else ["./elaris", "setup"]
    if args.ui:
        command.append("--ui")
    if args.run and needs_bridge:
        ui.info("Reuse a current local Ladybird, or try a matching build less than seven days old via authenticated gh.")
        if getattr(args, "build_ladybird", False):
            command.append("--build-ladybird")
        else:
            ui.info("If none is available, ask before building Ladybird from source.")
    if args.skip_system_deps:
        command.append("--skip-system-deps")
        ui.info("Skip package installation; still verify the system prerequisites.")
    else:
        _system_packages(args.ui)
    if needs_bridge:
        platform_tools = "Xcode 26+" if platform.system() == "Darwin" else "Qt 6.10+"
        ui.info(f"Verify CMake 3.30+, {platform_tools} and build tools.")
    pinned = dependencies.pinned_rust_channel()
    toolchains = f"stable and {pinned}" if pinned and pinned != "stable" else "stable"
    ui.info(f"Ensure rustup and Rust ({toolchains}) with rustfmt and Clippy.")
    if needs_bridge:
        ui.info("Update the pinned Ladybird submodule, check its compiler and prepare its Rust toolchain.")
    if args.build or args.run:
        command.append("--run" if args.run else "--build")
        if args.jobs:
            command.extend(["--jobs", args.jobs])
        ui.info("Build and launch." if args.run else "Build without launching.")
    ui.next_steps([(shlex.join(command), "Apply this setup")])
