"""Install and verify the host tools needed to build Elaris and Ladybird."""

import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Optional

from .common import ROOT, command_path, require, run

MACOS_PACKAGES = (
    "autoconf",
    "autoconf-archive",
    "automake",
    "ccache",
    "cmake",
    "libtool",
    "make",
    "nasm",
    "ninja",
    "pkg-config",
    "llvm@22",
)

DEBIAN_PACKAGES = (
    "autoconf",
    "autoconf-archive",
    "automake",
    "ca-certificates",
    "build-essential",
    "ccache",
    "cmake",
    "curl",
    "fonts-liberation2",
    "git",
    "gnupg",
    "glslang-tools",
    "libdrm-dev",
    "libgl1-mesa-dev",
    "libncurses-dev",
    "libpipewire-0.3-dev",
    "libpulse-dev",
    "libtool",
    "libwayland-dev",
    "libxcb-icccm4-dev",
    "libxkbcommon-dev",
    "nasm",
    "ninja-build",
    "patch",
    "pkg-config",
    "python3-venv",
    "qt6-base-private-dev",
    "qt6-positioning-dev",
    "qt6-tools-dev-tools",
    "qt6-wayland",
    "tar",
    "unzip",
    "zip",
    "lsb-release",
    "patchelf",
)

FEDORA_PACKAGES = (
    "autoconf-archive",
    "automake",
    "ccache",
    "cmake",
    "curl",
    "gcc-c++",
    "git",
    "glslang",
    "libdrm-devel",
    "liberation-sans-fonts",
    "libglvnd-devel",
    "pulseaudio-libs-devel",
    "libxkbcommon-devel",
    "libtool",
    "nasm",
    "ncurses-devel",
    "ninja-build",
    "patch",
    "patchelf",
    "perl-FindBin",
    "perl-IPC-Cmd",
    "perl-lib",
    "perl-Time-Piece",
    "pipewire-devel",
    "pkgconf-pkg-config",
    "qt6-qtbase-private-devel",
    "qt6-qtpositioning-devel",
    "qt6-qttools-devel",
    "qt6-qtwayland-devel",
    "tar",
    "unzip",
    "xcb-util-wm-devel",
    "zip",
    "zlib-ng-compat-static",
    "clang",
    "clang-tools-extra",
)

ARCH_PACKAGES = (
    "autoconf-archive",
    "base-devel",
    "ccache",
    "cmake",
    "curl",
    "git",
    "libgl",
    "libpulse",
    "libxkbcommon",
    "nasm",
    "ninja",
    "pipewire",
    "python",
    "qt6-base",
    "qt6-positioning",
    "qt6-tools",
    "qt6-wayland",
    "ttf-liberation",
    "wayland",
    "xcb-util-wm",
    "tar",
    "unzip",
    "zip",
    "clang",
    "patchelf",
)

OPENSUSE_PACKAGES = (
    "autoconf-archive",
    "automake",
    "ccache",
    "cmake",
    "curl",
    "gcc16",
    "gcc16-c++",
    "git",
    "liberation-fonts",
    "libglvnd-devel",
    "libpulse-devel",
    "libxkbcommon-devel",
    "libtool",
    "nasm",
    "ncurses-devel",
    "ninja",
    "pipewire-devel",
    "pkg-config",
    "qt6-base-private-devel",
    "qt6-positioning-devel",
    "qt6-tools-devel",
    "qt6-wayland-devel",
    "tar",
    "unzip",
    "xcb-util-wm-devel",
    "zip",
    "clang",
    "clang-tools",
    "patchelf",
)


# The Rust UI links against desktop libraries on Linux but needs no Qt or LLVM repository.
UI_LINUX_PACKAGES = {
    "apt-get": ("build-essential", "ca-certificates", "curl", "libwayland-dev", "libxkbcommon-dev", "pkg-config"),
    "dnf": ("ca-certificates", "curl", "gcc-c++", "libxkbcommon-devel", "pkgconf-pkg-config", "wayland-devel"),
    "pacman": ("base-devel", "ca-certificates", "curl", "libxkbcommon", "wayland"),
    "zypper": ("ca-certificates", "curl", "gcc-c++", "libxkbcommon-devel", "pkg-config", "wayland-devel"),
}


LINUX_PACKAGES = {
    "apt-get": DEBIAN_PACKAGES,
    "dnf": FEDORA_PACKAGES,
    "pacman": ARCH_PACKAGES,
    "zypper": OPENSUSE_PACKAGES,
}


