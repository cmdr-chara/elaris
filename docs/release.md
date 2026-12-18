# Release procedure

The [Release workflow](../.github/workflows/release.yml) builds macOS (Apple Silicon) and Linux (x86_64 and ARM64) with Ladybird.

| Trigger | macOS signing | Result |
| --- | --- | --- |
| Manual `test` (default) | No credentials; verifies the signing plan | Unsigned test artifact; no release |
| Manual `release` on `main` with `allow_public_signed_artifact` | Developer ID, notarization and stapling | Signed test artifact; no release |
| Version tag from `main` | Developer ID, notarization and stapling | Draft pre-release; publish after review |
| Trusted canary on `main` | Developer ID, notarization and stapling | Rolling canary pre-release |

Signed-in readers of this public repo can download Actions artifacts until expiration, even if
there is no published release. Use a private delivery path for invited testers only.

## Cut a release

1. Set the version in `Cargo.toml`, then merge it to `main` with CI green.
2. Tag the commit with a version such as `v0.1.0-alpha.1` and push the tag.
3. Wait for the `Release` workflow. `verify` runs formatting, Clippy and tests, then the platform jobs build,
   smoke-test and package macOS, Linux x86_64, and Linux ARM64. The macOS signing job needs the protected `apple-signing` environment
   and fails if any Apple credential is missing or invalid.
4. Download each artifact's `.sha256` file and check it. Also validate the macOS DMG's stapled ticket, then run the
   browser from its archive on a clean machine; see [macOS code signing and notarization](macos-signing.md).
5. Publish the draft on GitHub, with release notes listing the limitations of the tested builds.

## Manual updates and security releases

Until Elaris has a signed updater, users update from the versioned GitHub Release linked by the official Elaris site:
quit Elaris, download the newest platform artifact and its `.sha256` file, verify the checksum, then install or extract
the new version over the old application. Keep the profile directory intact. For macOS, also verify the app signature
and Gatekeeper assessment after mounting the DMG:

```sh
shasum -a 256 -c Elaris-<version>-macos-arm64.dmg.sha256
codesign --verify --deep --strict --verbose=2 /Applications/Elaris.app
spctl --assess --type execute --verbose=2 /Applications/Elaris.app
```

On Linux, verify the archive checksum before extraction:

```sh
sha256sum -c Elaris-<version>-linux-x86_64.tar.gz.sha256
```

The Linux checksum is published beside the archive and is not a detached publisher signature. Linux remains out of
public beta downloads until its runtime gate and distribution trust requirements are met. Do not use nightly or
Actions artifacts for a security update.

Elaris reviews Ladybird advisories and upstream security fixes weekly, and reviews the pinned engine and native
dependency changes monthly. Critical fixes trigger a patch release as soon as the fix and targeted tests are ready;
the release notes name affected Elaris versions, the fixed version and the Ladybird revision. The complete cadence,
triage priorities, pin mapping and emergency release steps are in [Ladybird security maintenance](ladybird-security-maintenance.md).

## Building Ladybird separately

Keep using **Release** or pushing a version tag. Release calls [Build release Ladybird](../.github/workflows/release-engine.yml)
once per target (macOS arm64, Linux x86-64 and Linux arm64). Each Elaris job links against its own runtime and
embeds the libraries, helpers and resources in the package. There is no first-launch download.

[Warm release Ladybird](../.github/workflows/warm-release-engine.yml) runs on changes to native inputs on
`main`. To prime all three targets without building, signing or publishing Elaris, run **Actions → Warm release
Ladybird → Run workflow** on `main`. Tags can read these caches but cannot share caches written by other tags.
An expired cache or a changed input triggers a native build in the Ladybird workflow, not in the Elaris job.

