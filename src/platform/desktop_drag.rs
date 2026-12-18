// SPDX-License-Identifier: GPL-3.0-only

//! Pointer coordinates and placement for drags between desktop windows.
//! macOS can identify the topmost window; other desktops use window geometry.

#[cfg(not(target_os = "macos"))]
use elaris_ui::{Drag, WindowHandle};

#[cfg(target_os = "linux")]
pub(crate) use super::linux::x11::{Placement, placement};
#[cfg(target_os = "macos")]
pub(crate) use super::macos::desktop_drag::{DesktopPointer, Placement, placement};

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
#[derive(Clone, Copy)]
pub(crate) struct Placement;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
impl Placement {
    pub(crate) fn apply(self, _: &WindowHandle) {}
}

#[cfg(not(target_os = "macos"))]
pub(crate) struct DesktopPointer((i32, i32));

#[cfg(not(target_os = "macos"))]
impl DesktopPointer {
    pub(crate) fn from_drag(drag: &Drag) -> Option<Self> {
        drag.screen_point().map(Self)
    }

    pub(crate) fn in_window(&self, window: &WindowHandle) -> Option<[f32; 2]> {
        if !window.is_ready() {
            return None;
        }
        let placement = window.placement()?;
        if placement.minimized {
            return None;
        }
        content_point(
            self.0,
            placement.content_position,
            placement.content_size,
            placement.scale,
        )
    }
}

#[cfg(any(test, not(target_os = "macos")))]
fn content_point(
    point: (i32, i32),
    origin: (i32, i32),
    size: (u32, u32),
    scale: f64,
) -> Option<[f32; 2]> {
    let x = f64::from(point.0) - f64::from(origin.0);
    let y = f64::from(point.1) - f64::from(origin.1);
    (scale.is_finite()
        && scale > 0.0
        && x >= 0.0
        && y >= 0.0
        && x < f64::from(size.0)
        && y < f64::from(size.1))
    .then(|| [(x / scale) as f32, (y / scale) as f32])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_negative_desktop_coordinates_using_destination_scale() {
        assert_eq!(
            content_point((-1000, 100), (-1200, 0), (800, 600), 2.0),
            Some([100.0, 50.0])
        );
        assert_eq!(
            content_point((-400, 100), (-1200, 0), (800, 600), 2.0),
            None
        );
    }
}
