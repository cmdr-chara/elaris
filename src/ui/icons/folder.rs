// SPDX-License-Identifier: GPL-3.0-only

use super::icon;
use elaris_ui::Icon;

pub(crate) static FOLDER: Icon = icon(
    "folder",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4H8.59A1 1 0 0 1 9.29 4.29L10.71 5.71A1 1 0 0 0 11.41 6H18A3 3 0 0 1 21 9V17A3 3 0 0 1 18 20H6A3 3 0 0 1 3 17V7A3 3 0 0 1 6 4Z"/><path d="M3 10H21"/></g>"#,
);

// The paths meet at (3, 17). Skew around that point so the hinge stays joined.
pub(crate) static FOLDER_MOTION: Icon = icon(
    "folder-motion",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
      <g transform="translate(0 17)">
        <path d="M3 0V-10A3 3 0 0 1 6 -13H8.59L10.59 -11H17.5A3 3 0 0 1 20.5 -8V-7">
          <animateTransform attributeName="transform" type="skewX" values="0;7" dur="0.2s" calcMode="spline" keySplines="0.42 0 0 1" fill="freeze"/>
        </path>
        <path d="M3 -7H20.5V0A3 3 0 0 1 17.5 3H6A3 3 0 0 1 3 0Z">
          <animateTransform attributeName="transform" type="skewX" values="0;-20" dur="0.2s" calcMode="spline" keySplines="0.42 0 0 1" fill="freeze"/>
        </path>
      </g>
    </g>"#,
);

#[cfg(test)]
mod tests {
    use elaris_ui::{Color, Env, Runtime, icon};

    #[test]
    fn folder_panels_move_without_fading() {
        let [closed, midway, open] = [0.0, 0.5, 1.0].map(|progress| {
            let mut runtime = Runtime::new(
                progress,
                |progress, _| {
                    icon(&super::FOLDER_MOTION, 16.0)
                        .key("folder")
                        .color(Color::WHITE)
                        .icon_progress(*progress)
                },
                (16.0, 16.0),
                Env::new(false, 1.0),
            );
            runtime.frame(0.0);
            runtime.capture_subtree_pixels("folder").unwrap().rgba()
        });
        assert_ne!(closed, midway);
        assert_ne!(midway, open);
        let ink = |pixels: &[u8]| {
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| u32::from(p[3]))
                .sum::<u32>()
        };
        assert!(ink(&midway) > ink(&closed).min(ink(&open)) * 9 / 10);
    }
}