def linux_package_manager() -> str:
    manager = _linux_package_manager()
    if not manager:
        raise SystemExit(
            "elaris: no supported Linux package manager found (apt, dnf, pacman, or zypper); "
            "see SETUP.md for manual setup or Docker"
        )
    return manager


def install_ui_system_dependencies() -> None:
    """Skip package manager and sudo on repeat runs when the UI prerequisites already work."""
    if platform.system() == "Darwin":
        return  # Git and the Apple command-line tools are bootstrapping prerequisites.
    if platform.system() != "Linux":
        raise SystemExit("elaris: UI setup is supported on macOS and Linux; see SETUP.md")
    if linux_ui_ready():
        return
    manager = linux_package_manager()
    _install_linux_packages(_privileged_prefix(), manager, UI_LINUX_PACKAGES[manager])


def linux_ui_ready() -> bool:
    """Probe before prompting for sudo. The Rust bootstrap may need curl."""
    if not command_path("c++") or not (command_path("curl") or command_path("rustup")):
        return False
    try:
        _verify_linux_ui()
    except SystemExit:
        return False
    return True


def _verify_linux_ui() -> None:
    require("git", "cc", "pkg-config")
    missing = [
        library for library in ("xkbcommon", "wayland-client")
        if subprocess.run(["pkg-config", "--exists", library], capture_output=True, check=False).returncode
    ]
    if missing:
        raise SystemExit(f"elaris: pkg-config cannot find {', '.join(missing)}; check PKG_CONFIG_PATH")


def verify_ui_system_dependencies() -> None:
    """Check the local compiler and libraries without installing anything."""
    system = platform.system()
    if system == "Darwin":
        require("git", "xcrun", "cc")
        sdk = subprocess.run(["xcrun", "--show-sdk-path"], capture_output=True, text=True, check=False)
        if sdk.returncode or not sdk.stdout.strip():
            raise SystemExit("elaris: install/select the Apple command-line tools with xcode-select --install")
    elif system == "Linux":
        _verify_linux_ui()
    else:
        raise SystemExit("elaris: UI setup is supported on macOS and Linux; see SETUP.md")


def install_system_dependencies() -> None:
    """Install upstream Ladybird build packages through the host package manager."""
    system = platform.system()
    if system == "Darwin":
        if not shutil.which("brew"):
            raise SystemExit(
                "elaris: Homebrew is required for automatic macOS setup. Install Homebrew, then rerun ./elaris setup."
            )
        _verify_xcode_version()
        run("brew", "install", *MACOS_PACKAGES)
        return

    if system != "Linux":
        raise SystemExit(f"elaris: automatic setup is not supported on {system}; see SETUP.md")

    package_manager = linux_package_manager()
    privileged = _privileged_prefix()
    packages = LINUX_PACKAGES[package_manager]
    if package_manager == "apt-get":
        _install_apt_dependencies(privileged, packages)
    else:
        _install_linux_packages(privileged, package_manager, packages)


def _install_linux_packages(privileged: tuple[str, ...], manager: str, packages: tuple[str, ...]) -> None:
    if manager == "apt-get":
        run(*privileged, "apt-get", "update")
        run(*privileged, "apt-get", "install", "-y", *packages)
    elif manager == "dnf":
        run(*privileged, "dnf", "install", "-y", *packages)
    elif manager == "pacman":
        run(*privileged, "pacman", "-S", "--needed", "--noconfirm", *packages)
    elif manager == "zypper":
        run(*privileged, "zypper", "refresh")
        run(*privileged, "zypper", "--non-interactive", "install", *packages)
    else:
        raise ValueError(f"unknown package manager: {manager}")


# Primary key fingerprints of the package repositories setup adds. Update them when the
# publisher announces a key rotation.
LLVM_APT_KEY_FINGERPRINT = "6084F3CF814B57C1CF12EFD515CF4D18AF4F7421"
KITWARE_APT_KEY_FINGERPRINT = "4DBEBE3EEC96E7B8C6EC5BE99E92FDC6C5B9BA75"


def _require_key_fingerprint(key_file: Path, expected: str, name: str) -> None:
    """Accept a downloaded repository key only when its single primary key has the pinned fingerprint."""
    with tempfile.TemporaryDirectory(prefix="elaris-gpg-") as home:
        result = subprocess.run(
            ["gpg", "--batch", "--show-keys", "--with-colons", str(key_file)],
            capture_output=True,
            text=True,
            check=False,
            env={**os.environ, "GNUPGHOME": home},
        )
    primary = []
    previous = ""
    for line in result.stdout.splitlines():
        fields = line.split(":")
        if fields[0] == "fpr" and previous == "pub":
            primary.append(fields[9].upper())
        previous = fields[0]
    if result.returncode or primary != [expected]:
        raise SystemExit(f"elaris: the downloaded {name} package signing key does not have the expected fingerprint")


