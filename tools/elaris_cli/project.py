"""Rust application and general development commands."""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from . import dependencies, dev_engine, engine, packaging, setup_plan, ui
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
    vcpkg_triplet,
)
from .version import sync_workspace_lockfile

# Build directories that may hold the compiled bridge, most preferred first.
BRIDGE_LIB_DIRS = (CPP_BUILD_DIR / "lib", ROOT / "build" / "ladybird-integrated" / "lib")


def _profile(args: argparse.Namespace) -> str:
    """The Cargo profile directory the command builds into."""
    return "release" if getattr(args, "release", False) else "debug"


def _default_channel(profile: str) -> str:
    """Development runs use the dev brand; release builds follow the package version."""
    return "dev" if profile == "debug" else packaging.macos_release_channel()


def _run_with_live_log(
    *command: str, log_path: Path, cwd: Path | None = None, capture_child_output: bool = False
) -> int:
    """Run a command while streaming its combined log; optionally capture direct-child output."""
    log_path.parent.mkdir(parents=True, exist_ok=True)
    executable = command_path(command[0]) or command[0]
    with log_path.open("w", encoding="utf-8", errors="replace") as output:
        try:
            process = subprocess.Popen(
                (executable, *command[1:]),
                cwd=cwd,
                stdout=output if capture_child_output else None,
                stderr=subprocess.STDOUT if capture_child_output else None,
            )
        except FileNotFoundError:
            raise SystemExit(f"elaris: required command '{command[0]}' was not found") from None

        try:
            with log_path.open(encoding="utf-8", errors="replace") as log:
                while process.poll() is None:
                    line = log.readline()
                    if line:
                        sys.stdout.write(line)
                        sys.stdout.flush()
                    else:
                        time.sleep(0.05)
                for line in log:
                    sys.stdout.write(line)
                    sys.stdout.flush()
        except KeyboardInterrupt:
            if process.poll() is None:
                process.terminate()
                process.wait()
            raise
        result = process.returncode
        if result:
            raise SystemExit(result)
        return result


def _run_macos_bundle(
    launch_services_command: tuple[str, ...],
    direct_command: tuple[str, ...],
    *,
    log_path: Path,
    cwd: Path,
    verbose: bool,
) -> None:
    """Prefer Launch Services' running-app handoff, then fall back to the executable."""
    log_path.parent.mkdir(parents=True, exist_ok=True)
    if verbose:
        try:
            _run_with_live_log(*launch_services_command, log_path=log_path, cwd=cwd)
            return
        except SystemExit as error:
            launch_status = error.code if isinstance(error.code, int) else 1
    else:
        with log_path.open("w", encoding="utf-8", errors="replace") as output:
            try:
                launch_status = subprocess.run(
                    launch_services_command, cwd=cwd, stdout=output, stderr=subprocess.STDOUT, check=False
                ).returncode
            except FileNotFoundError:
                launch_status = 1

    if launch_status == 0:
        return

    if not verbose and log_path.is_file():
        # Keep Launch Services' error before the direct fallback truncates the log.
        with log_path.open("r", encoding="utf-8", errors="replace") as diagnostics:
            shutil.copyfileobj(diagnostics, sys.stderr)
        sys.stderr.flush()
    ui.muted("Launch Services could not open the release bundle; starting its executable directly.")
    _run_bundle_executable(direct_command, log_path=log_path, cwd=cwd, verbose=verbose)


def _run_bundle_executable(
    direct_command: tuple[str, ...], *, log_path: Path, cwd: Path, verbose: bool
) -> None:
    log_path.parent.mkdir(parents=True, exist_ok=True)
    if verbose:
        _run_with_live_log(
            *direct_command, log_path=log_path, cwd=cwd, capture_child_output=True
        )
        return

    with log_path.open("w", encoding="utf-8", errors="replace") as output:
        try:
            direct_status = subprocess.run(
                direct_command, cwd=cwd, stdout=output, stderr=subprocess.STDOUT, check=False
            ).returncode
        except FileNotFoundError:
            raise SystemExit(f"elaris: app executable is missing: {direct_command[0]}") from None
    if direct_status:
        # The executable's own error (a dyld abort, a panic) is otherwise only in the log.
        with log_path.open("r", encoding="utf-8", errors="replace") as diagnostics:
            shutil.copyfileobj(diagnostics, sys.stderr)
        sys.stderr.flush()
        raise SystemExit(f"elaris: the app exited with status {direct_status}; its output is in {log_path}")


def _target_dir() -> Path:
    return ROOT / (os.environ.get("CARGO_TARGET_DIR") or "target")


def _executable(profile: str) -> Path:
    return _target_dir() / profile / ("elaris.exe" if os.name == "nt" else "elaris")


