# SPDX-License-Identifier: GPL-3.0-only
"""First-clone commands must work without assuming Rust, sudo, or a checked-out engine."""

import io
import subprocess
import sys
import unittest
from contextlib import redirect_stdout
from types import SimpleNamespace
from unittest.mock import patch

import cli
from elaris_cli import dependencies, doctor, project


class FirstRunTests(unittest.TestCase):
    def preview(self, system, *options):
        output = io.StringIO()
        with (
            patch.object(dependencies.platform, "system", return_value=system),
            patch.object(dependencies, "run") as run,
            patch.object(dependencies, "_privileged_prefix") as privileged,
            patch.object(dependencies, "install_rust_toolchain") as rust,
            patch.object(project, "run") as submodule,
            patch.object(project, "launch") as launch,
            patch.object(project, "build") as build,
            redirect_stdout(output),
        ):
            args = cli.parser().parse_args(["setup", "--dry-run", *options])
            args.handler(args)
        for action in (run, privileged, rust, submodule, launch, build):
            action.assert_not_called()
        return output.getvalue()

    def test_apple_ui_preview_only_needs_command_line_tools(self):
        ui = self.preview("Darwin", "--ui", "--run", "--jobs", "2")
        self.assertIn("xcode-select --install", ui)
        self.assertIn("./elaris setup --ui --run --jobs 2", ui)
        self.assertNotIn("Ladybird", ui)
        self.assertNotIn("llvm@", ui)
        full = self.preview("Darwin", "--build")
        self.assertIn("Xcode 26+", full)
        self.assertIn("Homebrew packages", full)
        self.assertNotIn("Qt", full)
        self.assertIn("Ladybird submodule", full)
        self.assertIn("./elaris setup --build", full)

    def test_apple_ui_doctor_suggests_command_line_tools_without_the_engine(self):
        with (
            patch.object(dependencies.platform, "system", return_value="Darwin"),
            patch.object(dependencies, "require"),
            patch.object(subprocess, "run", return_value=SimpleNamespace(returncode=1, stdout="")),
            patch.object(doctor, "command_path", return_value=None),
            patch.object(doctor, "_incremental_caches", return_value="empty"),
        ):
            findings = doctor.findings(ui_only=True)
        apple = next(finding for finding in findings if finding.name == "UI system libraries")
        self.assertEqual((apple.status, apple.fix), ("fail", "run xcode-select --install"))
        self.assertFalse(any("Homebrew" in finding.fix for finding in findings))

    def test_linux_previews_use_the_installer_package_lists(self):
        for manager, packages in dependencies.UI_LINUX_PACKAGES.items():
            with (
                self.subTest(manager=manager),
                patch.object(dependencies, "_linux_package_manager", return_value=manager),
                patch.object(dependencies, "linux_ui_ready", return_value=False),
            ):
                ui = self.preview("Linux", "--ui")
                self.assertIn(" ".join(packages), ui)
                self.assertNotIn("LLVM", ui)
                self.assertNotIn("Qt", ui)
                full = self.preview("Linux")
                self.assertIn(" ".join(dependencies.LINUX_PACKAGES[manager]), full)
                self.assertEqual("LLVM 22 apt" in full, manager == "apt-get")
                self.assertIn("Qt 6.10+", full)

    def test_skip_system_deps_preview_does_not_require_a_package_manager(self):
        with patch.object(dependencies, "linux_package_manager") as manager:
            result = self.preview("Linux", "--skip-system-deps")
        manager.assert_not_called()
        self.assertIn("Skip package installation", result)
        self.assertIn("./elaris setup --skip-system-deps", result)

    def test_ready_linux_skips_sudo_and_install(self):
        with (
            patch.object(dependencies.platform, "system", return_value="Linux"),
            patch.object(dependencies, "command_path", return_value="/bin/curl"),
            patch.object(dependencies, "require"),
            patch.object(subprocess, "run", return_value=SimpleNamespace(returncode=0)),
            patch.object(dependencies, "_privileged_prefix") as privileged,
            patch.object(dependencies, "run") as run,
        ):
            dependencies.install_ui_system_dependencies()
            self.assertIn("No system package installation", self.preview("Linux", "--ui"))
        privileged.assert_not_called()
        run.assert_not_called()

    def test_missing_linux_library_is_named(self):
        with (
            patch.object(dependencies.platform, "system", return_value="Linux"),
            patch.object(dependencies, "require"),
            patch.object(subprocess, "run", side_effect=[SimpleNamespace(returncode=n) for n in (0, 1)]),
            self.assertRaises(SystemExit) as error,
        ):
            dependencies.verify_ui_system_dependencies()
        self.assertIn("wayland-client", error.exception.code)
        self.assertNotIn("xkbcommon", error.exception.code)

    def test_ui_doctor_retry_stays_ui_only(self):
        with (
            patch.object(doctor, "findings", return_value=[doctor.Finding("rustup", "fail")]),
            redirect_stdout(io.StringIO()),
            self.assertRaises(SystemExit) as error,
        ):
            doctor.doctor(SimpleNamespace(ui=True))
        self.assertIn("./elaris doctor --ui", error.exception.code)

    def test_submodule_status_failure_is_not_a_matching_pin(self):
        with (
            patch.object(doctor, "ENGINE"),
            patch.object(subprocess, "run", return_value=SimpleNamespace(returncode=1, stdout="")),
            self.assertRaises(SystemExit) as error,
        ):
            doctor._submodule()
        self.assertIn("could not verify", error.exception.code)

    def test_list_and_python_checks_do_not_touch_cargo_or_clean(self):
        for options in (["--list"], ["--only", "ui-source"], ["--only", "tools-tests"]):
            with (
                self.subTest(options=options),
                patch.object(sys, "argv", ["./elaris", "check", *options]),
                patch.object(project, "workspace_members") as metadata,
                patch.object(project, "sync_workspace_lockfile") as sync,
                patch.object(cli.clean, "maybe_auto_clean") as clean,
                patch.object(project, "run_step") as step,
                redirect_stdout(io.StringIO()),
            ):
                cli.main()
                metadata.assert_not_called()
                sync.assert_not_called()
                clean.assert_not_called()
                self.assertEqual(step.call_count, int("--only" in options))

    def test_rust_checks_still_require_cargo_and_report_setup_command(self):
        with patch.object(project, "command_path", return_value=None), self.assertRaises(SystemExit) as error:
            project.check(cli.parser().parse_args(["check", "--only", "fmt"]))
        self.assertIn("./elaris setup --ui", error.exception.code)
