# Public beta readiness

This is the release gate for a public beta. Alpha features, CI, and release packaging are not
evidence that a gate has passed. Record a dated result and the tested commit or artifact beside
each gate before changing its status. `Open` means evidence is missing; it does not mean the
feature is absent. This checklist is maintained here while the Linear workspace is at capacity.

## Security and privacy audit — 2026-12-04

Audit baseline: commit `211a51836df259157c81c970ef5f668c1a8b59ff` plus the focused test and documentation changes in
this audit; pinned Ladybird `d4ba069f0c797b92e549fe87b01fc1a517a70b2f`; compared with upstream master
`d0b4507d5fee022fe043912fe22a562ab470c4b8`. Tests ran on Apple Silicon macOS without opening native windows. Source
inspection is recorded separately from runtime evidence.

### Runtime evidence and regression coverage

| Area | Evidence | Result |
| --- | --- | --- |
| Context-menu regression | Full `cargo test --locked`; `app::tests::settings::internal_pages_open_a_context_menu_with_page_actions` | Passed. The old fixed coordinate landed on the editable search-engine name field, which correctly opened its text-editing menu. The test now targets a blank point within the page viewport and still checks the full page-action menu. |
| Private cookies, storage, permissions, downloads and cleanup | `ctest --test-dir build/cpp-ladybird --output-on-failure -R '^elaris_ladybird_download_smoke$'` | Passed. It verifies normal/private cookie and local-storage separation, shared private-session data, per-view session storage, private camera/microphone decisions, reset state, private download-list isolation, staging cleanup, and RequestServer teardown. Completed private downloads remain on disk by design. |
| Private history and session handoff | `cargo test --locked private_omnibox_does_not_read_normal_history_or_send_queries_to_history_search`; `cargo test --locked private_tab_handoff_keeps_both_windows_out_of_the_session_registry` | Passed. Private suggestions do not query normal history and private window snapshots do not enter persisted session state. Destruction of a last private window still needs a release-artifact check. |
| Local file boundary | `ctest --test-dir build/cpp-ladybird --output-on-failure -R '^elaris_ladybird_download_smoke$'` | Passed. A page loaded from a `data:` URL attempted to navigate to a local HTML sentinel; the renderer stayed on the page and reported the navigation blocked. This tests renderer navigation; it is not a complete file/subresource access matrix. |
| Cross-origin permissions and cancellation | `ELARIS_TEST_LOCATION=1 ... cargo run --locked --features ladybird-bridge --example ladybird_permissions` against `bridge/tests/permissions.html` | Passed headlessly. A cross-origin geolocation request without `allow="geolocation"` was denied without prompting. With delegation, the prompt exposed both the requesting origin and embedding origin; denial was scoped to the top-level site. Navigation and frame removal dismissed pending prompts, and stale replies did not grant permission. |
| OS permission denial | Same permission example with `ELARIS_TEST_MICROPHONE_DENIED=1` | Passed with the bridge's simulated OS-denied state. Elaris showed the denial and did not save a site decision. This does not replace testing a real macOS or Linux permission denial. |
| TLS certificate validation | `ctest --test-dir build/cpp-ladybird --output-on-failure -R '^TestRequestServer$'` | Passed. Ladybird's headless RequestServer tests cover self-signed certificates, exception scoping, expired certificates, and system-trust reason mapping on macOS. This does not validate Elaris's complete certificate error page, hostname-mismatch presentation, trust UI, or release build. |
| Profile directory permissions | `cargo test --locked existing_browser_data_directories_are_restricted_to_the_current_user`; `cargo test --locked broadly_accessible_symlinked_data_directory_fails_closed` | Passed on macOS. Existing Unix app/profile/config directories are restricted to `0700`; broadly accessible symlink targets fail closed. Atomic profile/config files use `0600` by source inspection. |
| Diagnostic normalization | `python3 -m unittest discover -s tools/perf -p 'test_frame_capture.py' -v` | All 13 tests passed. The allowlist removes URLs, titles, credentials and source paths from performance captures. This does not prove that all engine stderr or operating-system logs omit page data. |

