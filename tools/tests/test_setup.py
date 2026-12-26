"""Check setup routing without installing packages or touching a real profile."""

from contextlib import redirect_stderr
import io
import os
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import MagicMock, Mock, call, patch

from cli import parser
from elaris_cli import dependencies, project


class SetupTests(unittest.TestCase):
    @staticmethod
    def invoke(argv):
        args = parser().parse_args(["setup", *argv])
        args.handler(args)

    def test_ui_setup_and_launch_never_initialise_ladybird(self):
        with (
            patch.object(project, "dependencies") as prereq,
            patch.object(project, "run") as run,
            patch.object(project, "prepare_ladybird_paths") as prepare,
            patch.object(project, "launch") as launch,
        ):
            self.invoke(["--ui", "--run", "--jobs", "2"])
        self.assertEqual(prereq.mock_calls, [
            call.install_ui_system_dependencies(),
            call.verify_ui_system_dependencies(),
            call.install_rust_toolchain(),
        ])
        run.assert_not_called()
        prepare.assert_not_called()
        args = launch.call_args.args[0]
        self.assertTrue(args.ui)
        self.assertEqual(args.jobs, "2")
        self.assertIsNone(args.url)

    def test_full_build_keeps_the_pinned_dependency_setup_order(self):
        calls = MagicMock()
        with (
            patch.object(project, "dependencies", calls.dependencies),
            patch.object(project, "run", calls.run),
            patch.object(project, "prepare_ladybird_paths", calls.prepare),
            patch.object(project, "build", calls.build),
        ):
            self.invoke(["--skip-system-deps", "--build", "--jobs", "3"])
        self.assertEqual(calls.mock_calls[:-1], [
            call.dependencies.verify_system_dependencies(),
            call.dependencies.install_rust_toolchain(),
            call.run("git", "submodule", "update", "--init", "--recursive"),
            call.prepare(),
            call.dependencies.verify_ladybird_compiler(),
            call.dependencies.install_ladybird_toolchain(),
        ])
        calls.build.assert_called_once()
        args = calls.build.call_args.args[0]
        self.assertFalse(args.ui)
        self.assertEqual(args.jobs, "3")

    def test_build_and_run_are_mutually_exclusive(self):
        with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as result:
            parser().parse_args(["setup", "--build", "--run"])
        self.assertEqual(result.exception.code, 2)

    def test_ui_setup_without_system_install_still_checks_prerequisites(self):
        with patch.object(project, "dependencies") as prereq:
            with patch.object(project, "launch") as launch:
                self.invoke(["--ui", "--skip-system-deps"])
        self.assertEqual(prereq.mock_calls, [
            call.verify_ui_system_dependencies(),
            call.install_rust_toolchain(),
        ])
        launch.assert_not_called()

    def test_apt_ui_install_does_not_add_package_repositories(self):
        with (
            patch.object(dependencies.platform, "system", return_value="Linux"),
            patch.object(dependencies, "_linux_package_manager", return_value="apt-get"),
            patch.object(dependencies, "linux_ui_ready", return_value=False),
            patch.object(dependencies, "_privileged_prefix", return_value=("sudo",)),
            patch.object(dependencies, "run") as run,
        ):
            dependencies.install_ui_system_dependencies()
        self.assertEqual(run.call_args_list[0], call("sudo", "apt-get", "update"))
        self.assertEqual(len(run.call_args_list), 2)
        self.assertEqual(run.call_args.args[:4], ("sudo", "apt-get", "install", "-y"))
        packages = run.call_args.args[4:]
        self.assertIn("libxkbcommon-dev", packages)
        self.assertIn("libwayland-dev", packages)
        self.assertFalse(any(name.startswith(("qt", "clang")) for name in packages))

    def test_ci_reaches_the_allowed_package_command_without_validating_sudo(self):
        with (
            patch.dict(os.environ, {"CI": "true"}),
            patch.object(dependencies.os, "geteuid", return_value=1000),
            patch.object(dependencies.shutil, "which", return_value="/usr/bin/sudo"),
            patch.object(dependencies.platform, "system", return_value="Linux"),
            patch.object(dependencies, "_linux_package_manager", return_value="apt-get"),
            patch.object(dependencies, "linux_ui_ready", return_value=False),
            patch.object(dependencies, "run") as run,
        ):
            dependencies.install_ui_system_dependencies()
        self.assertEqual(len(run.call_args_list), 2)
        self.assertEqual(run.call_args_list[0], call("sudo", "-n", "apt-get", "update"))
        self.assertEqual(run.call_args.args[:5], ("sudo", "-n", "apt-get", "install", "-y"))

    def test_rustup_uses_configured_cargo_home_without_changing_shell_profiles(self):
        with tempfile.TemporaryDirectory() as temporary:
            cargo_bin = Path(temporary) / "bin"
            cargo_bin.mkdir()
            with (
                patch.dict(os.environ, {"CARGO_HOME": temporary, "PATH": "/usr/bin"}),
                patch.object(dependencies, "command_path", return_value=None),
                patch.object(dependencies, "require"),
                patch.object(dependencies, "run") as run,
                patch.object(dependencies, "_ensure_rust_toolchain") as ensure,
            ):
                dependencies.install_rust_toolchain()
                self.assertEqual(os.environ["PATH"].split(os.pathsep)[0], str(cargo_bin))
            self.assertIn("--no-modify-path", run.call_args.args)
            self.assertEqual(ensure.call_args_list[0], call("stable"))
            self.assertEqual(ensure.call_args_list[1:], [call(dependencies.pinned_rust_channel())])

    def test_incomplete_rust_toolchain_is_reinstalled_instead_of_failing_setup(self):
        def rustup(command, **_):
            if command[:3] == ["rustup", "toolchain", "list"]:
                return Mock(returncode=0, stdout="1.98.0-aarch64-unknown-linux-gnu (default)\n", stderr="")
            attempts.append(command)
            if len(attempts) == 1:
                return Mock(returncode=1, stdout="", stderr="error: missing manifest in toolchain\n")
            return Mock(returncode=0, stdout="clippy-aarch64\nrustfmt-aarch64\n", stderr="")

        attempts = []
        with (
            patch.object(dependencies.subprocess, "run", side_effect=rustup),
            patch.object(dependencies, "run") as run,
            patch("sys.stderr"),
        ):
            dependencies._ensure_rust_toolchain("1.98.0")
        self.assertEqual(len(attempts), 2)
        self.assertEqual(
            [item.args[:4] for item in run.call_args_list],
            [
                ("rustup", "toolchain", "uninstall", "1.98.0-aarch64-unknown-linux-gnu"),
                ("rustup", "toolchain", "install", "1.98.0"),
            ],
        )

    def test_rust_toolchain_that_stays_broken_still_fails_with_the_reason(self):
        broken = Mock(returncode=1, stdout="", stderr="error: missing manifest\n")
        listing = Mock(returncode=0, stdout="1.98.0-x86_64-unknown-linux-gnu\n", stderr="")
        with (
            patch.object(dependencies.subprocess, "run", side_effect=[listing, broken, broken]),
            patch.object(dependencies, "run"),
            patch("sys.stderr"),
            self.assertRaises(SystemExit) as raised,
        ):
            dependencies._ensure_rust_toolchain("1.98.0")
        self.assertIn("failed with exit code 1", str(raised.exception))

    def test_new_stamp_cannot_hide_an_old_executable(self):
        with tempfile.TemporaryDirectory() as temporary, patch.object(project, "ROOT", Path(temporary)):
            with patch.dict(os.environ, {"CARGO_TARGET_DIR": "target", "ELARIS_CHANNEL": "alpha"}):
                source = project.ROOT / "Cargo.toml"
                executable = project._executable("release")
                stamp = project._build_stamp(True, "release")
                executable.parent.mkdir(parents=True)
                for path, timestamp in [(executable, 10), (source, 20), (stamp, 30)]:
                    path.write_text("alpha")
                    os.utime(path, (timestamp, timestamp))

                self.assertFalse(project._run_artifacts_are_current(True, "release"))
                os.utime(executable, (25, 25))
                self.assertTrue(project._run_artifacts_are_current(True, "release"))

    def test_bridge_stamp_from_another_ladybird_revision_is_stale(self):
        with tempfile.TemporaryDirectory() as temporary, patch.object(project, "ROOT", Path(temporary)):
            with patch.dict(os.environ, {"CARGO_TARGET_DIR": "target", "ELARIS_CHANNEL": "dev"}), \
                patch.object(project, "BRIDGE_LIB_DIRS", (Path(temporary) / "lib",)), \
                patch.object(project, "bridge_files", return_value=[]), \
                patch.object(project.subprocess, "run", return_value=SimpleNamespace(stdout="new\n")):
                (Path(temporary) / "lib").mkdir()
                (Path(temporary) / "lib" / "libelaris_ladybird.dylib").write_text("")
                executable = project._executable("debug")
                executable.parent.mkdir(parents=True)
                executable.write_text("")
                stamp = project._build_stamp(False, "debug")
                stamp.write_text("dev\nold")
                self.assertFalse(project._run_artifacts_are_current(False, "debug"))
                stamp.write_text("dev\nnew")
                self.assertTrue(project._run_artifacts_are_current(False, "debug"))

    def test_build_and_launch_use_the_same_custom_target_directory(self):
        with patch.dict(os.environ, {"CARGO_TARGET_DIR": "alternate-target"}):
            self.assertEqual(project._executable("debug").parent, project.ROOT / "alternate-target" / "debug")
            self.assertEqual(project._build_stamp(True, "debug").parent, project._executable("debug").parent)