def _build_stamp(ui_only: bool, profile: str) -> Path:
    """Marks the inputs and brand channel of a successful build."""
    return _target_dir() / profile / f"elaris-{'ui' if ui_only else 'bridge'}-build.stamp"


def _build_stamp_text(ui_only: bool, channel: str, runtime: Path | None = None) -> str:
    """A bridge build also records the Ladybird revision it linked, so a pin change rebuilds before launch."""
    if ui_only:
        return channel
    if runtime:
        return f"{channel}\n{runtime}"
    if custom := os.environ.get("ELARIS_LADYBIRD_LIB_DIR"):
        if Path(custom) not in BRIDGE_LIB_DIRS:
            return f"{channel}\n{custom}"
    revision = subprocess.run(
        ["git", "-C", str(ENGINE), "rev-parse", "HEAD"], capture_output=True, text=True, check=False
    ).stdout.strip()
    return f"{channel}\n{revision}"


def _run_artifacts_are_current(ui_only: bool, profile: str = "debug", runtime: Path | None = None) -> bool:
    """Return whether a previous build's executable and (when enabled) bridge are current."""
    stamp = _build_stamp(ui_only, profile)
    executable = _executable(profile)
    if not (executable.is_file() and stamp.is_file()):
        return False
    if stamp.read_text() != _build_stamp_text(ui_only, os.environ.get("ELARIS_CHANNEL", ""), runtime):
        return False

    # Only what the build compiles in. The Python CLI under tools/ is not, and since a CLI-only change never
    # relinks the executable, counting it would leave every later launch on the slow build path.
    source_roots = [ROOT / name for name in ("src", "crates", "assets", "packaging")]
    inputs = [ROOT / name for name in ("Cargo.toml", "Cargo.lock", "build.rs", "rust-toolchain.toml")]
    inputs.extend(path for source_root in source_roots if source_root.is_dir() for path in source_root.rglob("*"))
    if not ui_only and not runtime:
        bridge = next((directory / f"libelaris_ladybird.{suffix}" for directory in BRIDGE_LIB_DIRS
                       for suffix in ("dylib", "so", "a")
                       if (directory / f"libelaris_ladybird.{suffix}").is_file()), None)
        if bridge is None:
            return False
        inputs.extend(bridge_files())
        inputs.extend((ROOT / "bridge" / "CMakeLists.txt", ROOT / "bridge" / "Peek.cmake"))

    newest_input = max((path.stat().st_mtime_ns for path in inputs if path.is_file()), default=0)
    return min(stamp.stat().st_mtime_ns, executable.stat().st_mtime_ns) >= newest_input


def _approve_source_build(args: argparse.Namespace) -> None:
    """Only the implicit development launch needs confirmation."""
    if getattr(args, "build_ladybird", False):
        return
    if sys.stdin.isatty() and sys.stderr.isatty() and not os.environ.get("CI"):
        print("No up-to-date Ladybird build found. Build it from source? This can take a while. [y/N] ",
              end="", file=sys.stderr, flush=True)
        if sys.stdin.readline().strip().lower() in {"y", "yes"}:
            return
    raise SystemExit("elaris: Ladybird source build not started. To proceed, run ./elaris setup --run --build-ladybird")


def _development_engine(args: argparse.Namespace) -> tuple[Path | None, bool]:
    """Select a current local runtime first, then a fresh verified download, then ask."""
    explicit = os.environ.get("ELARIS_LADYBIRD_LIB_DIR")
    managed = tuple(directory.resolve() for directory in BRIDGE_LIB_DIRS)
    configured = Path(explicit).resolve() if explicit else None
    if configured is None or configured in managed:
        local = engine.local_runtime_is_current()
        # Use the canonical build output rather than carrying a stale managed override.
        if configured is not None:
            os.environ.pop("ELARIS_LADYBIRD_LIB_DIR", None)
    else:
        local = any((configured / f"libelaris_ladybird.{suffix}").is_file()
                    for suffix in ("so", "dylib", "a"))
    if local:
        return None, True
    runtime = dev_engine.resolve()
    if runtime is None:
        _approve_source_build(args)
    return runtime, False


