# Architecture

For source builds, start with [development setup](../SETUP.md). For detailed engine build and test
commands, see the [Ladybird bridge](../bridge/README.md).

The `elaris` binary coordinates windows, page views, storage and platform callbacks. Elaris UI
owns the interface on the UI thread. Ladybird runs on its own thread behind the Elaris C++ bridge.
The storage worker owns SQLite and writes session files. The browser can exercise session,
command and profile behaviour without constructing any of those runtime objects.

## Command and interface dependencies

The arrows show direct Cargo dependencies within the workspace. The
[full dependency graph](workspace-dependencies.md) includes the framework internals.

```mermaid
flowchart LR
    browser[elaris] --> session[elaris-session]
    browser --> commands[elaris-commands]
    browser --> imports[elaris-bookmark-import]
    browser --> core[elaris-core]
    browser --> memory[elaris-memory-saver]
    browser --> updater[elaris-updater]
    browser --> kit[elaris-ui-kit]
    browser --> ui[elaris-ui]
    commands --> core
    imports --> core
    core --> memory
    core --> migrator[elaris-migrator]
    kit --> ui
```

### Boundaries

`./elaris check` (and CI) runs `tools/check_architecture.py`, which fails when one of these breaks:

| Rule | Why |
|---|---|
| Domain crates (`elaris-core`, `-session`, `-commands`, `-bookmark-import`, `-memory-saver`, `-migrator`, `-updater`) do not depend on Elaris UI or on windowing and graphics crates. | Browser behaviour builds and tests on any host without a window. |
| Elaris UI crates (`elaris-ui*`) do not depend on a browser crate. | The framework knows nothing about tabs, history or permissions. |
| Operating-system framework crates (`objc2*`, `wayland_*`, `x11rb`, ...) are used only under `src/platform/` and the engine's graphics code (`src/engine/gpu.rs`, `src/engine/wayland*`). | Shared browser logic reaches the OS through a facade in `src/platform/`. `cfg(target_os)` itself is not counted: a conditional that picks a facade is fine. The check has no application exceptions. |

The crate lists and the platform scopes are tables at the top of the script, so a new crate needs one line.

### Diagnostics

