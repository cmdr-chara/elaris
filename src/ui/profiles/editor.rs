// SPDX-License-Identifier: GPL-3.0-only

use crate::app::AppState;
use crate::ui::components::{controls, identity};
use crate::ui::theme::{self, Theme};
use elaris_core::{
    context::ProfileId,
    profiles::{ProfileInfo, ProfileState},
};
use elaris_ui::{
    El, col, el, icon, row, text,
    tok::{space, type_},
};

pub(in crate::ui) fn view(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) {
    if !state.profile_editor {
        return;
    }
    let kit = theme.kit(theme.overlay_panel);
    let creating = state.profile_target.is_none();
    let name = state.profile_name.text.trim();
    let preview = ProfileInfo {
        id: state.profile_target.unwrap_or(ProfileId::DEFAULT),
        name: if name.is_empty() {
            "New Profile".into()
        } else {
            name.into()
        },
        state: ProfileState::Active,
        color: state.profile_color.clone(),
        icon: state.profile_icon.clone(),
    };
    let field = crate::ui::components::widgets::search_editor(
        theme,
        &state.profile_name,
        "profile-name",
        "Profile name",
        |state| &mut state.profile_name,
    )
    .on_input_change(|state: &mut AppState, _| state.profile_error = None)
    .on_submit(|state: &mut AppState, _| state.save_profile())
    .autofocus();
    let field = crate::ui::components::widgets::field_frame(theme, field);
    let title = if creating {
        "Create a new profile"
    } else {
        "Edit profile"
    };
    let size = theme::ICON_BUTTON * 2.0;
    let mark = theme::ICON_BUTTON - space::S2;
    let badge = el()
        .key("profile-badge-picker")
        .role("button")
        .label("Change profile badge")
        .help("Change colour and icon")
        .expanded(state.profile_picker_open)
        .size(size, size)
        .radius(size / 2.0)
        .focusable(true)
        .focus_ring(theme::FOCUS_WIDTH, space::S1, theme.focus)
        .hover(theme.hover)
        .press(theme.press)
        .on_press(|state: &mut AppState| state.profile_picker_open = !state.profile_picker_open)
        .child(super::disc(
            &preview,
            false,
            theme,
            state.reduced_motion(),
            size,
        ))
        .child(
            el().absolute(size - mark + space::S1, size - mark + space::S1)
                .size(mark, mark)
                .radius(mark / 2.0)
                .fill(theme.accent)
                .border(2.0, theme.overlay_panel)
                .center()
                .child(icon(&crate::ui::icons::PLUS, space::S3).color(kit.c.text_inverse))
                .a11y_hidden(),
        );
    let mut hero = row().w_full().center_y().gap(space::S3).child(badge);
    if !name.is_empty() {
        hero = hero.child(
            text(name.to_owned())
                .single_line()
                .truncate()
                .min_w(0.0)
                .font(type_::TITLE)
                .color(theme.text_muted),
        );
    }
    let mut body = col()
        .w_full()
        .gap(theme::DIALOG_INSET)
        .padding(theme::DIALOG_INSET)
        .shrink()
        .min_h(0.0)
        .scroll(elaris_ui::ScrollSpec::default())
        .child(hero);
    if state.profile_picker_open {
        body = body.child(
            look_pickers(state, theme, &preview)
                .key("profile-picker")
                .transition(theme::overlay_row_transition(
                    state.reduced_motion(),
                    elaris_ui::Side::Bottom,
                ))
                .animated_changes(),
        );
    }
    let mut intro = col().w_full().gap(space::S3).child(
        text(title)
            .role("heading")
            .font(theme::DIALOG_TITLE)
            .color(theme.text),
    );
    if creating {
        intro = intro.child(text("Keep work and personal browsing separate. Each profile has its own history, bookmarks, cookies and settings.").font(type_::BODY).color(theme.text_muted).wrap().w_full());
    }
    let mut form = col()
        .w_full()
        .gap(space::S2)
        .child(text("Profile name").font(type_::TITLE).color(theme.text))
        .child(field);
    if let Some(error) = &state.profile_error {
        form = form.child(
            text(error.clone())
                .role("alert")
                .font(type_::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    } else if creating {
        form = form.child(
            text("Profiles stay on this device.")
                .font(type_::LABEL)
                .color(theme.text_muted),
        );
    }
    let actions = row()
        .w_full()
        .justify_end()
        .gap(space::S2)
        .child(
            controls::editor_cancel()
                .on_press(AppState::close_profile_editor)
                .build(&kit),
        )
        .child(
            controls::editor_submit(if creating { "Create" } else { "Save" })
                .on_press(AppState::save_profile)
                .build(&kit)
                .key("profile-save"),
        );
    let panel = col()
        .key("profile-editor")
        .role("dialog")
        .label(title)
        .w_full()
        .max_w(theme::PAGE_DIALOG_WIDTH)
        .shrink()
        .min_h(0.0)
        .radius(elaris_ui::tok::radius::LG)
        .continuous_corners()
        .border(1.0, theme.overlay_border)
        .fill(theme.overlay_panel)
        .token_motion(kit.motion.overlay)
        .child(body.child(intro).child(form).child(actions));
    overlays.push(
        el().key("profile-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(kit.c.scrim)
            .token_motion(kit.motion.overlay)
            .a11y_hidden(),
    );
    overlays.push(
        col()
            .key("profile-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(space::S3)
            .center()
            .child(
                kit.elevate(panel, &kit.elevation.overlay)
                    .modal(false, AppState::close_profile_editor),
            ),
    );
}

fn look_pickers(state: &AppState, theme: &Theme, profile: &ProfileInfo) -> El {
    let look = super::look_of(profile);
    identity::pickers(
        identity::Subject {
            prefix: &format!("profile-{}", profile.id.raw()),
            label: &profile.name,
            accent: look.accent,
            icon: Some(look.icon),
            room: None,
        },
        theme,
        state.reduced_motion(),
        |state, token| state.profile_color = Some(token.into()),
        |state, token| state.profile_icon = Some(token.into()),
    )
}
