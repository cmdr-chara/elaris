"""Relocatable Ladybird runtimes for development, never inputs to release builds."""

from __future__ import annotations

import hashlib
import json
import os
import platform
import re
import secrets
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from . import dev_artifact, packaging, release_engine as native, ui
from .common import CPP_BUILD_DIR, ENGINE, ROOT
from .version import application_version

CACHE = ROOT / "build/dev-engines"
UPLOAD = ROOT / "build/dev-engine-upload"
WORKFLOW = ".github/workflows/warm-release-engine.yml"
MAX_AGE = 7 * 86400
# The local application, its metadata and its ad-hoc seal are not part of the engine.
MAC_LOCAL = frozenset((
    "MacOS/elaris", "Info.plist", "Resources/Assets.car", "Resources/Icon.icns",
    "_CodeSignature", "_CodeSignature/CodeResources",
))
LINUX_LOCAL = frozenset(("bin/elaris",))
CUSTOM = (
    "CI", "GITHUB_ACTIONS", "ELARIS_LADYBIRD_LIB_DIR", "ELARIS_LADYBIRD_RESOURCE_DIR",
    "ELARIS_SESSION_PROBES", "LADYBIRD_BUILD_DIR", "CMAKE_TOOLCHAIN_FILE", "CARGO_BUILD_TARGET",
)


def target() -> str:
    arch = platform.machine()
    if sys.platform == "darwin" and arch == "arm64" and int(platform.mac_ver()[0].split(".")[0]) >= 26:
        return "macos-arm64"
    if sys.platform == "linux" and arch in {"aarch64", "x86_64"}:
        libc = (os.confstr("CS_GNU_LIBC_VERSION") or "").split()
        if len(libc) == 2 and libc[0] == "glibc" and tuple(map(int, libc[1].split("."))) >= (2, 39):
            return f"linux-{arch}"
    raise ValueError("unsupported runtime platform")


def source_key(*, producer: bool = False) -> str:
    """Unlike the release key, match the portable ABI, not a runner's absolute paths or compiler."""
    def git(*args):
        return subprocess.check_output(("git", *args), cwd=ROOT, stderr=subprocess.PIPE)

    host = target()
    setup = "macos" if host == "macos-arm64" else "linux"
    paths = (
        "vendor/ladybird", ".gitmodules", "bridge", *native.NATIVE_TOOL_FILES,
        f".github/actions/release-setup-{setup}", WORKFLOW, "tools/elaris_cli/release_engine.py",
        "tools/elaris_cli/packaging.py", "tools/elaris_cli/dev_engine.py", "src/ladybird/bridge/ffi.rs", "build.rs",
    )
    if git("rev-parse", "HEAD:vendor/ladybird").decode().strip() != native.AUDITED_PIN:
        raise ValueError("unaudited pin")
    if not producer:
        if git("status", "--porcelain", "--untracked-files=normal", "--ignore-submodules=none", "--", *paths):
            raise ValueError("local native changes")
        if ENGINE.is_dir() and not (ENGINE / ".git").exists() and any(ENGINE.iterdir()):
            raise ValueError("local Ladybird checkout")
    entries = git("ls-tree", "-rz", "HEAD", "--", *paths).split(b"\0")
    digest = hashlib.sha256(b"\0".join(entry for entry in entries if not entry.endswith(b".md")))
    digest.update(application_version(ROOT / "Cargo.toml").encode())
    return f"dev-engine-v1-{host}-{digest.hexdigest()}"


def _contents(root: Path) -> Path:
    return root / "ElarisDev.app/Contents" if sys.platform == "darwin" else root


def _local() -> frozenset[str]:
    return MAC_LOCAL if sys.platform == "darwin" else LINUX_LOCAL


def _linkage(contents: Path) -> None:
    """Check the system dependencies that neither the archive nor a Rust build supplies."""
    mac = sys.platform == "darwin"
    helpers = contents / ("MacOS" if mac else "libexec")
    bridge = contents / "lib" / ("libelaris_ladybird.dylib" if mac else "libelaris_ladybird.so")
    binaries = [bridge]
    for name in native.HELPERS | ({"ladybird-reaper"} if mac else set()):
        helper = helpers / name
        if not os.access(helper, os.X_OK):
            raise ValueError("missing Ladybird helper")
        binaries.append(helper)
    if not all(native._elf_or_macho(path) for path in binaries):
        raise ValueError("wrong architecture or missing bridge")
    if mac:
        # The producer verified bundle-relative linkage and re-signed the helpers with their entitlements.
        for path in binaries:
            subprocess.run(["codesign", "--verify", path], check=True, capture_output=True)
    else:
        binaries.extend((contents / "lib").glob("*-ladybird.so.*"))
        result = subprocess.run(["ldd", *binaries], env={"PATH": os.defpath, "LC_ALL": "C"},
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True)
        if b"not found" in result.stdout:
            raise ValueError("unsatisfied system library")