def _install_apt_dependencies(privileged: tuple[str, ...], packages: tuple[str, ...]) -> None:
    _install_linux_packages(privileged, "apt-get", packages)

    codename = subprocess.run(["lsb_release", "-sc"], capture_output=True, text=True, check=False)
    if codename.returncode:
        raise SystemExit("elaris: could not determine the Linux release codename for LLVM's package repository")
    release = codename.stdout.strip()
    if not release:
        raise SystemExit("elaris: Linux release codename is empty; cannot configure LLVM's package repository")

    with tempfile.TemporaryDirectory(prefix="elaris-apt-") as temporary_directory:
        key_file = Path(temporary_directory) / "llvm-snapshot.gpg.key"
        source_file = Path(temporary_directory) / "elaris-llvm-22.list"
        run(
            "curl",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "https://apt.llvm.org/llvm-snapshot.gpg.key",
            "--output",
            str(key_file),
        )
        _require_key_fingerprint(key_file, LLVM_APT_KEY_FINGERPRINT, "LLVM")
        run(
            *privileged,
            "install",
            "-D",
            "-m",
            "0644",
            str(key_file),
            "/usr/share/keyrings/llvm-snapshot.gpg.key",
        )
        source_file.write_text(
            f"deb [signed-by=/usr/share/keyrings/llvm-snapshot.gpg.key] "
            f"https://apt.llvm.org/{release}/ llvm-toolchain-{release}-22 main\n"
        )
        run(
            *privileged,
            "install",
            "-D",
            "-m",
            "0644",
            str(source_file),
            "/etc/apt/sources.list.d/elaris-llvm-22.list",
        )
    run(*privileged, "apt-get", "update")
    run(
        *privileged,
        "apt-get",
        "install",
        "-y",
        "clang-22",
        "clangd-22",
        "clang-tools-22",
        "clang-format-22",
        "clang-tidy-22",
        "lld-22",
    )

    if _cmake_version_is_current():
        return
    if _linux_distribution_id() != "ubuntu":
        return

    with tempfile.TemporaryDirectory(prefix="elaris-kitware-") as temporary_directory:
        key_file = Path(temporary_directory) / "kitware-archive-latest.asc"
        source_file = Path(temporary_directory) / "kitware.list"
        run(
            "curl",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "https://apt.kitware.com/keys/kitware-archive-latest.asc",
            "--output",
            str(key_file),
        )
        _require_key_fingerprint(key_file, KITWARE_APT_KEY_FINGERPRINT, "Kitware")
        run(
            *privileged,
            "gpg",
            "--dearmor",
            "--yes",
            "--output",
            "/usr/share/keyrings/kitware-archive-keyring.gpg",
            str(key_file),
        )
        source_file.write_text(
            f"deb [signed-by=/usr/share/keyrings/kitware-archive-keyring.gpg] "
            f"https://apt.kitware.com/ubuntu/ {release} main\n"
        )
        run(
            *privileged,
            "install",
            "-D",
            "-m",
            "0644",
            str(source_file),
            "/etc/apt/sources.list.d/kitware.list",
        )
    run(*privileged, "apt-get", "update")
    run(*privileged, "apt-get", "install", "-y", "cmake")


def _linux_distribution_id() -> str:
    release = Path("/etc/os-release")
    if not release.is_file():
        return ""
    match = re.search(r"^ID=(?:\"([^\"]+)\"|'([^']+)'|([^\s]+))", release.read_text(errors="replace"), re.MULTILINE)
    return next((value for value in match.groups() if value), "") if match else ""


def _cmake_version_is_current() -> bool:
    cmake = command_path("cmake")
    if not cmake:
        return False
    result = subprocess.run([cmake, "--version"], capture_output=True, text=True, check=False)
    match = re.search(r"version\s+(\d+)\.(\d+)(?:\.(\d+))?", result.stdout)
    return bool(match and result.returncode == 0 and tuple(int(part or 0) for part in match.groups()) >= (3, 30, 0))