class RepositoryKeyTests(unittest.TestCase):
    @staticmethod
    def listing(*fingerprints):
        lines = []
        for fingerprint in fingerprints:
            lines += ["pub:-:4096:1:0000000000000000:1:::-:::scESC::::::23::0:", f"fpr:::::::::{fingerprint}:"]
            lines += ["sub:-:4096:1:1111111111111111:1:::-:::e::::::23:", f"fpr:::::::::{'B' * 40}:"]
        return subprocess.CompletedProcess(["gpg"], 0, "\n".join(lines) + "\n", "")

    def test_pinned_primary_fingerprint_is_accepted(self):
        with patch.object(dependencies.subprocess, "run", return_value=self.listing("A" * 40)):
            dependencies._require_key_fingerprint(Path("key.asc"), "A" * 40, "LLVM")

    def test_other_or_additional_primary_keys_are_rejected(self):
        for listing in (self.listing("C" * 40), self.listing("A" * 40, "C" * 40), self.listing()):
            with self.subTest(listing=listing.stdout), \
                 patch.object(dependencies.subprocess, "run", return_value=listing), \
                 self.assertRaisesRegex(SystemExit, "expected fingerprint"):
                dependencies._require_key_fingerprint(Path("key.asc"), "A" * 40, "LLVM")

    def test_unexpected_llvm_key_stops_before_it_is_installed(self):
        listing = self.listing("C" * 40)
        with patch.object(dependencies, "_install_linux_packages"), \
             patch.object(dependencies, "run") as run, \
             patch.object(dependencies.subprocess, "run", side_effect=[
                 subprocess.CompletedProcess(["lsb_release"], 0, "noble\n", ""), listing,
             ]), \
             self.assertRaisesRegex(SystemExit, "LLVM package signing key"):
            dependencies._install_apt_dependencies(("sudo",), ())
        self.assertEqual([command.args[0] for command in run.call_args_list], ["curl"])