def setup(args: argparse.Namespace) -> None:
    if args.dry_run:
        setup_plan.show(args)
        return
    needs_bridge = not args.ui and sys.platform != "win32"
    selection = _development_engine(args) if args.run and needs_bridge else (None, False)
    runtime, local = selection
    if not needs_bridge or runtime or local:
        if not args.skip_system_deps:
            dependencies.install_ui_system_dependencies()
        dependencies.verify_ui_system_dependencies()
    else:
        if not args.skip_system_deps:
            dependencies.install_system_dependencies()
        dependencies.verify_system_dependencies()
    dependencies.install_rust_toolchain()
    if needs_bridge and not runtime and not local:
        run("git", "submodule", "update", "--init", "--recursive")
        prepare_ladybird_paths()
        dependencies.verify_ladybird_compiler()
        dependencies.install_ladybird_toolchain()

    ui.success("UI setup is complete" if args.ui else "Browser setup is complete")
    if args.ui:
        ui.muted("The UI-only build does not load web pages.")
    elif needs_bridge and not runtime and not local:
        ui.muted("The first engine build can take a while. See SETUP.md.")
    if args.run:
        launch(argparse.Namespace(
            ui=args.ui, linux_ui=False, release=False, jobs=args.jobs,
            url=None, rune_args=[], verbose=args.verbose, development_engine=selection,
        ))
    elif args.build:
        build(argparse.Namespace(ui=args.ui, rust=False, ladybird=False, release=False, jobs=args.jobs))
    else:
        cli = "python tools/cli.py" if sys.platform == "win32" else "./elaris"
        ui.next_steps([
            (f"{cli} run --ui" if args.ui else f"{cli} run", "Build if needed, then launch"),
            (f"{cli} check", "Run contributor checks"),
        ])


def _sparkle_bundle_config() -> tuple[str, str, str] | None:
    sdk = os.environ.get("ELARIS_SPARKLE_SDK")
    feed = os.environ.get("ELARIS_SPARKLE_FEED_URL")
    key = os.environ.get("ELARIS_SPARKLE_PUBLIC_KEY")
    if not feed and not key:
        return None
    if sys.platform != "darwin" or not (sdk and feed and key):
        raise SystemExit("elaris: Sparkle bundles require macOS, SDK, feed URL and public key")
    return sdk, feed, key

def _linux_update_bundle() -> bool:
    if not sys.platform.startswith("linux"):
        return False
    root = os.environ.get("ELARIS_LINUX_TUF_ROOT")
    repository = os.environ.get("ELARIS_LINUX_TUF_REPOSITORY")
    if bool(root) != bool(repository):
        raise SystemExit("elaris: Linux update builds require both a TUF root and repository URL")
    return bool(root)


def _bundle_features(sparkle: bool) -> str:
    if sparkle:
        return "ladybird-bridge,sparkle"
    if _linux_update_bundle():
        return "ladybird-bridge,linux-updates"
    return "ladybird-bridge"

def build(args: argparse.Namespace, *, runtime: Path | None = None, reuse_local: bool = False) -> None:
    sync_workspace_lockfile()
    os.environ.setdefault("ELARIS_CHANNEL", _default_channel(_profile(args)))
    release = ["--release"] if _profile(args) == "release" else []
    cargo_jobs = ["--jobs", args.jobs] if args.jobs else []
    features = _bundle_features(getattr(args, "sparkle", False))
    # Windows uses WebView2 by default. An explicit --ladybird still requests only the bridge.
    rust_requested = args.rust or args.ui or (sys.platform == "win32" and not args.ladybird)
    build_rust = rust_requested or not args.ladybird
    build_ladybird = args.ladybird or not rust_requested
    stamp = _build_stamp(not build_ladybird, _profile(args))
    # Removed first, so a build that fails or is stopped part way cannot leave artifacts marked as current.
    stamp.unlink(missing_ok=True)
    if build_ladybird and not runtime and not reuse_local:
        engine.build_for_elaris(args.jobs)
    if not build_rust:
        return
    if build_ladybird:
        _configure_bridge_environment(dev_engine.library(runtime) if runtime else bridge_lib_dir())
        run_step("Elaris browser", "cargo", "build", "--locked", *release, *cargo_jobs, "--features", features)
    else:
        run_step("Elaris interface", "cargo", "build", "--locked", *release, *cargo_jobs)
    stamp.write_text(_build_stamp_text(not build_ladybird, os.environ["ELARIS_CHANNEL"], runtime))


def format_sources(_args: argparse.Namespace) -> None:
    require("cargo", "clang-format")
    run("cargo", "fmt")
    files = [str(path) for path in bridge_files()]
    if files:
        run("clang-format", "-i", *files)


def bridge_lib_dir() -> str:
    if configured := os.environ.get("ELARIS_LADYBIRD_LIB_DIR"):
        return configured
    for directory in BRIDGE_LIB_DIRS:
        if any(directory.glob("libelaris_ladybird.*")):
            return str(directory)
    raise SystemExit("elaris: no built Ladybird bridge found; build it as bridge/README.md describes")


def runtime_library_dirs(bridge_dir: str) -> list[str]:
    directories = [bridge_dir]
    if (triplet := vcpkg_triplet()) and (vcpkg_lib := VCPKG_INSTALLED / triplet / "lib").is_dir():
        directories.append(str(vcpkg_lib))
    return directories


