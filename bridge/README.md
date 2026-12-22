# Ladybird bridge

Start with [development setup](../SETUP.md):

| Goal | Command |
| --- | --- |
| Prepare and open the full browser | `./elaris setup --run` |
| Prepare and open the UI without Ladybird | `./elaris setup --ui --run` |
| Build the native engine and bridge | `./elaris build --ladybird` |
| Run the full Linux fixture suite in Docker | `./elaris linux-test` |

The bridge is Elaris's C ABI over the pinned `vendor/ladybird` checkout. Ladybird stays the top-level
CMake project because its Rust rules use `CMAKE_SOURCE_DIR`; Elaris adds its bridge target after
Ladybird's libraries are declared. Patches are applied in the build tree, not to the source checkout.
Elaris leaves the spare WebContent process off to reduce idle memory. Set
`ELARIS_PREWARM_WEB_CONTENT=1` to keep one ready for faster new tabs in development.

## Ladybird 2026.51.2

The default profile owns Ladybird's installed extensions. Its ordinary Spaces share the engine's
default session and registry. Private windows and additional persistent sessions (including other
profiles) have no extension host. Ladybird has a single application-wide registry, so do not
enable it in another session without giving that session its own registry and storage.

The build-tree `extension-registry` patch selects profile ownership in manual mode. The
`extension-sessions` and `extension-resources` patches restrict the manager, content scripts,
tab and navigation events, network observation and package access to the owning session.
The `extension-resources` patch also stops a navigation from asking a source page that lost its process, such as a
password manager's frame in a tab that just closed, whether it hosts an extension.
The extensions page is native (`elaris://extensions`) and drives the registry through
`elaris_ladybird_manage_extensions`; installs and reviews are only raised by that call.
For legacy packages without approval, the registry decides whether to offer review. It checks
the installed package again and requires explicit acceptance before it can run.
The host presents Ladybird's install and permission text as plain text. Toolbar actions use
load serials so a stale menu cannot remove a reloaded package. The engine-features test packs
a local extension, installs it, restores legacy metadata, declines then accepts review, restarts,
checks isolation, opens its popup and removes it.
The same test clicks a clipboard button in the popup and in an inline login picker, then checks
that both form fields receive the selected fixture login through extension messaging.
A page's Copy button can also send plain text to the host while the page has focus and transient
user activation. Ladybird must attribute the write to the top-level origin.
Elaris forwards plain text from a focused, user-activated extension document only when Ladybird
attributes the write to that extension's origin. The host treats these copies as sensitive, asks
clipboard managers not to retain them and clears them after one minute if unchanged. Background
scripts cannot overwrite the system clipboard, and the bridge does not grant new clipboard reads.
The `extension-frame-canvas` patch keeps the frames of an extension transparent over a page of another
color scheme: without it Ladybird paints an opaque backdrop behind the overlays a password manager injects.
Drop it once upstream stops giving those frames one.
The `extension-sandboxed-resources` patch lets a sandboxed page that the Hub made from a file of an extension load
the other files of that extension. Bitwarden's inline menu frames are sandboxed (opaque origin) and load their own
scripts and styles, which Ladybird refused. Drop it once upstream lets such a page load its extension's files.

This release handles closing and dismissing colour pickers upstream. The form-picker smoke test
still covers cancelling, reopening and choosing a colour.

## Focused local C++ checks

On macOS, after Ladybird's vcpkg dependencies have been installed and built for the host architecture:

```sh
./elaris cpp-configure
cmake --build build/cpp-ladybird --target elaris_ladybird_smoke \
  WebContent RequestServer Hub ImageDecoder Compositor SystemProbe \
  AudioServer MediaServer VideoDecoderServer ProcessReaper -j 8
ctest --test-dir build/cpp-ladybird --output-on-failure -R elaris_ladybird_smoke
```

`cpp-configure` selects the local vcpkg triplet and Ladybird's pinned Rust toolchain. The smoke test needs Ladybird's resources and helper executables. CMake wires the helper runtime paths to the build libraries and the installed vcpkg libraries.

