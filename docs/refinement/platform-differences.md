# Platform differences and verification status

What differs between the macOS and Linux interfaces today, and what has and has not been checked. Updated alongside the cross-platform refinement pass.

## Shared on purpose

| Area | How it is shared |
| --- | --- |
| Design tokens and components | One theme (`src/ui/theme.rs`) and the Elaris UI kit draw every surface on both platforms. |
| Contrast and focus | `chrome_contrast_in_both_appearances` and the kit palette tests assert contrast ratios for text, icons, borders and the focus ring in light and dark. |
| Linux quit confirmation | Its view lives in `ui/quit_dialog.rs` and compiles everywhere, so macOS type-checks and can capture it (`quit` fixture). Only Linux sets the flag. |
| Wayland page backdrop | `platform::note_page_backdrop` hides the Linux-only call from the views. |
| Native glass hosting | `theme::native_glass_panel` is the only place that decides whether a panel is hosted in a system material. Callers pass the same arguments on every platform. |

## Differences kept on purpose

| Area | macOS | Linux |
| --- | --- | --- |
| Layout selection | `elaris_ui = "macos"` | `elaris_ui = "linux"`; `--features linux-ui` previews it on macOS |
| Window controls | Native traffic lights, sized by the running system (`TrafficLights`) | Drawn in the toolbar; minimise appears only when the window manager reports it (`can_minimize`) |
| Glass and blur | System material through hosted native surfaces | Opaque surfaces; `theme::glass` is false whatever the setting says |
| Shortcut labels | Glyphs (⌘ ⇧ ⌥), no separator | Words (Ctrl, Shift, Alt) joined with `+`; chosen from `target_os` in `elaris-commands` |
| Platform code | `src/platform/macos` | `src/platform/linux` (X11 helpers) and `engine::wayland` |

## Still scattered

| Where | What | Blocker |
| --- | --- | --- |
| `src/ui/viewport`, `src/shortcuts.rs` | macOS-only page edit and redo routing | Already narrow; left as is |
| `src/engine/gpu.rs`, `runtime.rs` | Heavy `cfg(target_os)` use | Rendering internals, out of scope |

## Verification

| Check | Status |
| --- | --- |
| macOS native layout screenshots, light and dark, 2× and 1.5×, wide, narrow and minimum size | Looked at for the tabs fixture at 2× and 1.5×; the other fixtures were not inspected on macOS |
| Linux layout rendered on macOS (`--features linux-ui`) | Toolbar, command palette, Peek, split and Settings inspected; no defects found |
| Linux titlebar, window decorations, menus and popover placement | **Not verified.** Offscreen fixtures do not draw them. |
| Wayland and X11 behaviour, fractional scaling and mixed DPI on a real display | **Not verified.** No Linux machine or running Docker daemon was available. |
| Linux compilation of the refactors | **Not verified.** Only the macOS target was installed. |
| Peek page content, engine-backed surfaces | Not covered; fixtures have no engine |

## Known visual limitations

- At the minimum size a split view clips each page and needs horizontal scrolling. A compact category chooser would remove that.
- The accessibility overhaul is separate. Screen-reader behaviour was not tested here.

## Reproducing

```sh
ELARIS_SETTINGS_SHOTS=$(mktemp -d) ELARIS_SETTINGS_SCALE=1.5 \
  cargo test --locked --bin elaris settings_screenshots -- --ignored
# Linux layout preview on macOS:
cargo test --locked --features linux-ui --bin elaris settings_screenshots -- --ignored
```