def _configure_bridge_environment(bridge_dir: str) -> None:
    os.environ["ELARIS_LADYBIRD_LIB_DIR"] = bridge_dir
    loader_variable = "DYLD_LIBRARY_PATH" if sys.platform == "darwin" else "LD_LIBRARY_PATH"
    directories = runtime_library_dirs(bridge_dir)
    if existing := os.environ.get(loader_variable):
        directories.append(existing)
    os.environ[loader_variable] = os.pathsep.join(directories)


def _release_executable(
    engine_key: str, engine_reused: bool, channel: str, app_key: str | None, app_hit: bool,
    *, sparkle: bool = False,
) -> Path:
    from . import release_app

    if app_key:
        try:
            if app_key != release_app.key(engine_key, channel):
                raise ValueError("build inputs changed after identifying the executable")
        except (OSError, ValueError, subprocess.CalledProcessError) as error:
            ui.muted(f"Exact Elaris executable cache disabled; using Cargo: {error}")
            app_key = None
    if app_key and app_hit and engine_reused:
        try:
            executable, manifest = release_app.restore(app_key)
        except (OSError, ValueError) as error:
            ui.muted(f"Invalid Elaris executable cache; using Cargo: {error}")
        else:
            release_app.write_build_info(app_key, "reused exact output", manifest)
            ui.muted("Reusing the exact Elaris release executable.")
            return executable

    _configure_bridge_environment(bridge_lib_dir())
    features = _bundle_features(sparkle)
    run_step("Elaris browser", "cargo", "build", "--locked", "--release", "--features", features)
    executable = _executable("release")
    if app_key:
        try:
            manifest = release_app.export(executable, app_key)
        except (OSError, ValueError) as error:
            ui.muted(f"Not saving Elaris executable: {error}")
            release_app.write_build_info(app_key, "built with Cargo; not cached", {})
        else:
            release_app.write_build_info(app_key, "built with Cargo", manifest)
    return executable


def bundle(args: argparse.Namespace) -> None:
    """Build an optimised Elaris and package it with Ladybird's engine and the brand icon for this platform."""
    channel = "canary" if args.canary else packaging.macos_release_channel()
    os.environ["ELARIS_CHANNEL"] = channel
    sparkle = _sparkle_bundle_config()
    if sparkle and channel == "canary":
        raise SystemExit("elaris: canary does not have a Sparkle feed")
    cache_key = getattr(args, "release_engine_cache_key", None)
    cache_hit = getattr(args, "release_engine_cache_hit", False)
    artifact = getattr(args, "release_engine_artifact", None)
    if artifact is not None:
        if not artifact or cache_key or cache_hit:
            raise SystemExit("elaris: the release job requires exactly one engine artifact key")
        cache_key = artifact
        cache_hit = True
    app_key = getattr(args, "release_app_cache_key", None)
    app_hit = getattr(args, "release_app_cache_hit", False)
    if sparkle or _linux_update_bundle():
        app_key = None
        app_hit = False
    manifest = None
    if app_hit and not app_key:
        raise SystemExit("elaris: a release executable cache hit requires a key")
    if app_key and not cache_key:
        raise SystemExit("elaris: an exact release executable cache requires a native engine key")
    if cache_hit and not cache_key:
        raise SystemExit("elaris: a release engine cache hit requires a key")
    fresh_bundle = cache_key is not None
    if cache_key is not None:
        from . import release_engine

        release_engine._validate_key(cache_key)
        try:
            if artifact and cache_key == release_engine.run_key():
                # A cold, run-bound engine has no stable ABI key for an executable cache.
                app_key = None
                app_hit = False
            elif cache_key != release_engine.key():
                raise ValueError("native build inputs changed after identifying the release engine")
        except (OSError, RuntimeError, ValueError, subprocess.CalledProcessError, StopIteration) as error:
            if artifact:
                raise SystemExit(f"elaris: incompatible release engine artifact: {error}") from error
            # Only key calculation is optional; failures installing verified outputs stay fatal.
            ui.muted(f"Exact release caches disabled; compiling from source: {error}")
            cache_key = app_key = None

    if cache_key is not None:
        if cache_hit:
            try:
                manifest = release_engine.restore(cache_key)
            except (OSError, ValueError, TypeError, KeyError) as error:
                if artifact:
                    raise SystemExit(f"elaris: invalid release engine artifact: {error}") from error
                ui.muted(f"Invalid release engine cache; compiling natively: {error}")
        if manifest is None:
            ui.muted("No usable release engine cache; compiling natively.")
            os.environ["ELARIS_RELEASE_HSTS_DIR"] = str(release_engine.HSTS_FILE.parent)
            try:
                engine.build_for_elaris()
            finally:
                os.environ.pop("ELARIS_RELEASE_HSTS_DIR", None)
        else:
            ui.muted(f"Reusing release engine built at {manifest['producer']}.")
        executable = _release_executable(cache_key, manifest is not None, channel, app_key, app_hit, sparkle=bool(sparkle))
    else:
        build(argparse.Namespace(ui=False, rust=False, ladybird=False, release=True, jobs=None, sparkle=bool(sparkle)))
        executable = _executable("release")
    # A restored executable is staged directly into the bundle, not installed into Cargo's target tree.
    if executable == _executable("release"):
        stamp = _build_stamp(False, "release")
        stamp.parent.mkdir(parents=True, exist_ok=True)
        stamp.write_text(_build_stamp_text(False, channel))
    if sys.platform == "darwin":
        bundled = packaging.macos_release_bundle(
            executable, packaging.macos_release_channel(args.canary), fresh=fresh_bundle, sparkle=sparkle,
        )
        ui.success(f"Bundled {bundled.parents[2]}")
    elif sys.platform.startswith("linux"):
        prefix = ROOT / "build" / "linux" / "Elaris"
        packaging.linux_prefix_bundle(executable, prefix, fresh=fresh_bundle)
        ui.success(f"Bundled {prefix}")
        ui.info(f"Install with: cp -R {prefix}/. ~/.local/  (then run update-desktop-database ~/.local/share/applications)")
    else:
        raise SystemExit("elaris: bundle supports macOS and Linux")


    if cache_key is not None:
        if manifest is not None:
            built_here = artifact and manifest.get("run") == os.environ.get("GITHUB_RUN_ID")
            state = "built in native job" if built_here else "reused exact output"
            release_engine.write_build_info(cache_key, state, manifest)
        else:
            state = "built natively"
            try:
                manifest = release_engine.export(cache_key)
            except (OSError, ValueError) as error:
                # An unusual native layout must not cause an otherwise valid release to fail.
                ui.muted(f"Not saving release engine outputs: {error}")
                state = "built natively; not cached"
                manifest = release_engine.provenance()
            release_engine.write_build_info(cache_key, state, manifest)