def _package() -> Path:
    """Use the real release relocators, with a link probe in place of the Rust application."""
    lib = CPP_BUILD_DIR / "lib"
    probe = ROOT / "build" / "elaris"
    flags = ["-Wl,-headerpad_max_install_names"] if sys.platform == "darwin" else ["-Wl,--allow-shlib-undefined"]
    subprocess.run(
        ["cc", "-x", "c", "-", *flags, f"-L{lib}", f"-Wl,-rpath,{lib}", "-lelaris_ladybird", "-o", probe],
        input=b"extern void elaris_ladybird_set_dev_options(unsigned);"
              b"int main(void) { elaris_ladybird_set_dev_options(0); return 0; }",
        check=True,
    )
    if sys.platform == "darwin":
        installed = packaging.macos_release_bundle(probe, "dev", fresh=True)
    else:
        installed = packaging.linux_prefix_bundle(probe, ROOT / "build/dev-prefix", fresh=True)
        subprocess.run([sys.executable, ROOT / "packaging/linux/check-glibc-baseline.py",
                        installed.parents[1], "2.39"], check=True)
    contents = installed.parents[1]
    _linkage(contents)
    subprocess.run([installed], env={"PATH": os.defpath}, check=True)
    return contents


def export(key: str, *, restore: bool) -> None:
    if os.environ.get("GITHUB_REF") != "refs/heads/main" or os.environ.get("ELARIS_BASELINE_CPU") != "1":
        raise ValueError("development engines are produced on main with the portable CPU baseline only")
    engine = native.validate(key)
    if not _fresh(engine.get("built_at")):
        # An exact immutable release cache still works for shipping. Re-uploading it
        # must not reset its age, and no native rebuild is scheduled just to refresh it.
        print("Skipping developer upload: the native build is not from the last seven days.")
        return
    if restore:
        native.restore(key)
    identity = source_key(producer=True)
    contents = _package()
    files = native._inventory(contents, exclude=_local())
    # The Actions ZIP loses executable bits and symlinks. Upload regular blobs only;
    # the verified manifest owns the layout. No paths from ZIP entries get extracted.
    blobs = UPLOAD / "blobs"
    blobs.mkdir(parents=True)
    for name, entry in files.items():
        if entry[0] == "file" and not (blobs / entry[2]).exists():
            os.link(contents / name, blobs / entry[2])
    manifest = {
        "identity": identity, "key": key, "built_at": engine["built_at"], **native.provenance(),
        "files": files, "macos": platform.mac_ver()[0] if sys.platform == "darwin" else None,
    }
    (UPLOAD / native.MANIFEST).write_bytes(native._json(manifest))
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        print(f"name={identity}", file=output)


def _snapshot(contents: Path, raw: bytes) -> str:
    """Cheap local change detection, never used to accept a downloaded archive."""
    digest = hashlib.sha256(raw)
    digest.update(platform.release().encode())
    if sys.platform == "linux":
        linker = Path("/etc/ld.so.cache")
        if linker.exists():
            digest.update(str(linker.stat().st_ctime_ns).encode())
    else:
        digest.update(platform.mac_ver()[0].encode())

    def visit(directory: Path, prefix: str) -> None:
        for item in sorted(os.scandir(directory), key=lambda entry: entry.name):
            name = prefix + item.name
            if name in _local() or name == native.MANIFEST:
                continue
            info = item.stat(follow_symlinks=False)
            # Directories also contain the local app, so count their mode and children rather than timestamps.
            digest.update(os.fsencode(name) + b"\0" + str(info.st_mode).encode())
            if stat.S_ISDIR(info.st_mode):
                visit(Path(item.path), name + "/")
            else:
                digest.update(str((info.st_dev, info.st_ino, info.st_size, info.st_ctime_ns, info.st_mtime_ns)).encode())

    visit(contents, "")
    return digest.hexdigest()


