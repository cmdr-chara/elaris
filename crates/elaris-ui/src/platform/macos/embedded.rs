//! A transparent drawable for a subtree of the owning AppKit window.

#![allow(unsafe_code)]

use std::collections::{HashMap, HashSet};

use objc2::{
    MainThreadMarker, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::render::{Gpu, Renderer};
use crate::runtime::{RuntimeCore, Waker};
use elaris_ui_glass::{GlassGroupHost, GlassStyle, NoActions, Panel};

mod appkit;
mod container;
mod controls;
mod events;
#[cfg(feature = "native-swiftui")]
mod swift;
use controls::Controls;

#[derive(Default)]
pub(crate) struct Hosts {
    by_key: HashMap<&'static str, Embedded>,
    seen_glass: HashSet<&'static str>,
    glass_groups: HashMap<String, GlassGroupHost>,
    controls: Controls,
}

#[cfg(test)]
mod native_button_tests {
    use super::{appkit::native_button_bezel_style, events::*};
    use objc2_app_kit::NSBezelStyle;
    use std::sync::{Arc, Mutex};

    #[test]
    fn native_button_uses_liquid_glass_when_appkit_supports_it() {
        assert_eq!(native_button_bezel_style(crate::native_view::NativeStyle::Glass, true), NSBezelStyle::Glass);
    }

    #[test]
    fn native_button_keeps_standard_bezel_on_older_macos() {
        assert_eq!(native_button_bezel_style(crate::native_view::NativeStyle::Glass, false), NSBezelStyle::Push);
    }

    #[test]
    fn queued_callbacks_from_replaced_native_hosts_are_discarded() {
        let mut events = vec![
            NativeEvent::Press("reload".into(), 4),
            NativeEvent::Value("reload".into(), 4, crate::NativeValue::Boolean(true)),
            NativeEvent::Value("other".into(), 9, crate::NativeValue::Number(0.5)),
        ];
        retain_live_native_events(&mut events, |key| match key {
            "reload" => Some(5),
            "other" => Some(9),
            _ => None,
        });
        assert_eq!(events.len(), 1);
        assert!(
            matches!(events[0], NativeEvent::Value(ref key, 9, crate::NativeValue::Number(0.5)) if key == "other")
        );
    }

    #[test]
    fn continuous_slider_callbacks_coalesce_to_one_pending_value_per_host() {
        let queue = Arc::new(Mutex::new(Vec::new()));
        queue_native_event(&queue, NativeEvent::Value("zoom".into(), 12, crate::NativeValue::Number(0.2)));
        queue_native_event(&queue, NativeEvent::Value("zoom".into(), 12, crate::NativeValue::Number(0.4)));
        queue_native_event(&queue, NativeEvent::Value("zoom".into(), 13, crate::NativeValue::Number(0.8)));
        let queue = queue.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(queue.len(), 2);
        assert!(
            matches!(queue[0], NativeEvent::Value(ref key, 12, crate::NativeValue::Number(0.4)) if key == "zoom")
        );
    }
}

mod content;
use content::PresentedContent;

struct Embedded {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    panel: Panel,
    device: crate::compose::DeviceKey,
    srgb: bool,
    geometry: Option<(NSRect, f64, u32, usize, crate::ColorScheme, bool)>,
    group: Option<String>,
    pending: Option<(wgpu::SurfaceTexture, crate::runtime::SubtreeCapture)>,
    /// Drawn this frame; presented by [`Hosts::present_drawn`] inside the window's transaction.
    drawn: Option<(wgpu::SurfaceTexture, Option<PresentedContent>)>,
    presented: Option<PresentedContent>,
}

impl Embedded {
    fn new(
        window: &winit::window::Window,
        gpu: &Gpu,
        device: crate::compose::DeviceKey,
        size: (u32, u32),
        srgb: bool,
        style: GlassStyle,
    ) -> Option<Self> {
        let parent = super::content_view(window)?;
        let mtm = MainThreadMarker::new()?;
        let panel = container::panel(mtm, style)?;
        // SAFETY: the retained layer outlives the surface (field drop order) and is used on
        // the window thread.
        let surface = unsafe {
            gpu.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
                    std::ptr::from_ref(panel.layer()).cast_mut().cast(),
                ))
                .ok()?
        };
        let (mut config, alpha) = crate::window::surface_config(&surface, &gpu.adapter, size, srgb, false)?;
        config.alpha_mode = alpha?;
        crate::window::configure(&surface, gpu, &config).ok()?;
        // SAFETY: addSubview:positioned:relativeTo: accepts NSWindowAbove and nil.
        unsafe {
            let _: () = msg_send![&*parent, addSubview: panel.container(), positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
        }
        Some(Self {
            surface,
            config,
            panel,
            device,
            srgb,
            geometry: None,
            group: None,
            pending: None,
            drawn: None,
            presented: None,
        })
    }
}