def launch(args: argparse.Namespace) -> None:
    if getattr(args, "gallery", False):
        if args.release:
            raise SystemExit("elaris: the component gallery is built into debug builds only")
        args.ui = True
        os.environ["ELARIS_GALLERY"] = "1"
    sync_workspace_lockfile()
    profile = _profile(args)
    os.environ.setdefault("ELARIS_CHANNEL", _default_channel(profile))
    release = ["--release"] if profile == "release" else []
    # Windows uses the same Rust executable for WebView2 and the interface preview.
    if sys.platform == "win32" and args.ui:
        os.environ["ELARIS_UI_ONLY"] = "1"
    ui_only = args.ui or args.linux_ui or sys.platform == "win32"
    if not args.linux_ui:
        runtime, local = None, False
        if not ui_only and not release:
            selection = getattr(args, "development_engine", None)
            runtime, local = selection if selection is not None else _development_engine(args)
        current = _run_artifacts_are_current(ui_only, profile, runtime)
        if not current or (not ui_only and not release and not (runtime or local)):
            build(argparse.Namespace(ui=ui_only, rust=False, ladybird=False, release=args.release, jobs=args.jobs),
                  runtime=runtime, reuse_local=local)
        if not ui_only:
            _configure_bridge_environment(dev_engine.library(runtime) if runtime else bridge_lib_dir())
        executable = dev_engine.stage_app(runtime, _executable(profile)) if runtime else _executable(profile)
    if sys.platform == "darwin" and not ui_only:
        if release:
            executable = packaging.macos_release_bundle(
                _executable(profile), packaging.macos_release_channel()
            )
        elif not runtime:
            executable = packaging.macos_app_bundle(_executable(profile), "ElarisDev")
        extra = [*([args.url] if args.url else []), *args.rune_args]
        log = ROOT / "build" / "elaris-run.log"
        direct = (str(executable), *extra)
        if not release:
            # Elaris UI forwards repeat launches over its socket. Launch the rebuilt
            # binary directly so development runs don't depend on Launch Services.
            _run_bundle_executable(direct, log_path=log, cwd=ROOT, verbose=args.verbose)
            return
        environment = [
            item
            for name, value in sorted(os.environ.items())
            if name.startswith("ELARIS_") or name == "DYLD_LIBRARY_PATH"
            for item in ("--env", f"{name}={value}")
        ]
        launch_services = (
            "open", "-W", "-a", str(executable.parents[2]), *environment,
            "--stdout", str(log), "--stderr", str(log),
            *(["--args", *extra] if extra else []),
        )
        _run_macos_bundle(launch_services, direct, log_path=log, cwd=ROOT, verbose=args.verbose)
        return
    if not args.linux_ui:
        command = [str(executable)]
        if args.url:
            command.append(args.url)
        command.extend(args.rune_args)
        run(*command)
        return
    # A separate target directory keeps this build's executable apart from the normal interface build.
    command = [
        "cargo", "run", "--locked", *release,
        "--features", "linux-ui", "--target-dir", str(ROOT / "target" / "linux-ui"),
    ]
    if args.url:
        command += ["--", args.url]
    if args.rune_args:
        if not args.url:
            command.append("--")
        command.extend(args.rune_args)
    run(*command)


