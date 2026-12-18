"""Exercise the dev runtime contract offline, without loading any foreign native code."""

import argparse
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest
from unittest.mock import patch
import zipfile

from tools.elaris_cli import dev_artifact as artifact, dev_engine as dev, project, release_engine as native


class DevEngine(unittest.TestCase):
    def setUp(self):
        self.scope = contextlib.ExitStack()
        self.addCleanup(self.scope.close)
        self.root = Path(self.scope.enter_context(tempfile.TemporaryDirectory()))
        self.scope.enter_context(patch.dict(os.environ, {
            "PATH": os.environ["PATH"], "GITHUB_OUTPUT": str(self.root / "output"),
            "GITHUB_REF": "refs/heads/main", "ELARIS_BASELINE_CPU": "1",
        }, clear=True))
        self.scope.enter_context(patch.multiple(
            dev, ROOT=self.root, CACHE=self.root / "build/dev-engines", CPP_BUILD_DIR=self.root / "build/cpp-ladybird",
            ENGINE=self.root / "vendor/ladybird", UPLOAD=self.root / "upload",
        ))

    def test_portable_identity_includes_pin_bridge_abi_and_version_not_ui(self):
        def git(*args):
            subprocess.run(["git", "-c", "user.name=fixture", "-c", "user.email=fixture@example.invalid",
                            *args], cwd=self.root, check=True, capture_output=True)

        def commit():
            git("add", ".")
            git("commit", "-qm", "fixture", "--no-gpg-sign")

        git("init")
        dev.ENGINE.mkdir(parents=True)
        git("update-index", "--add", "--cacheinfo", f"160000,{native.AUDITED_PIN},vendor/ladybird")
        manifest = self.root / "Cargo.toml"
        manifest.write_text('[workspace.package]\nversion = "1.0.0"\n')
        bridge = self.root / "bridge/code.cpp"
        bridge.parent.mkdir()
        bridge.touch()
        ffi = self.root / "src/ladybird/bridge/ffi.rs"
        ffi.parent.mkdir(parents=True)
        ffi.touch()
        commit()
        with patch.object(dev, "target", return_value="linux-x86_64") as target:
            key = dev.source_key()
            (self.root / "src/ui.rs").write_text("fn repaint() {}")
            commit()
            self.assertEqual(dev.source_key(), key)
            for path in (bridge, ffi, bridge.parent / "new.patch"):
                path.write_text("change")
                with self.assertRaises(ValueError):
                    dev.source_key()
                commit()
                self.assertNotEqual(dev.source_key(), key)
                key = dev.source_key()
            manifest.write_text('[workspace.package]\nversion = "1.1.0"\n')
            self.assertNotEqual(dev.source_key(), key)
            key = dev.source_key()
            target.return_value = "linux-aarch64"
            self.assertNotEqual(dev.source_key(), key)
            git("update-index", "--cacheinfo", f"160000,{'e' * 40},vendor/ladybird")
            with self.assertRaises(ValueError):
                dev.source_key()
            git("commit", "-qm", "new pin", "--no-gpg-sign")
            with self.assertRaisesRegex(ValueError, "unaudited"):
                dev.source_key()

    def test_host_limits(self):
        with patch.object(dev.sys, "platform", "linux"), patch.object(dev.platform, "machine", return_value="aarch64"):
            with patch.object(os, "confstr", return_value="glibc 2.39", create=True):
                self.assertEqual(dev.target(), "linux-aarch64")
            for version in ("glibc 2.38", "musl 1.2"):
                with patch.object(os, "confstr", return_value=version, create=True), self.assertRaises(ValueError):
                    dev.target()
        with patch.object(dev.sys, "platform", "darwin"), patch.object(dev.platform, "machine", return_value="arm64"):
            with patch.object(dev.platform, "mac_ver", return_value=("26.1",)):
                self.assertEqual(dev.target(), "macos-arm64")
            with patch.object(dev.platform, "mac_ver", return_value=("15.1",)), self.assertRaises(ValueError):
                dev.target()

    def _producer(self, mac=False):
        self.scope.enter_context(patch.object(dev.sys, "platform", "darwin" if mac else "linux"))
        self.scope.enter_context(patch.object(dev.platform, "mac_ver", return_value=("26.1",)))
        self.scope.enter_context(patch.object(dev.platform, "machine", return_value="arm64" if mac else "x86_64"))
        self.scope.enter_context(patch.object(dev.shutil, "which", return_value="gh"))
        self.scope.enter_context(patch.object(dev, "source_key", return_value="fixture"))
        self.scope.enter_context(patch.object(dev, "target", return_value="macos-arm64" if mac else "linux-x86_64"))
        self.jobs = []
        self.scope.enter_context(patch.object(dev.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, b"")))
        contents = dev._contents(self.root / "prefix")
        lib = contents / "lib"
        lib.mkdir(parents=True)
        (lib / "dep").write_bytes(b"data")
        (lib / "link").symlink_to("dep")
        header = (b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01" + bytes(12) if mac
                  else b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00")
        (lib / ("libelaris_ladybird.dylib" if mac else "libelaris_ladybird.so")).write_bytes(header)
        helpers = contents / ("MacOS" if mac else "libexec")
        helpers.mkdir()
        for name in native.HELPERS | ({"ladybird-reaper"} if mac else set()):
            (helpers / name).write_bytes(header)
            (helpers / name).chmod(0o755)
        binary = contents / ("MacOS/elaris" if mac else "bin/elaris")
        binary.parent.mkdir(exist_ok=True)
        binary.write_bytes(b"link probe")
        provenance = {"producer": "3" * 40, "run": "7", "attempt": "1"}
        with patch.object(dev, "_package", return_value=contents), patch.object(native, "restore") as restore, \
             patch.object(native, "validate", return_value={"built_at": int(time.time()) - 100}), \
             patch.object(native, "provenance", return_value=provenance):
            dev.export("release-engine-v1-" + "a" * 64, restore=True)
            restore.assert_called_once()
        self.archive = Path(shutil.make_archive(str(self.root / "artifact"), "zip", dev.UPLOAD))
        self.run = {
            "id": 7, "head_sha": provenance["producer"], "head_branch": "main", "status": "completed",
            "repository": {"id": artifact.REPOSITORY_ID}, "head_repository": {"id": artifact.REPOSITORY_ID},
            "event": "push", "conclusion": "success", "path": dev.WORKFLOW, "run_attempt": 1,
        }
        self.item = {
            "id": 11, "name": "fixture", "expired": False, "size_in_bytes": self.archive.stat().st_size,
            "digest": "sha256:" + native._hash(self.archive),
            "workflow_run": {"id": 7, "head_sha": provenance["producer"], "head_branch": "main",
                             "repository_id": artifact.REPOSITORY_ID, "head_repository_id": artifact.REPOSITORY_ID},
        }

        def api(endpoint, *, output=None):
            if endpoint.startswith("artifacts?"):
                return {"artifacts": [self.item]}
            if endpoint == "runs/7":
                return self.run
            if endpoint == "runs/7/jobs?filter=all&per_page=100":
                return {"jobs": self.jobs}
            self.assertEqual(endpoint, "artifacts/11/zip")
            output.write(self.archive.read_bytes())

        return self.scope.enter_context(patch.object(artifact, "_api", side_effect=api))

    def test_linux_cold_then_offline_hit_and_reject_corruption(self):
        api = self._producer()
        root = dev.resolve()
        self.assertEqual(root.parent, dev.CACHE)
        self.assertTrue((root / "lib/link").is_symlink())
        self.assertTrue(os.access(root / "libexec/ladybird-render", os.X_OK))
        self.assertFalse((root / "bin/elaris").exists())
        self.assertFalse(dev.CPP_BUILD_DIR.exists())
        api.reset_mock()
        (root / "bin/elaris").write_bytes(b"Rust app")
        with patch.object(native, "_inventory") as inventory, patch.object(dev, "_linkage") as linkage:
            self.assertEqual(dev.resolve(), root)
            api.assert_not_called()
            inventory.assert_not_called()
            linkage.assert_not_called()
        (root / "lib/dep").write_text("edit")
        with patch.object(shutil, "which", return_value=None):
            self.assertIsNone(dev.resolve())
        refreshed = dev.resolve()
        self.assertNotEqual(root, refreshed)
        self.assertEqual((refreshed / "lib/dep").read_bytes(), b"data")
        self.assertEqual((root / "lib/dep").read_bytes(), b"edit")

    def test_incompatible_artifact_does_not_mask_a_compatible_one(self):
        api = self._producer(mac=True)
        original = api.side_effect
        compatible = self.item
        for minimum in ("27.0", None):
            with self.subTest(minimum=minimum):
                manifest = dev.UPLOAD / native.MANIFEST
                info = json.loads(manifest.read_bytes())
                manifest.write_text(json.dumps({**info, "macos": minimum}))
                unsuitable = Path(shutil.make_archive(str(self.root / "unsuitable"), "zip", dev.UPLOAD))
                candidate = {**compatible, "id": 12, "size_in_bytes": unsuitable.stat().st_size,
                             "digest": "sha256:" + native._hash(unsuitable)}

                def list_candidates(endpoint, *, output=None):
                    if endpoint.startswith("artifacts?"):
                        return {"artifacts": [candidate, compatible]}
                    if endpoint == "artifacts/12/zip":
                        output.write(unsuitable.read_bytes())
                        return None
                    return original(endpoint, output=output)

                api.side_effect = list_candidates
                with patch.object(dev, "CACHE", self.root / f"cache-{minimum}"):
                    root = dev.resolve()
                    self.assertIsNotNone(root)
                    self.assertEqual(json.loads((root / native.MANIFEST).read_bytes())["macos"], "26.1")

    def test_managed_override_checks_freshness_external_override_is_preserved(self):
        managed = self.root / "managed"
        managed.mkdir()
        (managed / "libelaris_ladybird.so").touch()
        alias = self.root / "alias"
        alias.symlink_to(managed, target_is_directory=True)
        external = self.root / "external"
        external.mkdir()
        (external / "libelaris_ladybird.so").touch()
        args = argparse.Namespace(build_ladybird=False)
        with patch.object(project, "BRIDGE_LIB_DIRS", (managed,)), \
             patch.object(project.engine, "local_runtime_is_current", return_value=False) as probe, \
             patch.object(dev, "resolve", return_value=self.root / "prebuilt") as resolve:
            os.environ["ELARIS_LADYBIRD_LIB_DIR"] = str(alias)
            self.assertEqual(project._development_engine(args), (self.root / "prebuilt", False))
            probe.assert_called_once()
            resolve.assert_called_once()
            self.assertNotIn("ELARIS_LADYBIRD_LIB_DIR", os.environ)
            os.environ["ELARIS_LADYBIRD_LIB_DIR"] = str(external)
            self.assertEqual(project._development_engine(args), (None, True))
            self.assertEqual(os.environ["ELARIS_LADYBIRD_LIB_DIR"], str(external))
            probe.assert_called_once()

    def test_refresh_preserves_a_runtime_already_selected_by_another_launch(self):
        self._producer()
        first = dev.resolve()
        manifest = dev.UPLOAD / native.MANIFEST
        info = json.loads(manifest.read_bytes())
        now = info["built_at"] + dev.MAX_AGE + 1
        manifest.write_text(json.dumps({**info, "built_at": now}))
        shutil.make_archive(str(self.root / "artifact"), "zip", dev.UPLOAD)
        self.item.update(size_in_bytes=self.archive.stat().st_size, digest="sha256:" + native._hash(self.archive))
        with patch.object(dev.time, "time", return_value=now):
            second = dev.resolve()
            self.assertNotEqual(first, second)
            self.assertEqual(dev.resolve(), second)
            self.assertEqual(json.loads((first / native.MANIFEST).read_bytes()), info)
            self.assertEqual((first / "lib/dep").read_bytes(), b"data")
            self.assertEqual((second / "lib/dep").read_bytes(), b"data")

    def test_macos_preserves_helpers_but_not_the_smoke_binary(self):
        self._producer(mac=True)
        root = dev.resolve()
        self.assertTrue((root / "ElarisDev.app/Contents/MacOS/ladybird-reaper").is_file())
        self.assertFalse((root / "ElarisDev.app/Contents/MacOS/elaris").exists())
        self.assertEqual(dev.library(root), str(root / "ElarisDev.app/Contents/lib"))
        with patch.object(dev.platform, "mac_ver", return_value=("26.0",)):
            self.assertIsNone(dev.resolve())

    def test_untrusted_wrong_attempt_or_corrupt_archive_never_installs(self):
        api = self._producer()
        for change in ({"event": "pull_request"}, {"head_repository": {"id": 9}}, {"path": "other"},
                       {"head_branch": "feature"}, {"conclusion": "failure"}, {"run_attempt": 2}):
            with self.subTest(change=change), patch.dict(self.run, change):
                self.assertIsNone(dev.resolve())
        with patch.dict(self.item, {"digest": "sha256:" + "0" * 64}):
            self.assertIsNone(dev.resolve())
        api.side_effect = subprocess.TimeoutExpired("gh", 15)
        self.assertIsNone(dev.resolve())
        self.assertFalse(any(dev.CACHE.iterdir()))

    def test_only_the_matching_successful_target_can_survive_another_target_failure(self):
        self._producer()
        self.run["conclusion"] = "failure"
        job = {"name": "warm (macos-arm64) / Ladybird (macos-arm64)", "status": "completed",
               "conclusion": "success", "run_id": 7, "run_attempt": 1, "head_sha": self.run["head_sha"]}
        self.jobs.append(job)
        self.assertIsNone(dev.resolve())
        job["name"] = "warm (linux-x86_64) / Ladybird (linux-x86_64)"
        job["conclusion"] = "failure"
        self.assertIsNone(dev.resolve())
        job["conclusion"] = "success"
        self.assertIsNotNone(dev.resolve())

    def test_partial_rerun_requires_the_exact_successful_producer_attempt(self):
        self._producer()
        self.run["run_attempt"] = 2
        job = {"name": "warm (linux-x86_64) / Ladybird (linux-x86_64)", "status": "completed",
               "conclusion": "success", "run_id": 7, "run_attempt": 2, "head_sha": self.run["head_sha"]}
        self.jobs.append(job)
        self.assertIsNone(dev.resolve())  # Attempt 2 does not vouch for an upload from attempt 1.
        job["run_attempt"] = 1
        for change in ({"conclusion": "failure"}, {"run_id": 8}, {"head_sha": "4" * 40}, {"run_attempt": 3}):
            with self.subTest(change=change), patch.dict(job, change):
                self.assertIsNone(dev.resolve())
        self.assertIsNotNone(dev.resolve())

    def test_local_macho_matches_host_without_loosening_release_validation(self):
        path = self.root / "helper"
        for cpu, arch in ((7, "x86_64"), (12, "arm64")):
            path.write_bytes(bytes.fromhex("cffaedfe") + bytes([cpu, 0, 0, 1]) + bytes(12))
            for machine in ("x86_64", "arm64", "unknown"):
                with patch.object(native.sys, "platform", "darwin"), patch.object(native.platform, "machine", return_value=machine):
                    self.assertEqual(native._elf_or_macho(path, local=True), machine == arch)
                    self.assertEqual(native._elf_or_macho(path), arch == "arm64")

    def test_missing_source_prerequisites_offer_explicit_recovery(self):
        with patch.object(project.engine, "ENGINE", dev.ENGINE), self.assertRaisesRegex(
            SystemExit, "./elaris setup --run --build-ladybird"
        ):
            project.engine.build_for_elaris()

    def test_rejects_zip_manifest_traversal_links_special_modes_and_app_overrides(self):
        data = hashlib.sha256(b"").hexdigest()
        with zipfile.ZipFile(io.BytesIO(), "w") as archive:
            archive.writestr("blobs/" + data, b"")
            for name, entry in (("../file", ["file", 0o644, data]), ("/file", ["directory", 0o755]),
                                ("link", ["symlink", "../escape"]), ("link", ["symlink", "/tmp"]),
                                ("bin/elaris", ["file", 0o755, data]), ("device", ["fifo", 0o600]),
                                ("setuid", ["file", 0o4755, data])):
                with self.subTest(name=name), self.assertRaises(ValueError):
                    artifact._install(archive, {name: entry}, self.root / "staging", dev.LINUX_LOCAL)

    def test_source_override_ci_and_custom_build_never_access_network(self):
        with patch.object(dev, "source_key") as key:
            for name in dev.CUSTOM:
                with patch.dict(os.environ, {name: "1"}):
                    self.assertIsNone(dev.resolve())
            with patch.dict(os.environ, {"ELARIS_PREBUILT_ENGINE": "0"}):
                self.assertIsNone(dev.resolve())
            key.assert_not_called()

    def test_age_uses_native_build_time_including_at_the_boundary(self):
        self._producer()
        stored = json.loads((dev.UPLOAD / native.MANIFEST).read_text())["built_at"]
        with patch.object(dev.time, "time", return_value=stored + 7 * 86400):
            self.assertIsNotNone(dev.resolve())
        with patch.object(dev.time, "time", return_value=stored + 7 * 86400 + 1):
            self.assertIsNone(dev.resolve())
        self.assertFalse(dev._fresh(None))
        self.assertFalse(dev._fresh(True))
        self.assertFalse(dev._fresh(int(time.time()) + 1))

    def test_warm_repackaging_does_not_refresh_an_old_native_build(self):
        for age in (None, int(time.time()) - 8 * 86400):
            with patch.object(native, "validate", return_value={"built_at": age}), \
                 patch.object(native, "restore") as restore, patch.object(dev, "_package") as package:
                dev.export("release-engine-v1-" + "a" * 64, restore=True)
            package.assert_not_called()
            restore.assert_not_called()
            self.assertFalse(dev.UPLOAD.exists())
            self.assertFalse((self.root / "output").exists())

    def test_source_build_requires_explicit_yes_and_defaults_to_no(self):
        for tty, reply, allow, accepted in (
            (True, "y\n", False, True), (True, "YES\n", False, True),
            (True, "\n", False, False), (True, "n\n", False, False),
            (True, "", False, False), (False, "y\n", False, False),
            (False, "", True, True),
        ):
            with self.subTest(tty=tty, reply=reply, allow=allow), \
                 patch.object(dev, "resolve", return_value=None), \
                 patch.object(project.engine, "local_runtime_is_current", return_value=False), \
                 patch.object(project.sys, "stdin", io.StringIO(reply)), \
                 patch.object(project.sys.stdin, "isatty", return_value=tty), \
                 patch.object(project.sys, "stderr", io.StringIO()), \
                 patch.object(project.sys.stderr, "isatty", return_value=tty):
                args = argparse.Namespace(build_ladybird=allow)
                if accepted:
                    self.assertEqual(project._development_engine(args), (None, False))
                else:
                    with self.assertRaisesRegex(SystemExit, "source build not started"):
                        project._development_engine(args)

    @patch.object(project.sys, "platform", "linux")
    def test_setup_decline_does_not_install_prerequisites(self):
        with patch.object(dev, "resolve", return_value=None), \
             patch.object(project.engine, "local_runtime_is_current", return_value=False), \
             patch.object(project.sys.stdin, "isatty", return_value=False), \
             patch.object(project, "dependencies") as deps, patch.object(project, "build") as build:
            with self.assertRaisesRegex(SystemExit, "source build not started"):
                project.setup(argparse.Namespace(ui=False, run=True, dry_run=False))
        deps.install_system_dependencies.assert_not_called()
        build.assert_not_called()

    def test_rust_only_edit_reuses_local_engine_before_trying_the_network(self):
        args = argparse.Namespace(ui=False, linux_ui=False, release=False, jobs=None, url=None, rune_args=[])
        with patch.object(project, "ROOT", self.root), patch.object(project, "sync_workspace_lockfile"), \
             patch.object(project, "BRIDGE_LIB_DIRS", (self.root / "lib",)), \
             patch.object(project.engine, "local_runtime_is_current", return_value=True), \
             patch.object(dev.sys, "platform", "linux"), patch.object(dev, "resolve") as remote, \
             patch.object(project.engine, "build_for_elaris") as native_build, \
             patch.object(project, "run_step") as rust_build, patch.object(project, "run") as run:
            library = self.root / "lib/libelaris_ladybird.so"
            library.parent.mkdir()
            library.touch()
            target = self.root / "target/debug"
            target.mkdir(parents=True)
            project.launch(args)
        remote.assert_not_called()
        native_build.assert_not_called()
        rust_build.assert_called_once()
        run.assert_called_once_with(str(target / ("elaris.exe" if os.name == "nt" else "elaris")))

    def test_existing_local_engine_must_be_complete_and_ninja_must_report_no_work(self):
        engine = project.engine
        b = dev.CPP_BUILD_DIR
        e = dev.ENGINE
        (e / ".git").mkdir(parents=True)
        (b / "lib").mkdir(parents=True)
        (b / "build.ninja").touch()
        deps = b / "vcpkg/fixture/lib"
        deps.mkdir(parents=True)
        stamp = b / "elaris-dependencies.stamp"
        stamp.write_text("deps\ntools\n")
        helper_dir = b / "libexec"
        helper_dir.mkdir()
        for name in native.HELPERS:
            path = helper_dir / name
            path.touch()
            path.chmod(0o755)
        bridge = b / "lib/libelaris_ladybird.so"
        bridge.touch()
        resources = b / "share/Lagom"
        resources.mkdir(parents=True)
        (resources / "data").touch()
        with patch.multiple(engine, ROOT=self.root, ENGINE=e, CPP_BUILD_DIR=b, VCPKG_INSTALLED=b / "vcpkg",
                            DEPENDENCIES_STAMP=stamp), patch.object(engine, "dependencies_fingerprint", return_value="deps"), \
             patch.object(engine, "toolchain_fingerprint", return_value="tools"), \
             patch.object(engine, "vcpkg_triplet", return_value="fixture"), \
             patch.object(engine, "prepare_ladybird_paths"), \
             patch.object(native, "_layout", return_value={b / "lib": "native", helper_dir: "helpers",
                                                          resources: "resources", deps: "vcpkg"}), \
             patch.object(native, "_elf_or_macho", side_effect=lambda path, *, local: local and path.is_file()), \
             patch.object(dev.sys, "platform", "linux"), \
             patch.object(engine.cpp, "configure_command", return_value=["cmake"]), \
             patch.object(engine.cpp, "configure_is_current", return_value=True) as cfg, \
             patch.object(engine.cpp, "configured_version_is_current", return_value=True), \
             patch.object(engine.subprocess, "check_output", return_value=b"native-pin") as pin, \
             patch.object(engine.subprocess, "run") as ninja:
            ninja.return_value.stdout = "ninja: Entering directory /build\nninja: no work to do.\n"
            self.assertTrue(engine.local_runtime_is_current())
            self.assertIn("-n", ninja.call_args.args[0])
            ninja.return_value.stdout = "[1/1] Re-running CMake\n"
            self.assertFalse(engine.local_runtime_is_current())
            ninja.return_value.stdout = "ninja: no work to do.\n"
            bridge.unlink()
            self.assertFalse(engine.local_runtime_is_current())
            bridge.touch()
            cfg.return_value = False
            self.assertFalse(engine.local_runtime_is_current())
            cfg.return_value = True
            pin.side_effect = [b"new pin", b"old pin"]
            self.assertFalse(engine.local_runtime_is_current())

    def test_setup_run_and_fast_launch_bind_the_exact_engine(self):
        runtime = dev.CACHE / "abc"
        runtime.mkdir(parents=True)
        with patch.object(project, "ROOT", self.root), patch.object(project, "sync_workspace_lockfile"), \
             patch.object(dev.sys, "platform", "linux"), patch.object(project, "dependencies") as deps, \
             patch.object(project.engine, "local_runtime_is_current", return_value=False), \
             patch.object(dev, "resolve", return_value=runtime) as resolve, \
             patch.object(dev, "stage_app", return_value=runtime / "bin/elaris"), \
             patch.object(project.engine, "build_for_elaris") as cpp, patch.object(project, "run") as run, \
             patch.object(project, "run_step") as cargo:
            executable = project._executable("debug")
            executable.parent.mkdir(parents=True)
            executable.touch()
            project.setup(argparse.Namespace(ui=False, dry_run=False, run=True, jobs=None, verbose=False,
                                             skip_system_deps=False))
            resolve.assert_called_once()
            deps.verify_ui_system_dependencies.assert_called_once()
            deps.install_ladybird_toolchain.assert_not_called()
            cpp.assert_not_called()
            cargo.assert_called_once()
            run.assert_called_once_with(str(runtime / "bin/elaris"))
            self.assertEqual(os.environ["ELARIS_LADYBIRD_LIB_DIR"], str(runtime / "lib"))
            self.assertTrue(project._run_artifacts_are_current(False, runtime=runtime))
            self.assertFalse(project._run_artifacts_are_current(False, runtime=dev.CACHE / "other"))
            self.assertFalse(project._run_artifacts_are_current(False))