impl Hosts {
    pub(crate) fn is_empty(&self) -> bool {
        self.by_key.is_empty() && self.controls.is_empty()
    }

    pub(crate) fn forget_presented(&mut self) {
        for host in self.by_key.values_mut() {
            host.presented = None;
        }
    }

    pub(crate) fn clear(&mut self, rt: &mut RuntimeCore) {
        self.by_key.clear();
        self.glass_groups.clear();
        self.controls.clear();
        rt.clear_hosted_views();
    }

    pub(crate) fn dispatch_native_actions(&mut self, rt: &mut RuntimeCore) -> bool {
        self.controls.dispatch(rt)
    }

    pub(crate) fn discard_native_actions(&mut self) {
        self.controls.discard_events();
    }

    pub(crate) fn prepare(
        &mut self,
        window: &winit::window::Window,
        gpu: &Gpu,
        renderer: &mut Renderer,
        rt: &mut RuntimeCore,
        wake: Waker,
    ) {
        self.prepare_glass_groups(window, rt);
        self.controls.prepare(window, rt, wake);
        rt.begin_glass_captures();
        if gpu.is_lost() {
            self.by_key.clear();
            self.glass_groups.clear();
            rt.repaint_hosted_glass(Vec::new());
            return;
        }
        if rt.native_glass().is_empty() {
            self.by_key.clear();
            rt.repaint_hosted_glass(Vec::new());
            return;
        }
        let count = rt.native_glass().len();
        let mut ready = Vec::with_capacity(count);
        let mut scratch = crate::runtime::CaptureScratch::default();
        self.seen_glass.clear();
        for order in 0..count {
            let (key, radius, scheme) = rt.native_glass()[order];
            if !self.seen_glass.insert(key) {
                continue;
            }
            let Some(node) = rt.native_glass_node(key) else {
                self.by_key.remove(key);
                continue;
            };
            let group = rt.native_glass_group_for_node(node).and_then(|(group_key, _)| {
                self.glass_groups.get(group_key).map(|host| (group_key.to_owned(), Retained::clone(&host.content)))
            });
            if self.prepare_draw(key, radius, scheme, order, group, window, gpu, renderer, rt, &mut scratch) {
                ready.push(node);
            } else {
                self.by_key.remove(key);
            }
        }

        // Failed and unmounted hosts release their swapchains and remove their views before
        // the parent drawable is encoded. Its normal paint pass covers all of those subtrees.
        self.by_key.retain(|key, _| self.seen_glass.contains(key));
        rt.repaint_hosted_glass(ready);
    }