def rune_dev_launcher() -> Path:
    """The hot-reload launcher that ships with the in-repo UI framework."""
    launcher = ROOT / "scripts" / "rune-dev"
    if not launcher.is_file():
        raise SystemExit(f"elaris: the hot-reload launcher is missing: {launcher}")
    return launcher


def rune_dev_python() -> str:
    if sys.version_info >= (3, 11):
        return sys.executable

    candidates: list[tuple[int, Path]] = []
    for directory in os.environ.get("PATH", "").split(os.pathsep):
        for candidate in Path(directory or ".").glob("python3.*"):
            minor = candidate.name.removeprefix("python3.")
            if minor.isdigit() and int(minor) >= 11 and candidate.is_file() and os.access(candidate, os.X_OK):
                candidates.append((int(minor), candidate.resolve()))
    if candidates:
        return str(max(candidates, key=lambda candidate: candidate[0])[1])

    current = ".".join(str(version) for version in sys.version_info[:3])
    raise SystemExit(f"elaris: the hot-reload launcher needs Python 3.11+; found Python {current}")


def rune_git_shim(directory: Path) -> Path:
    # The launcher's source walker reads Git submodule entries as files; omit those directory paths.
    git = shutil.which("git")
    if git is None:
        raise SystemExit("elaris: git is required by the hot-reload launcher")

    shim = directory / "git"
    shim.write_text(
        "#!/usr/bin/env python3\n"
        "import os\n"
        "import subprocess\n"
        "import sys\n"
        f"real_git = {git!r}\n"
        "args = sys.argv[1:]\n"
        "if 'ls-files' not in args or '-z' not in args:\n"
        "    os.execv(real_git, [real_git, *args])\n"
        "result = subprocess.run([real_git, *args], capture_output=True)\n"
        "output = result.stdout\n"
        "if result.returncode == 0:\n"
        "    paths = [\n"
        "        path\n"
        "        for path in output.split(b'\\0')\n"
        "        if path and (\n"
        "            os.path.islink(os.fsdecode(path))\n"
        "            or not os.path.isdir(os.fsdecode(path))\n"
        "        )\n"
        "    ]\n"
        "    output = b'\\0'.join(paths)\n"
        "    if output:\n"
        "        output += b'\\0'\n"
        "sys.stdout.buffer.write(output)\n"
        "sys.stderr.buffer.write(result.stderr)\n"
        "raise SystemExit(result.returncode)\n",
        encoding="utf-8",
    )
    shim.chmod(0o755)
    return shim


def rune_dx_shim(directory: Path) -> Path:
    """Enable Dioxus terminal shortcuts in the local hot-reload server."""
    dx = Path(os.environ.get("RUNE_DX", Path.home() / ".cargo" / "bin" / "dx"))
    if not dx.is_file():
        raise SystemExit(f"elaris: Dioxus CLI was not found: {dx}")

    shim = directory / "dx"
    shim.write_text(
        "#!/usr/bin/env python3\n"
        "import os\n"
        "import sys\n"
        f"real_dx = {str(dx)!r}\n"
        "args = sys.argv[1:]\n"
        "for index in range(len(args) - 1):\n"
        "    if args[index:index + 2] == ['--interactive', 'false']:\n"
        "        args[index + 1] = 'true'\n"
        "        break\n"
        "os.execv(real_dx, [real_dx, *args])\n",
        encoding="utf-8",
    )
    shim.chmod(0o755)
    return shim


def hot_reload(args: argparse.Namespace) -> None:
    command = [
        rune_dev_python(),
        str(rune_dev_launcher()),
        "--local",
        "--manifest-path",
        str(ROOT / "Cargo.toml"),
        "--patch",
        "src/ui/**/*.rs",
    ]
    for pattern in args.patch:
        command.extend(("--patch", pattern))

    original_path = os.environ.get("PATH")
    original_dx = os.environ.get("RUNE_DX")
    with tempfile.TemporaryDirectory(prefix="elaris-rune-hot-") as directory:
        rune_git_shim(Path(directory))
        os.environ["PATH"] = os.pathsep.join(filter(None, (directory, original_path)))
        os.environ["RUNE_DX"] = str(rune_dx_shim(Path(directory)))
        try:
            run(*command)
        except KeyboardInterrupt:
            pass
        finally:
            if original_path is None:
                os.environ.pop("PATH", None)
            else:
                os.environ["PATH"] = original_path
            if original_dx is None:
                os.environ.pop("RUNE_DX", None)
            else:
                os.environ["RUNE_DX"] = original_dx


