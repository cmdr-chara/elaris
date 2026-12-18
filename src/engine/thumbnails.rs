// SPDX-License-Identifier: GPL-3.0-only

//! Small previews sampled from RGBA frames already copied for a visible viewport.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Weak};

use elaris_ui::Pixels;

use super::{Surface, THUMBNAIL_ASPECT};
use crate::tab::TabId;

const MAX_WIDTH: usize = 320;
const CAPACITY: usize = 12;

/// Only the engine holds cache entries strongly. Pending UI events hold weak
/// references, so a blocked UI cannot accumulate a queue of image buffers.
#[derive(Default)]
pub(super) struct Cache(VecDeque<(TabId, Arc<Pixels>)>);

impl Cache {
    pub(super) fn remove(&mut self, tab: TabId) {
        self.0.retain(|(id, _)| *id != tab);
    }

    /// Existing image handles wake Rune for previews, but a changed toolbar colour
    /// needs a chrome update even if no preview is visible.
    pub(super) fn store(
        &mut self,
        tab: TabId,
        sample: Sample,
        surface: &Surface,
    ) -> Option<Weak<Pixels>> {
        let color = sample.top_color();
        let changed = surface
            .top_edge
            .swap(color, std::sync::atomic::Ordering::Relaxed)
            != color;
        let existing = self
            .0
            .iter()
            .position(|(id, _)| *id == tab)
            .and_then(|index| self.0.remove(index));
        let (entry, new) = match existing {
            Some(entry) => (entry, false),
            None => {
                if self.0.len() == CAPACITY {
                    self.0.pop_front();
                }
                ((tab, Arc::new(Pixels::new())), true)
            }
        };
        entry.1.set(sample.width, sample.height, sample.rgba);
        let announced = (new || changed).then(|| Arc::downgrade(&entry.1));
        self.0.push_back(entry);
        announced
    }
}

pub(super) struct Sample {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Sample {
    /// Both capture paths crop from the top. Sample a shallow band so a hairline
    /// border, logo or scrollbar cannot dictate the colour of the whole toolbar.
    fn top_color(&self) -> u32 {
        const ROWS: usize = 3;
        let mut counts = HashMap::new();
        let mut best = (0, 0);
        for row in self.rgba.chunks_exact(self.width as usize * 4).take(ROWS) {
            for &[r, g, b, alpha] in row.as_chunks::<4>().0 {
                if alpha == 0 {
                    continue;
                }
                let color = u32::from_be_bytes([1, r, g, b]);
                let count = counts.entry(color).or_insert(0);
                *count += 1;
                if *count > best.0 {
                    best = (*count, color);
                }
            }
        }
        best.1
    }
}

/// How many pixels along each edge `edge_color` looks at.
const EDGE_SAMPLES: usize = 64;

/// The sRGB colour most of a frame's right and bottom edges share: what a page paints where its
/// content ends, and so what shows where the frame is too small for a pane that has grown.
pub(super) fn edge_color(width: u32, height: u32, rgba: &[u8]) -> Option<[u8; 3]> {
    let (width, height) = (width as usize, height as usize);
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return None;
    }
    let pixel = |x: usize, y: usize| {
        let at = (y * width + x) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2]]
    };
    let mut counts = HashMap::<[u8; 3], usize>::new();
    for i in 0..EDGE_SAMPLES {
        *counts
            .entry(pixel(width - 1, i * height / EDGE_SAMPLES))
            .or_default() += 1;
        *counts
            .entry(pixel(i * width / EDGE_SAMPLES, height - 1))
            .or_default() += 1;
    }
    counts
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map(|(color, _)| color)
}

pub(super) fn snapshot(width: u32, height: u32, rgba: Vec<u8>) -> Option<Sample> {
    let (aspect_w, aspect_h) = THUMBNAIL_ASPECT;
    if width > 0
        && width as usize <= MAX_WIDTH
        && width.is_multiple_of(aspect_w)
        && height == width / aspect_w * aspect_h
        && rgba.len() == width as usize * height as usize * 4
    {
        return Some(Sample {
            width,
            height,
            rgba,
        });
    }
    sample(width, height, &rgba)
}

