// SPDX-License-Identifier: GPL-3.0-only

use super::components::browser_logo;
use super::{components, icons, theme};
use crate::app::{
    AppState,
    onboarding::{Setup, Step, Transfer},
};
use elaris_bookmark_import::Source;
use elaris_core::{
    address::SearchEngine,
    settings::{LAYOUT_PRESETS, LayoutPresetId, SidebarSide, TabLayout},
};
use elaris_ui::{
    Color, Cx, El, Pixels, Tx, col, el, icon, row, text,
    tok::{Family, TextStyle, space},
};

const WHITE: Color = Color::WHITE;
const WIDTH: f32 = theme::SETUP_CONTENT_WIDTH;

fn color(code: &str) -> Color {
    elaris_ui::color::hex(code).unwrap_or(WHITE)
}

fn ink() -> Color {
    color("#172044")
}
fn accent() -> Color {
    color("#1472e6")
}
fn label(value: &str, size: f32, weight: f32) -> El {
    let style = TextStyle::new(size, weight)
        .family(Family::Named("Allo Variable"))
        .optical_size(size.min(32.));
    text(value.to_owned()).font(style).color(WHITE)
}
fn heading(title: &str, size: f32) -> El {
    label(title, size, 670.)
}

fn smooth(p: f32, start: f32, end: f32) -> f32 {
    let t = span(p, start, end);
    t * t * (3. - 2. * t)
}

fn welcome(progress: f32) -> El {
    welcome_reveal(
        |index| {
            let start = 0.32 + index * 0.012;
            smooth(progress, start, start + 0.15)
        },
        smooth(progress, 0.84, 1.),
        |t| 1. - t,
    )
}

fn welcome_reveal(
    letter_progress: impl Fn(f32) -> f32,
    button: f32,
    lift: impl Fn(f32) -> f32,
) -> El {
    const TITLE: &str = "Welcome to Elaris";
    thread_local! {
        static RUN: elaris_ui::text::Run = elaris_ui::text::Run::new(TITLE);
    }
    let title = RUN.with(|run| {
        row()
            .key("welcome-title")
            .role("heading")
            .label(TITLE)
            .items_center()
            .children(TITLE.char_indices().map(|(at, letter)| {
                let t = letter_progress(at as f32);
                label(&letter.to_string(), 54., 670.)
                    .advance_in(run, at)
                    .color(WHITE)
                    .a11y_hidden()
                    .opacity(t)
                    .offset(0., 15. * lift(t))
                    .blur(if t > 0. { 9. * (1. - t) } else { 0. })
            }))
    });
    let t = button;
    let mut slot = el().size(84., 48.).center();
    if t > 0. {
        slot = slot.child(
            control("Get started", |s, tx| s.setup_step(Some(Step::Look), tx))
                .size(84., 48.)
                .radius(14.)
                .continuous_corners()
                .fill(WHITE.alpha(0.85))
                .hover_fill(WHITE)
                .focus_ring(2., 3., WHITE)
                .shadow(4., 12., ink().alpha(0.12))
                .child(icon(&icons::FORWARD, 23.).color(color("#3546d4")))
                .opacity(t)
                .offset(0., 16. * lift(t))
                .blur(10. * (1. - t)),
        );
    }
    col().items_center().gap(28.).child(title).child(slot)
}

fn detail(value: &str) -> El {
    label(value, 15., 460.).color(WHITE.alpha(0.8))
}

fn status_text(value: &str) -> El {
    col()
        .key("setup-status")
        .w(WIDTH)
        .max_h(48.)
        .scroll(elaris_ui::ScrollSpec::default())
        .child(
            detail(value)
                .align(elaris_ui::Align::Center)
                .w(WIDTH)
                .wrap(),
        )
}

fn panel(content: El) -> El {
    content
        .radius(18.)
        .continuous_corners()
        .fill(WHITE.alpha(0.085))
        .border(1., WHITE.alpha(0.14))
        .shadow(5., 18., ink().alpha(0.055))
}

fn control(name: &str, action: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    row()
        .key(format!("setup-{name}"))
        .role("button")
        .label(name)
        .focusable(true)
        .focus_ring(2., 3., accent())
        .cursor(elaris_ui::Cursor::Pointer)
        .center()
        .press_brightness(0.94)
        .press_scale(theme::SETUP_PRESS_SCALE)
        .on_press_tx(move |s: &mut AppState, tx| {
            if s.setup.as_ref().is_none_or(|setup| setup.finishing) {
                return;
            }
            action(s, tx)
        })
}

fn sidebar_width() -> f32 {
    STAGE.with(|stage| (stage.get().window.0 * 0.35).clamp(252., 320.))
}