def _fresh(built_at: object) -> bool:
    return type(built_at) is int and 0 <= time.time() - built_at <= MAX_AGE


def _validate(root: Path, identity: str, *, previous: str | None = None) -> str:
    contents = _contents(root)
    if root.is_symlink() or contents.is_symlink() or (root / native.MANIFEST).is_symlink():
        raise ValueError("invalid cache location")
    raw = (root / native.MANIFEST).read_bytes()
    manifest = json.loads(raw)
    native._validate_key(manifest["key"])
    if manifest["identity"] != identity or not _fresh(manifest.get("built_at")):
        raise ValueError("stale engine")
    if sys.platform == "darwin":
        minimum = manifest.get("macos")
        if not isinstance(minimum, str) or not re.fullmatch(r"[0-9]+(?:\.[0-9]+)*", minimum):
            raise ValueError("invalid macOS requirement")
        if tuple(map(int, platform.mac_ver()[0].split("."))) < tuple(map(int, minimum.split("."))):
            raise ValueError("newer macOS required")
    if any((contents / path).is_symlink() for path in _local()):
        raise ValueError("unexpected local symlink")
    snapshot = _snapshot(contents, raw)
    if previous != snapshot:
        if native._inventory(contents, exclude=_local()) != manifest["files"]:
            raise ValueError("damaged development engine")
        _linkage(contents)
    return snapshot


MISS = (ValueError, RuntimeError, KeyError, IndexError, TypeError, OSError, subprocess.SubprocessError, *dev_artifact.ERRORS)


def _download(identity: str) -> tuple[Path, str]:
    CACHE.mkdir(parents=True, exist_ok=True)
    for candidate in dev_artifact.candidates(identity, WORKFLOW, target()):
        with tempfile.TemporaryDirectory(dir=CACHE) as directory:
            staging = Path(directory) / "staging"
            try:
                dev_artifact.fetch(identity, candidate, staging, _contents(staging), _local())
                verified = _validate(staging, identity)
            except MISS:
                continue
            if source_key() != identity:
                raise ValueError("native inputs changed during download")
            # Keep the prior generation available to any launch that already selected it.
            root = CACHE / f"{identity}-{secrets.token_hex(16)}"
            staging.rename(root)
            return root, verified
    raise ValueError("no compatible fresh main build")


def resolve() -> Path | None:
    """Use a verified, separate runtime for a debug launch, otherwise leave the source path untouched."""
    if os.environ.get("ELARIS_PREBUILT_ENGINE", "1") != "1" or any(os.environ.get(name) for name in CUSTOM):
        return None
    try:
        identity = source_key()
        receipt = CACHE / f"{identity}.verified"
        try:
            if not receipt.is_file() or receipt.is_symlink():
                raise ValueError("invalid cache receipt")
            name, previous = receipt.read_text().splitlines()
            if not re.fullmatch(re.escape(identity) + r"-[0-9a-f]{32}", name):
                raise ValueError("invalid cache generation")
            root = CACHE / name
            verified = _validate(root, identity, previous=previous)
            if verified == previous:
                return root
        except MISS:
            if not shutil.which("gh"):
                return None
            root, verified = _download(identity)
        with tempfile.NamedTemporaryFile(dir=CACHE, mode="w", delete=False) as output:
            output.write(f"{root.name}\n{verified}\n")
        Path(output.name).replace(receipt)
        return root
    except MISS:
        ui.muted("No fresh, compatible prebuilt Ladybird available.")
        return None


def library(root: Path) -> str:
    return str(_contents(root) / "lib")


def stage_app(root: Path, executable: Path) -> Path:
    """Keep the local Rust app beside its matching helpers, never inside the native source tree."""
    if sys.platform == "darwin":
        return packaging.macos_app_bundle(executable, f"dev-engines/{root.name}/ElarisDev")
    installed = root / "bin" / "elaris"
    if not installed.exists() or installed.stat().st_mtime_ns != executable.stat().st_mtime_ns:
        with tempfile.TemporaryDirectory(dir=installed.parent) as directory:
            temporary = Path(directory) / "elaris"
            shutil.copy2(executable, temporary)
            temporary.replace(installed)
    return installed


if __name__ == "__main__":
    export(sys.argv[1], restore="--restore" in sys.argv[2:])
