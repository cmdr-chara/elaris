# Themes

A theme is the look of the window in a handful of choices: light or dark, a window colour (or a fade between two), an accent, glass and grain. Elaris derives every other colour from those, so text stays readable however a theme is edited.

Pick one in **Settings > Appearance > Themes**, or write your own in `theme.toml`. A space can wear a different theme from the rest of the window: open its editor and choose one under **Theme**. Swiping between spaces crossfades their backgrounds.

## `theme.toml`

`theme.toml` sits beside `config.toml` (Settings > Advanced > Open File shows where) and is created on first launch with every key explained. Edit it, then press **Reload** in Settings > Appearance.

```toml
default = "midnight"            # the theme for every space that doesn't pick its own

[themes.work]                   # your own theme; "work" is its id
name = "Work"
extends = "paper"               # start from another theme, then change what follows
mode = "light"                  # auto | light | dark
accent = "#3b82f6"              # blue, purple, pink, orange, green, gray, or #rrggbb
background = "#e8eefc"          # the window colour
background_strength = 80        # how much of it shows, 0-100
gradient_to = "#cfd9f7"         # fade to this colour, top to bottom
glass = true                    # see-through window where the system allows
glass_style = "frosted"         # frosted | liquid
tint = 30                       # colour over the glass, 0-100
grain = 10                      # film grain, 0 (off) to 100

[themes.work.overrides]         # pin single colours when the derived ones aren't right
text_muted = "#4b5575"
tab_active = "#ffffffcc"
```

Every key is optional; one you leave out keeps whatever lies beneath the theme. Colours are `#rgb`, `#rrggbb` or `#rrggbbaa`. The overridable colours are listed in the file's template. A mistake is reported (Settings > Advanced) and skipped; the rest of the file still applies.

A theme named like a preset replaces it, and may `extends` it to start from the original.

## Presets

`elaris` (the plain look from Appearance settings), `midnight`, `graphite`, `nord`, `aurora`, `sunset`, `forest`, `paper`, `rose` and `snow`. They are ordinary TOML under `crates/elaris-core/presets/`; copy one into `theme.toml` to start from it.

## How the look is built

From lowest to highest:

1. Built-in defaults.
2. `[appearance]` in `config.toml` (what Settings > Appearance and Customize edit).
3. The default theme, or the space's own theme, which *replaces* the default for that space.

`elaris` chooses nothing, so with it selected layer 2 is the look. Changing a setting that the active theme decides (say, the glass tint under Midnight) switches the default back to `elaris`, so your change shows instead of being silently overridden.

Increase Contrast still wins over any theme or pinned colour.

## Spaces

A space stores only a theme id. A theme that no longer exists falls back to the default. The interface's colours follow the space nearest the middle of the window while swiping; the window material, glass and grain follow the space you land on.