fn sidebar_action(
    caption: &str,
    primary: bool,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    control(caption, action)
        .size(sidebar_width() - 48., 36.)
        .radius(18.)
        .fill(if primary {
            accent()
        } else {
            WHITE.alpha(0.065)
        })
        .border(1., WHITE.alpha(0.13))
        .hover_fill(if primary {
            color("#2884f4")
        } else {
            WHITE.alpha(0.14)
        })
        .child(label(caption, 14., 640.))
}

fn primary(caption: &str, next: Option<Step>) -> El {
    sidebar_action(caption, true, move |s, tx| s.setup_step(next, tx))
}

fn planet(width: f32) -> El {
    thread_local! {
        static LOGO: Pixels = elaris_ui::image::svg_rgba(
            include_bytes!("../../assets/brand-kit/logo/logo.svg"), 512,
        )
        .map(|(w, h, bytes)| Pixels::from_rgba(w, h, bytes))
        .unwrap_or_else(|_| Pixels::new());
    }
    LOGO.with(|image| {
        el().size(width, width * 779. / 1146.)
            .pixels(image)
            .a11y_hidden()
    })
}

fn app_icon(width: f32) -> El {
    thread_local! {
        static ICON: Pixels = elaris_ui::image::png_rgba8(include_bytes!(
            "../../assets/brand-kit/apple/Icon Exports/Icon-iOS-Default-512@1x.png"
        ))
        .map(|image| Pixels::from_rgba(image.width(), image.height(), image.into_raw()))
        .unwrap_or_else(|_| Pixels::new());
    }
    ICON.with(|image| el().size(width, width).pixels(image).a11y_hidden())
}

fn choice_row<T: Copy + PartialEq + 'static>(
    title: &str,
    current: T,
    options: [(T, &str); 2],
    select: fn(&mut AppState, T),
) -> El {
    let choices = row()
        .role("radiogroup")
        .label(title)
        .padding(4.)
        .radius(13.)
        .fill(ink().alpha(0.1))
        .children(options.map(|(value, name)| {
            let active = value == current;
            control(name, move |s, _| select(s, value))
                .role("radio")
                .checked(active)
                .size(108., 32.)
                .radius(10.)
                .fill(WHITE.alpha(if active { 0.2 } else { 0. }))
                .hover_fill(WHITE.alpha(if active { 0.24 } else { 0.12 }))
                .child(label(name, 14., if active { 650. } else { 490. }))
        }));
    look_row(title, choices)
}

fn look_row(title: &str, choices: El) -> El {
    row()
        .size(WIDTH, 56.)
        .px(16.)
        .items_center()
        .justify_between()
        .child(label(title, 15., 590.))
        .child(choices)
}

fn layout_options(state: &AppState) -> El {
    let settings = &state.settings;
    let theme = theme::for_settings(settings, false);
    let current = state.layout_preset();
    let presets = LAYOUT_PRESETS
        .iter()
        .filter(|p| p.tab_layout == settings.tab_layout);
    let count = presets.clone().count() as f32;
    let width = (WIDTH + 12.) / count - 12.;
    row()
        .role("radiogroup")
        .label("Layout")
        .gap(12.)
        .children(presets.map(|preset| {
            let id = preset.id;
            let active = current == Some(id);
            let name = match id {
                LayoutPresetId::Horizontal | LayoutPresetId::Vertical => "Standard",
                _ => preset.label,
            };
            let sketch = super::internal::layout_sketch(
                &theme,
                preset,
                settings.sidebar_side,
                settings.page_style,
            );
            panel(control(name, move |s, _| s.set_layout_preset(id)))
                .role("radio")
                .checked(active)
                .w(width)
                .py(10.)
                .fill(WHITE.alpha(if active { 0.16 } else { 0.07 }))
                .hover_fill(WHITE.alpha(0.18))
                .border(
                    if active { 2. } else { 1. },
                    if active { accent() } else { WHITE.alpha(0.16) },
                )
                .child(
                    col()
                        .w(width - 20.)
                        .items_center()
                        .gap(8.)
                        .child(sketch)
                        .child(
                            row()
                                .items_center()
                                .gap(6.)
                                .child(radio_mark(active))
                                .child(label(name, 14., 560.)),
                        ),
                )
        }))
}

fn switch_row(
    state: &AppState,
    cx: &mut Cx<AppState>,
    name: &'static str,
    copy: El,
    read: fn(&AppState) -> bool,
    set: fn(&mut AppState, bool, &mut Tx),
) -> El {
    let change = move |state: &mut AppState, next: bool, tx: &mut Tx| {
        if state.setup.as_ref().is_some_and(|setup| !setup.finishing) {
            set(state, next, tx);
        }
    };
    let mut kit = theme::for_settings(&state.settings, true).kit(ink());
    kit.c.bg_accent = accent();
    kit.c.layer_04 = WHITE.alpha(0.24);
    let switch =
        components::controls::switch(state, cx, &kit, format!("setup-{name}"), name, read, change);
    row()
        .key(format!("setup-row-{name}"))
        .center_y()
        .justify_between()
        .gap(space::S3)
        .cursor(elaris_ui::Cursor::Pointer)
        .on_background_press_tx(move |state: &mut AppState, tx| change(state, !read(state), tx))
        .child(copy)
        .child(switch)
}