    fn prepare_glass_groups(&mut self, window: &winit::window::Window, rt: &RuntimeCore) {
        if rt.native_glass_groups().is_empty() || rt.glass_style() != GlassStyle::Liquid {
            self.glass_groups.clear();
            return;
        }
        let Some(parent) = super::content_view(window) else {
            self.glass_groups.clear();
            return;
        };
        let declarations = rt.native_glass_groups();
        let mut active = HashSet::with_capacity(declarations.len());
        for (key, spacing) in declarations {
            if !active.insert(key) {
                continue;
            }
            if let Some(group) = self.glass_groups.get_mut(key) {
                group.update_spacing(*spacing);
            } else if let Some(group) = GlassGroupHost::new(&parent, *spacing) {
                self.glass_groups.insert(key.clone(), group);
            }
        }
        self.glass_groups.retain(|key, _| active.contains(key));
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_draw(
        &mut self,
        key: &'static str,
        radius: u32,
        scheme: crate::ColorScheme,
        order: usize,
        group: Option<(String, Retained<AnyObject>)>,
        window: &winit::window::Window,
        gpu: &Gpu,
        renderer: &mut Renderer,
        rt: &mut RuntimeCore,
        scratch: &mut crate::runtime::CaptureScratch,
    ) -> bool {
        if gpu.is_lost() {
            return false;
        }
        let Ok(capture) = rt.capture_with_scratch(key, scratch) else { return false };
        if capture.has_surfaces || capture.size.0.max(capture.size.1) > gpu.device.limits().max_texture_dimension_2d {
            return false;
        }
        // Both rectangles are in window device pixels. Only overlapping panels need
        // the parent-pass fallback; a sibling above or beside a page can use AppKit.
        if !rt.is_glass_overlay(key)
            && rt.surfaces.iter().any(|draw| overlaps_surface(capture.origin_px, capture.size, draw.rect))
        {
            return false;
        }
        let device = renderer.device_key();
        if self.by_key.get(key).is_some_and(|host| host.device != device || host.srgb != capture.srgb_blend) {
            self.by_key.remove(key);
        }
        let host = match self.by_key.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let Some(host) =
                    Embedded::new(window, gpu, device, capture.size, capture.srgb_blend, rt.glass_style())
                else {
                    return false;
                };
                entry.insert(host)
            }
        };
        let scale = window.scale_factor();
        let Some(parent) = super::content_view(window) else { return false };
        let next_group = group.as_ref().map(|(key, _)| key.clone());
        if host.group != next_group {
            host.presented = None;
            // SAFETY: these live views are moved between parent and group content on AppKit's main thread.
            unsafe {
                let _: () = msg_send![host.panel.container(), removeFromSuperview];
                if let Some((_, content)) = group.as_ref() {
                    let _: () = msg_send![&**content, addSubview: host.panel.container(), positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
                } else {
                    let _: () = msg_send![&*parent, addSubview: host.panel.container(), positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
                }
            }
            host.group = next_group;
        }
        let (bounds, flipped) = match group.as_ref() {
            Some((_, content)) => {
                // SAFETY: the retained group content is a live NSView on the window's main thread.
                let (bounds, flipped): (NSRect, Bool) =
                    unsafe { (msg_send![&**content, bounds], msg_send![&**content, isFlipped]) };
                (bounds, flipped.as_bool())
            }
            None => (parent.bounds(), parent.isFlipped()),
        };
        let frame = frame_in_parent(bounds, flipped, capture.origin_px, capture.size, scale);
        let interactive = rt.glass_interactive(key);
        let geometry = (frame, scale, radius, order, scheme, interactive);
        let style = rt.glass_style();
        let changed = host.geometry != Some(geometry) || host.panel.style() != style;
        let resize = (host.config.width, host.config.height) != capture.size;
        if resize
            || host.panel.style() != style
            || host.geometry.is_none_or(|(_, s, r, _, palette, _)| s != scale || r != radius || palette != scheme)
        {
            host.presented = None;
        }
        let _guard = (changed || resize).then(NoActions::begin);
        if changed {
            if host.geometry.map_or(crate::ColorScheme::System, |previous| previous.4) != scheme {
                super::appearance::set_object_appearance(host.panel.container(), scheme);
            }
            let Some(mtm) = MainThreadMarker::new() else { return false };
            if host.panel.update(mtm, style, frame, scale, radius, order).is_none() {
                return false;
            }
            if style == GlassStyle::Liquid && let Some(effect) = host.panel.container().subviews().firstObject() {
                // SAFETY: The retained AppKit effect is on the main thread; macOS 27 added this BOOL setter.
                unsafe {
                    let supported: bool = msg_send![&*effect, respondsToSelector: objc2::sel!(setEffectIsInteractive:)];
                    if supported {
                        let _: () = msg_send![&*effect, setEffectIsInteractive: interactive];
                    }
                }
            }
            host.geometry = Some(geometry);
        }
        if resize {
            let mut config = host.config.clone();
            (config.width, config.height) = capture.size;
            if crate::window::configure(&host.surface, gpu, &config).is_err() {
                return false;
            }
            host.config = config;
        }
        if host.pending.is_none()
            && host.drawn.is_none()
            && host.presented.as_ref().is_some_and(|content| content.matches(&capture, rt))
        {
            scratch.recycle(capture);
            return true;
        }
        host.presented = None;
        // Presented with the window's own drawable (`present_drawn`), in one transaction with the
        // page layers and the main frame; wgpu reads this flag when it acquires the drawable.
        super::present_with_transaction(&host.surface, true);
        let drawable = match host.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => return false,
        };
        host.pending = Some((drawable, capture));
        true
    }

