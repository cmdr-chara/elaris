# Accessibility

Accessibility in Elaris is a property of the UI framework and the shared components, not a pass
over individual screens. This page describes how the chrome and web content reach assistive
technology (AT), what has been verified and how, what is known to be missing, and how to keep new
work accessible. It is not a compliance statement: automated tests catch regressions in semantics
and keyboard behaviour, and say nothing about how a screen reader actually sounds. See
[Verification status](#verification-status).

## Architecture

Two trees reach the operating system as one.

```
 Browser chrome                                    Web content
 ──────────────                                    ───────────
 El tree (elaris-ui)                               Ladybird WebContent process
   role, label, state, actions                       DOM + ARIA → accessibility tree
        │                                                 │
 a11y/ (crates/elaris-ui/src/a11y)                 bridge/src/bridge.cpp
   lazy, incremental AccessKit TreeUpdates           AccessibilityTreeManager → JSON events
        │                                                 │
        │                                           src/ladybird/  AccessibilityEvent
        │                                                 │
        │                                           src/page_accessibility.rs
        │                                             per-tab tree, whole + delta → TreeUpdate
        │                                                 │
        │            El::accessibility_graft(tree)  ◄─────┘   (src/ui/viewport/page.rs)
        ▼
 AccessKit window tree ── vendored, patched adapters ──► NSAccessibility (macOS)
                                                        AT-SPI (Linux, accesskit_unix)
                                                        UI Automation (Windows)
```

- **Chrome.** `elaris-ui` builds the AccessKit tree from the same `El` tree it draws. Nothing is built
  until an AT client asks, and later frames send only the nodes that changed
  (`crates/elaris-ui/src/a11y/`, `crates/elaris-ui/README.md`). Platform adapters are the vendored,
  patched `accesskit_macos`, `accesskit_unix` and `accesskit_windows` (see `vendor/*.patch`).
- **Web content.** Ladybird builds the page's accessibility tree in WebContent. The bridge forwards
  whole trees and numbered deltas as JSON; `src/page_accessibility.rs` keeps one tree per tab and turns
  them into AccessKit updates. Rune grafts that tree under the page's `Web page` element, so
  a screen reader sees one continuous tree: toolbar, sidebar, then the page's own landmarks
  and headings. Page trees are requested only while an AT client is reading the window
  (`Browser::set_accessibility`), and sleeping and internal tabs have none.
- **AT actions on page nodes** arrive in `Browser::accessibility_action` and become engine commands:
  press, focus, scroll into view and a text selection within one node. Nothing else is forwarded.
- **Moving between the two.** Tab walks the chrome's controls in tree order, then the page. Once
  the page has focus, Tab belongs to the page, so **F6 / Shift+F6** cycle focus between the
  tabs, the toolbar and the page from anywhere, including from inside a page or a text field
  (`src/ui/focus_regions.rs`, installed as the window's key-capture hook). Cmd/Ctrl+L still goes to
  the address bar. Escape from the omnibox returns focus to the page, as in other browsers.

What belongs where when something is wrong:

| Symptom | Likely owner |
| --- | --- |
| A chrome control has no name, wrong role or wrong state | Elaris (`src/ui`) or the shared kit |
| A kit component is wrong in every app | `elaris-ui-kit`, fix there |
| Roles or states don't reach the OS, or reach it wrongly | `elaris-ui` `a11y/` or the vendored AccessKit adapter |
| A page node is missing a property the engine has | Elaris: the bridge or `page_accessibility.rs` |
| The engine's tree is wrong for a page | Ladybird (report upstream; do not patch the vendored tree) |

Ladybird's own `vendor/ladybird/ACCESSIBILITY.md` and `Documentation/ScreenReaderSupport.md`
describe Ladybird's **Qt** browser: its Qt AT-SPI bridge, Orca script and macOS element swizzles.
Elaris uses none of that. Only the WebContent-side tree and its IPC format are shared, so those documents'
claims about VoiceOver, Orca and their limits are not claims about Elaris.

## Verified behaviour

Each row names the test that holds it. "Headless" means the real view is built and the real
accessibility tree is read back with `Runtime::accessibility_json`; it does not involve an AT.

| Capability | How it is held |
| --- | --- |
| Every interactive control in the window, omnibox, find bar, every settings category and the new tab, history and bookmarks pages has a non-empty accessible name; dialogs are named | Headless sweep, `src/app/tests/accessibility.rs` |
| Tabs are `tab`s in a named `tablist`, the active one is `selected`, with position in set; Back and Forward stay buttons (dimmed) when unavailable | Headless |
| The sidebar is a `navigation` landmark and the header a `toolbar` | Headless |
| Tab reaches the address launcher, new tab, the tab list, Downloads, Bookmarks, Settings, the page and the toolbar; the tab list is one stop and its per-row close buttons are not stops | Headless (full keyboard access on, as Linux and Windows always are) |
| Tab and F6 visit the browser controls, then the tabs, then the page (the header is first in the tree and `paint_order` keeps it on top); F6 skips a hidden sidebar | Headless |
| The active tab is marked by a heavier title as well as fill and colour | Not separately tested; seen in the code only |
| A web page's headings, landmarks, links, form fields (password fields as secure fields), checkboxes, sliders, tables (size, row and column indices, spans, captions), lists and tabs (position in set), document language, access keys and multiselectable lists reach AccessKit from the real engine; whitespace-only text is dropped | `cargo run --features ladybird-bridge --example ladybird_accessibility -- <resources> <profile> bridge/tests/accessibility.html --check` (exits non-zero on failure; needs the Ladybird build) |
| Page actions act on the real engine: press (the page's script runs and its live status changes), focus, and setting a range input's value; increment and decrement become a set | Same example, `--check`; the step arithmetic is unit tested |
| The running Elaris app's chrome and a loaded page are readable through the macOS accessibility API (System Events): toolbar, sidebar landmark, tab group with a `tab`, page headings, secure text field, table rows and cells, tab groups, and an `AXPress` on a page button runs the page's handler and its live text appears in the tree | Run by hand once (see below); not automated |
| Return activates a focused control; Space already did | Set in `ui::view`; not separately tested |
| Escape from the omnibox returns focus to the page | Headless |
| A started download is announced politely whether or not the sidebar is visible | Headless |
| Text, muted text, icons and the focus ring meet WCAG AA against every chrome surface in light and dark for every accent | `ui::theme` tests |
| With the system's Increase Contrast / high contrast on, copy meets 7:1, the focus ring and control borders 4.5:1, hairlines 3:1 | `ui::theme` tests, and the view following the preference |
| Reduced motion (system setting or the in-app one) turns off animation in the surfaces that have a test for it: the tab switcher, split tabs, tab preview, folder panel and update button | Existing per-surface tests. Other surfaces use the same helpers but are not individually tested. |
| Kit components expose role, name, value, state and actions, with golden trees | `cargo test -p elaris-ui-kit --features markdown --test a11y` |
| Rune's tree reaches AppKit: roles, names, ids, `accessibilityPerformPress` and value changes | macOS harness, below |

### Verification status

| Platform | AT | Status |
| --- | --- | --- |
| macOS | AppKit accessibility API (`accessibilityChildren`, `accessibilityPerformPress`) on a Rune test window | **Run:** `RUNE_GUI_TESTS=1 cargo test --locked -p elaris-ui --test macos_harness -- accessibility_macos`. It passes, and now exits non-zero when a check fails. It does not exercise Elaris's chrome or a web page. |
| macOS | AppKit accessibility API against the **real Elaris app** loading `bridge/tests/accessibility.html` | **Run by hand**, not automated: launch `target/debug/elaris file://…/accessibility.html` built with `--features ladybird-bridge` (set `ELARIS_DATA_DIR` and `ELARIS_LADYBIRD_PROFILE_DIR` to scratch folders to keep your profile out of it), then walk `window 1` with System Events. The tree and an `AXPress` on the page's "More" button behaved as listed above. `AXExpanded` is not exposed for a button. |
| macOS | **VoiceOver** with the Elaris chrome or web content | **Not verified.** Nobody listened to it. The API checks above show what VoiceOver is given, not what it says. |
| Linux | **Orca** / AT-SPI | **Not verified.** The Linux suite (`./elaris linux-test`) needs the engine build and a running container; neither was available. |
| Windows | Narrator, NVDA, UI Automation | **Not verified.** `crates/elaris-ui/tests/gui_harness/accessibility_windows.rs` exists for the Rune bridge and was not run. |
| Any | Page accessibility through a real Ladybird build | **Run on macOS** with the example above (build with `./elaris build`, or set `ELARIS_LADYBIRD_LIB_DIR=build/cpp-ladybird/lib` and `DYLD_LIBRARY_PATH` as `bridge/README.md` shows). The find counter's live-region test runs with `--features ladybird-bridge`. |

Before calling any behaviour here "works with VoiceOver" or "works with Orca", run it with that
screen reader: walk the sidebar, the omnibox suggestions, a menu, a settings page and a page
with headings, a form and a table.

## Known limitations

Ordered roughly by impact on a screen-reader user. "Elaris" means fixable in this repository.

**Web content**

1. **A page's text fields are not followable by caret.** The bridge sends caret and selection,
   but `page_accessibility.rs` builds no text runs and no AccessKit text selection, so a screen
   reader cannot be expected to track editing in a page's text field (it reads the value). The
   engine also holds per-character geometry and text style that the bridge does not send.
   Header ids, the table caption id and summary are not forwarded either (the caption is mapped
   from its role). *Owner: Elaris; needs synthetic text-run nodes and a mapping back to field
   offsets.*
2. **Page AT actions are limited** to press, focus, scroll into view, a single-node text
   selection and setting a range input's value (which sliders offer as set, increment and
   decrement). Expand, collapse, scroll and context menu requests return unhandled; ARIA sliders
   that are not `<input type=range>` are ignored by the engine. *Upstream: `perform_accessibility_action`
   handles only those.*
   **Position in set, size of set and relationships** (`aria-controls`, `labelledby`,
   `describedby`, `owns`) are not in Ladybird's `AccessibilityNodeData`. Elaris derives position
   from siblings of the same role; relationships are *upstream, not available*.
3. **Role mapping is coarse.** `separator` becomes a splitter whether or
   not it is focusable; unknown roles become generic containers. *Elaris, `page_accessibility.rs`.*
4. **The engine's accessibility tree quality** (missing names, unexposed ARIA, no Windows support
   upstream) is Ladybird's. Compare against `vendor/ladybird/ACCESSIBILITY.md`, remembering its
   Qt-specific parts do not apply. *Upstream.*
5. **Caret browsing is not implemented by the engine** (upstream's own list says so). Whether the
   Menu key or Shift+F10 opens a page context menu in Elaris has not been checked. *Upstream, and
   unchecked.*

**Chrome**

6. **Text scaling is not applied.** Rune exposes the system text size (`Cx::system_text_scale`:
   Windows, GNOME and iOS; macOS has none) and leaves applying it to the app. Elaris's chrome
   uses fixed row and control heights, so scaling type alone would clip, and a uniform
   `Cx::zoom` may disturb how page coordinates map to the engine. It needs a design and checking
   on Linux and Windows. *Elaris.*
7. **The focus ring is not thicker under increased contrast.** Its colour is stronger, but its
   width is a constant used where each control is built. *Elaris.*
8. **Tab order puts the toolbar after the page**, because the header is later in the tree than
   the viewport. F6 reaches it directly. Fixing the order means explicit tab indices or
   restructuring. *Elaris.*
9. **Not every overlay has a focus-handoff test.** Omnibox dismissal is covered here, and the kit's
   menus, select listboxes and toasts are covered in `crates/elaris-ui-kit/tests/a11y/overlays.rs`.
   The browser's own permission, passkey, page-dialog and tab-switcher surfaces are not tested
   for modal containment or focus return. *Elaris.*
10. **Elements not exercised by the sweep**: the sweep draws one window with a few tabs. It does not
    cover split view, folders, downloads shelf contents, or any menu
    or popover while open. Add scenes as these are touched. *Elaris.*
11. **The active tab is still drawn by fill and shadow alone.** Screen readers now hear it as
    selected, but a sighted user who cannot tell the fills apart has no other cue, which falls
    short of WCAG 1.4.1. A shape cue (an edge or marker) is needed. *Elaris.*

**Framework**

12. The macOS harness cannot fail its process. Treat its printed output as the result. *Rune.*

## Writing accessible UI

Defaults carry most of this: a `button`, `Switch`, `Dialog` or `TextInput` from the kit is already
named, focusable and announced correctly. Reach for the raw `El` APIs only when you have to.

1. **Name every control.** Visible text names a button or row. An icon-only control needs
   `.label("…")` (the shared `icon_button` takes it as an argument). Debug builds warn about
   nameless focusable controls. Hide pure decoration with `.a11y_hidden()`.
2. **Use the right role and state.** `.role("tab")` with `.checked(active)` for a tab, `"tablist"` on its
   container, `"toolbar"`, `"navigation"` and so on for landmarks. A disabled control keeps its
   role: `.disabled(true)` after `.role("button")`, because a disabled element with no press handler
   otherwise falls back to a plain group. Don't encode state in colour alone; give it a
   state, a label or a shape too.
3. **Make it reachable.** Use `controls::keyboard_reachable` (already applied by `icon_button*` and
   `row_button_titled`) so a control is a Tab stop without taking focus from the page on click. A
   set of related items, such as tabs, should be one stop with arrow keys:
   `.focus_group()` on the container and `.focus_selected(active)` on the items. Keep
   repeated secondary controls (per-row close buttons) out of the Tab order with `.focusable(false)`
   and give them a keyboard route elsewhere (a shortcut or the row's menu).
4. **Keep the keyboard contract.** Never swallow keys a focused field or the page needs. Window-level keys
   go through `on_key_capture` only when they must work from anywhere (F6 is the only one), and
   they must return `false` for everything else.
5. **Announce changes without moving focus.** `tx.announce(text, LiveRegion::Polite)` for results and
   confirmations; `Assertive` only for errors that block work. A changing label can be a live
   region (`.live_region(LiveRegion::Polite)`). Don't announce every tick of a progress value; announce
   start and finish.
6. **Hand focus back.** A popover or menu returns focus to its trigger (`.focus_return(trigger)`, or
   `Tx::focus` in the closing handler). A modal contains Tab while open and its background leaves the
   accessibility tree. The omnibox and find bar hand focus to the page on dismissal.
7. **Take colours from the theme.** Every colour is a `Theme` token with a tested contrast ratio,
   and increased contrast is applied once, in `Theme::with_increased_contrast`. A new token that carries text
   or a boundary needs a pair added to the contrast tests in `src/ui/theme.rs`.
8. **Respect motion.** Gate animation on `cx.is_reduced_motion()` (via the helpers in `ui::theme`,
   such as `spatial_motion`) and use `Transition::none()` when reduced.

### Testing a surface

Add a scene to `src/app/tests/accessibility.rs`: build the state, open the surface, call
`scene(state, size)`, then `assert_named("label", &runtime)` for the sweep, and read
`runtime.accessibility_json()` for structure (`key_of`, `nodes`, `has_state`). For keyboard
behaviour send `runtime.key(...)` and read `focused_key(&runtime)`; call
`runtime.set_full_keyboard_access(true)` first (headless runs default to macOS's setting with
Keyboard Navigation off), and `runtime.set_on_key_capture(...)` for window-wide keys. Inspect any
window by hand with `--tree` (`crates/elaris-ui/README.md`). Kit components are tested
in `crates/elaris-ui-kit/tests/a11y/` with golden trees (`RUNE_BLESS=1` to accept a reviewed change).

```sh
cargo test --locked --bin elaris app::tests::accessibility
cargo test --locked -p elaris-ui-kit --features markdown --test a11y
RUNE_GUI_TESTS=1 cargo test --locked -p elaris-ui --test macos_harness -- accessibility_macos
```

Automated checks guard regressions. They do not replace listening to the result with VoiceOver or Orca,
which is part of finishing any change that adds a new kind of control or surface.