fn preferences(state: &AppState, cx: &mut Cx<AppState>) -> El {
    use SearchEngine::*;
    let mut engines = col()
        .role("radiogroup")
        .label("Search engine")
        .padding(4.)
        .radius(13.)
        .fill(ink().alpha(0.065));
    for pair in [[Google, DuckDuckGo], [Brave, Bing]] {
        let mut choices = row();
        for engine in pair {
            let selected = state.settings.search_engine == engine;
            let mut item = control(engine.label(&[]), move |s, _| s.set_search_engine(engine))
                .role("radio")
                .checked(selected)
                .size((WIDTH - 48.) / 2., 36.)
                .radius(10.)
                .hover_fill(WHITE.alpha(0.12));
            if selected {
                item = item
                    .fill(WHITE.alpha(0.2))
                    .shadow(1., 4., ink().alpha(0.13));
            }
            choices = choices.child(item.child(label(
                if engine == Brave {
                    "Brave"
                } else {
                    engine.label(&[])
                },
                14.,
                if selected { 650. } else { 490. },
            )));
        }
        engines = engines.child(choices);
    }
    let toggle = switch_row(
        state,
        cx,
        "Content blocking",
        col()
            .gap(2.)
            .child(label("Content blocking", 16., 610.))
            .child(detail("Use Elaris Shields to block ads and trackers.")),
        |s| s.settings.content_blocking.enabled,
        |s, next, tx| {
            if !s.reduced_motion() {
                tx.animated();
                tx.motion(theme::SIDEBAR_TOGGLE);
            }
            s.set_content_blocking(next);
        },
    )
    .w(WIDTH - 40.);
    let settings = panel(
        col()
            .w(WIDTH)
            .padding(20.)
            .gap(17.)
            .child(
                col()
                    .gap(10.)
                    .child(label("Search engine", 16., 610.))
                    .child(engines),
            )
            .child(el().w_full().h(1.).fill(WHITE.alpha(0.12)))
            .child(toggle),
    );
    let privacy = row()
        .items_center()
        .gap(6.)
        .child(icon(&icons::LOCK, 15.).color(color("#b9deff")))
        .child(detail("Private windows never save browsing history."));
    page(
        "Browse your way",
        "Choose how you search and what gets blocked.",
        col().items_center().gap(18.).child(settings).child(privacy),
        Step::Look,
        primary("Continue", Some(Step::Bookmarks)),
    )
}

fn accent_swatches(state: &AppState) -> El {
    use elaris_core::appearance::AccentColor;
    let mut swatches = row().role("radiogroup").label("Accent colour").gap(10.);
    for accent in AccentColor::ALL {
        let selected = state.settings.accent() == elaris_core::appearance::Accent::Named(accent);
        let swatch = theme::accent_color(accent);
        swatches = swatches.child(
            control(accent.label(), move |s, tx| {
                if !s.reduced_motion() {
                    tx.animated();
                    tx.motion(theme::SIDEBAR_TOGGLE);
                }
                s.set_accent_color(accent)
            })
            .role("radio")
            .checked(selected)
            .size(36., 36.)
            .radius(18.)
            .border(if selected { 2. } else { 0. }, swatch)
            .hover_fill(WHITE.alpha(0.6))
            .child(
                el().size(26., 26.)
                    .radius(13.)
                    .fill(swatch)
                    .scale(if selected { 0.82 } else { 1. }),
            ),
        );
    }
    swatches
}

fn look(state: &AppState) -> El {
    let settings = &state.settings;
    let tabs = choice_row(
        "Tabs",
        settings.tab_layout,
        TabLayout::ALL.map(|layout| (layout, layout.label())),
        |s, layout| {
            if layout != s.settings.tab_layout {
                s.set_layout_preset(match layout {
                    TabLayout::Vertical => LayoutPresetId::Vertical,
                    TabLayout::Horizontal => LayoutPresetId::Horizontal,
                });
            }
        },
    );
    let detail = match settings.tab_layout {
        TabLayout::Vertical => Some(choice_row(
            "Sidebar",
            settings.sidebar_side,
            SidebarSide::ALL.map(|side| (side, side.label())),
            AppState::set_sidebar_side,
        )),
        TabLayout::Horizontal if !state.compact_tabs() => Some(choice_row(
            "Tab style",
            settings.horizontal_connected_tabs,
            [(false, "Separate"), (true, "Connected")],
            AppState::set_horizontal_connected_tabs,
        )),
        TabLayout::Horizontal => None,
    };
    let choices = col()
        .gap(12.)
        .child(panel(tabs))
        .child(layout_options(state))
        .child(panel(
            col()
                .children(detail)
                .child(look_row("Accent colour", accent_swatches(state))),
        ));
    page(
        "Make Elaris yours",
        "Choose a tab layout and an accent colour.",
        choices,
        Step::Welcome,
        primary("Continue", Some(Step::Preferences)),
    )
}