# `elaris-ui` stays out of formatting (see "Quality policy" in docs/ElarisUI.md). `cargo fmt --all` would also reformat
# the patched forks in vendor/, so formatting names its packages instead.
UNFORMATTED = ("elaris-ui",)
UI_FEATURES = "elaris-ui/test-gpu-counters,elaris-ui-gpu/test-gpu-counters,elaris-ui-kit/markdown,elaris-ui-kit/mermaid"


def workspace_members() -> tuple:
    """Names of every workspace package, from Cargo itself so a new crate needs no list edit."""
    if not command_path("cargo"):
        raise SystemExit("elaris: Cargo not found. Run ./elaris setup --ui first.")
    result = subprocess.run(
        ("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"),
        cwd=ROOT, capture_output=True, text=True, check=False,
    )
    if result.returncode:
        raise SystemExit(f"elaris: cargo metadata failed: {result.stderr.strip() or 'run ./elaris doctor --ui'}")
    return tuple(sorted(package["name"] for package in json.loads(result.stdout)["packages"]))


def package_flags(names) -> tuple:
    return tuple(flag for name in names for flag in ("-p", name))


def _tool(name: str) -> str:
    return str(ROOT / "tools" / name)


def check_steps(*, ci: bool, members: tuple) -> list:
    """Every check as (key, title, command, tier). Tier "fast" steps need no compilation of dependencies.

    These run on the repository's pinned Rust toolchain, the one CI installs, so a local pass means a CI pass.
    """
    ui_packages = [name for name in members if name.startswith("elaris-ui") or name == "procwatch"]
    # Metal runs the framework's GPU tests and doctests on macOS; elsewhere only the library tests run.
    framework_tests = (
        ("--features", UI_FEATURES) if sys.platform == "darwin" else ("--lib",)
    )
    steps = [
        ("fmt", "Formatting", ("cargo", "fmt", *package_flags(n for n in members if n not in UNFORMATTED), "--", "--check"), "fast"),
        ("architecture", "Architecture boundaries", (sys.executable, _tool("check_architecture.py")), "fast"),
        ("ui-source", "Elaris UI source", (sys.executable, _tool("check_ui_source.py")), "fast"),
        ("types", "Type checking", ("cargo", "check", "--locked"), "fast"),
        ("clippy", "Clippy lints", ("cargo", "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"), "full"),
        ("ui-lints", "Elaris UI lint ratchet", (sys.executable, _tool("check_ui_lints.py")), "full"),
        ("tests", "Browser tests", ("cargo", "test", "--locked"), "full"),
        (
            "ui-tests", "Elaris UI tests",
            ("cargo", "test", "--locked", *package_flags(ui_packages), *framework_tests, "--no-fail-fast"), "full",
        ),
        (
            "tools-tests", "Developer CLI tests",
            (sys.executable, "-m", "unittest", "discover", "-s", _tool("tests"), "-t", str(ROOT / "tools")), "fast",
        ),
    ]
    if ci:
        # What CI also checks. Both need a submodule or tool that a UI-only checkout may lack, so they are skipped there.
        cli = (sys.executable, _tool("cli.py"))
        if command_path("clang-format"):
            steps.insert(1, ("cpp-format", "C++ formatting", (*cli, "cpp-format"), "fast"))
        if (ROOT / "vendor" / "ladybird" / ".git").exists():
            steps.insert(1, ("patches", "Ladybird patches apply", (*cli, "patches", "check"), "fast"))
    return steps


def check(args: argparse.Namespace) -> None:
    # Listing checks and running Python-only steps must work before installing Rust.
    python_only = args.only and set(args.only) <= {"tools-tests", "ui-source"}
    needs_packages = not args.list and not python_only
    steps = check_steps(ci=args.ci, members=workspace_members() if needs_packages else ())
    if args.list:
        ui.table([(key, f"{title} ({tier})", None) for key, title, _, tier in steps], label_role="accent")
        return
    if args.only:
        unknown = sorted(set(args.only) - {key for key, *_ in steps})
        if unknown:
            raise SystemExit(f"elaris: unknown check(s) {', '.join(unknown)}; see ./elaris check --list")
        steps = [step for step in steps if step[0] in args.only]
    elif args.fast:
        steps = [step for step in steps if step[3] == "fast"]
    else:
        # Clippy compiles everything type checking would.
        steps = [step for step in steps if step[0] != "types"]
    if not args.only:
        sync_workspace_lockfile()
    for number, (_, title, command, _) in enumerate(steps, start=1):
        run_step(title, *command, position=(number, len(steps)))
    ui.success("All checks passed")