The smoke executable checks invalid arguments and a failed profile initialization, then creates three views in one application. Each view loads the deterministic `tests/smoke.html`, observes navigation, title, loading start/finish and ready-to-paint callbacks, pumps without blocking, resizes, waits with a timeout and until woken from another thread, and is closed and destroyed. It also destroys and reinitializes the application. The test verifies invalid dimensions and rejects a resize from a non-owner thread. CTest passes resource, profile and page paths to the executable.

The `elaris_ladybird_engine_features` test checks two engine behaviours Elaris relies on without its own code. The bundled site compatibility rules must load and hide Ladybird from `cnn.com` while leaving `example.com` alone, and `tests/sample.pdf` must open in the pdf.js viewer without a download. Run it with `ctest --test-dir build/cpp-ladybird --output-on-failure -R elaris_ladybird_engine_features`.

The focused `elaris_ladybird_form_pickers` test loads a webpage and answers its picker requests through the bridge. It checks file contents, multiple files, color and date choices, grouped select options, disabled options, and cancellation. Run it with `ctest --test-dir build/cpp-ladybird --output-on-failure -R elaris_ladybird_form_pickers`. The pinned Ladybird revision accepts individual files and has no directory-upload request.

`elaris_ladybird_fullscreen` presses a key on a page that cancels it and toggles fullscreen, as a video player's shortcut does. It checks that the key enters, leaves and enters fullscreen again without a click, and on Linux that the bridge reports when the page has laid out.

## Passkeys

Ladybird runs WebAuthn ceremonies itself: platform passkeys, security keys over USB, and phones over a QR code and Bluetooth. It asks the host to show each step, and `src/passkey/passkey_prompter.cpp` turns those requests into the `ELARIS_LADYBIRD_PASSKEY` event (JSON, described in `src/passkey/passkey_prompter.h`) and the host's answers into the engine's callbacks. The Rust UI draws the steps in `src/ui/passkey_prompt/`. The `elaris_ladybird_passkey_prompter` test checks the step logic without a page: `ctest --test-dir build/cpp-ladybird --output-on-failure -R elaris_ladybird_passkey_prompter`. On macOS the Hub helper needs the Bluetooth entitlement and the app's `Info.plist` its usage description for the phone flow.

## Rust boundary

The Rust wrapper and executable smoke example are behind the `ladybird-bridge` feature. After building the C++ bridge, link and run them on macOS with:

```sh
prefix="$PWD/vendor/ladybird/Build/release/vcpkg_installed/arm64-osx-dynamic"
ELARIS_LADYBIRD_LIB_DIR="$PWD/build/cpp-ladybird/lib" \
DYLD_LIBRARY_PATH="$PWD/build/cpp-ladybird/lib:$prefix/lib" \
  cargo run --locked --features ladybird-bridge --example ladybird_smoke -- \
  "$PWD/vendor/ladybird/Base/res" \
  "$PWD/build/cpp-ladybird/elaris-rust-profile" \
  "$PWD/bridge/tests/smoke.html"
```

The C ABI unsafe code is isolated in `src/ladybird/bridge/`, with the raw declarations in `ffi.rs`. Its owner is neither `Send` nor `Sync`, views borrow that owner, and Rust callback panics are caught before returning through C. The example tests navigation/title/frame delivery, resize and an application reinitialization. Normal Cargo builds remain independent of the bridge.

The callback panic boundary regression test can be run with:

```sh
ELARIS_LADYBIRD_LIB_DIR="$PWD/build/cpp-ladybird/lib" \
DYLD_LIBRARY_PATH="$PWD/build/cpp-ladybird/lib:$prefix/lib" \
  cargo test --locked --features ladybird-bridge --lib \
  callback_panics_are_contained_at_the_ffi_boundary
```

## Linux verification in GitHub Actions