    /// Draws after the parent frame has been submitted. The shared renderer's instance buffer,
    /// glyph atlas and image textures can then be reused without racing the parent's queued work.
    pub(crate) fn draw_pending(&mut self, gpu: &Gpu, renderer: &mut Renderer, rt: &mut RuntimeCore) {
        if gpu.is_lost() {
            self.clear(rt);
            return;
        }
        for host in self.by_key.values_mut() {
            let Some((drawable, capture)) = host.pending.take() else { continue };
            let format = crate::window::blend_target(host.config.format, capture.srgb_blend);
            let target = drawable.texture.create_view(&wgpu::TextureViewDescriptor {
                format: (format != host.config.format).then_some(format),
                ..Default::default()
            });
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            renderer.draw_subtree(
                &gpu.device,
                &gpu.queue,
                &mut rt.images,
                &mut rt.text.atlas,
                &capture,
                format,
                &target,
                &mut encoder,
            );
            renderer.submit(&gpu.queue, encoder);
            if gpu.is_lost() {
                return;
            }
            host.drawn = Some((drawable, PresentedContent::retain(capture, rt)));
        }
    }

    /// Presents what `draw_pending` drew. Call it inside the window's present transaction so the
    /// glass lands on screen on the same frame as the main layer and any page layers.
    pub(crate) fn present_drawn(&mut self, gpu: &Gpu) {
        for host in self.by_key.values_mut() {
            if let Some((drawable, content)) = host.drawn.take() {
                if gpu.is_lost() {
                    return;
                }
                gpu.queue.present(drawable);
                host.presented = content;
            }
        }
    }
}

fn overlaps_surface([x, y]: [f32; 2], size: (u32, u32), [left, top, width, height]: [f32; 4]) -> bool {
    x < left + width && left < x + size.0 as f32 && y < top + height && top < y + size.1 as f32
}

fn frame_in_parent(bounds: NSRect, flipped: bool, origin: [f32; 2], size: (u32, u32), scale: f64) -> NSRect {
    let width = f64::from(size.0) / scale;
    let height = f64::from(size.1) / scale;
    let x = f64::from(origin[0]) / scale;
    let y = f64::from(origin[1]) / scale;
    NSRect::new(
        NSPoint::new(
            bounds.origin.x + x,
            bounds.origin.y + if flipped { y } else { bounds.size.height - y - height },
        ),
        NSSize::new(width, height),
    )
}

fn frame_for_rect(bounds: NSRect, flipped: bool, rect: [f32; 4]) -> NSRect {
    let (x, y, width, height) = (f64::from(rect[0]), f64::from(rect[1]), f64::from(rect[2]), f64::from(rect[3]));
    NSRect::new(
        NSPoint::new(
            bounds.origin.x + x,
            bounds.origin.y + if flipped { y } else { bounds.size.height - y - height },
        ),
        NSSize::new(width, height),
    )
}

#[cfg(test)]
mod tests {
    use super::{NSPoint, NSRect, NSSize, frame_for_rect, frame_in_parent};

    #[test]
    fn glass_clear_of_a_native_page_can_stay_hosted() {
        let page = [400.0, 112.0, 1600.0, 1200.0];
        let overlaps = |origin, size| super::overlaps_surface(origin, size, page);
        assert!(!overlaps([720.0, 28.0], (960, 68)));
        assert!(!overlaps([0.0, 200.0], (400, 80)));
        assert!(overlaps([720.0, 45.0], (960, 68)));
        assert!(overlaps([600.0, 200.0], (800, 400)));
    }

    #[test]
    fn frame_converts_pixels_to_parent_points() {
        let bounds = NSRect::new(NSPoint::new(5.0, 10.0), NSSize::new(400.0, 300.0));
        let flipped = frame_in_parent(bounds, true, [20.0, 60.0], (100, 40), 2.0);
        let standard = frame_in_parent(bounds, false, [20.0, 60.0], (100, 40), 2.0);
        assert_eq!(flipped, NSRect::new(NSPoint::new(15.0, 40.0), NSSize::new(50.0, 20.0)));
        assert_eq!(standard.origin, NSPoint::new(15.0, 260.0));
    }

    #[test]
    fn native_control_frame_uses_committed_layout_points_in_both_view_coordinates() {
        let bounds = NSRect::new(NSPoint::new(5.0, 10.0), NSSize::new(400.0, 300.0));
        let rect = [20.0, 60.0, 100.0, 30.0];
        assert_eq!(
            frame_for_rect(bounds, true, rect),
            NSRect::new(NSPoint::new(25.0, 70.0), NSSize::new(100.0, 30.0))
        );
        assert_eq!(
            frame_for_rect(bounds, false, rect),
            NSRect::new(NSPoint::new(25.0, 220.0), NSSize::new(100.0, 30.0))
        );
    }
}