def _linux_package_manager() -> Optional[str]:
    release = Path("/etc/os-release")
    os_release = release.read_text(errors="replace") if release.is_file() else ""
    raw_ids = re.findall(r"^(?:ID|ID_LIKE)=(?:\"([^\"]+)\"|'([^']+)'|([^\s]+))", os_release, re.MULTILINE)
    ids = {identifier for group in raw_ids for value in group if value for identifier in value.split()}

    preferences = ("apt-get", "dnf", "pacman", "zypper")
    if "debian" in ids or "ubuntu" in ids:
        preferences = ("apt-get", *preferences[1:])
    elif "fedora" in ids:
        preferences = ("dnf", "apt-get", "pacman", "zypper")
    elif "arch" in ids or "manjaro" in ids:
        preferences = ("pacman", "apt-get", "dnf", "zypper")
    elif "opensuse" in ids or "suse" in ids:
        preferences = ("zypper", "apt-get", "dnf", "pacman")
    return next((manager for manager in preferences if shutil.which(manager)), None)


def _privileged_prefix() -> tuple[str, ...]:
    if os.geteuid() == 0:
        return ()
    if not shutil.which("sudo"):
        raise SystemExit("elaris: sudo is required to install Linux system packages")
    if os.environ.get("CI", "").lower() == "true":
        # CI may permit specific package commands without permitting sudo -v.
        return ("sudo", "-n")
    run("sudo", "-v")
    return ("sudo",)


def install_rust_toolchain() -> None:
    """Ensure rustup and the project's stable Rust toolchain are available to child commands."""
    cargo_bin = (Path(os.environ["CARGO_HOME"]) if os.environ.get("CARGO_HOME") else Path.home() / ".cargo") / "bin"

    def use_cargo_bin() -> None:
        path = os.environ.get("PATH", "")
        if cargo_bin.is_dir() and str(cargo_bin) not in path.split(os.pathsep):
            os.environ["PATH"] = os.pathsep.join(filter(None, (str(cargo_bin), path)))

    use_cargo_bin()

    if not command_path("rustup"):
        require("curl", "sh")
        with tempfile.TemporaryDirectory(prefix="elaris-rustup-") as temporary_directory:
            installer = Path(temporary_directory) / "rustup-init.sh"
            run(
                "curl",
                "--proto",
                "=https",
                "--tlsv1.2",
                "-sSf",
                "https://sh.rustup.rs",
                "-o",
                str(installer),
            )
            run("sh", str(installer), "-y", "--profile", "minimal", "--no-modify-path", "--default-toolchain", "none")
        use_cargo_bin()

    require("rustup")
    _ensure_rust_toolchain("stable")
    # Builds and `./elaris check` run on the version rust-toolchain.toml pins, the one CI installs.
    pinned = pinned_rust_channel()
    if pinned and pinned != "stable":
        _ensure_rust_toolchain(pinned)


def pinned_rust_channel() -> Optional[str]:
    """The Rust channel the repository pins in rust-toolchain.toml, if any."""
    match = re.search(r'^channel\s*=\s*"([^"]+)"', (ROOT / "rust-toolchain.toml").read_text(), re.MULTILINE)
    return match.group(1) if match else None


def install_ladybird_toolchain() -> None:
    """Install the Rust toolchain pinned by the Ladybird submodule."""
    toolchain_file = ROOT / "vendor" / "ladybird" / "rust-toolchain.toml"
    if not toolchain_file.is_file():
        raise SystemExit("elaris: Ladybird submodule is missing; run ./elaris setup")
    match = re.search(r'^channel\s*=\s*"([^"]+)"', toolchain_file.read_text(), re.MULTILINE)
    if not match:
        raise SystemExit(f"elaris: could not read Ladybird's Rust toolchain from {toolchain_file}")
    _ensure_rust_toolchain(match.group(1))


def verify_ladybird_compiler() -> None:
    """Run Ladybird's compiler selector so an unsupported C++ toolchain fails during setup."""
    compiler_script = ROOT / "vendor" / "ladybird" / "Meta" / "Utils" / "find_compiler.py"
    if not compiler_script.is_file():
        raise SystemExit("elaris: Ladybird submodule is missing; run ./elaris setup")
    run(sys.executable, str(compiler_script))


def _install_rust_toolchain(channel: str) -> None:
    run(
        "rustup",
        "toolchain",
        "install",
        channel,
        "--profile",
        "minimal",
        "--component",
        "clippy",
        "--component",
        "rustfmt",
    )