def register_commands(commands) -> None:
    for name, handler, help_text in (
        ("setup", setup, "Install prerequisites, then optionally build and launch"),
        ("format", format_sources, "Format Elaris Rust and C++ source files"),
        ("build", build, "Build Ladybird, the bridge and the browser"),
        ("run", launch, "Build if needed and open Elaris (add a URL to load a page)"),
        ("bundle", bundle, "Build an optimised, packaged app"),
        ("hot", hot_reload, "Run the guarded UI hot-reload workflow"),
        ("check", check, "Run formatting, Clippy and tests (--fast to skip the slow ones)"),
    ):
        subcommand = commands.add_parser(name, help=help_text)
        subcommand.set_defaults(handler=handler)
        if handler is setup or handler is launch:
            subcommand.add_argument(
                "--build-ladybird", action="store_true", help="Allow a source build in a full development run"
            )
        if handler is setup:
            subcommand.add_argument(
                "--dry-run", action="store_true", help="Preview setup without installing, downloading or building"
            )
            subcommand.add_argument("--ui", action="store_true", help="Prepare only the interface, without Ladybird")
            next_action = subcommand.add_mutually_exclusive_group()
            next_action.add_argument("--build", action="store_true", help="Build after setup without opening a window")
            next_action.add_argument("--run", action="store_true", help="Build and launch after setup")
            subcommand.add_argument("--jobs", help="Parallel jobs with --build or --run")
            subcommand.add_argument(
                "--skip-system-deps",
                action="store_true",
                help="Skip package manager installs but still verify required tools",
            )
        elif handler is check:
            subcommand.add_argument("--fast", action="store_true", help="Only the checks that skip Clippy and the test suites")
            subcommand.add_argument("--only", nargs="+", metavar="STEP", help="Run just these steps (see --list)")
            subcommand.add_argument("--list", action="store_true", help="List the steps without running them")
            subcommand.add_argument(
                "--ci", action="store_true", help="Also run the C++ formatting and Ladybird patch checks that CI runs"
            )
        elif handler is bundle:
            subcommand.add_argument("--release-engine-cache-key", help=argparse.SUPPRESS)
            subcommand.add_argument("--release-engine-cache-hit", action="store_true", help=argparse.SUPPRESS)
            subcommand.add_argument("--release-engine-artifact", help=argparse.SUPPRESS)
            subcommand.add_argument("--release-app-cache-key", help=argparse.SUPPRESS)
            subcommand.add_argument("--release-app-cache-hit", action="store_true", help=argparse.SUPPRESS)
            subcommand.add_argument(
                "--canary", action="store_true", help="Name the build as canary, with the yellow icon (macOS)"
            )
        elif handler is build:
            subcommand.add_argument("--rust", action="store_true", help="Build Elaris with Cargo")
            subcommand.add_argument("--ladybird", action="store_true", help="Build Ladybird and its bridge")
            subcommand.add_argument("--ui", action="store_true", help="Build only the interface, without Ladybird")
            subcommand.add_argument("--release", action="store_true", help="Build Elaris optimised (cargo --release)")
            subcommand.add_argument("--jobs", help="Parallel build jobs (default: ELARIS_JOBS or 4)")
        if handler is launch:
            subcommand.add_argument(
                "-v",
                "--verbose",
                action="store_true",
                default=argparse.SUPPRESS,
                help="Stream build output and application logs",
            )
            subcommand.add_argument(
                "--ui", action="store_true", help="Run the interface alone, without the Ladybird engine"
            )
            subcommand.add_argument(
                "--linux-ui",
                action="store_true",
                help="Run the interface with the Linux layout on any host, to preview it on macOS (implies --ui)",
            )
            subcommand.add_argument("--release", action="store_true", help="Run Elaris optimised (cargo --release)")
            subcommand.add_argument(
                "--gallery",
                action="store_true",
                help="Show the component gallery instead of the browser (debug builds, implies --ui)",
            )
            subcommand.add_argument("--jobs", help="Parallel build jobs (default: ELARIS_JOBS or 4)")
            subcommand.add_argument("url", nargs="?", help="Address to open, such as example.com")
            subcommand.add_argument(
                "rune_args",
                nargs=argparse.REMAINDER,
                help="App options after --, such as --snap /tmp/elaris.png",
            )
        if handler is hot_reload:
            subcommand.add_argument(
                "--patch",
                action="append",
                default=[],
                metavar="GLOB",
                help="Additional Rust source glob to live patch (default: src/ui/**/*.rs)",
            )