fn radio_mark(active: bool) -> El {
    let mark = el()
        .size(15., 15.)
        .center()
        .radius(8.)
        .border(1., WHITE.alpha(0.25));
    if active {
        mark.fill(accent())
            .child(icon(&icons::CHECK, 11.).color(WHITE))
    } else {
        mark
    }
}

fn default_browser(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let is_default = state.is_known_default_browser();
    let choice = if is_default {
        row()
            .items_center()
            .gap(space::S2)
            .child(radio_mark(true))
            .child(label("Elaris is your default browser", 16., 600.))
    } else {
        let name = "Make Elaris my default browser";
        let toggle = switch_row(
            state,
            cx,
            name,
            label(name, 16., 610.),
            |s| s.setup.as_ref().is_some_and(|setup| setup.make_default),
            |s, next, _| {
                if let Some(setup) = s.setup.as_mut() {
                    setup.make_default = next;
                }
            },
        )
        .size(WIDTH, 68.)
        .px(20.);
        panel(toggle).hover_fill(WHITE.alpha(0.18))
    };
    let mut body = col()
        .items_center()
        .gap(20.)
        .child(app_icon((cx.window_size().1 - 382.).clamp(88., 128.)))
        .child(choice);
    if !is_default && let Some(error) = &state.default_browser_error {
        body = body.child(status_text(error));
    }
    page(
        "You’re all set",
        if is_default {
            "Your next tab is ready."
        } else {
            "Open links from other apps in Elaris. You can change this later."
        },
        body,
        Step::Bookmarks,
        primary("Start browsing", None),
    )
}

fn logo_id(source: Source) -> String {
    format!("setup-logo-{}", source.label())
}

fn source_tile(source: Source, selected: bool, fg: Color, tint: Color) -> El {
    let mark = el()
        .size(19., 19.)
        .radius(10.)
        .center()
        .border(1.5, fg.alpha(0.24));
    let mark = if selected {
        mark.fill(tint).child(icon(&icons::CHECK, 13.).color(WHITE))
    } else {
        mark
    };
    control(source.label(), move |s, tx| {
        if let Some(setup) = &mut s.setup {
            tx.instant();
            setup.selected = (setup.selected != Some(source)).then_some(source);
        }
    })
    .checked(selected)
    .size(theme::SETUP_TILE_WIDTH, theme::SETUP_TILE_HEIGHT)
    .px(16.)
    .justify_between()
    .radius(24.)
    .continuous_corners()
    .fill(if selected {
        tint.alpha(0.16)
    } else {
        fg.alpha(0.055)
    })
    .border(1., if selected { tint } else { fg.alpha(0.09) })
    .hover_fill(if selected {
        tint.alpha(0.23)
    } else {
        fg.alpha(0.11)
    })
    .focus_ring(2., 2., tint)
    .child(
        row()
            .items_center()
            .gap(14.)
            .child(
                browser_logo::view(source, theme::SETUP_TILE_LOGO)
                    .key(logo_id(source))
                    .matched(logo_id(source)),
            )
            .child(label(source.label(), 17., 520.).color(fg)),
    )
    .child(mark)
}

