// SPDX-License-Identifier: GPL-3.0-only

//! AppKit pointer sampling, drop hit testing and detached-window placement.
//! The caller supplies the windows; this module does not own the app registry.

use elaris_ui::{Drag, WindowHandle};

pub(crate) struct DesktopPointer {
    point: objc2_foundation_02::NSPoint,
    topmost: u32,
}

impl DesktopPointer {
    pub(crate) fn from_drag(_drag: &Drag) -> Option<Self> {
        Self::current()
    }

    pub(crate) fn current() -> Option<Self> {
        use objc2_app_kit_02::NSEvent;
        use objc2_foundation_02::MainThreadMarker;

        let main = MainThreadMarker::new()?;
        // SAFETY: drag handlers run on AppKit's main thread.
        let point = unsafe { NSEvent::mouseLocation() };
        let topmost = crate::platform::macos::drag_overlay::window_below_preview(point, main);
        Some(Self {
            point,
            topmost: u32::try_from(topmost).ok()?,
        })
    }

    pub(crate) fn primary_button_down() -> bool {
        use objc2_app_kit_02::NSEvent;
        // SAFETY: Elaris UI polls the source window on AppKit's main thread.
        unsafe { NSEvent::pressedMouseButtons() & 1 != 0 }
    }

    pub(crate) fn in_window(&self, window: &WindowHandle) -> Option<[f32; 2]> {
        use elaris_ui::raw_window_handle::RawWindowHandle;
        use objc2_app_kit_02::NSView;

        if !window.is_ready() || window.window_number()? != self.topmost {
            return None;
        }
        window
            .with_raw_handle(|handle| {
                let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
                    return None;
                };
                // SAFETY: Rune holds the live AppKit view throughout this main-thread callback.
                let view = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
                let native = view.window()?;
                let point =
                    view.convertPoint_fromView(native.convertPointFromScreen(self.point), None);
                let bounds = view.bounds();
                let x = point.x - bounds.origin.x;
                let y = point.y - bounds.origin.y;
                if x < 0.0 || y < 0.0 || x >= bounds.size.width || y >= bounds.size.height {
                    return None;
                }
                Some([
                    x as f32,
                    if view.isFlipped() {
                        y
                    } else {
                        bounds.size.height - y
                    } as f32,
                ])
            })
            .ok()
            .flatten()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Placement {
    pointer: objc2_foundation_02::NSPoint,
    usable: objc2_foundation_02::NSRect,
}

pub(crate) fn placement<'a>(
    source: &WindowHandle,
    mut windows: impl Iterator<Item = &'a WindowHandle>,
) -> Option<Placement> {
    use objc2_app_kit_02::{NSEvent, NSScreen};
    use objc2_foundation_02::MainThreadMarker;

    let frame = crate::platform::macos::window::with_window(source, |native| native.frame())?;
    let main = MainThreadMarker::new()?;
    // SAFETY: the drag handler is on AppKit's main thread.
    let pointer = unsafe { NSEvent::mouseLocation() };
    let hit = crate::platform::macos::drag_overlay::window_below_preview(pointer, main);
    // Finder and the wallpaper can have window numbers. Only an Elaris hit consumes this drop.
    let browser_hit = u32::try_from(hit)
        .ok()
        .is_some_and(|hit| windows.any(|window| window.window_number() == Some(hit)));
    if !can_detach_at(frame, pointer, browser_hit) {
        return None;
    }
    let usable = NSScreen::screens(main)
        .iter()
        .map(|screen| screen.visibleFrame())
        .find(|frame| contains(*frame, pointer, 0.0))?;
    Some(Placement { pointer, usable })
}

fn can_detach_at(
    source: objc2_foundation_02::NSRect,
    pointer: objc2_foundation_02::NSPoint,
    browser_hit: bool,
) -> bool {
    const EDGE_DISTANCE: f64 = 28.0;
    !browser_hit && !contains(source, pointer, EDGE_DISTANCE)
}

fn contains(
    rect: objc2_foundation_02::NSRect,
    point: objc2_foundation_02::NSPoint,
    margin: f64,
) -> bool {
    point.x >= rect.origin.x - margin
        && point.y >= rect.origin.y - margin
        && point.x < rect.origin.x + rect.size.width + margin
        && point.y < rect.origin.y + rect.size.height + margin
}

impl Placement {
    pub(crate) fn apply(self, window: &WindowHandle) {
        crate::platform::macos::window::with_window(window, |native| {
            native.setFrame_display(self.frame_near_pointer(native.frame().size), true);
        });
    }

    fn frame_near_pointer(self, size: objc2_foundation_02::NSSize) -> objc2_foundation_02::NSRect {
        use objc2_foundation_02::{NSPoint, NSRect, NSSize};

        let width = size.width.min(self.usable.size.width);
        let height = size.height.min(self.usable.size.height);
        let x = (self.pointer.x - width / 4.0).clamp(
            self.usable.origin.x,
            self.usable.origin.x + self.usable.size.width - width,
        );
        let y = (self.pointer.y - height + 48.0).clamp(
            self.usable.origin.y,
            self.usable.origin.y + self.usable.size.height - height,
        );
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_clamps_to_the_pointer_display_in_negative_coordinates() {
        use objc2_foundation_02::{NSPoint, NSRect, NSSize};

        let usable = NSRect::new(NSPoint::new(-1200.0, 40.0), NSSize::new(1200.0, 800.0));
        let placement = Placement {
            pointer: NSPoint::new(-20.0, 55.0),
            usable,
        };
        let frame = placement.frame_near_pointer(NSSize::new(960.0, 640.0));
        assert_eq!(frame.origin, NSPoint::new(-960.0, 40.0));
        assert_eq!(frame.size, NSSize::new(960.0, 640.0));
    }
    #[test]
    fn detachment_requires_clearance_and_yields_to_browser_windows() {
        use objc2_foundation_02::{NSPoint, NSRect, NSSize};

        let source = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
        assert!(!can_detach_at(source, NSPoint::new(810.0, 300.0), false));
        assert!(!can_detach_at(source, NSPoint::new(900.0, 300.0), true));
        assert!(can_detach_at(source, NSPoint::new(900.0, 300.0), false));
    }
}
