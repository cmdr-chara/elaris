# Elaris UI: architecture review

A lightweight review of the imported framework, done at migration time to guide later work. It records what was seen from
the manifests, the source and the repository's own docs. Nothing here was changed, and nothing was profiled. Claims about
runtime behaviour (leaks, bottlenecks) are leads to check, not findings.

Background: [`ElarisUI.md`](ElarisUI.md), [ADR 0001](adr/0001-internalise-rune-as-elaris-ui.md) and
`third_party/rune/ARCHITECTURE.md`.

## Shape

| Crate | Rust lines (with tests) |
| --- | ---: |
| `elaris-ui` | 643k |
| `elaris-ui-kit` | 129k |
| `elaris-ui-text` | 63k |
| `elaris-ui-media` | 39k |
| `elaris-ui-image`, `-gpu`, `-mermaid`, `-motion`, `-edit`, `-core` | 12k to 20k each |
| `-taffy`, `-theme-opencode`, `-spell`, `-highlights`, `-staging`, `procwatch` | 2k to 6k each |

`elaris-ui` holds the runtime, renderer, window hosts, platform bridges and tooling in one crate. The foundation crates
below it (`core`, `motion`, `gpu`, `text`, ...) are the natural seams.

Elaris resolves 294 normal dependencies on macOS and 389 on Linux for the whole browser.

## Unnecessary dependencies and carried code

- **Duplicate versions in the macOS graph** (`cargo tree -d`): `objc2` 0.5 and 0.6 (with `block2`, `objc2-app-kit` and
  `objc2-foundation`), `png` 0.17 and 0.18, `miniz_oxide` 0.8 and 0.9, `bitflags` 1 and 2, `rustc-hash` 1 and 2,
  `syn` 2 and 3. The `objc2` pair comes from Elaris's own manifest (`objc2_05`, `objc2_06`) as well as the framework.
  Aligning them is the cheapest binary-size and build-time win.
- **Unused-dependency candidates**, from a name search of each manifest against its source (not `cargo machete`, so
  verify before removing): `objc2-io-surface` in `elaris-ui-media`, `windows-core` in `elaris-ui-text`.
- **Features Elaris never enables:** `hot` aside, Elaris builds `elaris-ui` with `default-features = false` and six
  features (`accessibility`, `embedded-fonts`, `metal-backend`, `native-file-dialog`, `svg`, `tooling`). The default set
  also pulls `web-video`, `ogg-audio`, `hunspell`, `png`, `x11` and `dbus`. They cost nothing in Elaris builds but their
  source is carried and tested.
- **Carried for platforms Elaris does not ship:** Windows (`win32`, `native_menu/win32`, jump lists, taskbar, system
  material), Android and wasm (`app/web.rs`, `web_math`, `webgl`). About 270 source files contain `cfg` branches for
  Android, wasm or iOS. They are kept on purpose (see `ElarisUI.md`), and should be removed only deliberately.
- **Empty crate directories:** `crates/elaris-ui-fx` and `crates/elaris-ui-light` have no `Cargo.toml`. They only hold
  shader sources that `elaris-ui` includes by relative path. Moving them under `elaris-ui/src/shaders` would remove two
  misleading crate-shaped directories.

## Duplicated functionality

- **Gesture physics.** `elaris-ui-motion` has `VelocityTracker`, `rubber_band`, `project` and `deceleration`. Only
  `src/ui/sidebar/resize.rs` uses them. `src/browser/swipe.rs` tracks the navigation swipe itself from
  `GesturePhase` and `WheelEvent`; check whether it can use the framework primitives.
- **Theme vocabularies.** `elaris-ui-core` has a `theme` module, `elaris-ui-kit` has its own themes, and
  `src/ui/theme.rs` adds Elaris's. Not checked for overlap in detail.
- **Text stack.** `elaris-ui-text` (63k lines) wraps a patched `parley_engine`, and `elaris-ui-edit` and
  `elaris-ui-spell` build on it. Only one text engine is in use, so this is a size concern, not a duplication one.
- **Two `taffy` paths.** `elaris-ui-taffy` keeps a `LayoutStore` and a `baseline-taffy` comparison path alongside
  upstream `TaffyTree` for differential tests. Elaris does not need the baseline outside tests.

## Resource lifetimes (leads, not proven)

- **macOS native hosting** (`platform/macos/{popover,panel_bridge,presentation,surface}.rs`, about 1,900 lines) holds
  AppKit objects as `objc2::rc::Retained` and returns the view to its panel on `closed()`. The popover and panel bridge
  swap a view between hosts, so a window destroyed mid-popover is the case to test. No manual `CFRetain` and `CFRelease`
  pairs were found in that directory.
- **Intentional leaks found:** `Box::leak` of the GPU adapter name once per process (`render/device.rs`, guarded by
  `marks::noted`), a zero-sized closure in `runtime/layout_read.rs`, and `mem::forget(windows)` when the process exits
  (`window/event_loop.rs`). None grows.
- **`unsafe`:** 50 `unsafe impl Send/Sync` blocks. `undocumented_unsafe_blocks = deny` is on, so each unsafe block has a
  `SAFETY` comment. The invariants were not audited.