fn import_picker(state: &AppState, setup: &Setup, cx: &mut Cx<AppState>) -> El {
    let h = cx.window_size().1;
    let fg = WHITE;
    let tint = accent();
    let inner = sidebar_width() - 48.;
    let mut list = col()
        .role("group")
        .label("Browsers")
        .items_center()
        .gap(space::S3);
    let count = setup.sources.len() as f32;
    if setup.sources.is_empty() {
        list = list
            .child(heading("No other browsers found", 18.).color(fg))
            .child(
                label("Import a file later in Settings → Bookmarks.", 14., 470.)
                    .color(fg.alpha(0.8)),
            );
    } else {
        list = list.children(
            setup
                .sources
                .iter()
                .map(|&source| source_tile(source, setup.selected == Some(source), fg, tint)),
        );
        if count * (theme::SETUP_TILE_HEIGHT + space::S3) > h - 80. {
            list = list
                .key("setup-sources")
                .size(theme::SETUP_TILE_WIDTH + 32., h - 80.)
                .py(8.)
                .scroll(elaris_ui::ScrollSpec::default())
                .scroll_edge_fade(8.);
        }
    }
    let selected = setup.import_selection().is_some();
    let caption = if selected { "Import" } else { "Skip" };
    let action = sidebar_action(caption, selected, AppState::setup_confirm_import);
    if let Some(source) = setup.selected {
        let mut switches = col()
            .child(
                switch_row(
                    state,
                    cx,
                    "Bookmarks",
                    label("Bookmarks & folders", 13., 520.),
                    |s| s.setup.as_ref().is_some_and(|s| s.options.bookmarks),
                    |s, on, _| {
                        if let Some(setup) = &mut s.setup {
                            setup.options.bookmarks = on;
                        }
                    },
                )
                .size(inner, 38.),
            )
            .child(
                switch_row(
                    state,
                    cx,
                    "Include open tabs",
                    label("Open tabs", 13., 520.),
                    |s| s.setup.as_ref().is_some_and(|s| s.options.tabs),
                    |s, on, _| {
                        if let Some(setup) = &mut s.setup {
                            setup.options.tabs = on;
                        }
                    },
                )
                .size(inner, 38.),
            );
        if source != Source::Ardia {
            switches = switches.child(
                switch_row(
                    state,
                    cx,
                    "Include browsing history",
                    label("Recent history", 13., 520.),
                    |s| s.setup.as_ref().is_some_and(|s| s.options.history),
                    |s, on, _| {
                        if let Some(setup) = &mut s.setup {
                            setup.options.history = on;
                        }
                    },
                )
                .size(inner, 38.),
            );
        }
        split_page(
            &format!("Import from {}", source.label()),
            switches,
            list,
            Step::Preferences,
            action,
        )
    } else {
        page(
            "Make it easier\nto switch",
            "Import bookmarks, folders, open tabs and recent history. Passwords and signed-in sessions stay in your old browser.",
            list,
            Step::Preferences,
            action,
        )
    }
}

/// The chosen browser's logo on the left hands a stream of bookmarks to Elaris on the right.
fn transfer_stage(state: &AppState, transfer: &Transfer) -> El {
    let import = &state.bookmark_import;
    let source = transfer.source;
    let e = transfer.elapsed;
    let reduced = state.reduced_motion();
    // Seconds since the outcome showed.
    let after = transfer.landed.map(|at| if reduced { 1e3 } else { e - at });
    let failed = after.is_some() && import.status.as_ref().is_some_and(|s| s.failed);
    let arrived = after.filter(|_| !failed);
    let complete = arrived.is_some();
    let gap = theme::SETUP_TRANSFER_GAP;

    // The source bobs as it sends, settles once done, and shakes off a failed read.
    let mut logo_dx = 0.;
    let mut logo_dy = if after.is_none() && !reduced {
        (e * 3.2).sin() * 3.
    } else {
        0.
    };
    if let (true, Some(t)) = (failed, after) {
        let k = (1. - t / 0.5).max(0.);
        logo_dx = (t * 42.).sin() * 7. * k;
        logo_dy = 0.;
    }
    let sender = if complete {
        el().size(0., 0.)
    } else {
        browser_logo::view(source, theme::SETUP_TRANSFER_LOGO)
            .key(logo_id(source))
            .matched(logo_id(source))
            .offset(logo_dx, logo_dy)
    };

    // Bookmarks travel along an arc: a ribbon of dots that thins out once the read has ended.
    let stream_out = after.map_or(0., |t| ease_out(span(t, 0., 0.35)));
    let mut path = el().size(if complete { 0. } else { gap }, theme::SETUP_TRANSFER_LOGO);
    if !reduced && stream_out < 1. {
        for i in 0..theme::SETUP_TRANSFER_DOTS {
            let phase = (e * 0.62 + i as f32 / theme::SETUP_TRANSFER_DOTS as f32).fract();
            let x = phase * gap;
            let lift = (phase * std::f32::consts::PI).sin();
            let size = 4. + 3. * lift;
            path = path.child(
                el().absolute(
                    x - size / 2.,
                    theme::SETUP_TRANSFER_LOGO / 2. - size / 2. - 22. * lift,
                )
                .size(size, size)
                .radius(size / 2.)
                .fill(accent())
                .opacity(lift * (1. - stream_out)),
            );
        }
    }

    // Elaris swells as the last bookmarks land, with a ring rippling out of it.
    let pulse = arrived.map_or(0., |t| (std::f32::consts::PI * span(t, 0., 0.5)).sin());
    let ring = arrived.map_or(0., |t| ease_out(span(t, 0., 0.9)));
    let size = theme::SETUP_TRANSFER_LOGO;
    let receiver = el()
        .size(size * 1.3, size)
        .center()
        .child(
            el().absolute(0., 0.).size(size * 1.3, size).center().child(
                el().size(size, size)
                    .radius(size / 2.)
                    .border(2., accent().alpha(0.6 * (1. - ring)))
                    .scale(0.9 + 0.6 * ring)
                    .opacity(if arrived.is_some() { 1. } else { 0. }),
            ),
        )
        .child(app_icon(size).scale(1. + 0.1 * pulse))
        .child(if complete {
            el().absolute(size * 0.98, size * 0.03)
                .size(24., 24.)
                .radius(12.)
                .fill(accent())
                .center()
                .child(icon(&icons::CHECK, 14.).color(WHITE))
        } else {
            el()
        });

    let caption = match (after, &import.status) {
        (Some(_), Some(status)) => status_text(&status.message),
        (Some(_), None) => detail("Import complete"),
        _ => detail(&format!("Importing from {}…", source.label())),
    };
    let mut info = col().items_center().gap(space::S2).w(WIDTH).child(caption);
    if after.is_some() && import.status.as_ref().is_some_and(|s| s.needs_disk_access) {
        info = info.child(
            control("Open Full Disk Access", |s, _| {
                s.open_disk_access_settings()
            })
            .child(label("Open Full Disk Access", 14., 600.).color(color("#b9deff"))),
        );
    }
    if after.is_some() && import.status.as_ref().is_some_and(|s| s.dia_export) {
        info = info.child(
            control("Choose Dia tab export", AppState::import_dia_tabs)
                .h(30.)
                .child(label("Choose Dia tab export…", 14., 560.).color(color("#b9deff"))),
        );
    }
    if failed {
        info = info.child(
            control(
                "Import from another browser",
                AppState::setup_import_another,
            )
            .h(30.)
            .child(label("Import from another browser", 14., 560.).color(color("#b9deff"))),
        );
    }
    col()
        .items_center()
        .gap(space::S6)
        .child(
            row()
                .items_center()
                .child(sender)
                .child(path)
                .child(receiver),
        )
        .child(info)
}

