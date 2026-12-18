# Native UI design and verification

`src/ui/theme.rs` owns chrome surfaces, foregrounds and interaction colours. Window, page and
floating surfaces provide stable backgrounds for text. Hover and press use restrained alpha
overlays. Dragged tabs and keyboard selection use dedicated fills. Keep focus, selection and
control boundaries distinct from decorative dividers and shadows.

Build Elaris UI Kit palettes through `Theme::kit`, using the Settings group or floating panel as the
seed surface. Elaris UI Kit derives elevations and control geometry. Elaris supplies foregrounds for
menu labels, shortcuts and icons, plus the focus and interaction colours.

Use the shared native page title for full pages and Elaris UI's body and label styles for common copy.
Reuse Elaris UI spacing and radius tokens and Elaris's existing field, row and icon button dimensions.
Keep pointer-tracked geometry direct, spring surrounding layout, and respect system reduced
motion when revealing overlays or toolbars. The two theme tests use the [WCAG 2.2 contrast
criteria](https://www.w3.org/TR/WCAG22/#contrast-minimum) as a baseline. They model linear
source-over on stable backgrounds and include the surfaces Elaris UI Kit derives.

## Chrome hierarchy

- Use `components::surface::current_tab` on the active tab, or `split_tab` on the **outer**
  group. Keep inner panes flat and inactive favourites on the same well as the address field.
- Use `components::surface::popover` for floating utility panels. The caller still owns focus,
  anchoring, material choice and the opaque fallback.
- Use `controls::result_row` for a keyboard-selectable result and `theme::row_type` for its
  title. Command categories appear on the highlighted row and stay in every accessible name.
  The omnibox reveals the panel as one unit; filtering should not stagger the hit targets.
- Use `internal::layout::header` for a native page or a Settings category. The title and
  optional description wrap beside one accent tile.

## Tab layout

Tabs live in the sidebar. Settings → Tabs & sidebar → Browser layout chooses where the address bar
sits. Older `config.toml` files may still hold `[appearance].tab_layout`, `compact_tabs` and the
other keys of the removed horizontal tab strip; they are ignored.

In the sidebar, Settings → Tabs & sidebar → New Tab button places New Tab above the tabs (the
default) or below them. The preference is stored as `[appearance].new_tab_position` in `config.toml`
as `"top"` or `"bottom"`. It sits at the start or end of the scrollable tab list, below any
favourites. With New Tab at the top, a tab opened from the omnibox lands directly below the button and
the tabs under it move down.

Dragging the sidebar's edge and hiding or showing the sidebar are saved as
`[appearance].sidebar_width` and `[appearance].sidebar_collapsed` in `config.toml`. New windows and
the next launch open the sidebar that way; windows already open keep their own.

## Tab folders

A folder row in the pinned or regular tabs shows its icon and name, with no chevron and no tab
count. The default folder icon opens and closes with the folder. Each level indents its rows by
`FOLDER_INDENT` (24 pt), narrowed so the deepest visible level takes at most `FOLDER_INDENT_SHARE`
(30%) of the sidebar's width. Clicking the row, or Enter on it, only opens or closes it, empty or
not. Closing a folder hides everything inside it, the active tab included. A tab selected while
its folder is closed, such as by keyboard tab switching, shows alone, or with its whole split,
under the folder rows above it, until another tab is selected or the folder opens or closes.
Keyboard tab switching still reaches every tab.

The tab menu offers New Folder with Tab, which opens an inline name field, Move to Folder, and
Remove from Folder, which moves up one level. The sidebar's empty space offers New Folder and,
outside private windows, New Pinned Folder. The folder row's menu offers, in groups: New Tab in
Folder (regular folders) and New Subfolder (off at the fifth level); Rename, Customize, Duplicate,
Move to and Sort Tabs (by Site or Title); Copy Links (plain or as Markdown, folders with an
address); Unload Tabs; then Ungroup Folder, which keeps every tab and subfolder in place one level
up, and Delete Folder, which shows how many tabs it will close. An empty folder goes at once.
One with tabs first asks in a dialog naming the folder and how many tabs and subfolders it holds,
with a Don't ask again box. Settings > Tabs > Ask before deleting a folder with tabs turns the
dialog back on. Delete then closes the folder, its subfolders and its tabs, and shows a toast
whose Undo brings the whole folder back in its place. Reopen Closed Tab (Cmd/Ctrl+Shift+T)
also restores a folder, Close Other Tabs or Clear Tabs as one action in its original Space.
Reopening a split pane puts it back next to its existing partners unless they moved or the
layout changed. This history stays in the window and never goes into a saved session. Both Move to
menus list the section's folders as an indented tree, each with its own icon and colour, under Top
Level for a nested folder. Where it is now shows ticked and can't be picked, and a folder is never
offered itself or anything inside it. Past ten folders a search field filters the list, and each
match shows its parent path. Sorting orders the folder's
own tabs; a split moves as one, and subfolders keep their slots. Duplicate Folder adds a copy
just below with the same name, subfolders and tabs; the copied tabs load only once shown. Copying
links puts every address in the folder and its subfolders on the clipboard in sidebar order, one
per line or as a Markdown list named by tab titles, and shows a toast. Enter saves a
name, Escape cancels, and leaving the field saves.

The Menu key or Shift+F10 on a focused folder row opens its menu with focus on the first item, so
the keyboard reaches every action, Customize Folder included. Customize Folder opens a picker beside
the sidebar, on the page side, level with the folder's header, so it never covers the folder it
restyles. A small arrow on its edge points at the header, even when the picker shifts up near the
bottom of the window. It has an icon grid of the default folder plus
eleven icons, a row of a default and eight colours, and Use Default Folder, which resets both. A
choice applies at once and the picker stays open. Icon and colour are set apart, and the colour
tints only the icon, never the row, so the hover wash is unchanged and the default folder icon
still animates when it opens and closes. Each colour has a light and a dark value that keeps 3:1
contrast on the sidebar, its hover wash and the picker. The picker opens with focus on the current
icon. Arrows move between choices and pick as they go, Tab moves to the colours and the reset, and
Escape or a press outside closes it and returns focus to the folder row. It closes if the folder
goes away. While it is open, a floating sidebar stays out.

Resting the pointer on a closed folder with tabs, for the tab preview's hover delay, opens a
floating panel beside it without taking focus. It holds a "Search <folder>" field and every tab in
the folder and its subfolders, most recent first, with sleeping tabs dimmed. Typing filters by
title or URL. The pointer can cross from the row into the panel; leaving both closes it. Up and Down move the selection, Enter or a
click shows the tab and leaves the folder closed, and Escape closes the panel and returns focus.
The panel fits inside the window and scrolls past seven rows. It closes when a drag, menu or other
overlay starts, when the folder row moves, opens, empties or goes away, and it never wakes a tab.

Dragging a tab or a folder row onto the middle of a folder row adds it to that folder: at the top
when the folder shows rows inside, at its end when it shows none. A gap lands in the deepest folder holding the rows on both sides, where an open folder row
counts as inside its folder: the gap under an open folder row leads in, the gap under a folder's
last row leads out. A dragged folder that would pass the fifth level goes up until it fits. Tabs
hidden in a closed folder still count toward the drop index.

## Alignment lines

Gridline review, 21 November 2026:

| Area | Text line | Other lines |
|---|---:|---|
| Vertical sidebar | The shared `SIDEBAR_PADDING` inset | Search and tab icons share a centred icon column; section labels follow the icon column plus one gap. |
| Vertical sidebar, icons | Leading icons centre on the rows' icon column (rows' edge plus `ROW_PADDING`, then half an icon); trailing icons centre on the matching column from the other edge | Icon buttons (header navigation, bottom controls) sit `ICON_BUTTON_INSET` in so their icons land on those columns; dividers run from the leading column to the trailing icon's edge. Checked 7 December 2026 against the runtime's element rects: every icon on its column. |
| Native page groups | The shared `PAGE_GROUP_PADDING` inset inside the group and section heading | Group controls end at the matching trailing inset. |
| Downloads popover | 12 pt inside the popover frame | The body content receives a 4 pt inset inside the popover's 8 pt content padding to match its title. |
| Window toolbar | Centred on the native titlebar controls | First and last controls use the frame's leading and trailing insets. |