- **Tests worth adding:** open and close an overlay popover and a second window 1,000 times and watch Metal, `CALayer` and
  RSS counts; the existing `test-gpu-counters` feature already counts wgpu resources.

## Performance leads

From `ARCHITECTURE.md` and the code:

- **Single thread for input, view functions, layout, animation sampling and painting.** Only decoding, media, task pool
  work and GPU pre-warming leave it. A slow view function or layout stalls animation. Views are not re-run just to
  animate, which mitigates this.
- **Resting windows release spare layouts, images and GPU targets after 10 s idle**, then re-create them on wake. Look at
  wake-from-idle latency in the browser.
- **GPU path:** wgpu with a patched `wgpu-hal`; shaders are uber-quad variants hashed against precompiled Metal and DX12
  shaders. Backdrop blur and isolated layers are extra passes. Webview surfaces composite as native layers (macOS) or
  Wayland subsurfaces, outside the wgpu pass.
- **Build cost:** `elaris-ui` is one 640k-line crate, so any edit in it recompiles all of it. Splitting platform bridges
  from the runtime would shorten edit cycles, and that is a refactor for later.

## Existing animation capabilities

`elaris-ui-motion` (16k lines) already provides most of what the browser needs:

- analytic springs, cubic-bezier and keyframe curves, retargetable `Animated` tracks, and `Decay`;
- layout and presence animation and **matched geometry** (shared-element transitions), both `Scene`-level;
- `Choreography`, `PhaseAnimator` and `Stagger` sequencing, looping, and playback clocks (`ManualClock` for tests);
- gestures: `VelocityTracker`, `project`, `deceleration` and `rubber_band` variants;
- animation runs between commits without re-running views, and is retargeted from the current pose, which makes it
  interruptible.

Elaris already uses matched geometry in `src/ui/sidebar`, `src/ui/passport`, `src/ui/components/widgets.rs` and
`src/browser/swipe.rs`, and springs in the downloads progress track.

## Rendering instrumentation

- Cargo features: `frame-profile` (with `procwatch`), `alloc-sites`, `tooling` (headless runs, snapshots, virtual
  desktop), `keys-overlay`, `test-gpu-counters` and `test-gpu-noop`.
- Environment variables: `RUNE_PERF`, `RUNE_PERF_SLOW_MS`, `RUNE_FRAME_LOG`, `RUNE_LOOP_CHECK`, `RUNE_CPU_FIRST` and
  `RUNE_TEXT_SCALE`. They keep the old names on purpose; renaming them touches tooling and docs.
- `frame/` (`live_log`, `present_time`, `host_step`) records frame timing, and `marks` records startup marks.
- Not imported: `rune-perf`, `rune-knobs` and the research notes, which held the benchmark harness.

## Overcomplicated APIs

- `elaris-ui/src/lib.rs` re-exports the foundation crates, so Elaris sees one flat namespace. That is convenient but
  hides layering and makes it easy to add browser logic to `elaris-ui`.
- The `El` builder is spread over `el.rs` and its submodules, about 530 public functions in total.
- The default feature list couples unrelated capabilities (video, audio, spellcheck, X11, D-Bus).
- The window layer has separate `app`, `window`, `host`, `event_loop` and per-OS handover paths; adding a window type
  means touching several of them.

## Browser-specific abstraction opportunities

| Candidate | Why | Current state |
| --- | --- | --- |
| Tab strip and reorder | Drag, reorder and favourite morphing are hand-built in `src/ui/sidebar` | Uses matched geometry; the choreography could move into a reusable primitive |
| Animated sidebar container | Resize, collapse and overlay share springs and clipping | Implemented in `src/ui/sidebar` |
| Split panes | Resizable dividers with interruptible layout animation | `src/ui/viewport` |
| Shared-element transitions | Tab to peek, tab to split, favourite to tab | `elaris-ui-motion` matched geometry exists; no browser wrappers |
| Drag and drop | Tab and link drags across windows | The framework has `app_drag` and platform drop handling, which Elaris's `src/` does not use; cross-window transfer is Elaris-side |
| Webview surface compositing | Ladybird pages are native surfaces under UI | `elaris-ui-media` native surfaces, macOS layer hosting, Wayland subsurfaces |
| Overlay and panel system | Popovers, menus, permission prompts | `overlay` with native `NSPopover` on macOS; Linux has its own path |
| Window chrome | Traffic lights, borderless drag, minimise | `window/chrome`, `platform/macos/traffic_lights.rs` |

These belong behind Elaris UI's boundary as primitives. Tab, history and permission state stays in the browser, as the ADR
says.

## Suggested order

1. Align the duplicate dependency versions and verify the two unused-dependency candidates.
2. Add the overlay and window-lifecycle leak test above.
3. Measure idle wake latency and sidebar and tab-drag frame times with `RUNE_PERF` before changing anything.
4. Move the empty shader-only directories into `elaris-ui`.
5. Only then consider splitting `elaris-ui` along its platform and runtime seams.