fn bookmarks(state: &AppState, setup: &Setup, cx: &mut Cx<AppState>) -> El {
    let Some(transfer) = &setup.transfer else {
        return import_picker(state, setup, cx);
    };
    let status = state.bookmark_import.status.as_ref();
    let completed = transfer.landed.is_some() && !status.is_some_and(|s| s.failed);
    let partial = completed && status.is_some_and(|s| s.partial);
    let body = transfer_stage(state, transfer);
    page(
        if partial {
            "Some items didn’t transfer"
        } else if completed {
            "Import complete"
        } else {
            "Bring your browser with you"
        },
        if completed {
            "You can import more later in Settings → Bookmarks."
        } else {
            "You can continue setting up Elaris at any time."
        },
        body,
        Step::Preferences,
        primary("Continue", Some(Step::DefaultBrowser)),
    )
}

fn layer() -> El {
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
}
fn mesh() -> Pixels {
    const GRID: [[u32; 5]; 4] = [
        [0x395694, 0x1b2d65, 0x171f53, 0x323597, 0x5e5dfb],
        [0x253c78, 0x15244f, 0x121943, 0x252779, 0x494bd1],
        [0x4278c5, 0x243e82, 0x192458, 0x191e56, 0x2c3188],
        [0x76b4fb, 0x426eca, 0x283f85, 0x202762, 0x171d4f],
    ];
    let mut rgba = Vec::with_capacity(160 * 100 * 4);
    for y in 0..100 {
        for x in 0..160 {
            let u = x as f32 / 159.;
            let v = y as f32 / 99.;
            let x = (4. * u + 0.44 * (v * 5. + u * 3.).sin()).clamp(0., 3.999);
            let y = (3. * v + 0.38 * (u * 6. - v * 2.).sin()).clamp(0., 2.999);
            let (i, j) = (x as usize, y as usize);
            let (fx, fy) = (smooth(x.fract(), 0., 1.), smooth(y.fract(), 0., 1.));
            for shift in [16, 8, 0] {
                let sample = |c: u32| ((c >> shift) & 255u32) as f32;
                let line = |row: [u32; 5]| sample(row[i]) * (1. - fx) + sample(row[i + 1]) * fx;
                rgba.push((line(GRID[j]) * (1. - fy) + line(GRID[j + 1]) * fy).round() as u8);
            }
            rgba.push(255);
        }
    }
    Pixels::from_rgba(160, 100, rgba)
}

fn welcome_sky(scale: f32, p: f32) -> El {
    thread_local! {
        static MESH: Pixels = mesh();
    }
    let drift = smooth(p, 0., 1.);
    let mut sky = col()
        .w_full()
        .h_full()
        .center()
        .child(MESH.with(|pixels| layer().pixels(pixels).a11y_hidden()));
    for (center, radii, tint) in [
        (
            [0.02 + 0.22 * drift, 0.26 + 0.64 * drift],
            [340., 245.],
            "#bbd9fc",
        ),
        (
            [0.93 - 0.32 * drift, 0.85 - 0.75 * drift],
            [290., 235.],
            "#5e5dfb",
        ),
    ] {
        let light = color(tint);
        sky = sky.child(layer().radial_gradient(
            center,
            radii,
            [
                (0., light.alpha(0.36)),
                (0.5, light.alpha(0.14)),
                (1., Color::TRANSPARENT),
            ],
        ));
    }
    sky.child(components::grain::layer(true, 30, scale))
}

