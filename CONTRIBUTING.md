# Contributing to Elaris

## Get running

From the repository root, run `./elaris setup --ui --run` for interface work, or `./elaris setup --run` to run with Ladybird. See [Development setup](SETUP.md) for prerequisites and Docker alternatives. If a build fails for a reason that looks like your machine, run `./elaris doctor` first: it lists what is missing and how to fix it.

Most interface work needs no engine. `./elaris run --ui` launches the browser without Ladybird, and `./elaris run --ui --gallery` opens the [component gallery](docs/ui-design.md#component-gallery) to build a control on its own. Rebuilding after an edit takes a few seconds.

## Check your change

| When | Run |
| --- | --- |
| While editing | `./elaris check --fast` (formatting, type checking, architecture boundaries, source rules, CLI tests) |
| Before pushing | `./elaris check` (adds Clippy, browser tests and Elaris UI tests) |
| To match CI exactly | `./elaris check --ci` (adds the C++ formatting and Ladybird patch checks) |
| One step | `./elaris check --only clippy` (`--list` shows the names) |
| Visible UI change | `./elaris shots --baseline <earlier captures>`; see [Screenshots and comparisons](docs/ui-design.md#screenshots-and-comparisons) |

These run on the Rust version `rust-toolchain.toml` pins, the one CI installs, so a local pass on a host matches CI on that host. Linux-only code is only compiled on Linux. For C++ bridge changes, run `./elaris cpp-format` and `./elaris cpp-tidy` after configuring the bridge, then follow the [bridge test guide](bridge/README.md).

Routine CI links and runs the browser test binary. To check the separate UI-only application build, run `./elaris setup --ui --build` locally or manually run the **CI** workflow in GitHub Actions.

Explain what changed and how you checked it in your pull request. Mention which platforms you ran on and any limitations. Include screenshots for visible UI changes if useful.

## Keep pull requests easy to merge

- Keep each pull request focused. Put an Elaris UI framework change in its own commit so framework failures are separate from browser changes. The framework lives in `crates/` and builds with the browser; there is no separate checkout or pin. See [docs/ElarisUI.md](docs/ElarisUI.md).
- Use [Conventional Commits](https://www.conventionalcommits.org/): `feat(scope): ...`, `fix: ...`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`.
- Before merging, bring the PR up to date with `main` if it has moved and wait for **Verify UI source** and **Check** on macOS and both Linux architectures. For a visible UI change, also try the changed interaction in the app.

## Work in the right place

- `src/`: Rust application, UI, browser state, and engine-thread integration.
- `crates/`: shared Rust libraries. The domain crates (`elaris-core`, `-session`, `-commands`, ...) have no UI; `elaris-ui*` is the framework and has no browser knowledge.
- `bridge/`: Elaris's C ABI bridge to Ladybird.
- `tools/elaris_cli/`: the `./elaris` developer commands.

Keep browser state separate from Elaris UI rendering, and isolate platform-specific code under `src/platform/`. The [architecture boundaries](docs/architecture.md#boundaries) are checked automatically. Reuse existing Elaris UI APIs and avoid unrelated refactors. Keep ordinary `cargo run` working without Ladybird.

Ladybird follows the revision pinned by the repository. Don't edit `vendor/ladybird` directly; keep Elaris's integration and any documented compatibility patches in this repository. See [Architecture](docs/architecture.md), [Ladybird integration](docs/ladybird-embedding.md) and [moving the pin](#update-the-pinned-ladybird).

## Recipes

Each lists the places a change touches, found by following an existing example.

**A component.** Add it under `src/ui/components/` (shared controls) or beside the surface that owns it. Take colours, sizes and fonts from `src/ui/theme.rs` and the Elaris UI kit, never literal values. Add a `section` to `src/ui/gallery.rs` with one row per state, then check it with `./elaris run --ui --gallery` and `./elaris shots --gallery`.

**A keyboard command.** In `crates/elaris-commands/src/lib.rs`, add a `Shortcut` variant, its default in `DEFAULTS`, its menu title in `GROUPS` and its `config.toml` name in `NAMES`. Handle it in the `match shortcut` in `src/shortcuts.rs`. The crate's tests cover conflicts and the settings list; add the native menu item under `src/platform/macos/menu/` only if macOS needs one.

**A setting.** Follow `reduce_motion`. Add the field and its default to `Settings` in `crates/elaris-core/src/settings.rs`, a `SettingsChange` variant, the key in `config/load.rs` and `config/write.rs` (and `DEFAULT_CONFIG` in `config/mod.rs`), a setter on `AppState` in `src/app/settings_actions.rs`, and the control in the matching file under `src/ui/internal/settings/`. Describe the key in [docs/configuration.md](docs/configuration.md). Settings that need a restart or touch the engine say so in their row.

**A surface or page.** Add its state to `AppState` and its view under `src/ui/`; keep the view a function of state. Add a fixture and key to `src/app/tests/settings_shots.rs` so `./elaris shots` captures it in both appearances and at the minimum window size.

**Accessibility.** Every control needs an accessible name, the right role and a keyboard route; every new surface goes in the sweep in `src/app/tests/accessibility.rs`. Read [docs/accessibility.md](docs/accessibility.md) first, and say in your pull request whether you listened to the change with VoiceOver or Orca, not only whether tests pass.

**A log message.** Use `elaris_core::log::{warn, error, info, debug}` with a subsystem from `elaris_core::log::targets`. Say what failed and give identifiers or counts, never an address, title, search text or the name of a saved file. See [Diagnostics](docs/architecture.md#diagnostics).

## Update the pinned Ladybird

```sh
./elaris patches check --upstream   # would our patches still apply to upstream master?
./elaris pin --ladybird <ref>       # fetch the branch, tag or commit, pin it, and show each patch's status
./elaris patches refresh            # only if a patch applies with offset or fuzz
./elaris build --ladybird           # dependencies rebuild automatically; unchanged ones do not
./elaris check --ci
```

A patch that conflicts stops `pin`; fix it in `bridge/patches/` and run it again. [Ladybird security maintenance](docs/ladybird-security-maintenance.md) says when to bump and who reviews it. The engine's dependencies rebuild only when the pin, the patches, the vcpkg manifests or the C++ toolchain change.

## License

Elaris accepts contributions under [GPL-3.0-only](LICENSE), without a CLA or copyright assignment. Third-party components keep their own licenses. See [Trademarks](docs/TRADEMARKS.md) for branding guidance.