The Downloads empty state was 4 pt left of the popover title. Its content container now supplies the
missing inset; active rows use the same container inset. The live macOS review covered the default
sidebar, Settings, and the empty Downloads popover. The Elaris UI UI is native, so the web-only gridline
probe cannot measure it; narrow-window layouts, populated downloads, history, menus, and other
overlays were not reached in this pass.

## Split view grid

Split View opens with two panes. Settings → Split View sets the maximum between two and four;
`[split_view].max_panes` in `config.toml` accepts values through 64. With three or more panes,
panes share the width of their row.

The focused pane shows a small handle at its top edge. It fades after two idle seconds so it
does not cover page controls, and comes back when the pointer moves. Click it for the pane menu
(move, add a pane, even out, remove, exit), or drag it to move the pane. Narrow panes drop the
title from the handle. Drop previews say what will happen: swap with a pane, dock beside it, or
replace it. A dragged tab adds a pane only from a pane's edge; the middle replaces that pane.
Escape cancels any drag. Drag the vertical divider to resize, or double-click it to even out.

Shortcuts (Command instead of Ctrl on macOS): `Ctrl+\` adds a pane, `Ctrl+Shift+\` adds one
below, `Ctrl+Alt+]` and `[` focus the next or previous pane, and `Ctrl+Shift+Alt+]` and `[` move
the focused pane within its row. Removing a pane or exiting Split View shows a toast with Undo.
Undo does nothing once those tabs have moved on, or when the split no longer fits the Maximum
panes setting.

## Repeatable graphical check

Set `ELARIS_DATA_DIR` to a new absolute temporary directory before launching a bridge-enabled
build. Put the download destination inside it and keep any explicit Ladybird profile override
inside it as well. Use the local `bridge/tests/smoke.html` fixture for Find and favicon checks.
Open Settings and an unknown `elaris://` page. Add a pinned tab and two Favourites, then reopen
the browser to verify their order. Capture each surface in both forced appearances.

| Surface | What to inspect | November 2026 review |
|---|---|---|
| Sidebar, tabs, Favourites and pinned tabs | Current and inactive labels, favicon, fallback icon, close, drag across sections, resize and collapse | Both themes on macOS Retina. Light cross-section drag and resize observed. |
| Omnibox | Empty and populated, text selection, current result, footer and focus return | Populated and selected text inspected in both themes. Creation and submission verified. |
| Find | Placeholder, disabled arrows, no matches, matches and selection | No-match and three-match light states, three-match dark state on the local page. |
| Quick Tab Switcher | Selected row, URL, wrapping, long list and modifier release | Both themes in Elaris UI screenshots at 800×560. Native Control+Tab commit observed. |
| Settings and menus | Descriptions, selection, picker, keyboard focus and disabled rows | Both themes, including tab context menus. Light picker and narrower Settings layout inspected. Linux ARM64 Settings also reviewed in offscreen Mesa renders in both themes. |
| Downloads | Empty, active, completed and failed rows | Empty popover in both themes. macOS C++ download smoke covers transfer behaviour. |
| Native pages | Settings and unknown route, expanded and collapsed sidebar | Both themes, with collapsed layout inspected in dark mode. |

For the switcher's fleeting preview, use a restored session and Elaris UI's CLI renderer. Replay the
following script with `--script FILE --at 0.6 --size 800x560 --scale 1 --theme light --snap light.png`. Repeat with
`--theme dark`. Use `--tree` when checking that selected rows remain visible. Compare the
screenshots visually because text rasterization varies by display and platform.

```json
[
  {"t": 0.1, "hold": "ctrl"},
  {"t": 0.15, "type": "key", "name": "Tab", "ctrl": true},
  {"t": 0.75, "hold": ""}
]
```

Still to verify visually are live OS appearance changes, system reduced motion, screen-reader
navigation, tooltips and loading indicators across both themes, active download rows, and Linux
native windows. Headless tests cover reduced-motion omnibox and switcher behaviour. History
queries and search selection are covered by tests. The final close/quit check left a valid
session with the closed test page absent and no temporary session files. Elaris UI reported a 12 ms
main-thread wait during that quit. The wait is limited to close and quit hooks.

Linux ARM64 passed formatting, locked metadata, check, Clippy and the default tests in Docker.
Bridge-enabled check and Clippy also passed. The cached Linux bridge predates the current download
ABI, so the feature-enabled tests need a fresh bridge build to link and run.

## Performance observations

The macOS debug review used `ELARIS_PERF=1` on a restored 24-tab fixture. Recorded frame-interval
medians were about 17 ms across most interaction windows. Some windows included idle gaps and
occasional long intervals, so the log cannot establish continuous 60 Hz motion or a performance
improvement. One idle process observation showed 0.0% CPU after 27 seconds. The Elaris UI switcher
replay reported p95 CPU frame times of 6.1 ms in light and 4.9 ms in dark over 37 frames each.
Those are offscreen observations without a before/after comparison.

## Tab hover preview verification

Headless Elaris UI tests cover the hover and dismissal delays, switching between tab sections,
native fallback, closing and dragging tabs, Split View focus, sidebar and window resizing,
and reduced motion. The headless Ladybird runtime smoke test checks that both visible views
supply independent thumbnails, a hidden view supplies none, and navigation produces a fresh
sample. With the bridge environment described in [the bridge README](../bridge/README.md), run
`cargo test --locked --features ladybird-bridge visible_views_sample_their_own_ladybird_frames -- --ignored`.

The locked Rust checks and headless Ladybird smoke tests ran on macOS. Linux x86-64 passed a
cross-target check. Linux runtime behaviour, live responsiveness, and appearance and motion in
native windows remain unverified.

## Internal pages

Each page has one route and one renderer:

1. Add the slug and tab title to `internal_pages!` in `crates/elaris-core/src/internal.rs`.
2. Add a module under `src/ui/internal/` with `fn view(cx: &mut PageContext) -> PageLayout`.
3. Register it in `page` in `src/ui/internal/mod.rs`. The match is exhaustive, so a route
   without a renderer does not compile. List any `PageAction`s the page offers there too.

Right-clicking an internal page opens a native context menu (`src/ui/internal/menu.rs`): Back and
Forward when available, the page's actions, Copy Page Address, and links to the other internal
pages. It shares the web page menu's key, hover highlight and dismissal.

`PageContext` carries the app state, theme, an Elaris UI Kit palette for the grouped surface, the
overlay list for dialogs and pickers, reduced motion and the compact flag. `PageLayout::new`
takes a stable scroll key, an icon and the content. `.toolbar(..)` pins controls under the title
and `.nav(..)` adds category navigation. Navigation sits in a sticky column beside the content
when the pane is at least `PAGE_NAV_BREAKPOINT` wide and folds into a scrolling row under the
title otherwise. Settings uses `PageLayout::bare` and provides its own search field and navigation.
Its compact layout uses an equal-width icon strip above the content.

Native pages share the components in `src/ui/components/widgets.rs`.

| Widget | Use |
|---|---|
| `section` | A muted heading above one grouped surface |
| `rows` | A grouped surface of padded rows divided by inset hairlines; its height eases as rows are added or removed |
| `setting`, `setting_with` | A title, description and trailing control; the control drops under the copy in compact panes |
| `actions` | Several buttons as one control |
| `message` | Centred empty, unavailable and unknown states; append a button to offer a way forward |
| `group`, `separator` | Custom rows, such as History entries |
| `switch_kit` | Accent-coloured switches |

### Settings

Each category in `src/ui/internal/settings/` registers its navigation item, summary, entries
and section builder in `CATEGORIES`. Search and the screenshot suite both read this registry.
The shell uses the shared page title for the content and a smaller heading for navigation.
The selected category keeps its accent fill while its icon and label stay in place.
Search temporarily removes the selection. Clearing the query restores the current category.

Use `row::preference` for boolean settings. It derives the accessible name from the entry
and reads the current value again on activation. Use `row::toggle` for switches that need
custom transactions. Controls call the application actions in `src/app/settings_actions.rs`,
which handle validation, engine updates and persistence. The download folder picker follows
the same path. The configuration format and migration rules are unchanged.

`AppState::select_settings_category` owns the change of category and clears the query and
previous highlight. The navigation handler scrolls the content back to the top. Opening a
result instead reveals its row and clears filters that could hide it. Exact titles win ties
with longer prefix matches. Search, the shortcuts panel and omnibox commands borrow a single
list of shortcut titles. User bindings are looked up separately so edits take effect immediately.

### Motion and verification

The window root records the system motion preference. Callbacks use
`AppState::reduced_motion()` to combine that value with the current browser preference.
Use `theme::spatial_motion` for tab, split and selection springs. Keep drag travel attached
to the pointer. Menu, popover, omnibox and download rows share directional transitions.
Row starts are spaced by 10 ms with a 50 ms maximum delay and no delay under reduced motion.
These timings use the existing frame clock.

```sh
cargo test --locked --bin elaris settings_search_timing -- --ignored --nocapture
cargo run --locked --release -p elaris-ui-motion --example bench
```

Screenshots are covered in [Screenshots and comparisons](#screenshots-and-comparisons) below. The timing test runs 6,000 local queries without drawing.
On an Apple Silicon development machine the debug mean went from 372 to 297 µs per query
in one before/after run. The release motion benchmark sampled 10,000 mixed tracks in
0.147 ms per frame at a simulated 120 Hz (best of nine runs). This measures sampling alone.
GPU presentation and input latency require a separate [frame capture](../benchmarks/ui-performance.md).

## Component gallery

The gallery draws the browser's real controls on one sheet, with no tabs, sidebar or web engine, so a component can be built and judged on its own. It is compiled into debug builds and tests only.

```sh
./elaris run --ui --gallery        # open it in a window
ELARIS_GALLERY=1 ./elaris hot      # the same, with live function-body edits
```

It shows buttons in every variant enabled and disabled, switches on and off, the search field, selected and unselected rows, text too long for its row, and toasts with and without a detail line and action. Hover, press and Tab through the controls to see their states. It starts on the system appearance; the Dark theme switch at the top flips it without leaving the app. It honours the reduced-motion setting, and stacks each row's control under its caption below the page content width, so resize the window to see both layouts.

To add a component, write a function in `src/ui/gallery.rs` that returns a `section(..)` of `state_row(..)`s, one per state, and list it in `view`. Take colours, sizes and fonts from `theme` and the kit rather than writing values. The capture tests then include it.

## Screenshots and comparisons

`./elaris shots` renders the browser's surfaces headlessly (no window, GPU display or engine): Settings and each of its categories, search results, the gallery with its hover and keyboard-focus states, and the tab, folder, split and omnibox fixtures. Each is captured in light and dark at three sizes, including the minimum window size.

```sh
./elaris shots --out target/shots/before     # capture a baseline
# ...change the UI...
./elaris shots --baseline target/shots/before  # capture again and compare
./elaris shots --only commands                # centred and inline command bars
./elaris shots --gallery --scale 1.25          # one surface, at a fractional scale
```

Each fixture gets a fresh test profile. A seeded library must not leak into
later shots. Compare the same fixtures, window sizes and scale on both branches.

Comparison is per pixel with a tolerance of 2 levels per channel, so a different GPU's anti-aliasing is not a regression (`--tolerance 0` demands an exact match). Each mismatch is reported with how many pixels moved and writes `<name>.diff.png` beside the capture, with changed pixels in red. A capture whose size differs from its baseline is an error rather than a pass. Add a surface by giving `fixture` and the key list in `src/app/tests/settings_shots.rs` a new case. See also the [capture guide](refinement/README.md).

## Animated icons

`src/ui/components/animated_icon.rs` holds icons that play a motion glyph while hovered. Each `AnimatedIcon`
pairs a static rest glyph with a motion glyph whose SMIL `<animate>`/`<animateTransform>` elements
Elaris UI plays on mount. To adopt one:

1. Add a `static` motion `Icon` with `currentColor` shapes and a `<g>` of animations, keeping the
   rest pose at `t = 0` and at the end. Check it classifies as `AnimatedMono`; the module's test
   shows how.
2. Declare `static NAME: AnimatedIcon = AnimatedIcon::new("name", &icons::REST, &MOTION);`.
3. Attach `animated_icon::hover_change(&NAME)` to the control's hover (`hover_highlight::attach_with`
   when it already has a shared highlight), and draw `animated_icon::glyph(state, &NAME, key, ..)`.

Hover swaps the glyph under a new key, so the motion mounts afresh and replays on each hover.
Reduced motion keeps the rest glyph. Elaris UI's SMIL subset is bounded (see
`elaris-ui-text/src/icon/anim/parse.rs`), and multi-colour icons stay static. Lucide-animated (MIT) is
a Motion-based React library and Hugeicons' animated sets are third-party, so port their motion
to SMIL by hand and check each source's licence before copying artwork.