#[cfg(elaris_ui = "macos")]
fn launch_view(scale: f32, frame: f32) -> El {
    use elaris_ui::{ElementShader, ShaderSpec};
    thread_local! {
        static LAUNCH: ShaderSpec = ShaderSpec::new(include_str!("onboarding/launch.wgsl"));
    }
    let shader = LAUNCH.with(|spec| ElementShader::new(spec).uniform_f32(frame));
    let sky = el()
        .w_full()
        .h_full()
        .child(welcome_sky(scale, 1.).cache())
        .shader(shader)
        .opacity(smooth(frame, 0., 82.));
    let mut root = col()
        .key("onboarding")
        .w_full()
        .h_full()
        .center()
        .instant_changes()
        .child(layer().child(sky));
    if (263. ..406.).contains(&frame) {
        let rise = smooth(frame, 263., 319.);
        let exit = smooth(frame, 389., 406.);
        let y = 168. * (-(frame - 266.).max(0.) / 20.).exp();
        root = root.child(
            layer().center().child(
                planet(148.)
                    .offset(0., y - 22. * smooth(frame, 306., 406.) - 34. * exit)
                    .opacity(rise * (1. - exit))
                    .blur(9. * (1. - rise + exit)),
            ),
        );
    }
    if frame >= 266. {
        root = root.child(el().absolute(0., 0.).w_full().h(42.).window_drag());
    }
    root.child(welcome_reveal(
        |index| {
            let start = 442. + 1.85 * index;
            smooth(frame, start, start + 56.)
        },
        smooth(frame, 540., 600.),
        |t| 7.5 * (1. - t).powi(2),
    ))
}

fn glass(cx: &Cx<AppState>, finishing: bool) -> El {
    let base = col().w_full().h_full().center().fill(color("#5e6163"));
    if cx.system_reduced_transparency() || !theme::glass_supported() {
        return base;
    }
    let base = if finishing {
        base.fill(color("#303136"))
    } else if cfg!(elaris_ui = "macos") {
        base.system_material(elaris_ui::SystemMaterial::Sidebar)
    } else {
        base.fill(Color::TRANSPARENT)
            .system_material(elaris_ui::SystemMaterial::Sidebar)
    };
    base.child(layer().fill(color("#171a20").alpha(if cx.system_dark() { 0.28 } else { 0.62 })))
}

pub(super) fn view(state: &AppState, setup: &Setup, cx: &mut Cx<AppState>) -> El {
    let scale = cx.env().scale;
    let window = cx.window_size();
    #[cfg(elaris_ui = "macos")]
    if setup.intro()
        && let Some(launch) = &setup.launch
        && !cx.is_reduced_motion()
    {
        return launch_view(scale, launch.frame);
    }
    let p = setup.progress;
    let intro = if setup.intro() { p } else { 1. };
    let mut root = if setup.step == Step::Welcome {
        welcome_sky(scale, intro)
    } else {
        glass(cx, setup.finishing)
    };
    if !setup.finishing && !setup.intro() && p < 0.68 {
        let fade = 1. - smooth(p, 0., 0.68);
        if setup.previous == Some(Step::Welcome) {
            root = root.child(
                welcome_sky(scale, 1.)
                    .absolute(0., 0.)
                    .cache()
                    .layer_opacity(fade),
            );
        } else if setup.step == Step::Welcome && setup.previous.is_some() {
            root = root.child(glass(cx, false).absolute(0., 0.).opacity(fade));
        }
    }
    root = root.child(el().absolute(0., 0.).w_full().h(42.).window_drag());
    if intro < 0.30 {
        let rise = smooth(intro, 0., 0.15);
        let exit = smooth(intro, 0.19, 0.30);
        root = root.child(
            layer().center().child(
                planet(132.)
                    .offset(0., 32. * (1. - rise) - 18. * exit)
                    .scale(0.84 + 0.16 * rise)
                    .blur(6. * (1. - rise + exit))
                    .opacity(rise * (1. - exit)),
            ),
        );
    }
    let (step, outgoing, blend) = match setup.previous {
        Some(old) if !setup.finishing && old != Step::Welcome && setup.step != Step::Welcome => {
            let swap = 0.18;
            if p < swap {
                (old, true, 1. - smooth(p, 0., swap))
            } else {
                (setup.step, false, ease_out(span(p, swap, 0.86)))
            }
        }
        _ if setup.finishing || setup.intro() => (setup.step, false, 1.),
        _ => (setup.step, false, ease_out(span(p, 0., 0.64))),
    };
    let other = if outgoing {
        Some(setup.step)
    } else {
        setup.previous.filter(|&old| old != Step::Welcome)
    };
    STAGE.set(Stage {
        blend,
        window,
        step,
        other,
    });
    let mut body = || match step {
        Step::Welcome if setup.intro() => welcome(intro),
        Step::Welcome => morph(welcome(1.), 0.98),
        Step::Look => look(state),
        Step::Preferences => preferences(state, cx),
        Step::DefaultBrowser => default_browser(state, cx),
        Step::Bookmarks => bookmarks(state, setup, cx),
    };
    if setup.finishing {
        return reveal(root, body, p, window, state.sidebar_on_right());
    }
    let content = body();
    root.key("onboarding")
        .frame_motion(elaris_ui::Anim::INSTANT)
        .child(if outgoing { content.inert() } else { content })
}