Failures are logged through `elaris_core::log` (`warn!`, `error!`, `info!`, `debug!`, `trace!`), each naming a subsystem such as `"storage"` or `"engine"`. `ELARIS_LOG` filters by level and subsystem; see [Logging](../SETUP.md#logging). A message says what failed and gives identifiers or counts. It never includes an address, title, search text, form data or the name of a file someone saved, because logs get pasted into bug reports and private windows must stay private. Log arguments are evaluated only when the message prints, so keep calls with side effects out of them. There is no telemetry and no crash reporting.

For the engine, `engine` logs the web engine's start, each restart and a page process that crashes or is ended for memory. `ELARIS_PERF` and `ELARIS_STARTUP_PERF` remain the separate timing reports.

### State ownership

| State | Owner | Boundary |
|---|---|---|
| Live identities and selection | `elaris-session::tabs` | Identities and popup relationships survive transfers. Each window has one selection and recent-tab order. A blank viewport may retain that order. |
| Tab order and folders | `Browser` | The live tab vector owns pages. Folder nodes and splits refer to stable IDs. Section bounds are computed from the ordered vector. Closing, moving and undo still coordinate engine and folder effects here. |
| Split layout and find requests | `elaris-session::split` and `find` | Split operations calculate pane membership and geometry. Find generations reject late results. The browser supplies live pages and sends commands. |
| Restore and save | `elaris-session` | Versioned bytes use tab positions. Restore retains holes so a rejected page cannot redirect a folder or split to another tab. The storage worker handles paths, file permissions and atomic replacement. |
| Window lifetime | `WindowSessions` and `src/app/registry.rs` | Launch snapshots and the last closed ordinary window share one lock. Handoffs stage both sides before publication. The native registry owns handles, focus and private-window lifetime. |
| Downloads | `elaris_core::downloads::DownloadList` | One list per process tracks ordinary and private revisions separately. Windows read their own rows and retain a revision. Only finished ordinary transfers enter history. |
| Settings, permissions, bookmarks and history | `elaris-core` and the app's shared services | Core owns data formats, validation and stores. The app coordinates revisions, user choices, startup and acknowledgements. The storage worker performs disk writes. |
| Window presentation | `AppState` and `src/ui` | Text edits, drag state, overlays and focus stay with the window. Settings dropdowns use one open key. The component handles dismissal and sends the chosen value to a settings action. |

The current profile paths and private browsing mode define the existing storage boundaries.
There is no independent workspace or container model to persist. Private windows bypass launch
snapshots. Bookmarks belong to the profile, while favourites are tabs with a saved pinned page.

A key event enters `src/shortcuts.rs`, which extracts the typed command chord. The command crate
normalizes the key, resolves bindings and conflicts, and returns a shortcut. Keyboard and native
menu actions converge in the app dispatcher. The editor, native menu and platform key event types
stay outside the command crate.

`Browser::poll` consumes typed engine updates. A committed navigation updates the tab before
the app records a visit, so rejected internal routes and stale identities never become history.
`ViewSetup` applies the window's privacy, display, zoom, accessibility and mute policy when
opening or restoring tab views. Peek and hidden fetches keep their specialised setup. The
surface, preview revision, native layer attachment and frame transport stay in the engine and
presentation code.

Run the domain tests independently with `cargo test --locked -p elaris-session -p elaris-core -p elaris-commands`.
See the [test count audit and measurements](performance/session-architecture.md).

Native pages choose a standard scrolling frame or provide a custom view. Settings owns its navigation and New Tab owns its blank or private content. Search fields share editor styling, clear controls and focus restoration. Pages retain their own submission, navigation and storage effects.

See the [architecture review, captures and measurements](refinement/README.md).

## Modules

| Module | Responsibility |
|---|---|
| `crates/elaris-session/` | Live identity, section bounds, selection, find, native routes, split geometry, window snapshots and the session codec. Direct dependencies are Serde and serde_json. |
| `crates/elaris-core/` | UI-free core: settings, TOML configuration, permissions, address rules, the history and download stores, storage paths and development timing. Builds and tests without Elaris UI or the engine. |
| `crates/elaris-memory-saver/` | Memory Saver: its modes, which background tabs to sleep and when, and the system's memory pressure (macOS pressure level, Linux `/proc/meminfo`). Depends on nothing; `elaris-core` uses it for the setting. |
| `crates/elaris-migrator/` | Versioned [profile migrations](profile-migrations.md) for editable config and SQLite. |
| `crates/elaris-ui*/` | Elaris UI, the browser-focused UI framework derived from Rune: rendering, text, layout, input, animation, accessibility and platform integration. It knows nothing about tabs, history, sessions or permissions. See [Elaris UI](ElarisUI.md). |
| `src/main.rs` | Builds the Elaris UI app and installs its lifecycle hooks. |
| `src/app.rs` and `src/app/` | `AppState`, construction and startup policy, window registry and per-window helpers; `lifecycle/poll.rs` coordinates per-frame updates. |
| `src/browser.rs` and `src/browser/` | Ordered web and native tabs, section ordering, selection, navigation, find, lifecycle, engine connection and display state; download commands, engine polling and synchronization, input routing, Peek and Split View. |
| `src/tab.rs` | Per-tab address, committed address, title, favicon, section, page state, native route, engine state and transient find query/results. |
| `crates/elaris-commands/` | Shortcut identities, catalogue, keymap and chord resolution. |
| `src/shortcuts.rs` | Window-level routing and command execution. |
| `src/omnibox.rs` | Local suggestion ranking and typed actions. |
| `src/omnibox/editor.rs` | Editing state, scopes, inline completion and selection. |
| `src/app/history.rs` | Native History search, pagination, mutation acknowledgements and navigation. |
| `src/storage.rs` and `src/storage/` | Asynchronous history and configuration API, the storage worker and its command protocol, session file access and atomic replacement, and storage regressions. |
| `src/app/transfer.rs` and `transfer/transit.rs` | The window handoff state machine, then the pages, positions and split state needed for commit and rollback. |
| `src/platform/desktop_drag.rs` | Window hit testing and placement. The app chooses eligible windows; only the platform layer knows native pointer coordinates. |
| `src/ui/window.rs` | Assembles chrome and viewport, gathers transient overlays, then decides which foreground panel may host native glass. |
| `src/ui/spaces/`, `src/ui/profiles/` and `src/ui/components/identity.rs` | The Space creator and editor share draft fields and search menus. Profiles and Spaces resolve the same badge tokens, with separate fallback glyphs. |
| `src/engine/commands.rs` and `src/engine/updates.rs` | Typed requests, events and bounded retention; the engine handle still enforces ownership. |
| `src/platform/` | Operating-system integration. Shared facades (default browser, trackpad) select the implementation in `macos/` or `linux/`. |
| `src/engine/` | The engine thread and everything it owns (see below). |
| `src/ui/sidebar/drag.rs` and `drag/` | Tab drag state transitions, drop geometry and behavior tests. |
| `src/ui/sidebar/tabs.rs` and `tabs/` | Tab section rendering and sidebar tab context actions. |
| `src/ui/components/` | Shared controls: icon buttons and rows, menus and popovers, the hover highlight, animated icons, the hairline rule, page building blocks and the grain texture. |
| `src/ui/icons/` | One module per interface icon, plus the search providers' brand marks. |
| `src/input.rs` | Translates Elaris UI pointer, wheel and key input into Ladybird input. |
| `src/ui/` | Elaris UI views for the toolbar, sidebar, omnibox, floating find and site permissions popovers, viewport, native pages and shared theme. |
| `src/ladybird/` (library) | Safe Rust wrappers around the bridge's C ABI, split into `ffi`, `app`, `view` and `callback` modules. Plain event, frame and input types build without the bridge feature. |
| `bridge/` | The C++ bridge and its headless Ladybird views. |
| `tools/` | The `./elaris` CLI, notices generation, the Linux test runner and the desktop container. |
| `packaging/` | macOS `Info.plist` and the Linux desktop entry and icons used by bundling. |

The runtime path from an interaction to a web page is `ui` → `app` → `browser` → `engine` →
`ladybird` → bridge. The first four modules live in one binary and can share concrete types.
The separate domain crates enforce the dependency boundary at compile time.

## Storage and privacy

Release data lives in the native application-data directory:

| Platform | Release data directory |
|---|---|
| macOS | `~/Library/Application Support/Elaris/` |
| Linux | `$XDG_DATA_HOME/elaris/`, or `~/.local/share/elaris/` when `XDG_DATA_HOME` is unset or relative |

The user-editable `config.toml` lives at `~/Library/Application Support/Elaris/config.toml` on macOS
and `$XDG_CONFIG_HOME/elaris/config.toml` on Linux, falling back to `~/.config/elaris/config.toml`.
Existing Linux profiles in the uppercase `Elaris/` directory continue to use it without migration.
Debug builds place each profile under its own `development/` directory. `ELARIS_DATA_DIR` is an
explicit test/development override and places the config beside the selected data root.

Set `ELARIS_DATA_DIR` to select an exact application-data root for
development or tests; it must be absolute and bypasses the platform default and build-mode suffix.
The default Ladybird profile is `profile/` under the selected data root. The existing
`ELARIS_LADYBIRD_PROFILE_DIR` override still selects Ladybird's profile directory independently;
history and session files remain under `ELARIS_DATA_DIR` or the native application-data root.
Development and test variables such as `ELARIS_PERF`, `ELARIS_GPU_FRAMES` and `ELARIS_TEST_*` are read only in debug builds, so a release build ignores them. `ELARIS_LADYBIRD_RESOURCE_DIR` optionally overrides Ladybird's resources; by default Ladybird finds them beside its helper processes, in the app bundle or the build tree.

Elaris stores:

- `history.sqlite`: one row per visited HTTP or HTTPS URL, with its latest title, visit time and
  visit count. Internal, invalid and non-web URLs are excluded. Typed omnibox queries are never
  recorded.
- `session.json`: a versioned list of open tab URLs and titles plus the active tab index and the
  indices classified as Favourite or Pinned. A tab the user named saves the name as
  `custom_title`; the key is left out otherwise, and Elaris versions without tab names reject a
  session that has one. Favourites and pinned tabs also save the page they
  were pinned on; older sessions pin them where they were. Every completed split saves its pane
  indices and divider positions within each row. The visible split goes in `split` and the
  others in `parked_splits`. Older sessions use one ratio to position the first divider in
  each row and divide the remaining space evenly. The active tab identifies the focused pane. Tab
  folders save as `folders`, parents before their subfolders: each folder's name, whether it is
  collapsed, the indices of the tabs directly inside, its parent's position in the list, its
  section, and its slot among its parent's entries, which places a folder none of whose tabs came
  back. A folder with a chosen icon or colour also saves `icon` and `color`; a value this build does
  not know restores as the default. The key is left out when a window has no folders. Older sessions restore without folders,
  and sessions from before nested folders restore as top-level folders. Unreadable folder data is dropped while the
  tabs still restore; a parent that is missing, later in the list, too deep or in another section
  puts the folder at the top level, so cyclic data never loses a tab. Elaris versions without folders
  reject a session that has them. The file is written to a temporary file and atomically renamed
  into place.
- `bookmarks.toml` ([editing guide](configuration.md#editing-bookmarks)): saved links and folders
  beside `config.toml`. Existing `bookmarks.json` is kept as a migration backup.
- `profile/`: Ladybird's engine-owned profile data, separate from Elaris history and session
  metadata.
- `config.toml` ([reference](configuration.md)): appearance, split view limit, search provider, custom
  search engines and search keywords, keyboard shortcut overrides, download directory, startup mode and per-origin
  website permission overrides. The storage worker edits one value at a time, preserves unrelated
  TOML comments and keys, and replaces the file atomically. Website permission defaults are Ask;
  internal Elaris pages are excluded. A malformed file is reported and never replaced by defaults.
  Reloading from the settings page reads the file again without restarting the browser.

The storage worker owns the database connection. It serves recent and frequent snapshots and
search results to the UI from memory; searches are sent to SQLite off the UI thread. The local
history API supports recording visits, title updates, recent/frequent lists, search, individual
deletion and clearing. No remote autocomplete requests, telemetry or analytics are used.

Session metadata does not include scroll position, form state, cookies or Ladybird's internal
per-view navigation stack.
Restored background tabs are created in order but are not laid out or loaded until selected.

## The engine

`src/engine/` is the only Rust code that talks to Ladybird:

- `mod.rs`: the protocol. The browser sends `Command`s (open, load, resize, input, focus, close)
  and reads `Update`s (display URL, committed navigation, title, loading, history, favicon and
  error).
- `thread.rs`: starts the thread, runs its loop and joins it during process exit.
- `runtime.rs`: Ladybird view ownership, commands and event dispatch. Views stay on the engine
  thread and are neither `Send` nor `Sync`.
- `runtime/downloads.rs`: engine-owned download lifecycle and operating-system file actions.
- `runtime/presentation.rs`: copied frames, frame timing and hidden-frame fallback policy. Frame
  eviction is on; a development build with `ELARIS_EVICT_HIDDEN_FRAMES=0` turns it off.
- `runtime/tests.rs`: bridge-backed runtime smoke tests.
- `frames.rs`: which presented frames are worth copying.

Without `ladybird-bridge`, `Engine::start` reports the missing feature and `cargo run` still works
without Ladybird.

Ladybird permits one application per process, so Elaris uses one engine thread with one view per
tab. Commands and updates carry a stable tab ID. Closing a tab drops later updates for that ID.
Each visible tab receives its pane’s viewport size. Pointer and wheel input use pane-local
coordinates, and keyboard input goes to the focused tab. Hidden tabs retain their page. A restored
background tab’s initial load stays pending until its first appearance.

## Navigation and history

Ladybird's display-URL callback can report an in-progress address, so it is used only to update the
omnibox and tab label. The bridge also reports a distinct committed-navigation event from
Ladybird's top-level commit and history-traversal callbacks. `app::poll` records only those events
in SQLite. A title updates history only after the displayed address agrees with the last committed
URL, so a provisional page title cannot overwrite the prior entry. This keeps typed queries and
provisional navigations out of persistent history.

The omnibox combines a compact recent list or local database matches with existing open-tab
suggestions. Matching considers title and URL/domain, then favors stronger text matches, visit
count and recency. Query work runs on the storage worker; the UI reads a small in-memory result
snapshot and never waits for SQLite.

Typing the start of a site's address completes it inline, with the rest selected: the most visited
site in history, bookmarks or open tabs whose host starts with at least two typed characters.
The completed site leads the suggestions, so Enter opens it; Tab, → or End accept it as typed.
Completion reads only the in-memory snapshots, so a site completes once it has been visited,
bookmarked or opened, and no server is asked.

### Native History

`elaris://history` is a Elaris UI page. Command+Y on macOS and Control+H on Linux activate an existing
History tab or open one. Find focuses the native History search field. Both the route and the
active tab restore through the ordinary session file.

The database stores the most recent committed visit to each HTTP or HTTPS URL and a count of
visits to that address. The page shows one result per URL, most recent first, and groups results
by the local date of that visit. Date and time conversion uses the host timezone for each stored
timestamp. Today and Yesterday are based on local calendar dates and refresh at local midnight.

The storage worker searches title and full URL, including the domain, as the user types.
Substring matching is literal, with SQLite's default case folding for ASCII. The composite
timestamp and URL index provides stable cursor pagination in batches of 40. Newer and Older
replace the visible batch and keep the Elaris UI tree bounded. Arbitrary substring searches can scan
the index when matches are sparse. Request revisions let the worker skip superseded searches and
let the app discard results for older queries.

Opening a result replaces the current History tab. Middle-click or a platform shortcut-modifier
click opens a background tab. Adding Shift to the shortcut-modifier click opens a foreground tab.
History uses favicons from matching live tabs and a generic website icon for other entries.
Persisting favicons would require extending the history store.

Removing a result deletes its URL row and the visit count for that address. Clear History requires
confirmation and deletes all rows in a single SQLite transaction. The worker refreshes the
omnibox snapshots before acknowledging a successful mutation. The History page keeps the search
term and refreshes the results. Open tabs, Favourites, pinned tabs, session metadata and
Ladybird's profile data are outside these operations.

## From Elaris UI to Ladybird

1. Elaris UI calls `app::poll`. The browser sends changed viewport, focus, visibility and first-load
   state to the engine without waiting for a reply.
2. Commands travel over a channel. They wake Ladybird's event loop with a bridge waker.
3. Ladybird callbacks are collected during the engine wait, tagged with a tab ID and sent back to
   the app. Committed navigation events and title changes are queued to the storage worker.
4. On ready to paint, the engine skips frames already shown or laid out at an old scale, then
   copies the displayed frame into a new RGBA buffer.
5. Frames go into the tab's `elaris_ui::Pixels`, which Elaris UI can draw from any thread and which wakes the
   window. Elaris UI scales the latest complete frame to the viewport.

## Startup and shutdown

Tabs remain in one stable-ID browser collection, grouped for keyboard navigation in Favourite,
Pinned, then Regular order. Moving a tab only changes its section and position; it keeps its
existing Ladybird view and page state. A tab entering Favourites or Pinned remembers its current
page as its pinned page. Closing it follows `[pinned_tabs].close`: by default it switches to a
neighbour and goes back to the pinned page as a fresh, hibernated page with no history. The other
resets, and the U-turn, load the pinned page at once, even in the background, as Zen does. Each
reset or hibernate first asks the page to unload, as closing a tab does, so only a page with unsaved
changes prompts. Hibernating from the tab menu, the Task Manager or the shortcut works the same way,
as Firefox and Zen unload a tab: a tab on screen moves away first, and a tab Ladybird would keep
awake, say while it plays audio, hibernates anyway. It keeps its history but loses its
sessionStorage. Memory Saver alone leaves such tabs awake. Private windows keep no favourites or pinned tabs. A tab
in a split moves away with the whole split, which stays together. The close shortcut asks
first only when the press would lose something: the setting closes the tab for good, or it resets a
tab away from its pinned page. The first press shows a toast, and a second press while the toast is
up goes ahead. With `other_sites_in_new_tab` (on by default), an address on another site opens in a new tab instead
of replacing the pinned page. A pinned tab away from its pinned page (fragments aside, and so is the page the site
redirects a load of the pinned page to, kept with the pinned page) shows a U-turn at its end, active or not, which only resets it. The action button sits rightmost: a regular tab, or any tab when
the setting closes, gets a close button. An awake pinned tab gets a "-" that does what the setting
says, and none when that would do nothing, such as switching away from a tab not on screen or a
reset alone, which the U-turn already covers. Once the tab hibernates, its button closes it for good
without waking or resetting it. Favourites never show the U-turn or the "-". Elaris UI's sidebar owns the transient drag preview and shared row-to-tile transition, while the browser commits a move only on release or a context-menu action.
Any tab can carry a name the user gave it (`src/app/tab_rename.rs`). It shows in place of the
page's title in the sidebar, the strip, the tab switcher and the window title, while history,
bookmarks and the session keep the page's own title. The name stays through navigation, reset,
hibernation, moves between sections and windows, closing and reopening, and restarts; saving a
blank name removes it. A double click on a tab that shows its title, or Rename Tab in the tab's
menu (the Menu key or Shift+F10 opens it from a focused tab), puts a name field in place of the
title. A tab that shows only its icon gets the field in a small card under it, and a split's
folded pane unfolds while it is named. Return or leaving the field saves, Escape keeps the old
name, and a field left as it opened names nothing, so the page's title keeps updating.
Tab folders group pinned or regular tabs, never favourites, and nest up to five levels, as in Zen.
Each of the two sections owns a tree of tabs and folders; the flat tab list, which keyboard
switching and every shortcut use, is the tree read top to bottom and is rebuilt from it after each
change, with each tab holding its innermost folder id. Folders can be empty and keep their place
when their last tab closes or leaves; only Delete Folder removes them. Moves refuse cycles, a sixth
level and the other section. A drop names its exact slot in a folder, so it can land beside an
empty folder; moves by index (Peek, tab moves between windows and their rollback) go through one
placement rule that snaps to the nearest slot. Reopening a closed tab returns it to its folder if the
folder survives. Links and duplicates opened from a regular folder tab stay in the folder; new tabs
and links from pinned tabs land outside. Resetting or hibernating a pinned tab keeps its folder. A
split joins into one row only when its tabs share a section and folder, and splitting never moves
tabs. Private windows keep folders like any window and never save them. Unload All Tabs asks every
awake page inside a folder and its subfolders through the usual unload check, and cancels if a page
stays or the folder's awake tabs change meanwhile. Once all agree it moves off them once, onto an
awake tab whose split holds none of them or else the blank page, sleeps them and closes the folder.
Duplicate Folder copies the subtree as new tab ids at the originals' addresses, titles, icons and
pinned pages, deferred like restored session tabs, so no page opens and the active tab stays. A
split whose panes are all inside the folder is copied as a parked split with the same layout. If
any tab fails to copy, the copies made so far close and nothing changes. Delete Folder
(`src/app/folder_close.rs`) removes an empty folder at once. For one with tabs it asks first while
`general.confirm_folder_delete` is on, then asks every page inside through the same unload check
as closing tabs, and closes nothing if a page stays or the folder's tabs change meanwhile. Once all agree it takes a
snapshot as Duplicate Folder does, moves off the closing tabs (keeping an outside pane of a mixed
split on screen), closes them into Reopen Closed Tab and removes the folder. Undo builds the
snapshot again with new deferred tabs in the folder's old slot, or at the section's end when its
parent is gone or too deep, forgets those reopen entries and gives back the ones they pushed out.
The window keeps up to ten close layouts, keyed by the first individual entry of each close.
The keyboard shortcut and folder toast share one snapshot. Reopening a pane rebinds old IDs
to new ones in earlier layouts, then checks the surviving split still matches, including Space
membership, before restoring its rows and dividers. No closed layouts are serialized.
A tab already brought back is left where it is and not built again; reopen
entries share a flag that marks this, and Undo matches its own entries by that flag, not by value.
Two folder closes approved in one poll each get their own toast. It shows the copy of the active tab only while the screen still shows what the close left. Copy
All Links skips tabs
with no shown address (New Tab, blank) and leaves the clipboard alone when none is left.
The folder search panel (`src/ui/sidebar/folder_panel.rs`) is UI state only. It reads the window's
recent-tab order filtered to the folder's tabs, and its poll, run beside the tab preview's, opens it
after the hover delay and closes it once the target is no longer valid (folder gone, opened or
empty), a blocking surface appears, or the folder row's rect moves. Picking a tab goes through the
usual activate path; showing the panel never touches the engine.
Customize Folder in a folder's context menu opens a picker (`src/ui/folder_style.rs`) beside
the sidebar, level with the folder's header, with a small arrow at the header's middle. The arrow
is placed from the picker's laid-out rect, so it follows the picker when it shifts up near the
bottom of the window. The picker holds an icon grid and a colour row, two radio groups that apply at once, plus Use Default
Folder to reset both. Icon and colour are independent. The colour tints only the folder's icon, so
the default folder keeps its open and close motion and the hover wash stays the same. While the
picker is open the folder search panel stays closed.
Split View keeps pane membership separate from tab ownership. A window remembers every split, as
Zen and Arc do: the current one, and parked ones put away when a new split starts or a split tab
moves off screen. Showing any tab of a parked split brings the whole split back, parking the one it
replaces, and the sidebar joins each pair into one row. A tab is in at most one split; splitting
it again, or closing it, takes it out of its old split, which ends once one tab is left. Pinning or
unpinning one tab of a split moves the split with it. Elaris UI springs the existing surface
into place during a sidebar drag and sends pane sizes to Ladybird when the drop commits. Divider
drags update the committed sizes directly. With the blank-window startup preference,
restored Favourites and pinned tabs remain in the sidebar without activating a page; regular tabs
from the prior session are not restored into that blank window.

At app construction, Elaris resolves its data/config directories, loads the small settings file,
and reads the session file. It recreates tabs in saved order and activates the saved tab before the
engine starts. `elaris://` URLs restore as Elaris-owned native tabs and never create Ladybird views.
Only explicitly supported routes are rendered; unknown internal routes show a native not-found
page. A webpage's navigation to an `elaris:` URL is rejected at the browser/engine boundary.
Each visible web view’s first load waits for its viewport and the colour scheme. Restored
background web views stay lazy. History database opening, configuration saves/reloads and subsequent history
queries/writes happen on the storage worker.

## Find in Page

The floating bar is rendered through Elaris UI's root overlay layer. Its anchor uses the viewport's
sidebar and platform header geometry, so its right and top insets are measured from the webpage
area while it remains above the Ladybird surface. `Cmd+F` on macOS and `Ctrl+F` on Linux focus that field;
`Enter`/`Shift+Enter` and the platform `Cmd+G`/`Ctrl+G` shortcuts route to the active tab's next
or previous match. The omnibox and page context menu dismiss the bar before taking focus.

Each web `Tab` owns its last query, latest Ladybird result, and a monotonically advanced request
generation. `Browser` validates the stable `TabId` and sends typed find commands through the engine
queue. `Runtime` invokes `WebView::find_in_page`, `find_in_page_next_match`,
`find_in_page_previous_match`, and `find_in_page_end`; Ladybird performs text matching, paints all
match highlights, distinguishes the active range, and scrolls it into view. The Elaris bridge
reports Ladybird's current index and optional total asynchronously. The UI clears displayed counts
as soon as a query or page changes, and drops results whose generation no longer matches.

Ladybird's existing callback does not include a request token. The Elaris bridge tags its result
callbacks with each view's queued request IDs; the pinned engine processes these requests and
callbacks in order on the view's IPC path. Navigation invalidates pending Rust generations before
the retained query is issued again after commit. Closing a tab drops every later event for its
never-reused ID. Switching tabs clears the previous page's highlights while keeping its query in
memory, then restores the new active tab's query. Dismissing Find clears highlights and counts but
keeps that tab's query for the next open. Queries are never written to disk or history.

When Find opens with an empty query, the bridge reads the selected webpage text through
`ViewImplementation::selected_text()`'s asynchronous promise. The app accepts it only if the same
tab and request are still active and the user has not started typing. History routes Find to its
own search field. Other internal pages show the Find unavailable message.

Elaris UI connects the storage wake callback when the window is ready, including UI-only builds.
The callback schedules a poll after the worker publishes configuration or history updates.

On close or quit, App queues the current session and waits up to two seconds for the storage worker
to acknowledge the queue. The worker still owns all disk I/O and replaces the session atomically.
The acknowledgement means earlier commands finished processing. Write errors are logged by the worker.
Process-exit handlers still request worker shutdown and join the storage and engine threads when the
host runs those handlers. A forced exit or stalled disk can still leave pending work.

See [Design and visual verification](ui-design.md) for native UI conventions and checks.

### Quick Tab Switcher

Control+Tab previews the next recently used tab, and Control+Shift+Tab
cycles backwards. Elaris UI's desktop host delivers native modifier changes to
the focused switcher. Releasing Control or pressing Enter commits the
selection. Escape, an outside click, and window deactivation cancel it.
The switcher ignores the chord during an active sidebar drag.

Browser records recency at activation using stable tab IDs. Tabs without an
activation record follow in sidebar order. A restored session starts with
its saved active tab followed by the saved sidebar order. The switcher
snapshots that order when opened and keeps its preview separate from
Browser, so cycling leaves the page, session, and lazy loads untouched.

### Site Permissions

The site controls button opens the same Elaris UI Site Control Centre panel on macOS and Linux. On
macOS it fills a native `NSPopover` below the button (`platform::macos::site_controls`), which
AppKit draws, sizes to the panel and dismisses on a click outside; the popover keeps its own copy
of the page's presentation and queues each edit for the window that opened it. On Linux it is a
Elaris UI popover that uses the button's bounds and the semantic theme. Permission and autoplay
choices, the security details and the less common actions are pages inside the panel, with a way
back, rather than menus, since a native popover can't draw outside itself. Escape steps back to
the main page, then closes it. Private permission changes go through the engine's private
session, not the ordinary configuration store.
`PermissionStore` keys overrides by normalized HTTP(S) origin; Ask removes an override, while
Allow and Block are persisted under `[permissions."https://example.com"]` in `config.toml`.
`AppState::permission_decision` is the request-facing boundary and returns Prompt for Ask. Saved
Allow and Block choices are pushed into Ladybird through the bridge, and Ladybird's permission
prompts reach the host as `PermissionPrompt` events that the host answers with
`reply_to_permission`. Enforcement is therefore code-wired for camera, microphone, location and
notifications; it has not been exercised by a live run in this document.

### Sidebar tab hover previews

The sidebar tracks dwell and dismissal deadlines by stable tab ID using Elaris UI's window clock.
The root overlay reads the actual row or tile bounds, including scroll position, and places an
inert card inside the window. The focused tab skips the preview, including in Split View. The
overlay follows sidebar and window layout changes. Reduced
motion keeps the dwell delays and removes the card transitions.

After a committed navigation, the Ladybird engine thread samples an already copied RGBA viewport
frame at most once per second per visible view. Each Split View pane contributes its own frames.
Thumbnails crop to 16:9, showing the top of tall pages. The engine retains the 12 most recently
sampled thumbnails at up to 320 × 180 pixels, for at most 2.64 MiB of cached RGBA data. Tabs and queued updates hold weak references. Elaris UI can
update an open preview's existing pixel handle without rebuilding the view. Hovering reads the
cache and never requests rendering, loads or focus changes.

Navigation retires the old sample, and browser-initiated requests advance a per-surface revision
so queued thumbnails from before the request cannot be reused. Closing a view removes its cache
entry. Native pages and tabs without a current sample display the favicon or page icon and title.
