# Browser architecture and visual review

The [dependency diagram](../architecture.md#command-and-interface-dependencies) shows where the command crate fits. This review covers the browser package, its workspace dependencies and the UI used by the browser. Vendored code, the Ladybird bridge and rendering internals stayed outside the change set.

## Ownership decisions

| Finding | Decision and trade-off |
| --- | --- |
| Keyboard configuration, catalogue, native menu syntax and dispatch lived together. | `elaris-commands` owns command identity, binding resolution, conflicts and lookup. Its tests run without a window or engine. It uses the existing editor event types. The process keymap stays shared because the menu bar and every window must agree. |
| Inline completion has mutable editing invariants. Ranking consumes local data. | `omnibox/editor.rs` owns the selected suffix, pending completion, accepted site and scope transitions. Ranking stays in the browser package because suggestions reference live tab IDs and browser actions. Command matching now checks field prefixes directly. |
| The download panel, keyboard handler and shelf built several orderings. | The browser returns newest active transfers first and counts paused transfers as unfinished. A limited snapshot clones only visible shelf rows. The full panel still copies owned records so rendering never holds the shared lock. |
| Settings fabricated a standard frame with a dummy icon. New Tab used a missing renderer as a sentinel. | Each route now explicitly selects a custom view or standard frame. Only the latter has a header and scroll key. Narrow split views allow horizontal scrolling below the usable control width. |
| Settings, Bookmarks and History repeated field styling and clear behaviour. | Shared editors and clear controls own focus restoration. Consumers retain Escape, submission and data effects. The Kit still owns switches and button variants. The browser owns search, selection rows, keycaps, menu roles and inline messages. |
| Large files include both production code and test suites. | Keep transfer and session tests close to the state machines. Extract policy when it can run independently. Avoid separate crates for tokens, animations and individual controls that are already supplied by Elaris UI or tied to window state. |

No configuration keys, session formats, migration versions, engine patches or third-party dependencies changed. The native entry point still installs platform and lifecycle hooks. AppState remains a broad coordinator for per-window UI and shared services. A useful next boundary is the group of mutually exclusive panels, which still track open state and focus separately. Moving frame callbacks, swipe dispatch or drag delivery during concurrent performance work would complicate attribution.

## Visual comparisons

These are real 2× GPU offscreen captures with glass disabled. They show fixture data and UI-only page content. The comparisons use the same route and logical size in each column.

| Surface | Before | After |
| --- | --- | --- |
| Settings in light appearance | [![Settings in light appearance before](before/general-wide-light.png)](before/general-wide-light.png) | [![Settings in light appearance after](after/general-wide-light.png)](after/general-wide-light.png) |
| Settings in dark appearance | [![Settings in dark appearance before](before/general-wide-dark.png)](before/general-wide-dark.png) | [![Settings in dark appearance after](after/general-wide-dark.png)](after/general-wide-dark.png) |
| Command palette | [![Command palette before](before/commands-wide-light.png)](before/commands-wide-light.png) | [![Command palette after](after/commands-wide-light.png)](after/commands-wide-light.png) |
| Compact commands | [![Compact commands before](before/commands-narrow-dark.png)](before/commands-narrow-dark.png) | [![Compact commands after](after/commands-narrow-dark.png)](after/commands-narrow-dark.png) |
| Bookmarks | [![Bookmarks before](before/library-wide-light.png)](before/library-wide-light.png) | [![Bookmarks after](after/library-wide-light.png)](after/library-wide-light.png) |
| History | [![History before](before/visits-narrow-dark.png)](before/visits-narrow-dark.png) | [![History after](after/visits-narrow-dark.png)](after/visits-narrow-dark.png) |
| Downloads | [![Downloads before](before/transfers-wide-dark.png)](before/transfers-wide-dark.png) | [![Downloads after](after/transfers-wide-dark.png)](after/transfers-wide-dark.png) |
| Private New Tab | [![Private New Tab before](before/private-narrow-light.png)](before/private-narrow-light.png) | [![Private New Tab after](after/private-narrow-light.png)](after/private-narrow-light.png) |
| Narrow split | [![Narrow split before](before/split-narrow-light.png)](before/split-narrow-light.png) | [![Narrow split after](after/split-narrow-light.png)](after/split-narrow-light.png) |

Additional captures include [favourites and pinned tabs](after/tabs-wide-dark.png), [shortcuts](after/cheatsheet-narrow-dark.png), [confirmation](after/confirm-narrow-dark.png), [Peek controls](after/peek-wide-light.png), and the [compact](after/gallery-narrow-light.png) and [wide](after/gallery-wide-dark.png) galleries.

The first pass reduced secondary text contrast too far on dark active tabs. Restoring the foreground and reducing the accent overlay fixed the contrast checks. The narrow split exposed overlapping category icons. The strip now preserves target widths and scrolls. At the smallest split size, part of each page still requires horizontal scrolling. A dedicated compact category chooser would reduce that travel.

## Reproducing the review

Capture the gallery without launching the browser or connecting to Ladybird. Leave out `--gallery` for every fixture. Each is rendered in light and dark appearances at 1280 × 860, 640 × 860 and the minimum window size. A GPU is required for PNG output.

```sh
./elaris shots --gallery --out target/shots/before
./elaris shots --gallery --baseline target/shots/before
```

Comparison allows 2 levels of difference per channel (`--tolerance 0` makes it exact), which absorbs most GPU differences, and writes a `.diff.png` for each mismatch. Compare images visually across machines with different fonts or operating systems. The committed samples are a review subset. Generate a complete reference directory before running an unfiltered comparison.

## Validation

macOS arm64 passed locked metadata, formatting, check, Clippy with warnings denied and the default test suite. The browser binary suite passed 803 tests with five ignored. The gallery focus test exercises both appearances with reduced motion. The palette test reads the AccessKit tree to check the command name, group and shortcut. Two full runs produced 100 matching PNGs. Linux arm64 passed `cargo check --locked --tests` in the repository's Docker image.

No live Ladybird page, Linux GUI, screen reader or GPU presentation trace was tested. The gallery also runs interactively in debug builds with `./elaris run --ui --gallery`. Full onboarding, platform-native menus, populated site permission flows and engine-backed Peek content still need visual coverage. The stock blank page remains empty in ordinary windows.

## Native performance comparison

These are macOS arm64 debug builds with the web engine disabled. Each launch opened Settings in a fresh profile. The order alternated between builds. The table uses four complete pairs after discarding a warm-up pair. The temporary log was unavailable when the review resumed, so the final unpaired sample was excluded.

| Median measurement | Before | After | Change |
| --- | ---: | ---: | ---: |
| Startup trace to first UI frame | 128.69 ms | 130.02 ms | +1.03% |
| Resident memory three seconds after launch | 148.77 MiB | 149.08 MiB | +0.20% |
| Four General settings captures | 1.009 s | 1.012 s | +0.35% |

The differences are smaller than run-to-run variation. This sample cannot establish a speed improvement or rule out a small regression. The capture measurement includes process startup, layout, offscreen GPU rendering, readback and PNG encoding. It does not establish interactive frame pacing. Concurrent changes to swipe routing were present in the later build.

| Pair | First frame in ms, before / after | RSS in MiB, before / after | Capture seconds, before / after |
| --- | --- | --- | --- |
| 1 | 138.515 / 159.201 | 148.516 / 149.531 | 1.00637 / 1.01426 |
| 2 | 132.688 / 127.836 | 148.438 / 148.609 | 1.01111 / 1.01032 |
| 3 | 123.564 / 132.204 | 149.031 / 148.625 | 1.01336 / 1.00898 |
| 4 | 124.699 / 126.995 | 155.234 / 157.922 | 1.00268 / 1.04839 |

To repeat, build each revision with `cargo build --locked`, use a fresh `ELARIS_DATA_DIR` per launch and enable `ELARIS_STARTUP_PERF=1` with an explicit `ELARIS_STARTUP_PERF_FILE`. Record `first_ui_frame_drawn` and sample the process with `ps -o rss= -p PID`. Time the already compiled browser test binary with `settings_screenshots --ignored`, `ELARIS_SETTINGS_ONLY=general` and a fresh output directory.
