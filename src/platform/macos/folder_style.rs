// SPDX-License-Identifier: GPL-3.0-only

//! Native host for the folder picker, shared by the browser windows.

use crate::app::AppState;
use crate::ui::{
    folder_style::{self, Change},
    theme,
};
use elaris_session::folder_style::{FolderColor, FolderIcon};
use elaris_ui::{
    App, ColorScheme, Cx, El, NativePopover, OverlayHandle, OverlayInput, OverlayOptions,
    OverlaySpec, PopoverEdge, el, tok::space,
};
use std::cell::RefCell;

struct Picker {
    settings: elaris_core::settings::Settings,
    icon: Option<FolderIcon>,
    color: Option<FolderColor>,
    label: String,
    generation: u64,
}

struct Host {
    handle: OverlayHandle<Option<Picker>>,
    owner: Option<u64>,
    generation: u64,
    shown: bool,
    dismissed: bool,
    edits: Vec<Change>,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

pub(crate) fn install(app: &mut App<AppState>) {
    let spec =
        OverlaySpec::new("Customize Folder", folder_style::size(), view).options(OverlayOptions {
            input: OverlayInput::All,
            popover: Some(NativePopover::new([0.0; 4])),
            ..OverlayOptions::default()
        });
    HOST.replace(Some(Host {
        handle: app.overlay(spec, None),
        owner: None,
        generation: 0,
        shown: false,
        dismissed: false,
        edits: Vec::new(),
    }));
}

fn view(picker: &Option<Picker>, cx: &mut Cx<Option<Picker>>) -> El {
    let Some(p) = picker else { return el() };
    el().w_full()
        .h_full()
        .padding(space::S3)
        .role("dialog")
        .label(p.label.clone())
        .child(folder_style::panel(
            p.icon,
            p.color,
            &theme::for_settings(&p.settings, cx.system_dark()),
            edit,
        ))
}

fn edit(picker: &mut Option<Picker>, change: Change) {
    let Some(p) = picker else { return };
    match change {
        Change::Icon(icon) => p.icon = icon,
        Change::Color(color) => p.color = color,
        Change::Reset => {
            p.icon = None;
            p.color = None;
        }
    }
    HOST.with_borrow_mut(|host| {
        if let Some(host) = host
            && host.generation == p.generation
        {
            host.edits.push(change);
            crate::engine::wake_all_windows();
        }
    });
}

pub(crate) fn installed() -> bool {
    HOST.with_borrow(Option::is_some)
}

pub(crate) fn claim(window: u64) -> bool {
    HOST.with_borrow_mut(|host| {
        let Some(host) = host else { return false };
        host.generation += 1;
        if host.shown {
            host.handle.hide();
        }
        host.owner = Some(window);
        host.shown = false;
        host.dismissed = false;
        host.edits.clear();
        true
    })
}

pub(crate) fn anchor([x, y, w, h]: [f32; 4], edge: PopoverEdge) -> El {
    el().key("folder-style-anchor")
        .absolute(x, y)
        .size(w, h)
        .a11y_hidden()
        .on_screen_layout(move |state: &mut AppState, rect| {
            let Some((folder, _)) = state.folder_style_picker() else {
                return;
            };
            let Some(found) = state.browser.folder(folder) else {
                return;
            };
            HOST.with_borrow_mut(|host| {
                let Some(host) = host else { return };
                if host.owner != Some(state.window_id) {
                    return;
                }
                let scheme = match state.browser.interface_dark() {
                    Some(true) => ColorScheme::Dark,
                    Some(false) => ColorScheme::Light,
                    None => ColorScheme::System,
                };
                host.handle
                    .set_popover(Some(NativePopover::new(rect).edge(edge).scheme(scheme)));
                if host.shown {
                    return;
                }
                host.shown = true;
                let generation = host.generation;
                let settings = state.settings_in_view();
                let (icon, color) = (found.icon, found.color);
                let label = format!("Customize “{}”", found.name);
                host.handle.update(move |picker, tx| {
                    AppState::apply_interface_font(tx, &settings.font);
                    *picker = Some(Picker {
                        settings,
                        icon,
                        color,
                        label,
                        generation,
                    });
                    tx.focus(
                        folder_style::icon_key(icon.map_or("Folder", FolderIcon::label)),
                        false,
                    );
                });
                host.handle.show();
                host.handle.after_hidden(move |_, _| {
                    HOST.with_borrow_mut(|host| {
                        if let Some(host) = host
                            && host.generation == generation
                        {
                            host.dismissed = true;
                            crate::engine::wake_all_windows();
                        }
                    });
                });
            });
        })
}

pub(crate) fn poll(state: &mut AppState) -> bool {
    HOST.with_borrow_mut(|host| {
        let Some(host) = host else { return false };
        let picker = state.folder_style_picker();
        if host.owner != Some(state.window_id) {
            if picker.is_some() {
                state.close_folder_style_picker();
                return true;
            }
            return false;
        }
        let edited = !host.edits.is_empty();
        if let Some((folder, _)) = picker {
            for change in host.edits.drain(..) {
                change.apply(state, folder);
            }
        }
        if picker.is_none() || host.dismissed {
            if host.shown && !host.dismissed {
                host.handle.hide();
            }
            host.shown = false;
            host.owner = None;
            state.close_folder_style_picker();
            return true;
        }
        edited
    })
}