Run **Actions → Ladybird bridge (Linux) → Run workflow** and select the branch.
The [manual workflow](../.github/workflows/ladybird-bridge-linux.yml) uses the pinned Ladybird
submodule and Ladybird's Linux CI image. It checks the bridge, helpers, C++ and Rust smoke tests,
feature-enabled Clippy, and FFI cleanup under Xvfb with Mesa software rendering. It runs
clang-tidy on Elaris-owned C++ and uploads available diagnostics on failure. It is not a native
Linux desktop or GPU test.

For the hybrid GPU regression in [issue 720](https://github.com/obliqueco/elaris/issues/720), use a
Wayland session presenting on AMD with both AMD and NVIDIA Vulkan drivers visible. Start Elaris
without GPU overrides, open a WebGL page, and check `ps -C ladybird-gpu -o args=` for `--gpu-device`.
The device and driver UUIDs should match the AMD entry in `vulkaninfo --summary`, and the log should
not report `no supported DRM format modifiers for shared image`. The bridge resolves Wayland's DRM
node before probing Vulkan and passes that same identity to Ladybird's system probe and Compositor.

[Normal CI](../.github/workflows/ci.yml) formats Elaris-owned C++, and runs Rust formatting, check,
Clippy and tests without building Ladybird. The manual workflow separately caches vcpkg, ccache
(up to 3 GiB), and build directories keyed to the image and dependency manifests. It
can save incremental progress even after a failed smoke test.

## Runtime layout and previous checks

- macOS Apple Silicon: configured and compiled against Ladybird `644a06c792919bb565c5be0ca1f76de49fd60783`. The C++ smoke, form picker, and engine feature CTests passed.
- Linux (arm64, `./elaris linux-build` in the devcontainer on Apple Silicon): configure, compile, and all four `elaris_ladybird_*` CTest executables pass, as do feature-enabled Clippy, the Rust FFI tests and the Rust smoke example. That local check did not cover x86_64, a native desktop, or its GPU.
- Packaged runtime: the bridge picks Ladybird's helper directory at run time (beside the executable on macOS, or `libexec` under the prefix on Linux) and falls back to the build tree. Resources come from Ladybird's own layout unless `ELARIS_LADYBIRD_RESOURCE_DIR` or `resource_dir` overrides them.
- `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked -- -D warnings`, and `cargo test --locked` passed. Feature-enabled Rust check, Clippy and the callback-panic test passed. `clang-format` and the bridge's compiler warning-as-error build passed. `clang-tidy` is not installed in this environment, so static analysis with it remains unrun.
- Ladybird loads `WebCompat.json` and its pdf.js viewer while the application is created, from the `Ladybird.app` resources next to `WebContent`. `platform_init()` replaces the resource root the host passes in during `create()`, so the bridge's resource directory does not supply either of them. Both work from a build tree; a packaged build must keep that bundle layout, or change Ladybird's initialization.
- AppleClang needs one narrow warning exception for the statement-expression expansion inside Ladybird's `WEB_VIEW_APPLICATION` macro. No other Elaris C++ warnings were suppressed.

## Patch conflicts

`./elaris patches check` dry-runs every patch in `patches/` against the checkout and reports each as clean, fuzzy (applies with an offset; refresh it) or conflict. `./elaris engine build` runs it before configuring CMake, and the patch workflow also checks it. Before bumping the `vendor/ladybird` pin, check the target first:

```sh
./elaris patches check --upstream     # fetch and check upstream master
./elaris patches check --ref <commit> # a revision already fetched into vendor/ladybird
```

`./elaris patches refresh` regenerates every fuzzy patch against the checkout so it applies cleanly again; conflicts still need fixing by hand.

The weekly `Ladybird patches` workflow runs the `--upstream` check so drift shows up before a bump.

Elaris also applies [disable-reporting.patch](patches/disable-reporting.patch) to LibWebView. It keeps Ladybird's crash capture running but never keeps or submits crash reports, and it makes web-compatibility report submissions fail before any network request. The two switches are `reporting_enabled` in `ReportSubmission.cpp` and the `crash_report_sending()` getter in `Settings.h`.

If reporting is enabled later, only engine crashes can be reported. `ElarisApplication` overrides `captures_browser_crashes()` to `false`, so the Elaris host process never installs Ladybird's browser crash handler. Engine processes (WebContent, RequestServer, ImageDecoder, Compositor, and the other helpers) still capture crashes. Hub, which is part of the engine, still captures its own. Every report names `application` (`elaris`), `application_version` (from `Cargo.toml`) and `engine` (`ladybird`), next to the Ladybird build information. A future reporting backend can change the two switches and set `ReportSubmission::set_post_function` to its own transport.

The [Peek patch](patches/peek.patch) uses Ladybird's verified link callback for Shift-only clicks
on HTTP, HTTPS and file links. Normal links, downloads and other modifier combinations keep
their upstream activation paths.

The `session-policies`, `session-policies-view` and `session-policies-network` patches give a `BrowsingSession` its own autoplay settings and content blocking switch with site exceptions. A session that has chosen follows them in place of the application's settings: `Application::apply_content_blocking_policy`, `send_autoplay_settings`, the network loader and the shield state all read the page's session, and `Application::apply_session_policies` sends a change to the session's live pages. The filter rules stay one immutable buffer shared by every session, so only whether they apply is per session. `persistent-session` also lets `ClearBrowsingDataOptions` name one session, so `clear_browsing_data` clears that session's stores, request-server caches and downloads and never another's. Drop each patch with the code that reads the new fields.

The [wheel-scroll-result patch](patches/wheel-scroll-result.patch) lets the host tell a wheel event that scrolled something sideways from one that did not. `LocalNavigable` counts the compositor's scroll offsets it adopts that moved a box along the x axis, and `EventLoop` finishes a wheel event the compositor scrolled with the new `EventResult::HandledScrolledHorizontally` when that count rose since the last wheel event. The bridge reports it as `WHEEL_RESULT` value 2 and Elaris keeps that gesture a scroll. The new value stays last in the enum: LibWeb's Rust code has its own `EventResult` and the two convert by value, so a value added earlier makes a key press the page cancelled read as dropped. Elastic overscroll moves no box, so it still allows a history swipe. Scrolling that another wheel event or a rendering update adopts in between can be counted for the neighbouring event.

The [application-restart patch](patches/application-restart.patch) drops macOS helper-process messages that a destroyed `Application` left queued. The bridge keeps one event loop for the thread's lifetime, so such a message would otherwise run against freed memory once the host starts Ladybird again.

The [passkey-ceremony-succeeded patch](patches/passkey-ceremony-succeeded.patch) tells the host that a WebAuthn ceremony it showed gave the site its credential. Ladybird's `on_dismiss_passkey_prompt` says nothing about how a ceremony ended, so the prompt could not tell success from a timeout or a page that took its request back. `WebContentPage`'s two completion callbacks now call the new `ViewImplementation::on_passkey_ceremony_succeeded` before they dismiss the prompt, only for a result that is not an `AuthenticatorError` and only while the ceremony still asks the view's user. It changes the same files as the Peek patch, so `elaris_patch_ladybird(peek ... THEN passkey-ceremony-succeeded)` applies it to Peek's staged copies. An authenticator that answers dismisses its prompt a moment before this, on the same turn of the event loop, so `PasskeyPrompter` holds an engine dismissal until the next turn and ends the step as `succeeded` when the success comes first. `./elaris patches check` dry-runs each patch on its own against the checkout, so it does not check this one on top of Peek's; the build applies them in order and stops if that fails.

The patch helper supports both `Libraries/*` and `Services/WebContent/*` sources.

## Frames and threads

The CPU fallback copies frames as RGBA for the host to display. On macOS a host can instead let the Compositor show a view's frames itself (`elaris_ladybird_set_remote_layer`): it reports a CoreAnimation context ID in a `REMOTE_LAYER` event for the host to show with a `CALayerHost`, and `elaris_ladybird_request_snapshot` returns a scaled copy of the frame on display. A host can give Ladybird a thread of its own: `elaris_ladybird_wait` blocks that thread until Ladybird has work, and `elaris_ladybird_wake` interrupts it from any other thread. Elaris does this so the UI thread never waits on Ladybird; see [webview performance](../docs/performance/webview.md).

## Website permission verification

Serve the fixture on loopback so Ladybird considers it a secure context.

```sh
python3 -m http.server 41729 --bind 127.0.0.1 --directory bridge/tests
```

In a second terminal, set the bridge library paths as above and run:

```sh
ELARIS_TEST_LOCATION=1 cargo run --locked --features ladybird-bridge \
  --example ladybird_permissions -- "$PWD/vendor/ladybird/Base/res" \
  "$(mktemp -d)" http://127.0.0.1:41729/permissions.html
```

These switches, like the other `ELARIS_*` development and test variables, are read only in debug builds. A release build ignores them. The fixture selects a deterministic position source for the process. To check the
browser UI with an isolated profile, launch with `ELARIS_TEST_LOCATION=1`,
`ELARIS_DATA_DIR` set to a new absolute directory, and
`./elaris run http://127.0.0.1:41729/permissions.html`. Request location, allow
it, and repeat the request. Reset Location in site controls, request it again,
block it, and repeat the request. Reset again, request location, then follow
**Navigate away** while the prompt is open. The prompt should disappear and a
fresh request should ask again.

The microphone and notifications buttons use the real Web APIs. For a
microphone OS-denial check on macOS, deny Elaris access in System Settings,
reset the site's microphone override, and request it. Elaris should show a
system denial notice and keep the site override unset. Then set the site
override to Block and request again to check browser denial. Enable microphone
access in the system and allow the site to check the activity indicator and
**Stop microphone**. Notifications use Notification Center in the macOS app
bundle and the desktop notification daemon on the Linux session bus.

Set `ELARIS_TEST_CAMERA=1` for the example to also check the camera: a blocked
site gets `NotAllowedError`, and an unset one gets a `camera` prompt whose
denial is saved. It needs no camera hardware. Run it with a real camera and
allow the prompt by hand to check the picture and the tab's camera indicator.

Defaults can be edited in Elaris's `config.toml` using `ask` or `block`.
Elaris applies a blocked default in the bridge by refusing the prompt, so a
saved site decision still takes precedence, Ladybird's own settings and system
authorization still apply, and `navigator.permissions.query` reports `prompt`
for blocked-by-default sites.

```toml
[pages]
autoplay = "block-audio"   # allow, block-audio or block

[permission_defaults]
location = "ask"
microphone = "ask"
notifications = "block"

[permissions."https://example.com"]
notifications = "allow"
autoplay = "allow"
```

The same fixture server also serves `external.html` (external link prompts and the missing-handler
notice) and `storage.html` (site data clearing); the example exercises both.

## Content blocking

Elaris turns Ladybird's content blocker on by default with EasyList and EasyPrivacy; `config.toml` or the settings page changes that. The four built-in lists are independent; none is used until enabled.

```toml
[content_blocking]
enabled = true       # download the enabled lists and block matching requests
easylist = true      # advertising
easyprivacy = true   # trackers
cookie_notices = false
annoyances = false
custom_filters = "||ads.example^"
```

Turning blocking on starts the download of every enabled list that has never been fetched or is older than a day. Enabling a list while blocking is on fetches it too: `elaris_ladybird_set_content_blocking` turns the engine's filter list updates off and on again, because Ladybird otherwise fetches a new list only at its daily check. A page loaded before its list arrives is not blocked, so reload it afterwards. Settings → Web content also offers **Add Link** for an HTTP(S) subscription, **Add File** to import a local list, and **Custom filters** to edit rules in Ladybird's adblock syntax. Links and imported files live in Ladybird's profile; custom rules are saved in Elaris's `[content_blocking].custom_filters` setting. Per-site exceptions remain unavailable.