pub(super) fn sample(width: u32, height: u32, rgba: &[u8]) -> Option<Sample> {
    let (width, height) = (width as usize, height as usize);
    let (aspect_w, aspect_h) = (THUMBNAIL_ASPECT.0 as usize, THUMBNAIL_ASPECT.1 as usize);
    let crop_units = (width / aspect_w).min(height / aspect_h);
    if crop_units == 0 {
        return None;
    }
    let units = crop_units.min(MAX_WIDTH / aspect_w);
    let (w, h) = (units * aspect_w, units * aspect_h);
    let (crop_w, crop_h) = (crop_units * aspect_w, crop_units * aspect_h);
    let left = (width - crop_w) / 2;

    // Frame the top of a tall page, centre a wide page, and reuse the source column
    // offsets for every row. Sampling work depends on thumbnail size alone.
    let mut preview = Vec::with_capacity(w * h * 4);
    let row_start = |y| (2 * y + 1) * crop_h / (2 * h) * width * 4 + left * 4;
    if crop_w == w {
        for y in 0..h {
            let start = row_start(y);
            preview.extend_from_slice(&rgba[start..start + w * 4]);
        }
    } else {
        let mut columns = [0; MAX_WIDTH];
        for (x, column) in columns[..w].iter_mut().enumerate() {
            *column = (2 * x + 1) * crop_w / (2 * w) * 4;
        }
        for y in 0..h {
            let row = row_start(y);
            let source = &rgba[row..row + crop_w * 4];
            for &column in &columns[..w] {
                preview.extend_from_slice(&source[column..column + 4]);
            }
        }
    }
    Some(Sample {
        width: w as u32,
        height: h as u32,
        rgba: preview,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_snapshots_keep_the_bridge_buffer() {
        for (width, height) in [(16, 9), (320, 180)] {
            let pixels = vec![42; width as usize * height as usize * 4];
            let buffer = pixels.as_ptr();
            let sample = snapshot(width, height, pixels).unwrap();
            assert_eq!((sample.width, sample.height), (width, height));
            assert_eq!(sample.rgba.as_ptr(), buffer);
        }
    }

    #[test]
    fn the_edge_colour_is_the_one_the_right_and_bottom_edges_share() {
        let mut frame = vec![255; 100 * 80 * 4];
        for pixel in frame.as_chunks_mut::<4>().0 {
            pixel[..3].copy_from_slice(&[10, 20, 30]);
        }
        assert_eq!(edge_color(100, 80, &frame), Some([10, 20, 30]));
        assert_eq!(edge_color(0, 0, &[]), None);
        assert_eq!(edge_color(100, 80, &[0; 4]), None);
    }

    #[test]
    fn crops_tall_panes_from_the_top_and_centres_wide_panes() {
        let mut tall = vec![0; 320 * 720 * 4];
        tall[..320 * 180 * 4].fill(127);
        let tall = sample(320, 720, &tall).unwrap();
        assert_eq!((tall.width, tall.height), (320, 180));
        assert_eq!(tall.rgba, vec![127; 320 * 180 * 4]);

        let mut wide = vec![0; 32 * 9 * 4];
        for row in wide.as_chunks_mut::<{ 32 * 4 }>().0 {
            row[8 * 4..24 * 4].fill(127);
        }
        let wide = sample(32, 9, &wide).unwrap();
        assert_eq!((wide.width, wide.height), (16, 9));
        assert_eq!(wide.rgba, vec![127; 16 * 9 * 4]);
        let large = sample(640, 480, &vec![75; 640 * 480 * 4]).unwrap();
        assert_eq!((large.width, large.height), (320, 180));
        assert_eq!(large.rgba, vec![75; 320 * 180 * 4]);
        assert!(sample(1, 2, &[0; 8]).is_none());
    }

    #[test]
    fn toolbar_follows_the_header_even_when_the_footer_and_scrollbar_are_dark() {
        let mut cache = Cache::default();
        let surface = Surface::default();
        let tab = TabId::from_raw(1);
        let header = |value| {
            let mut pixels = [0, 0, 0, 255].repeat(16 * 9);
            for row in pixels
                .as_chunks_mut::<{ 16 * 4 }>()
                .0
                .iter_mut()
                .skip(1)
                .take(2)
            {
                row[..15 * 4].fill(value);
            }
            sample(16, 9, &pixels).unwrap()
        };
        assert!(cache.store(tab, header(255), &surface).is_some());
        assert_eq!(
            surface.toolbar_background(elaris_ui::Color::BLACK),
            elaris_ui::Color::WHITE
        );
        assert!(cache.store(tab, header(255), &surface).is_none());
        assert!(cache.store(tab, header(120), &surface).is_some());
        surface.request_preview_invalidation();
        assert_eq!(
            surface.toolbar_background(elaris_ui::Color::BLACK),
            elaris_ui::Color::BLACK
        );
    }

    #[test]
    fn refreshes_the_same_handle_and_evicts_the_oldest_sample() {
        let mut cache = Cache::default();
        let surface = Surface::default();
        let put = |cache: &mut Cache, id| {
            cache.store(
                TabId::from_raw(id),
                sample(16, 9, &[0; 16 * 9 * 4]).unwrap(),
                &surface,
            )
        };
        let first = put(&mut cache, 0).unwrap();
        let second = put(&mut cache, 1).unwrap();
        for id in 2..CAPACITY as u64 {
            put(&mut cache, id).unwrap();
        }
        assert!(put(&mut cache, 0).is_none());
        put(&mut cache, CAPACITY as u64).unwrap();
        assert!(first.upgrade().is_some());
        assert!(second.upgrade().is_none());
        assert_eq!(cache.0.len(), CAPACITY);
        cache.remove(TabId::from_raw(0));
        assert!(first.upgrade().is_none());
    }
}
