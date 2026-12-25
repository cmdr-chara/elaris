// SPDX-License-Identifier: GPL-3.0-only

use super::{BitmapSpare, Key, MouseKind, View, ViewCommand};

pub(super) fn apply_to_view(
    view: &mut View,
    command: ViewCommand,
    bitmap_spare: &mut BitmapSpare,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if matches!(command, ViewCommand::Visible(false))
        && view.visible
        && view.preview_committed
        && view.preview_revision == view.surface.preview_source.revision()
        && view.uses_snapshots()
    {
        view.request_snapshot()?;
    }
    let web = &mut view.view;
    match command {
        ViewCommand::LoadPrepared { source, request } => web.load_prepared(source.raw(), request),
        ViewCommand::DiscardPrepared(request) => web.discard_prepared(request),
        ViewCommand::OpenContext { request, new_tab } => web.open_context_target(request, new_tab),
        ViewCommand::PrepareContext(request) => web.prepare_context_target(request),
        ViewCommand::PeekContext(request) => web.peek_context_target(request),
        ViewCommand::CopyContextImage(request) => web.copy_context_image(request),
        ViewCommand::MediaAction(action) => web.media_action(action),
        ViewCommand::Playback(action) => web.playback(action),
        ViewCommand::ExtensionMenuItem(item) => web.click_extension_menu_item(item),
        ViewCommand::SetMuted(muted) => web.set_muted(muted),
        ViewCommand::Find { query, request_id } => web.find(&query, request_id),
        ViewCommand::FindNext { request_id } => web.find_next(request_id),
        ViewCommand::FindPrevious { request_id } => web.find_previous(request_id),
        ViewCommand::FindEnd => web.find_end(),
        ViewCommand::ExitWebFullscreen => web.exit_web_fullscreen(),
        ViewCommand::SetAccessibility(enabled) => web.set_accessibility(enabled),
        ViewCommand::AccessibilityAction { node, action } => web.accessibility_action(node, action),
        ViewCommand::AccessibilitySetValue { node, value } => {
            web.accessibility_set_value(node, value)
        }
        ViewCommand::AccessibilitySetText {
            node,
            text,
            replace_selection,
        } => web.accessibility_set_text(node, &text, replace_selection),
        ViewCommand::AccessibilitySelect { node, start, end } => {
            web.accessibility_select(node, start, end)
        }
        ViewCommand::ReplyToExternalUrl { request_id, open } => {
            web.reply_to_external_url(request_id, open)
        }
        ViewCommand::ReplyToPasskey { request_id, answer } => {
            web.reply_to_passkey(request_id, answer)
        }
        ViewCommand::ReplyToPermission { request_id, choice } => {
            web.reply_to_permission(request_id, choice)
        }
        ViewCommand::AllowPermissionWhileVisiting { request_id } => {
            web.allow_permission_while_visiting(request_id)
        }
        ViewCommand::ReplyToDialog {
            request_id,
            response,
        } => web.reply_to_dialog(request_id, response.as_deref()),
        ViewCommand::ReplyToAuthentication {
            request_id,
            credentials,
        } => web.reply_to_authentication(request_id, credentials.as_ref()),
        ViewCommand::SelectedText { request_id } => web.selected_text(request_id),
        ViewCommand::PreviewElement { point, depth } => web.preview_element(point, depth),
        ViewCommand::PickElement { request_id, point } => web.pick_element(request_id, point),
        ViewCommand::Screenshot { full } => web.take_screenshot(full),
        ViewCommand::Sleep {
            memory_pressure,
            force,
        } => web.discard(memory_pressure, force),
        ViewCommand::Restore(url) => match web.restore_discarded() {
            Ok(true) => Ok(()),
            _ => web.load(&url),
        },
        ViewCommand::Translate { language, download } => web.translate(&language, download),
        ViewCommand::Edit(edit) => web.edit(&edit),
        ViewCommand::Load(url) => web.load(&url),
        ViewCommand::CheckSearchHost { input, request } => {
            web.check_search_host(&input, request);
            Ok(())
        }
        ViewCommand::Extension(command) => web.extension(command),
        ViewCommand::ExtensionShortcut(key) => web.extension_command(&key),
        ViewCommand::Reload => web.reload(),
        ViewCommand::ReloadBypassingCache => web.reload_bypassing_cache(),
        ViewCommand::ViewSource => web.view_source(),
        ViewCommand::SetZoom(zoom) => web.set_zoom(f64::from(zoom) / 100.0),
        ViewCommand::TraverseToStep(step) => web.traverse_to_step(step),
        ViewCommand::NavigationItems { direction, request } => {
            web.navigation_items(direction, request)
        }
        ViewCommand::StopLoading => web.stop_loading(),
        ViewCommand::Traverse(delta) => web.traverse_history(delta),
        ViewCommand::Resize {
            width,
            height,
            scale,
        } => {
            view.gate.laid_out_at(scale);
            view.timing.resized((width as u32, height as u32));
            web.resize(width, height, scale)
        }
        ViewCommand::ScreenOrigin(origin) => web.set_screen_origin(origin),
        ViewCommand::Mouse(event) => {
            view.timing.input();
            if event.kind == MouseKind::Wheel {
                view.thumbnail_capture.resample_edges();
            }
            web.mouse_event(event)
        }
        ViewCommand::Pinch(event) => {
            view.timing.input();
            web.pinch_event(event)
        }
        ViewCommand::AnswerPointerLock(granted) => web.answer_pointer_lock(granted),
        ViewCommand::ReleasePointerLock => web.release_pointer_lock(),
        ViewCommand::FileDrag {
            stage,
            point,
            modifiers,
            paths,
        } => {
            view.timing.input();
            web.file_drag_event(stage, point, modifiers, &paths)
        }
        ViewCommand::Key(event) => {
            view.timing.input();
            if event.pressed
                && matches!(
                    event.key,
                    Key::Home
                        | Key::End
                        | Key::PageUp
                        | Key::PageDown
                        | Key::Up
                        | Key::Down
                        | Key::Left
                        | Key::Right
                        | Key::Character(' ')
                )
            {
                view.thumbnail_capture.resample_edges();
            }
            web.key_event(event)
        }
        ViewCommand::ReplyToPicker {
            request_id,
            response,
        } => web.reply_to_picker(request_id, response.as_deref()),
        ViewCommand::Focus(focused) => web.set_focus(focused),
        ViewCommand::Visible(visible) => {
            web.set_visible(visible)?;
            if !visible {
                *bitmap_spare = BitmapSpare::default();
                #[cfg(target_os = "linux")]
                view.surface.trim_hidden_buffers();
            }
            view.visible = visible;
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        ViewCommand::HostLayer(hosted) if hosted == view.hosted => Ok(()),
        ViewCommand::HostLayer(hosted) => {
            #[cfg(target_os = "macos")]
            {
                web.set_remote_layer(hosted)?;
                view.hosted = hosted;
                Ok(())
            }
            #[cfg(target_os = "linux")]
            {
                if let Some(gpu) = &view.surface.gpu {
                    if hosted && view.bitmap_requested && gpu.can_host() {
                        web.set_gpu_frames(true)?;
                        view.bitmap_requested = false;
                    }
                    gpu.set_hosted(hosted);
                }
                view.gpu_waiting = false;
                view.hosted = hosted;
                // Re-present the current frame immediately; a static page may not paint again
                // soon enough to make the renderer switch visible.
                view.gate.replay_current_frame();
                // Also while the page lays out for fullscreen, when frames otherwise wait.
                let laying_out = view.laying_out.take();
                let shown = super::show_frame(view, false, bitmap_spare);
                view.laying_out = laying_out;
                shown.map(drop)
            }
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            {
                view.hosted = hosted;
                Ok(())
            }
        }
    }
}
