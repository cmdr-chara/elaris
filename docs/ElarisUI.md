# Elaris UI

Elaris UI is the interface framework inside Elaris Browser. It lives in this repository under `crates/elaris-ui*`
and is built and maintained with the browser. It began as a copy of [Rune](https://github.com/anomalyco/rune) and
now evolves on its own around what a browser needs. The decision is recorded in
[ADR 0001](adr/0001-internalise-rune-as-elaris-ui.md).

Elaris UI is internal. It is not published, has no public API guarantees, and Elaris is its only consumer.
The proposed component-first application API is described in the [simpler API plan](elaris-ui-api-plan.md).

## Crates

| Crate | Role |
| --- | --- |
| `elaris-ui` | Windows, elements, layout, input, animation, platform integration |
| `elaris-ui-kit` | Ready-made components and theming |
| `elaris-ui-core`, `-text`, `-gpu`, `-image`, `-media`, `-motion`, `-staging`, `-taffy`, `-edit`, `-spell`, `-highlights`, `-mermaid` | Rendering, text, GPU, media and layout building blocks |
| `elaris-ui-theme-opencode` | A theme used by the kit's tests and examples only |
| `procwatch` | Process sampling helper |
| `vendor/` | Patched third-party crates (`winit`, `wgpu-hal`, `naga`, `parley_engine`, `sctk-adwaita`, `accesskit_*`, `tiny-skia-path`), each with a `.patch` that records the change and a `scripts/vendor-*.sh` that regenerates it |

Browser behaviour (tabs, history, sessions, permissions, downloads, navigation policy) stays in `src/` and
`crates/elaris-core`. The framework never depends on them. See the layering in the ADR.

## Provenance

The exact baseline is in [`third_party/rune/PROVENANCE.md`](../third_party/rune/PROVENANCE.md): upstream
`anomalyco/rune` at `308baad4b`, the Elaris fork at `807a51f34bbe` (tag `final-rune-sync`), imported on 2026-12-02. Rune is
MIT licensed; its licence and notices are in `third_party/rune/` and are reproduced in `THIRD_PARTY_NOTICES.md`.
Keep copyright notices when moving or renaming code.

The standalone fork <https://github.com/elarisbrowser/rune> is kept as a historical reference and is not used by any
build.

## Taking upstream changes

Elaris UI does not merge Rune. Watch <https://github.com/anomalyco/rune> for fixes worth having: security and memory
safety, rendering, performance, accessibility, platform compatibility, GPU resource management and stability.
Review each one on its own and skip architectural changes that conflict with Elaris.

```sh
./elaris adopt-rune --check <upstream-commit>   # does it apply? commits nothing
./elaris adopt-rune <upstream-commit> [...]     # port it, keeping the author
```

The command fetches the commit from <https://github.com/anomalyco/rune> (or `--repo <url-or-path>`), renames crate paths
and identifiers for Elaris UI (`crates/rune-*` to `crates/elaris-ui-*`, `rune_*` to `elaris_ui_*`, `rune::` to `elaris_ui::`),
drops files Elaris UI does not carry (`www/`, `site/`, `examples/`, `research/`), applies it with `git am -3`, and adds a
`Rune-Commit: <sha>` trailer. `git am` keeps the original author. It leaves `RUNE_*` variables and `rune_compositor` alone.
It needs a clean working tree and refuses merge commits.

Read the result before building. The history was squashed on import, so there is no common base: where Elaris has diverged,
or upstream split a file we edited, the patch stops mid-way. Resolve it, `git am --continue`, and add the trailer with
`git commit --amend --trailer 'Rune-Commit: <sha>'`. Then add the row the command prints to the table below.

| Date | Upstream commit | Summary | Elaris commit |
| --- | --- | --- | --- |
| 2026-12-06 | `ac29a92d7` | perf(gpu): smaller default shared allocation blocks (memory-policy portion only) | `d8a63626d` |
| 2026-12-09 | `0404f1802` | perf(gpu): cap default GPU suballocation blocks at 8 MiB | `d8a63626d` |
| 2026-12-02 | `bbfb54def` | fix(clipboard): copy and paste on Wayland compositors without data-control (GNOME) (#3276) | `ff47ed264` |
| 2026-12-02 | `888cd328d` | fix(rune-edit): rebase display transforms on undo and redo (#3277) (#3292) | `1a41e934a` |
| 2026-12-07 | `864529032` | perf(text): shrink idle outline backing (outline-store portion only) | `a331566d7` |
| 2026-12-09 | `ed4177405` | perf(text): purge stale-scale glyph and icon masks (adapted to Elaris atlas) | `951a20b6f` |
| 2026-12-02 | `f7ed7728a` | fix(rune-dev): exclude submodule gitlinks and directories during source collection (#3291) | `00b6eac6a` |
| 2026-12-02 | `c14bb8807` | fix(paint): include parent dissolve state in PaintKeep own_key (#3299) | `9462f7bf8` |
| 2026-12-02 | `4e7faa49d` | fix(runtime): clear live_only check when follow-up poll commits (#3293) | `e3f41b8dc` |
| 2026-12-02 | `d7ca6c5eb` | fix(render): serialize tests touching global prewarm slot (#3305) | `9349b290d` |
| 2026-12-02 | `a7a6f3552` | test(media): fix underrun recovery drain race in audio output test (#3286) | `ec0500473` |
| 2026-12-09 | `d5adc4062` | perf(ui): release idle tree scratch and skip release-only diagnostic allocation (partial port) | `e5d9bc44f` |
| 2026-12-02 | `49e88231a` | fix(wgpu-hal): recreate Vulkan command pool on shrink so NVIDIA releases peak host memory (#3306) | `a1589aff3` |
| 2026-12-02 | `f80b6982d` | fix(runtime): stop rebuilding view on built-in keyboard scrolling (#3312) | `872fb9cf5` |
| 2026-12-09 | `8685adc03` | perf(input): skip idle native IME redraws (#4917) | `ddaaa86b5` |
| 2026-12-02 | `c2cf59210` | fix(focus): drop focus handoff when modal returns focus to nothing (#3311) | `0cbcd8322` |
| 2026-12-02 | `0f36ed7d3` | fix(x11): map InputOnly XDND source window before pointer/keyboard grabs (#3310) | `b36d8bea4` |
| 2026-12-06 | `ac29a92d7` | perf(render): cap spare layer targets (layer-pool portion only) | `33a3d35fb` |
| 2026-12-09 | `0d1b9c82b` | perf(metal): avoid startup upload blits and trim idle spares (bounded wait adaptation) | `daa638457` |
| 2026-12-02 | `a48b98368` | fix(wayland): cache compiled XKB keymap per UI thread for layer-shell overlays (#3296) (#3309) | `e5ff22d75` |
| 2026-12-09 | `d7c657931` | fix(render): preserve pending glyph atlas uploads | `5f1ceca55` |
| 2026-12-09 | `8450acd8f` | fix(render): retry transient embedded surface timeouts | `879f9a73d` |
| 2026-12-09 | `d4084979a` | fix(render): redraw overlapping software backdrop blurs correctly | `e62feb2e5` |
| 2026-12-09 | `455564b61` | fix(linux): recognise unavailable desktop portal replies | `f0d560a98` |
| 2026-12-09 | `734cb608f` | fix(render): keep slow GPU warm-ups available after completion | `f457dae84` |
| 2026-12-16 | `5accbbc23` | perf(images): pack idle atlas shelves in 64-row units (idle sizing only) | `f1f72f5a6` |
| 2026-12-12 | `dbf5f7a08` | fix(edit): keep IME preedit cursors on UTF-8 boundaries (ime preedit cursor normalization only) | `2c92fe604` |
| 2026-12-12 | `29b16bfc5` | perf(ui): avoid allocating tooltip targets on pointer probes (borrowed tooltip target probes only) | `a4094a15e` |
| 2026-12-11 | `bf4d06412` | fix(ui): snap layout when interface zoom changes | `849d65644` |
| 2026-12-16 | `7f2ff73b6` | perf(text): avoid per-cubic allocations when smoothing macOS glyphs | `0be04adf1` |

## Working on it

- Change the framework in its own commit, with tests, and keep it free of browser concepts.
- **Refresh-rate independence is permanent.** Each window follows the presentation cadence of its associated display where the platform exposes it. Do not add an application-wide 60 Hz cap or infer a refresh rate when timing is unavailable. Animation progress uses monotonic elapsed time, and settled windows remain idle until invalidated.
- `vendor/*.patch` files are the source of truth for patched crates. Regenerate with the matching script rather than
  editing `vendor/<crate>` by hand.
- Formatting, lints and the `unwrap`/`expect` ratchet follow the quality policy below.
- `./elaris hot` runs the hot-reload launcher from `scripts/rune-dev` and `tools/rune-dev-guard`.
- To recover the last standalone revision: `git clone https://github.com/elarisbrowser/rune && git checkout final-rune-sync`.

## Dependency decisions

| Crate | Locked | Decision |
| --- | --- | --- |
| `naga` | 30.0.2 with `vendor/naga.patch` | The patch fixes `Statement::Emit` ranges when constant folding (gfx-rs/wgpu#7793) and 30.0.2 does not include it: it only widens one `cfg` in `front/mod.rs`. `vendor/naga` was 30.0.1, so cargo ignored it (`patch not used`) and `naga_override_tests` failed. It is rebased onto 30.0.2 with `scripts/vendor-naga.sh 30.0.2`. Delete the patch only when a naga release contains the fix. |
| `taffy` | 0.15.1 (`>= 0.15.1` required) | 0.15.1 clamps an auto-width flex row to fit-content as `elaris-ui-taffy`'s `LayoutStore` does, so the upstream baseline now measures as often. Layout parity is unchanged; the differential test expects equal counts. |
| `wgpu-hal` | 30.0.1 patched, `wgpu` 30.0.2 | Unchanged; builds and passes with `wgpu`/`wgpu-core` 30.0.2. |

## Quality policy

Elaris UI is first-party code. It keeps Rune's lint strictness where the code already meets it, and ratchets the rest.

- **Formatting.** `cargo fmt --check` covers every framework crate (`max_width = 120`, `use_small_heuristics = "Max"` in each
  `rustfmt.toml`). The one-off formatting commit is listed in `.git-blame-ignore-revs`
  (`git config blame.ignoreRevsFile .git-blame-ignore-revs`). Exception: `elaris-ui` stays unformatted
  (`disable_all_formatting`) because rustfmt cannot resolve the Windows-only `#[path]` test includes under
  `src/platform/win32/drop_target`. Restructure those includes, then enable formatting.
  `vendor/` is never formatted: it mirrors upstream plus its `.patch`.
- **Clippy config.** Rune's `clippy.toml` (no `dbg`/panic/unwrap in tests; `std::env::var`, `SystemTime::now` and
  `Instant::now` disallowed in favour of `elaris_ui_core::env`/`time`) is copied into each framework crate, because clippy reads
  the file beside a crate's manifest and Elaris's own crates must not be affected. `tools/check_ui_source.py` fails when a copy
  differs from `crates/elaris-ui/clippy.toml`. `disallowed_methods`, `dbg_macro`, `await_holding_*` and
  `undocumented_unsafe_blocks` are denied.
- **`unwrap`/`expect`/`todo`.** The crates still `allow` `unwrap_used` (373 hits in non-test code), `expect_used` (162) and
  `todo` (0). They are temporary allowances. `tools/check_ui_lints.py` counts them per crate and fails CI when a count rises above
  `tools/ui_lint_baseline.json`; lower the baseline with `--update` after removing some. Tests may use them.
- **`type_complexity`** is allowed in `elaris-ui` only; its signatures are inherited.
- **`needless_range_loop`** is allowed in `elaris-ui` (temporary; Rust 1.100's clippy flags its indexed loops). **`default_constructed_unit_structs`**
  is allowed in `elaris-ui-media` because `backend::Native` is a unit struct only on some platforms. A few `needless_bool` cases are allowed
  per function where other platforms add guards.
- **`unsafe`.** `unsafe_code` is denied by default; FFI and SIMD modules opt in locally and every block needs a `SAFETY` comment
  (`undocumented_unsafe_blocks = deny`). On macOS that holds. The Linux- and Windows-only blocks are not compiled in macOS
  checks, so their comments are only verified when CI builds those targets. Counts of `unsafe` blocks today: `elaris-ui` 1,565,
  `elaris-ui-media` 328, `elaris-ui-gpu` 104, `elaris-ui-text` 52, `elaris-ui-image` 38, `elaris-ui-spell` 16, `elaris-ui-core` 12,
  others 1-2 or none. Invariants have not been audited line by line.

## Architecture review

[`elaris-ui-review.md`](elaris-ui-review.md) records the migration-time review: dependencies, duplicated code, resource-lifetime and
performance leads, existing motion and instrumentation, and candidate browser-specific primitives. It lists findings only.

[Phase 3 architecture](ui-architecture-phase-3.md) describes the implemented API and ownership changes and the motion follow-ups.