On `main`, the warmer also creates [development runtimes](../SETUP.md#work-on-the-ui-with-real-web-pages).
It uses the existing release packagers with a small C link probe, checks relocation and launches the probe.
If the native runtime is at most seven days old it publishes the runtime and inventory to Actions, not the probe, Elaris binary
or signing credentials. The debug CLI checks the canonical workflow, repository, commit, run attempt, successful
target, archive digest and a portable source/ABI fingerprint before using the files. A different target's failure
does not invalidate an independently successful job. For partial reruns, the CLI checks the successful job for
the artifact's own target and attempt. The build timestamp is recorded when the native build is
exported; restoring or repackaging it never extends the age. Older builds can still be reused for releases with an
exact key. No scheduled recompilation keeps developer downloads fresh. Developer artifacts never feed a release.

Each architecture has two exact caches:

- **Patched Ladybird engine.** A hit skips native compilation and restores only runtime helpers, shared
  libraries, resources and macOS signing entitlements, never CMake or Ninja state. The key covers the Ladybird pin,
  bridge and patches, native build tooling, app version embedded in LibWebView, portable CPU flags, runner ABI and
  the Chromium HSTS preload data. Rust UI edits alone reuse Ladybird. Bumping the workspace version currently
  rebuilds it because LibWebView compiles that version into the engine.
- **Elaris executable.** An exact hit skips the release Cargo build. The key covers the Elaris commit and channel,
  Rust toolchain and build settings, and exact native engine key. The cached binary is checked against the bridge
  bytes, executable mode, architecture and checksum. The commit is embedded in the binary, so even a docs-only commit
  needs a new Elaris executable, but should still reuse Ladybird when its inputs match.

The native workflow receives no signing secrets. It validates cache hits before use, builds missing or rejected
outputs from source and runs the macOS native smoke tests on cold builds. It passes a short-lived tarball to the
Elaris job by artifact ID within the same run. That job checks the SHA-256, recomputes the key using the same
preload bytes, validates the manifest, and refuses a mismatched handoff instead of silently recompiling Ladybird.
Only `main` writes the shared engine cache. The warmer saves after the relocated link probe passes; a release
build saves only after smoke-testing the packaged browser and, on Linux, checking the glibc baseline. These
are separate checks: a successful warm build does not prove that Elaris will launch. If a warmed engine fails
packaging, or if the handoff expired or the toolchain changed, rerun **all jobs**. A release retry bypasses
the finished engine cache and recompiles from source using the normal compiler and dependency caches.
Release always assembles a fresh bundle, smoke-tests it and applies the usual signing, notarization and
publication gates.

After a Ladybird pin change, audit upstream mutable inputs and update `AUDITED_PIN` in
`tools/elaris_cli/release_engine.py`. An unaudited pin or failed input probe forces a cold, run-only handoff:
neither exact cache is used. To replace an invalid immutable cache, delete its key in **Actions → Caches** and
warm again. `BUILD-INFO.txt` records the producer commit and run for each native runtime.

## Before tagging: third-party notices

`THIRD_PARTY_NOTICES.md` covers the Rust crates and the bundled C++ components of both platforms. The Linux bundle is
built in the container, so its vcpkg metadata is staged out of the container's volumes first:

1. Build the x86_64 bundle with `./elaris linux-build --arch amd64`, or `./elaris linux-test --arch amd64`.
2. Stage its library list and vcpkg metadata into `build/notices-inputs/x64-linux-dynamic` (read-only from the build
   volumes; see the commit that added the Linux notices for the exact `docker run` command).
3. Regenerate the notices on the host with `./elaris bundle` run on macOS and `python3 tools/notices.py`, then check
   that `python3 tools/notices.py --check` passes.

## Versions

Releases use SemVer tags such as `v0.1.0-beta.1` and `v0.1.0`; the leading `v` is only part of the Git tag. `Cargo.toml`,
the release artifacts, the updater and `BUILD-INFO.txt` use the same semantic version without that prefix. The macOS bundle also records the full semantic version as
`ElarisVersion`. Bundles without Sparkle use the numeric version core in the Apple version
fields. Sparkle bundles use the semantic version for `CFBundleShortVersionString` and a
monotonic numeric mapping for `CFBundleVersion`. Sparkle starts only when the bundle
short version matches the version compiled into the executable.

Private alpha releases keep the manual distribution process and do not contact production update feeds. Public beta and
stable releases publish versioned installers on GitHub Releases; signed Sparkle/TUF metadata is deployed to GitHub Pages
only after the published assets and each supported architecture pass validation. See
[automatic update publication](update-publication.md) for channel policy and the owner setup.

## What each artifact contains

| Platform | File | Contents |
| --- | --- | --- |
| macOS, Apple Silicon | `Elaris-<version>-macos-arm64.dmg` | `Elaris.app`: browser, Ladybird helpers, resources, and linked libraries, Developer ID signed and notarized; the DMG ticket is stapled |
| Linux, x86_64 | `Elaris-<version>-linux-x86_64.tar.gz` | A prefix tree: `bin/elaris`, `libexec/` helpers, `lib/` libraries, `share/` resources, desktop entry and icons |
| Linux, x86_64 | `Elaris-<version>-linux-x86_64.AppImage` | Portable AppImage built from the same tested prefix tree, with Ladybird resources and bundled libraries |
| Linux, ARM64 (aarch64) | `Elaris-<version>-linux-aarch64.tar.gz` | Same bundle layout as Linux x86_64, built natively for ARM64 |
| Linux, ARM64 (aarch64) | `Elaris-<version>-linux-aarch64.AppImage` | Portable ARM64 build for 64-bit ARM Linux, including compatible VMs on Apple Silicon |

On Linux, run `uname -m` if you are unsure which to choose. Use the `aarch64` download when it prints `aarch64`
and the `x86_64` download when it prints `x86_64`. The macOS DMG does not run inside a Linux VM.
The ARM64 build is checked under Xvfb; this does not validate Wayland GPU presentation in a VM or on physical hardware.

Each package comes with a `.sha256` checksum and a `BUILD-INFO.txt` that records the Elaris commit, the pinned Ladybird
commit, and the toolchain used. Elaris UI is built from the Elaris commit itself.

## Test a Debian package from a Linux build

The Ubuntu 24.04 package candidate reuses the completed Linux prefix. It does not build Elaris or Ladybird again.
Run this on the matching Ubuntu 24.04 build architecture after the usual prefix smoke test. Install `dpkg-dev`
and `binutils` if they are not already available:

```sh
SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
  python3 packaging/linux/make-deb.py build/linux/Elaris 0.1.0-beta.1 "$(uname -m)" dist
cd dist
sha256sum Elaris-0.1.0-beta.1-linux-x86_64.deb > Elaris-0.1.0-beta.1-linux-x86_64.deb.sha256
```

Use `aarch64` instead of `x86_64` in the checksum command for the ARM64 build. Build on Ubuntu rather than a newer
distro: the package resolves linked dependencies from the build machine's package database. The bundle's private
libraries and Ladybird helpers are installed under `/usr/lib/elaris`, with a desktop entry and an `elaris` command.

On a clean Ubuntu 24.04 desktop for each supported architecture, verify the checksum, install with
`sudo apt install ./Elaris-<version>-linux-<arch>.deb`, open Elaris from the app launcher, and load an HTTPS page.
Install a newer package over it and confirm settings and open tabs survive. Finally, run `sudo apt remove elaris`
and confirm the browser is gone but the user's profile remains. Install the latest package manually to update;
the AppImage updater does not manage Debian installs.

These are test packages until both architectures pass the clean-desktop checks. The release workflow and website
do not publish them yet. AppImage and tarball releases are unchanged.

## Limitations of this release process

- macOS releases target Apple Silicon only. Signed distribution requires the Apple Developer membership and protected
  `apple-signing` secrets described in [the signing guide](macos-signing.md); release signing intentionally fails closed
  until those credentials are configured.
- Intel Macs and 32-bit ARM Linux are not supported for the alpha. The signing script discovers Mach-O
  architectures at runtime and does not assume arm64.
- The minimum macOS version is 14.4, the lowest version Ladybird supports.
- Linux needs a Vulkan driver at run time, which the system's GPU driver or Mesa provides.
- Both Linux bundles are built natively on Ubuntu 24.04 and the workflow checks that bundled ELF files require no newer than glibc 2.39.
  This matches the Ubuntu 24.04 baseline in Ladybird's pinned release matrix. Older distributions such as Debian 12 and
  RHEL 9 remain outside the supported baseline. The release workflow smoke-tests the relocated bundle under Xvfb; real
  Wayland and X11 desktop verification is still needed.
- Linux support targets both Wayland and X11 sessions. Neither has been tested on a real desktop yet.
- The pinned Ladybird revision is recorded in `BUILD-INFO.txt`. It must be pinned before tagging.

## Automatic update development

[#331](https://github.com/elarisbrowser/elaris/issues/331) / ELARIS-296 tracks automatic updates.
The `elaris-updater` crate provides the platform-independent state model and semantic-version
policy. The browser's native About page and sidebar display a shared snapshot. The manual release procedure above still applies to distribution builds without an update feed.

To preview the one-click flow, start a debug build and click **Update Elaris** above the sidebar
footer. **Settings → About** shows release details, progress, and preview-only preferences.

```sh
ELARIS_UPDATE_PREVIEW=available cargo run --locked --features update-preview
```

- `automatic` downloads in the background and stops at **Restart to update**.
- `manual` starts idle. Use **Check for updates** in About.
- `downloading`, `verifying`, `ready`, and `up-to-date` start partway through the flow.
- `download-failure`, `verification-failure`, `read-only`, and `failed` inject a one-time failure
  at download, verification, preparation, and installation respectively. Click **Retry update**
  to repeat the flow successfully.

Preview installation leaves the running process and files alone. The preview is excluded from
release builds even when the Cargo feature is enabled.

```sh
cargo test --locked -p elaris-updater
cargo test --locked --features update-preview ui::updates
```

On a native Linux host, the updater crate's tests also cover type 2 AppImage header, file
ownership, links, permissions, and mount validation. The read-only discovery code checks
the running bundle layout and FUSE mount and captures the image's device and inode. A
future replacement operation must establish the target's identity and writability separately.

Production validation remains open. macOS requires isolated Developer ID-signed and
notarized install-and-relaunch tests. Linux requires authenticated TUF metadata, safe AppImage
replacement, and isolated writable and read-only AppImage installs. Validate native install
and relaunch on each supported architecture before enabling publication.

### macOS Sparkle 2

Elaris opts into Sparkle at build and packaging time. The pinned Sparkle 2.10.1 framework
contains arm64 and x86_64 slices with a macOS 12.0 minimum. Elaris retains its macOS 14.4
minimum. The Objective-C driver uses Sparkle's scheduler, download and installer, and sends
state events to the shared Rust service. The native sidebar and About page use that service.
Automatic checks default to six hours and automatic downloads default to enabled. Both preferences are saved under `[updates]` in the existing Elaris configuration. The
driver applies them to Sparkle and keeps Sparkle's independent automatic-install mode off.

A download initiated by the update button carries restart consent through preparation. A
background download does not request termination. Sparkle can finish a prepared update when
the browser quits normally. An explicit restart runs Elaris's existing page-unload and session
shutdown hooks, including a confirmation when a browser download is active. Sparkle owns
bundle replacement and relaunch.

The application requires an HTTPS appcast, an embedded Ed25519 public key, a signed appcast,
and archive verification before extraction. The pinned version's fallback to unsigned feeds
after prolonged signature failure is disabled. Use a separate feed and signing key for each
release channel. Rust rejects releases outside the installed semantic-version channel.
Sparkle 2.10.1 predates appcast bundle-identifier binding. Use Sparkle's archive validation
and Developer ID identity checks, and keep test and production keys separate.

#### Isolated developer test

Run these commands from the repository. The script uses the pinned SDK tools to sign the
archive and appcast with a disposable development key. It creates two ad hoc signed bundles
and verifies their signatures. It prints two commands for serving the feed on loopback and
opening the older fixture. The script itself opens no windows. Add `--probe` to exercise the native driver through
verification and preparation in a windowless process. The probe declines installation and
checks that the older fixture remains installed.

```sh
work=$(mktemp -d "${TMPDIR:-/tmp}/elaris-sparkle.XXXXXX")
python3 packaging/macos/sparkle.py fetch "$work/sdk"
python3 packaging/macos/sparkle-fixture.py "$work/fixture" --sdk "$work/sdk"
```

Run the two printed commands in separate terminals. In the fixture, open Settings → About,
turn automatic downloads off, and select **Check for updates**. Click **Update Elaris** and
verify that the fixture relaunches advertising 0.1.0-alpha.6 in Software updates. Repeat with
automatic downloads enabled and verify that the prepared update waits at **Restart to
update**. The fixture's data is stored beside the installed test bundle and survives relaunch.
The fixture excludes Ladybird. Use a Developer ID-signed staging build with a separate test
profile to validate real browsing session restoration and interruption handling.

For a rejection test, prepare another fixture before opening it, then append a byte to the
ZIP in its feed directory. Follow the same check and download steps. The fixture should
report verification failure and preserve the older executable. The fixture preparation also
checks rejection using Sparkle's signature tool without running either bundle.

Production key provisioning, protected environments, feed hosting, and publication commands
are centralized in [Production update publication](update-publication.md). The packaging
script maps semantic versions to monotonic numeric bundle versions across alpha, beta, and
stable, and rejects versions outside Sparkle's supported bundle-version range. Keep signing
keys out of builds. For recovery, use the verified signed DMG to update manually.

### Linux AppImage updater

The opt-in x86_64 and ARM64 backend uses `tough` for TUF root rotation, signature, expiration, rollback,
and target verification. Signed target records identify the version, channel, platform,
architecture, filename, size, and SHA-256. Keep the rollback datastore in the private Elaris
data directory. The client uses HTTPS without redirects, with bounded downloads and request
timeouts. Elaris verifies the full stream before staging it as a private, non-executable file.

Update installation requires a genuine mounted Type 2 AppImage and a user-owned writable
directory. Elaris checks the runtime mount descriptor and backing FUSE worker, alongside the
target device, inode, permissions, and link count. Restart waits for active downloads and
requires approval from every open window. The browser runs page-unload and session shutdown hooks, then checks the staged hash and original inode again,
atomically exchanges the files, and re-execs the same installed filename. A filesystem that
cannot atomically exchange files is unsupported. If durability fails after exchange, Elaris
retains the old executable in the private staging directory for manual recovery. Relaunch
failure leaves the verified replacement at its installed path.

#### Disposable Linux fixture

On x86_64 or ARM64 Linux with a working FUSE setup and an existing Elaris Linux prefix, prepare signed
AppImages and a loopback repository. These debug fixtures exercise the UI and updater with
isolated versions and an isolated profile. The loopback mode cannot be built in release mode.

```sh
work=$(mktemp -d)
python3 -m venv "$work/venv"
"$work/venv/bin/pip" install 'tuf==6.0.0' 'securesystemslib[crypto]==1.3.1'
"$work/venv/bin/python" packaging/linux/tuf-fixture.py "$work/fixture" \
  --prefix build/linux/Elaris --appimagetool /absolute/path/to/appimagetool
```

Run the two printed commands in separate terminals. For one-click consent, disable automatic
downloads in About, check for updates, and click **Update Elaris**. Confirm that the installed
filename is unchanged and About reports 0.1.0-alpha.6 after relaunch. Repeat with automatic
downloads and verify that the update waits for **Restart to update**. Use a fresh fixture and
replace the served AppImage with `repository/corrupt.AppImage` to exercise rejection. The
original executable should remain intact.

Production packaging stays opt-in. Update-aware release builds bypass the generic executable
cache, while existing engine caches remain isolated by architecture, toolchain, engine
revision, and build inputs. Native Linux x86_64 and ARM64 security jobs run on
`ubuntu-24.04` and `ubuntu-24.04-arm`. Packaging checks the ELF architecture of the bundled
prefix and the final Type 2 runtime. The fixture command above works on either native
architecture. GPU acceleration, external display scaling, and genuine FUSE installation
and relaunch still require testing on each architecture. Software-rendered CI smoke tests do
not establish those runtime capabilities. Production key setup, feed URLs, protected
publication, and refresh scheduling are documented in
[Production update publication](update-publication.md).