def _ensure_rust_toolchain(channel: str) -> None:
    components = ("clippy", "rustfmt")
    installed = subprocess.run(["rustup", "toolchain", "list"], capture_output=True, text=True, check=False)
    if installed.returncode:
        sys.stderr.write(installed.stderr)
        raise SystemExit(f"elaris: 'rustup toolchain list' failed with exit code {installed.returncode}")
    toolchains = {line.split()[0] for line in installed.stdout.splitlines() if line.split()}
    if not any(name == channel or name.startswith(f"{channel}-") for name in toolchains):
        _install_rust_toolchain(channel)
        return

    command = ["rustup", "component", "list", "--toolchain", channel, "--installed"]
    installed_components = subprocess.run(command, capture_output=True, text=True, check=False)
    if installed_components.returncode:
        # Some hosted images ship a toolchain whose installation was interrupted: it is listed but has
        # no manifest. Reinstalling it repairs the toolchain, where failing here would block setup.
        sys.stderr.write(installed_components.stderr)
        print(f"elaris: reinstalling the incomplete Rust toolchain {channel}", file=sys.stderr)
        # An interrupted install leaves files that make a forced reinstall report conflicts, so remove it first.
        for name in sorted(toolchains):
            if name == channel or name.startswith(f"{channel}-"):
                run("rustup", "toolchain", "uninstall", name)
        _install_rust_toolchain(channel)
        installed_components = subprocess.run(command, capture_output=True, text=True, check=False)
        if installed_components.returncode:
            sys.stderr.write(installed_components.stderr)
            raise SystemExit(
                f"elaris: 'rustup component list --toolchain {channel}' failed with exit code "
                f"{installed_components.returncode}"
            )
    present = {line.split("-", 1)[0] for line in installed_components.stdout.splitlines()}
    missing = [component for component in components if component not in present]
    if missing:
        run("rustup", "component", "add", *missing, "--toolchain", channel)


def verify_system_dependencies() -> None:
    system = platform.system()
    if system not in {"Darwin", "Linux"}:
        raise SystemExit(f"elaris: setup is supported on macOS and Linux, not {system}")
    if system == "Darwin":
        _verify_xcode_version()
    require("git", "cmake", "ninja", "pkg-config", "clang-format", "clang-tidy")
    _verify_cmake_version()
    if system == "Linux":
        _verify_qt_version()


def _verify_cmake_version() -> None:
    result = subprocess.run(
        [command_path("cmake") or "cmake", "--version"], capture_output=True, text=True, check=False
    )
    match = re.search(r"version\s+(\d+)\.(\d+)(?:\.(\d+))?", result.stdout)
    if result.returncode or not match:
        raise SystemExit(
            "elaris: could not determine the installed CMake version; Ladybird requires CMake 3.30 or newer"
        )
    version = tuple(int(part or 0) for part in match.groups())
    if version < (3, 30, 0):
        found = ".".join(str(part) for part in version)
        raise SystemExit(
            f"elaris: CMake {found} is too old; Ladybird requires CMake 3.30 or newer. "
            "Install a newer CMake, then rerun ./elaris setup."
        )


def _verify_qt_version() -> None:
    candidates = (
        ("pkg-config", "--modversion", "Qt6Core"),
        ("qtpaths6", "--qt-version"),
        ("qmake6", "-query", "QT_VERSION"),
    )
    version = None
    for command in candidates:
        if not command_path(command[0]):
            continue
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        if result.returncode == 0 and (lines := result.stdout.strip().splitlines()):
            version = lines[0]
            break
    match = re.match(r"(\d+)\.(\d+)", version or "")
    if not match or tuple(int(part) for part in match.groups()) < (6, 10):
        found = version or "not found"
        raise SystemExit(
            f"elaris: Qt 6.10 or newer is required to build Ladybird (found {found}). "
            "Install a current Qt 6 development kit (see SETUP.md), or use ./elaris linux-build with Docker."
        )


def _verify_xcode_version() -> None:
    xcode_select = shutil.which("xcode-select")
    if not xcode_select:
        raise SystemExit("elaris: Xcode 26 or newer is required, including its command-line tools.")
    developer_dir = subprocess.run([xcode_select, "-p"], capture_output=True, text=True, check=False)
    if (
        developer_dir.returncode
        or "/Contents/Developer" not in developer_dir.stdout.strip()
        or "CommandLineTools" in developer_dir.stdout
    ):
        raise SystemExit(
            "elaris: select the full Xcode installation with xcode-select before building Ladybird."
        )
    if not command_path("xcodebuild"):
        raise SystemExit(
            "elaris: Xcode 26 or newer is required. Install Xcode, select it with xcode-select, then rerun setup."
        )
    result = subprocess.run(
        [command_path("xcodebuild") or "xcodebuild", "-version"], capture_output=True, text=True, check=False
    )
    match = re.search(r"^Xcode\s+(\d+)", result.stdout, re.MULTILINE)
    if result.returncode or not match or int(match.group(1)) < 26:
        found = match.group(1) if match else "unknown"
        raise SystemExit(f"elaris: Xcode 26 or newer is required to build Ladybird (found {found}).")