The other existing headless bridge tests (`elaris_ladybird_smoke`, `elaris_ladybird_form_pickers`, and
`elaris_ladybird_engine_features`) passed. These tests exercise the engine and C ABI, not a signed public release.

### Ladybird IPC and process security

Ladybird's generated IPC validates message framing and typed serialization; that does not authorize every semantic
request. The pinned and current upstream
[security policy](https://github.com/LadybirdBrowser/ladybird/blob/d0b4507d5fee022fe043912fe22a562ab470c4b8/SECURITY.md)
still says the browser and helper processes do not yet treat every WebContent request as untrusted. It explicitly
assigns lower severity to some flaws that require a previously compromised renderer. That limitation remains a
public-beta blocker.

| Boundary | What source inspection confirms at the pin | Residual trust or evidence gap |
| --- | --- | --- |
| WebContent → RequestServer | The server rejects duplicate live IDs, malformed or forbidden methods, invalid headers, non-HTTP(S)/bad-port URLs, and network isolation keys outside the client's bound site. Renderer Cookie headers are removed from WebSocket handshakes; RequestServer obtains cookies through the browser side. | The renderer supplies request metadata such as credentials, same-site context, originating page and transfer intent. The pin still has an exception for renderer-initiated cross-site navigation keys. Full hostile-message testing is absent. |
| WebContent → Hub/browser profile services | Page IDs route messages to a page. Cookie and storage handlers derive partition keys from hosted environment state; filesystem operations use the server's canonical storage key. | Routing IDs and typed payloads do not by themselves prove a compromised sender's intent. The large navigation, history, child-frame, storage and blob message surface has not been audited handler-by-handler or fuzzed. |
| WebContent → permissions and credentials | Permission handling verifies a known capability, canonical hosted document, top-level origin, Permissions Policy, secure context, and relevant user activation. WebAuthn derives caller origin from the browser's document record and checks secure context, visibility, policy and activation. Unknown Elaris permission kinds are cancelled. | Elaris draws the engine's passkey steps (account choice, security key touch, phone QR code, PIN, messages) in `src/ui/passkey_prompt/`, fed by `bridge/src/passkey/`. OS prompts, the passkey UI, security keys, the phone flow and platform authenticator behavior have not been tested in the public release configuration. Elaris has no site-password manager or Elaris-owned passkey vault; engine WebAuthn support must not be described as an Elaris credential manager. |
| WebContent → local files and file picker | Renderer file reads are brokered by Hub and require a process that hosts local-file content. WebDriver file reads are tied to the active file-selection command. A renderer navigation to `file:` is denied unless its process may read local files. | The process-level local-file grant and all file/subresource paths need adversarial boundary coverage. The new test covers only renderer navigation to a local file. |
| WebContent → camera/media/other helpers | Hub controls connection setup; camera streams are checked against permission state by the helper. WebRTC helper launches are rate-limited. | The remaining helper IPC and resource-handle methods need a capability-by-capability review and malformed-message coverage. |

**Process protections belong to Ladybird, not Elaris.** WebContent applies a Linux seccomp/Landlock sandbox or a macOS
Seatbelt profile before accepting IPC; its filesystem access and helper connections are restricted by that policy.
RequestServer and image/media helpers have their own platform sandboxes. The UI and Hub are privileged and are not
sandboxed. Network access and local-file access are brokered through those privileged services. Elaris adds no OS
sandbox around the UI or Hub; its bridge checks C ABI pointers and owner-thread use, which does not harden Ladybird's
internal IPC. This is source evidence; this audit did not independently inspect the live sandbox state of a packaged
release on macOS and Linux.

### Upstream comparison and proposed remediation

Upstream master `d0b4507d5fee022fe043912fe22a562ab470c4b8` has a RequestServer hardening improvement: it removes the
pin's renderer-supplied cross-site navigation exception from network-isolation-key authorization and restricts
requests to the grants bound to that RequestServer. The HTTP method/header/URL checks already present in the pin remain.
This is not sufficient to close the general IPC limitation: current upstream `SECURITY.md` still documents the same
trust assumption. The upstream change is also not a safe pin-only update for Elaris: `./elaris patches check --upstream`
reports two conflicts (`audio-output`, `peek`) and five fuzzy patch applications. The upstream source diff is broad;
the engine pin was not changed.

Proposed focused engine work, without an IPC framework rewrite:

1. Inventory every WebContent and WebWorker request that reaches Hub, browser state, RequestServer or a helper; mark
   which field is browser-derived and which can be renderer-chosen.
2. Add explicit browser-held session, document, origin and operation checks to the high-impact file, network, cookie,
   storage, permission and credential handlers. Remove renderer authority to assert a navigation's network partition
   or local-file capability where the browser can supply that context.
3. Add negative tests for forged/stale page and document IDs, cross-session handles, wrong-origin permission and
   credential requests, invalid network partitions, local-file attempts, and over-limit IPC payloads; fuzz the bounded
   decoders and sensitive request handlers.
4. Keep the UI and Hub privileged surface small and document their OS/process boundary assumptions. Do not move or
   rewrite the compositor as part of this work.

Estimated scope: roughly **2–4 engineer-weeks** for the high-risk authorization fixes and focused tests; a complete
handler-by-handler audit and fuzz campaign across the IPC surface could take **4–8 engineer-weeks**. These are planning
estimates, not a claim that the fix is already designed or validated. No substantial Ladybird architecture change was
made; implementation needs owner approval.

### Data, logs and remaining security blockers

- Elaris stores history, sessions, site permissions, bookmarks, settings and passport data under local profile/config
  directories. No Elaris site-password manager or Elaris-owned passkey vault was found. The engine implements
  WebAuthn and Elaris shows its passkey prompts, but the Elaris credential flow is not validated on release builds. The
  release signing grants Bluetooth only to the Hub helper, for the phone QR code flow. Completed private downloads intentionally
  remain on disk, as documented in the privacy notice.
- `bridge/patches/disable-reporting.patch` forces crash-report sending to `NeverSend` and makes report submissions fail
  before networking. Elaris has no issue-report or support-bundle uploader. RequestServer URL debug logging is disabled
  in the inspected release build (`REQUESTSERVER_DEBUG=0`); debug builds can log request URLs. The diagnostic normalizer
  test is not a full capture of engine stderr, system logs or crash paths, so private-page log redaction remains
  unverified.
- TLS certificate component tests passed, but Elaris's certificate error/trust UI and hostname mismatch behavior still
  need a browser-level test. The system permission denial test used a controlled bridge hook, not the actual OS prompt.
- Clipboard reads and writes are guarded by Ladybird focus and transient-activation checks in source; no runtime
  clipboard isolation test was run. Linux/macOS release sandbox state and local-file subresource boundaries also remain
  unverified.
- The update process is now documented in [Ladybird security maintenance](ladybird-security-maintenance.md) and
  [release.md](release.md). The opt-in macOS Sparkle path has callback tests and signed localhost fixtures. Actual release artifact installation,
  signature, notarization, checksum and clean-profile checks remain open.

Material blockers are the IPC trust limitation, incomplete browser-level certificate and OS permission validation,
private-window destruction/log-redaction evidence, and the distribution and release-candidate gates below. Do not ship
a public beta on the current engine pin.

## Security and stability

| Gate | Status | Evidence required |
| --- | --- | --- |
| Sandbox boundaries and engine security updates | Blocked | Source inspection found Ladybird's pinned security policy says every WebContent request is not yet treated as untrusted. The upstream comparison and Elaris maintenance cadence are documented, but focused IPC authorization changes and release-artifact sandbox evidence remain outstanding. |
| TLS and certificate handling | Partial | RequestServer's headless self-signed, exception-scope, expired-certificate and system-trust tests passed. Elaris's certificate error/trust UI, hostname-mismatch presentation, proxy/client-certificate behavior and release build remain unverified. |
| Website permission prompts | Partial | Headless checks passed for cross-origin geolocation policy, requesting-origin display, navigation/frame-removal cancellation, stale replies, and a simulated OS microphone denial. Real OS denial and native prompt behavior on supported releases remain unverified. |
| Private browsing and profile isolation | Partial | The dated audit records passing headless storage/download isolation and Rust history, permission and transfer checks. Release-artifact verification, last-window destruction, workers, logs/diagnostics and cross-platform cleanup remain open. Existing background: [private browsing](private-browsing.md). |
| Crash recovery and session restoration | Open | Force-quit during browsing and persistence; verify recovery, closed-tab behavior, active tab, ordering, and no loss or resurrection of saved data. |
| Failed cross-window tab transfer | In progress | The regression test `failed_merge_save_restores_tab_and_leaves_source_open` covers failed final-tab merge persistence in [transfer/tests.rs](../src/app/transfer/tests.rs): the original session snapshot and active tab return, the live surface is retained, the destination does not own the tab, and the failed-save path remains intact. The focused test passed locally; broader transfer and session-recovery coverage remains open. Tracked upstream as [#366](https://github.com/elarisbrowser/elaris/issues/366). |
| Everyday site compatibility and sign-in | Open | Test Google, YouTube, GitHub, Gmail, Reddit, Discord, and representative sign-in flows on release builds. Record failures and unsupported features. Include passkey sign-in with a platform passkey, a security key and a phone, and explicitly document password manager and passkey limitations. |

## Distribution and first launch

| Gate | Status | Evidence required |
| --- | --- | --- |
| Signed and notarized macOS installer | Open | Verify the exact public DMG signature, notarization ticket, checksum, clean install, first launch, and uninstall/reinstall behavior on a clean supported Mac. Packaging procedure: [release](release.md) and [macOS signing](macos-signing.md). |
| Linux runtime | Open | Keep Linux out of public downloads until the exact packages pass runtime checks on supported real Wayland and X11 desktops, including GPU and media behavior. Xvfb packaging smoke tests are insufficient. |
| Updates and security releases | Partial; production activation blocked | Private alpha builds omit production updater feeds and publication. Beta/stable distribution uses versioned GitHub Releases assets and a serialized GitHub Pages metadata snapshot; Sparkle appcasts are signed, Linux target names map only to authenticated release tags, and TUF metadata retains versioned roles and root history. Publication is gated by `ELARIS_ENABLE_PUBLIC_UPDATES=approved`; no production keys or feed were created. The disposable-key publication suite now covers TUF generation bounds and Sparkle signing-key/public-key matching. The latest native Linux x86_64 and ARM64 CI runs passed; final review changes are being revalidated. Exact Sparkle-configured/notarized DMG validation and genuine Type 2 AppImage FUSE replacement/relaunch on native x86_64 and ARM64 remain open. |
| First-launch onboarding | Open | Complete and verify the public-beta onboarding flow ([#351](https://github.com/elarisbrowser/elaris/issues/351)). |
| Default-browser setup | Open | Verify setup, success, cancellation, and recovery on macOS and Linux ([#323](https://github.com/elarisbrowser/elaris/issues/323)). |
| Bookmark import and export | Open | Verify HTML import/export, folders, duplicate handling, and malformed input ([#326](https://github.com/elarisbrowser/elaris/issues/326)). |
| Public release information | Open | Prepare download page, verified checksums, known limitations, privacy information, issue reporting instructions, and redacted diagnostics. |

## Release candidate

| Gate | Status | Evidence required |
| --- | --- | --- |
| Alpha tester candidate | Open | Give the exact candidate artifact to existing alpha testers; record platform, commit, scenarios, and regressions. |
| Critical regressions | Open | Resolve or explicitly block release on all critical security, stability, data-loss, installation, and compatibility findings. |
| Owner approval | Open | Record the release owner's approval for the exact candidate commit and artifacts before public release. |

## Release decision

**Do not publish a public beta while any gate above is open or in progress.** Framework refactors and
speculative optimisations are outside this gate. Keep the current compositor.
