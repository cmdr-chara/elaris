from importlib.util import module_from_spec, spec_from_file_location
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

SCRIPT = Path(__file__).resolve().parents[2] / "packaging/linux/make-deb.py"
spec = spec_from_file_location("make_deb", SCRIPT)
make_deb = module_from_spec(spec)
spec.loader.exec_module(make_deb)


class DebianVersion(unittest.TestCase):
    def test_prerelease_versions(self):
        self.assertEqual(make_deb.debian_version("0.1.0-alpha.2"), "0.1.0~alpha.2-1")
        self.assertEqual(make_deb.debian_version("0.1.0-beta.10"), "0.1.0~beta.10-1")
        self.assertEqual(make_deb.debian_version("0.1.0"), "0.1.0-1")
        for invalid in ("v0.1.0", "0.01.0", "0.1.0-beta.0", "0.1.0-canary", "0.1.0\nInjected: field"):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                make_deb.debian_version(invalid)

    def test_stage_rejects_a_link_outside_the_prefix(self):
        with TemporaryDirectory() as root:
            prefix = Path(root) / "Elaris"
            prefix.mkdir()
            (prefix / "unexpected").symlink_to("../outside")
            with self.assertRaisesRegex(ValueError, "unexpected file or mode"):
                make_deb.validate_prefix(prefix, "x86_64")


@unittest.skipUnless(
    platform.system() == "Linux" and platform.machine() in make_deb.ARCHES
    and all(shutil.which(tool) for tool in ("dpkg", "dpkg-deb", "dpkg-shlibdeps", "dpkg-architecture", "cc", "readelf")),
    "requires native Debian packaging tools and C compiler",
)
class PackageIntegration(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory(prefix="elaris deb fixture ")
        self.addCleanup(temporary.cleanup)
        self.work = Path(temporary.name)

    def fixture(self):
        prefix = self.work / "prefix"
        for directory in ("bin", "lib", "libexec", "share/Lagom", "share/applications", "share/licenses/libatomic"):
            (prefix / directory).mkdir(parents=True, exist_ok=True)
        desktop_name = f"{make_deb.APPLICATION}.desktop"
        shutil.copy2(SCRIPT.parent / desktop_name, prefix / "share/applications")
        shutil.copytree(SCRIPT.parent / "icons", prefix / "share/icons")
        (prefix / "share/Lagom/resource.txt").write_text("resource\n")
        (prefix / "share/licenses/libatomic/NOTICE.txt").write_text("fixture notice\n")

        # Only the private fixture library is linked. This keeps the test independent of the
        # host's dpkg library metadata, without mocking the actual shlibdeps or package tools.
        library = self.work / "library.c"
        library.write_text("int value(void) { return 42; }")
        libfile = prefix / "lib/libelaris-fixture.so.1"
        subprocess.run(
            ["cc", "-shared", "-nostdlib", "-fPIC", "-Wl,-soname,libelaris-fixture.so.1", "-o", libfile, library],
            check=True,
        )
        source = self.work / "launcher.c"
        source.write_text("""
            extern int value(void);
            void _start(void) {
                long status = value() != 42;
            #if defined(__x86_64__)
                __asm__ volatile("syscall" :: "a"(60L), "D"(status) : "rcx", "r11", "memory");
            #else
                register long code __asm__("x0") = status;
                register long call __asm__("x8") = 93;
                __asm__ volatile("svc 0" :: "r"(code), "r"(call) : "memory");
            #endif
                __builtin_unreachable();
            }
        """)
        subprocess.run(
            ["cc", "-nostdlib", "-no-pie", "-Wl,-rpath,$ORIGIN/../lib", "-o", prefix / "bin/elaris", source, libfile],
            check=True,
        )
        shutil.copy2(prefix / "bin/elaris", prefix / "libexec/ladybird-render")
        return prefix

    def test_build_and_launch_package_fixture(self):
        prefix = self.fixture()
        arch = platform.machine()
        output = self.work / "dist"
        jail = self.work / "install"
        user_data = jail / "home/test/.config/elaris/config.toml"
        user_data.parent.mkdir(parents=True)
        user_data.write_text("keep_me = true\n")

        # fakeroot is optional on developers' machines. Without it, still exercise the
        # actual package and launch from an extracted copy without touching the host.
        install_tools = ["dpkg"] if os.geteuid() == 0 else ["fakeroot", "dpkg"] if shutil.which("fakeroot") else []

        def dpkg(*args):
            subprocess.run([*install_tools, f"--root={jail}", f"--log={self.work / 'dpkg.log'}",
                            "--force-depends", "--path-include=/usr/share/doc/elaris/*", *args], check=True)

        for version, mask in (("0.1.0-beta.2", 0o022), ("0.1.0-beta.10", 0o077)):
            (prefix / "share/Lagom/resource.txt").write_text(version)
            subprocess.run([sys.executable, SCRIPT, prefix, version, arch, output], check=True, umask=mask)
            package = output / f"Elaris-{version}-linux-{arch}.deb"
            fields = subprocess.check_output(["dpkg-deb", "--field", package], text=True)
            self.assertIn(f"Version: {make_deb.debian_version(version)}\n", fields)
            self.assertIn(f"Architecture: {make_deb.ARCHES[arch]}\n", fields)
            self.assertIn("Depends: ca-certificates, libvulkan1\n", fields)
            listing = subprocess.check_output(["dpkg-deb", "--contents", package], text=True)
            self.assertIn("root/root", listing)
            self.assertNotIn(" ./usr/lib/libelaris-fixture", listing)
            if install_tools:
                dpkg("--install", package)
            else:
                subprocess.run(["dpkg-deb", "--extract", package, jail], check=True)
            launcher = jail / "usr/bin/elaris"
            self.assertEqual(os.readlink(launcher), "../lib/elaris/bin/elaris")
            subprocess.run([launcher], check=True)
            subprocess.run([jail / "usr/lib/elaris/libexec/ladybird-render"], check=True)
            desktop = jail / f"usr/share/applications/{make_deb.APPLICATION}.desktop"
            self.assertIn("Exec=elaris %U", desktop.read_text())
            self.assertTrue((jail / f"usr/share/icons/hicolor/512x512/apps/{make_deb.APPLICATION}.png").is_file())
            self.assertEqual((jail / "usr/lib/elaris/share/Lagom/resource.txt").read_text(), version)
            self.assertTrue((jail / "usr/lib/elaris/share/licenses/libatomic/NOTICE.txt").is_file())
            self.assertTrue((jail / "usr/share/doc/elaris/THIRD_PARTY_NOTICES.md").is_file())

        if install_tools:
            dpkg("--purge", "elaris")
            self.assertFalse(launcher.is_symlink())
            self.assertFalse(desktop.exists())
        self.assertEqual(user_data.read_text(), "keep_me = true\n")


    def test_missing_private_library_fails_closed(self):
        prefix = self.fixture()
        (prefix / "lib/libelaris-fixture.so.1").unlink()
        (prefix / "lib/placeholder.txt").touch()
        output = self.work / "dist"
        result = subprocess.run(
            [sys.executable, SCRIPT, prefix, "0.1.0-beta.1", platform.machine(), output],
            capture_output=True, text=True,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("cannot find library libelaris-fixture.so.1", result.stderr)
        self.assertEqual(list(output.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