## Menus

`src/ui/components/menu/` builds every menu, context menu, popover and dropdown: sidebar and page context
menus, the tab overflow and history menus, zoom, the omnibox search engine, site permission
choices, `<select>` lists, the Downloads popover and the Settings dropdowns (`Dropdown`). Its panel is a rounded container with rows inset inside it, as the Settings
category list is. Each highlight is concentric with the panel, so `MENU_ITEM_RADIUS` is
`MENU_RADIUS - MENU_INSET`. Opening reveals the panel, and rows fade and move in from the edge
nearest the trigger, using `OVERLAY_ROW_STAGGER` up to `OVERLAY_ROW_MAX_DELAY`.
Point-anchored context menus choose
the side that fits, or the side with more room when the menu must scroll. Reduced motion removes
the movement and stagger.

On macOS the tab, bookmarks bar, web page and internal page context menus are the system's own
`NSMenu`, through Elaris UI's `Tx::popup_menu`. A menu opts in with `.native()` and keeps one builder: the
rows become native items, the page header's Back, Forward and Reload become rows, group labels
become disabled rows, and icons and shortcut hints are left out. Dismissing it runs `on_close`.
Tests and the `linux-ui` preview keep the in-window panel described here, as do Linux and the
other menus, popovers and dropdowns.

Rows take a `.animated(..)` icon that plays its motion while hovered, such as copy, plus,
history, back and forward from `animated_icon.rs`. An item with an icon reserves the same icon
slot as its siblings, so labels stay aligned. Use `.icon(..)` for a static glyph and `.lead(..)`
for anything else. Popovers title their content and rise the body in after the title. Dropdowns
use a field trigger and a menu with the current choice ticked.

The highlight sits inside the panel's rows and is placed from their fixed heights
(`menu/highlight.rs`). Don't draw it as a window overlay positioned from the last frame's layout:
over a native page such as Settings, that overlay stayed hidden while a row was hovered. The
`menu_highlight_stays_inside_the_panel_over_settings` test guards this.