#[derive(Clone, Copy)]
struct Stage {
    blend: f32,
    step: Step,
    other: Option<Step>,
    window: (f32, f32),
}

thread_local! {
    static STAGE: std::cell::Cell<Stage> = const {
        std::cell::Cell::new(Stage { blend: 1., window: theme::SETUP_SIZE, step: Step::Welcome, other: None })
    };
}

fn morph(child: El, scale: f32) -> El {
    let t = STAGE.get().blend;
    child.opacity(t).scale(scale + (1. - scale) * t)
}

fn page(title: &str, subtitle: &str, body: El, back: Step, forward: El) -> El {
    let text = label(subtitle, 14., 500.)
        .color(WHITE.alpha(0.82))
        .w(sidebar_width() - 48.)
        .wrap();
    split_page(title, text, body, back, forward)
}

fn step_glyph(step: Step, amount: f32) -> El {
    let symbol = match step {
        Step::Welcome | Step::Look => &icons::PALETTE,
        Step::Preferences => &icons::SEARCH,
        Step::Bookmarks => &icons::DOWNLOAD,
        Step::DefaultBrowser => &icons::CHECK,
    };
    icon(symbol, 22.)
        .color(WHITE)
        .opacity(amount)
        .scale(1. - (1. - theme::GLYPH_MORPH_SCALE) * (1. - amount))
        .blur(theme::GLYPH_MORPH_BLUR * (1. - amount))
}

fn split_page(title: &str, details: El, body: El, back: Step, forward: El) -> El {
    let Stage {
        window: (w, h),
        blend,
        step,
        other,
    } = STAGE.get();
    let side = sidebar_width();
    let inner = side - 48.;
    let amount = if other.is_some() {
        0.5 + 0.5 * blend
    } else {
        blend
    };
    let mut badge = el()
        .key("setup-step-badge")
        .size(34., 34.)
        .radius(17. - 8. * blend)
        .continuous_corners()
        .center()
        .gradient(color("#042273"), color("#087cca"))
        .child(step_glyph(step, amount));
    if let Some(other) = other
        && amount < 1.
    {
        badge = badge.child(layer().center().child(step_glyph(other, 1. - amount)));
    }
    let previous = control("Back", move |s, tx| s.setup_step(Some(back), tx))
        .size(32., 32.)
        .radius(16.)
        .fill(WHITE.alpha(0.075))
        .hover_fill(WHITE.alpha(0.17))
        .child(icon(&icons::BACK, 16.).color(WHITE));
    let info = col()
        .gap(14.)
        .child(
            row()
                .w(inner)
                .items_center()
                .justify_between()
                .child(badge)
                .child(previous),
        )
        .child(morph(
            heading(title, 18.).role("heading").w(inner).wrap(),
            0.97,
        ))
        .child(morph(details, 0.98));
    row()
        .size(w, h)
        .child(
            el().size(w - side - 1., h)
                .center()
                .child(morph(body, 0.965)),
        )
        .child(el().size(1., h).fill(Color::BLACK.alpha(0.14)))
        .child(
            col()
                .key("setup-sidebar")
                .size(side, h)
                .px(24.)
                .py(24.)
                .justify_between()
                .fill(WHITE.alpha(0.065))
                .child(info)
                .child(forward),
        )
}

fn span(p: f32, from: f32, to: f32) -> f32 {
    ((p - from) / (to - from)).clamp(0., 1.)
}

/// Quint ease-out: a quick start that settles slowly.
fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(5)
}

fn reveal(mut sky: El, body: impl FnOnce() -> El, p: f32, (w, h): (f32, f32), right: bool) -> El {
    let leave = smooth(p, 0., 0.36);
    let sweep = smooth(p, 0.12, 1.);
    let center = [if right { 1.3 * w } else { -0.3 * w }, 0.36 * h];
    let feather = w * 0.36;
    let reach = (1.3 * w).hypot(0.64 * h);
    let radius = 0.3 * w + (reach + feather - 0.3 * w) * sweep;
    if leave < 1. {
        sky = sky.child(body().offset(0., -14. * leave).opacity(1. - leave));
    }
    let veil = sky.cutout_circle(center, radius - feather, radius);
    el().w_full()
        .h_full()
        .key("onboarding")
        .instant_changes()
        .hit()
        .child(veil)
}
