# Configuration

Most preferences are in Settings. A few advanced ones are set only in `config.toml`. The file's location is listed in
[the architecture notes](architecture.md#storage-and-privacy). Settings → Advanced has **Open File** and **Reveal** for `config.toml`, **Reload** to apply
changes without restarting, and **Reset…** to restore every setting to its default after a confirmation.
Invalid entries are reported on the Settings
page and skipped; the rest of the file still applies.
See [profile migrations](profile-migrations.md) for how Elaris handles older or newer config files.

Looks and per-space colours live in `theme.toml`; see [Themes](themes.md).

## Clear browsing data on quit

Under **Settings → Privacy & security → Clear on quit**, select the categories Elaris
should clear at the end of a normal quit. Nothing is selected by default. Clearing cookies
and site data signs you out. Clearing history or finished download records does not remove
bookmarks, open tabs, or downloaded files. Closing one of several windows never triggers it.
Force quit and power loss can interrupt cleanup. Elaris reports an unconfirmed cleanup in
Privacy settings the next time it starts.

```toml
[privacy]
clear_on_quit = ["history", "cache"]
```

The available categories are `history`, `site_data`, `cache` and `download_history`.

## Downloads button

In **Settings → General → Downloads**, turn on **Hide idle Downloads button** to show it
only when the list has a download from this session. Finished history is still available
with **Command+Shift+J** on macOS or **Ctrl+J** on Linux by default.

```toml
[downloads]
hide_idle_button = true
```

## Page zoom

Set the default under **Settings → Site settings**. Zooming with the shortcut or zoom menu
remembers the level for the current HTTP(S) origin (scheme, host and port). The zoom chip stays
visible on pages with an override. **Reset Page Zoom** removes that site's override and returns
to the browser default. Pinch gestures don't save a zoom level.

Regular-window overrides are stored by origin in `[site_zoom]` in `config.toml`:

```toml
[site_zoom]
"https://example.com" = 120
```

Private windows start from the browser default and keep their own changes until the window closes.

## Toolbar buttons

Right-click the sidebar and choose **Customize Toolbar…**. The page turns into a
palette of buttons: drag one onto the toolbar to add it, drag a placed one to move it, and drag it
back to the palette to hide it. **Reset** brings back the defaults.

The toolbar has two areas: `start` is the row atop the sidebar and `end` is the row below the
tabs. Both are saved in `[toolbar]`:

```toml
[toolbar]
start = ["sidebar", "spacer", "back", "forward", "reload"]
end = ["downloads", "bookmarks", "spacer", "settings"]
```

The buttons are `sidebar`, `back`, `forward`, `reload`, `new_tab`, `downloads`, `bookmarks`,
`history` and `settings`, each listed once, plus `spacer`, which can repeat. Spacers split a sidebar
row into groups: the first group keeps to the row's start, the last to its end, and the spacers
share the room left over. Two spacers put the buttons between them in the center. Two spacers side
by side merge into one. A row takes buttons and spacers while it has room for them, and the sidebar
is never narrower than its rows need.

An area left out of the file keeps its default buttons, except those the other area lists. A button
listed in both areas stays in `start`.

A hidden sidebar always keeps its toggle atop the window. A mini window shows only back, forward
and reload.

## Custom search engines

Settings → Search adds and removes search engines. Each one is saved as a table under
`[search.engines]`, which you can also write by hand. Select an engine in Settings, the omnibox's
search engine menu, or `[search].engine`:

```toml
[search]
engine = "kagi"

[search.engines.kagi]
name = "Kagi"
url = "https://kagi.com/search?q=%s"
keyword = "k"

[search.engines.docs]
url = "https://docs.rs/releases/search?query=%s"
```

| Key | Required | Meaning |
|---|---|---|
| table key (`kagi`) | Yes | What `[search].engine` refers to. Letters, digits, `-` and `_`. It cannot reuse a built-in key: `duckduckgo`, `google`, `bing` or `brave`. |
| `url` | Yes | An `http` or `https` URL containing `%s`. Each `%s` becomes the URL-encoded query. |
| `name` | No | The name shown in menus. Defaults to the table key. |
| `keyword` | No | What to type before a space in the address bar to search with this engine. See [Search keywords](#search-keywords). |

Custom engines follow the built-in ones in menus, in the order they appear in the file. They show a
generic search glyph instead of a brand mark.

## Search keywords

Type an engine's keyword and a space in the address bar to search with that engine once: `k rust`
searches Kagi in the example above. The address bar shows the engine's name in place of the keyword.
Pasting the keyword and space, or committing them from an input method, works too. Deleting text
up to a space doesn't. Escape, Tab, or Backspace at the start of the query turns it back into
ordinary text.

The built-in engines start with `@g` (Google), `@b` (Bing), `@ddg` (DuckDuckGo) and `@br` (Brave).
Settings → Search changes any engine's keyword. Custom engines save theirs in their own table, and
built-in ones in `[search.keywords]`, where an empty string turns a keyword off:

```toml
[search.keywords]
google = "goo"
bing = ""
```

A keyword cannot contain spaces or `/`, or start with `>`. Capital letters make no difference. No two
engines can share one: in a hand-edited file the first is kept, custom engines before built-in ones,
and Settings reports the other. In this file, a keyword you set also takes over the same built-in
default. Settings refuses one a built-in engine still has, so clear that engine's keyword first.

## Linux page rendering

On Wayland, Elaris normally presents each page in a separate compositor layer. To draw pages through
Rune's GPU path instead, turn on **Draw pages in Rune** in Settings → Advanced, or set:

```toml
[linux]
rune_compositor = true
```

Elaris shows frames through the CPU instead, with no GPU sharing, when no Wayland compositor
answers or the desktop may run on a GPU that uses the proprietary NVIDIA driver. A hybrid laptop
still shares frames when Elaris finds that its desktop runs on the other GPU, and Ladybird paints on
that GPU. If Elaris can't tell which GPU the desktop uses, it assumes NVIDIA.

Pages are drawn in this order: the compositor layer, then Rune's GPU path, then the CPU. Elaris
falls back to the CPU when Vulkan does not start, the Compositor cannot share a GPU buffer, or Rune
cannot import one. It then shows a notice over the page, which you can close; it returns the next
time Elaris opens while the GPU is still unavailable.

The setting takes effect immediately. Rune still imports Ladybird's dmabuf frames, so this can
help with Wayland layer presentation issues; it does not disable GPU sharing.

## Keyboard shortcuts

Type `>` first in the address bar to list every action below, searchable by name, with its current
key beside it. Up and Down move, Enter runs, and
Escape, Tab, or Backspace on an empty search leave it.

Settings → Keyboard shortcuts lists every action with its keys. Click the keys, then press the new
chord: Backspace removes the action's keys, Escape or a click elsewhere cancels, and the reset button
restores the default. A chord that another action had moves to the one you're recording, and
Settings says which action lost it. While Settings is listening, the macOS menu bar's shortcut keys
pause, so a chord reaches the recorder instead of running its menu item.

Settings saves the result to `[keybindings]` and replaces that table, so comments inside it are not
kept. `[keybindings]` replaces the keys of any action listed below. Actions not listed keep their
defaults.

```toml
[keybindings]
new_tab = "mod+k"                          # one chord
toggle_sidebar = ["mod+shift+s", "mod+e"]  # several; menus show the first
copy_address = ""                          # no keys at all
```

A chord is `mod`, then optionally `shift` and `alt`, then one key, joined with `+`. `mod` is the
platform's shortcut modifier: Command on macOS and Control on Linux, so one file works on both.
`alt` (or `option`) is Option on macOS. Write the key unshifted, `[` rather than `{`, and the `+`
key as `plus`. Modifier names are case-insensitive. Chords that use `cmd` or `ctrl` are rejected,
so their meaning on another platform is never a surprise.

Overrides win: a chord you assign is removed from whichever action had it by default. These are
reported in Settings and skipped:

- an unknown action name;
- two actions claiming the same chord (the first in alphabetical order keeps it);
- a chord reserved for editing or the application: `mod` with `z`, `shift+z`, `x`, `c`, `v`, `a`
  or `q`, and on macOS `h` and `m`.

Escape, Control-Tab, and `mod+1` to `mod+8` (select a tab by position) are fixed. A chord you assign
to one of `mod+1` to `mod+8` takes precedence over tab selection.

| Action | Default |
|---|---|
| `new_window` | `mod+n` |
| `new_private_window` | `mod+shift+n` |
| `new_tab` | `mod+t` (shows or hides the omnibox for a new tab; the tab opens when an address is committed) |
| `reopen_closed_tab` | `mod+shift+t` |
| `open_file` | `mod+o` |
| `close_tab` | `mod+w` |
| `hibernate_tab` | `mod+alt+s` |
| `back_to_pinned_page` | `mod+shift+h` |
| `close_pinned_tab` | `mod+shift+w` |
| `toggle_pin` | `mod+shift+p` |
| `focus_address_bar` | `mod+l` |
| `copy_address` | `mod+shift+c` |
| `find` | `mod+f` |
| `find_next` | `mod+g` |
| `find_previous` | `mod+shift+g` |
| `reload` | `mod+r` |
| `reload_bypassing_cache` | `mod+shift+r` |
| `back` | `mod+[` |
| `forward` | `mod+]` |
| `zoom_in` | `mod+=`, `mod+shift+=` |
| `zoom_out` | `mod+-` |
| `reset_zoom` | `mod+0` |
| `previous_tab` | `mod+shift+[` |
| `next_tab` | `mod+shift+]` |
| `select_last_tab` | `mod+9` |
| `toggle_sidebar` | `mod+s` |
| `open_history` | `mod+y` on macOS, `mod+h` on Linux |
| `open_downloads` | `mod+shift+j` on macOS, `mod+j` on Linux |
| `open_settings` | `mod+,` |
| `bookmark_page` | `mod+d` |
| `bookmark_all_tabs` | `mod+shift+d` |
| `open_bookmarks` | `mod+alt+b` |
| `search_bookmarks` | `mod+shift+o` |
| `open_task_manager` | none |
| `add_split_pane` | `mod+\` |
| `add_split_pane_below` | `mod+shift+\` |
| `focus_next_pane` | `mod+alt+]` |
| `focus_previous_pane` | `mod+alt+[` |
| `move_pane_right` | `mod+alt+shift+]` |
| `move_pane_left` | `mod+alt+shift+[` |

Menus and the shortcut hints in Elaris's own menus follow the keymap after Reload config.toml.

## Editing bookmarks

Open the Bookmarks page and right-click a blank area for **Edit bookmarks.toml** and
**Reload bookmarks.toml**. Save in your editor, then reload to apply the changes in every
window. Restarting Elaris also reads the file.

`bookmarks.toml` lives beside `config.toml`. On upgrade, Elaris creates it from the old
`bookmarks.json` if the TOML file does not already exist. The original JSON stays in the
data folder as a backup. If it is invalid, Elaris starts a new bookmarks file and
shows a warning without modifying the JSON.

```toml
version = 1

[[bar]]
title = "Elaris"
url = "https://elarisbrowser.com/"

[[other]]
title = "Work"

[[other.children]]
title = "Rust documentation"
url = "https://doc.rust-lang.org/"
```

`[[bar]]` entries go in the Bookmarks Bar and `[[other]]` entries go in Other Bookmarks.
An entry without a URL is a folder. Keep its children directly after it and add another
`.children` for each level below it. The order in the file is the order in Elaris. IDs
are not required; Elaris may add optional timestamps and cached icons.

If reload reports an error, the current bookmarks stay in place and the file is left
untouched. If the file already changed on disk, reload before making browser edits.
If an external save lands during the browser's save, Elaris keeps the displaced file in
a private `bookmarks-recovery-*` folder beside `bookmarks.toml` and shows its location.
Use an editor that saves by replacing the file, or close Elaris before running a script
that writes directly into it. If the filesystem cannot safely swap files, Elaris refuses
the save.
After a successful browser edit, Elaris rewrites the file in its standard format, so
custom comments and spacing are not retained.
