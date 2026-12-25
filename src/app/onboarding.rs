// SPDX-License-Identifier: GPL-3.0-only

use super::bookmark_import::ImportOptions;
use elaris_bookmark_import::Source;
use elaris_core::paths::Paths;
use elaris_ui::Tx;
use std::{fs, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Step {
    Welcome,
    Look,
    Preferences,
    Bookmarks,
    DefaultBrowser,
}

/// A browser import shown as its logo handing bookmarks over to Elaris.
pub(crate) struct Transfer {
    pub source: elaris_bookmark_import::Source,
    started: Option<f64>,
    /// Seconds since the import began.
    pub elapsed: f32,
    /// When the outcome showed, in `elapsed` seconds: once the read finished and the hand-over
    /// had run for at least [`TRANSFER_MIN_SECONDS`].
    pub landed: Option<f32>,
}

/// The hand-over always plays this long, so a fast read still reads as a transfer.
pub(crate) const TRANSFER_MIN_SECONDS: f32 = 1.4;
/// How long the arrival or the failure plays after landing.
pub(crate) const TRANSFER_LAND_SECONDS: f32 = 1.2;

pub(crate) struct Setup {
    pending: Option<PathBuf>,
    #[cfg(elaris_ui = "macos")]
    pub launch: Option<crate::platform::macos::startup_overlay::Launch>,
    pub step: Step,
    pub progress: f32,
    started: Option<f64>,
    intro: bool,
    pub finishing: bool,
    pub transfer: Option<Transfer>,
    /// Whether finishing setup asks to make Elaris the default browser.
    pub make_default: bool,
    pub sources: Vec<Source>,
    pub selected: Option<Source>,
    pub options: ImportOptions,
    pub previous: Option<Step>,
}

impl Setup {
    pub fn import_selection(&self) -> Option<(Source, ImportOptions)> {
        let source = self.selected?;
        let options = self.options.for_source(source);
        options.any().then_some((source, options))
    }

    pub fn detect(paths: &Paths, replay: bool) -> Option<Self> {
        let pending = Self::pending_file(paths);
        if pending.is_none() && !replay {
            return None;
        }
        // Read the browser icons while the welcome plays, so the import step opens without a stall.
        crate::ui::components::browser_logo::preload();
        Some(Self {
            #[cfg(elaris_ui = "macos")]
            launch: Some(Default::default()),
            pending,
            step: Step::Welcome,
            progress: 0.,
            started: None,
            intro: true,
            finishing: false,
            transfer: None,
            make_default: true,
            sources: Source::ALL
                .into_iter()
                .filter(|s| s.app().is_some())
                .collect(),
            selected: None,
            options: ImportOptions::ALL,
            previous: None,
        })
    }

    fn pending_file(paths: &Paths) -> Option<PathBuf> {
        let pending = paths.application_dir.join("setup.pending");
        let started = paths.application_dir.join("setup.started");
        let enrolled = started.try_exists().ok()?;
        if !pending.try_exists().ok()? {
            if enrolled {
                return None;
            }
            fs::create_dir_all(&paths.application_dir).ok()?;
            fs::File::create_new(&pending).ok()?;
        }
        if !enrolled {
            fs::File::create_new(started).ok()?;
        }
        Some(pending)
    }

    pub fn animate(&mut self, clock: f64, reduced: bool, tx: &mut Tx) -> bool {
        if self.progress >= 1. {
            return false;
        }
        let duration = if self.finishing {
            crate::ui::theme::SETUP_EXIT_SECONDS
        } else if self.intro {
            4.1
        } else {
            crate::ui::theme::SETUP_STEP_SECONDS
        };
        self.progress = if reduced {
            1.
        } else {
            ((clock - *self.started.get_or_insert(clock)) as f32 / duration).clamp(0., 1.)
        };
        if self.progress < 1. {
            // Pace the first-run animation to the display instead of spinning the UI thread.
            tx.wake_after(std::time::Duration::ZERO);
        }
        true
    }

    /// How far the browser has assembled behind the closing setup, or `None` outside the exit.
    pub fn entrance(&self) -> Option<f32> {
        self.finishing.then_some(self.progress)
    }

    pub fn intro(&self) -> bool {
        self.intro && self.progress < 1.
    }
}

impl super::AppState {
    pub(crate) fn poll_setup(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let reduced = self.reduced_motion();
        let Some(setup) = self.setup.as_mut() else {
            return false;
        };
        if setup.intro() && setup.started.is_none() {
            tx.add_font(include_bytes!("../../assets/fonts/allo/AlloVariable.ttf").as_slice());
        }
        #[cfg(elaris_ui = "macos")]
        if setup.intro()
            && let Some(launch) = &mut setup.launch
        {
            tx.instant();
            if !reduced && launch.advance(self.window_id, clock) {
                setup.started.get_or_insert(clock);
                tx.wake_after(std::time::Duration::ZERO);
                return true;
            }
            if reduced || !launch.showing() {
                setup.launch = None;
            }
            setup.progress = 1.;
            return true;
        }
        if setup.finishing || setup.progress < 1. {
            tx.instant();
        }
        let mut changed = setup.animate(clock, reduced, tx);
        if setup.step == Step::Bookmarks && !crate::ui::components::browser_logo::loaded() {
            tx.wake_after(std::time::Duration::from_millis(100));
            changed = true;
        }
        if setup.step == Step::Bookmarks
            && !setup.finishing
            && let Some(transfer) = setup.transfer.as_mut()
        {
            let running = self.bookmark_import.running.is_some();
            transfer.elapsed = (clock - *transfer.started.get_or_insert(clock)) as f32;
            if transfer.landed.is_none()
                && !running
                && (reduced || transfer.elapsed >= TRANSFER_MIN_SECONDS)
            {
                transfer.landed = Some(transfer.elapsed);
            }
            let settled = transfer
                .landed
                .is_some_and(|at| reduced || transfer.elapsed >= at + TRANSFER_LAND_SECONDS);
            if !settled {
                tx.wake_after(std::time::Duration::ZERO);
                changed = true;
            }
        }
        if setup.finishing && setup.progress >= 1. {
            let should_ask_default = setup.make_default && !self.is_known_default_browser();
            self.setup = None;
            if should_ask_default {
                self.make_default_browser();
            }
        }
        changed
    }

    pub(crate) fn setup_confirm_import(&mut self, tx: &mut Tx) {
        let Some(setup) = self.setup.as_mut() else {
            return;
        };
        if setup.finishing
            || setup.step != Step::Bookmarks
            || setup.transfer.is_some()
            || self.bookmark_import.running.is_some()
        {
            return;
        }
        let Some((source, options)) = setup.import_selection() else {
            self.setup_step(Some(Step::DefaultBrowser), tx);
            return;
        };
        setup.selected = None;
        setup.transfer = Some(Transfer {
            source,
            started: None,
            elapsed: 0.,
            landed: None,
        });
        self.import_browser_data(source, options);
        if !self.reduced_motion() {
            tx.animated();
            tx.motion(crate::ui::theme::SETUP_TRANSFER_FLIGHT);
        }
        tx.wake_after(std::time::Duration::ZERO);
    }

    /// Back from a finished transfer to the list of browsers.
    pub(crate) fn setup_import_another(&mut self, tx: &mut Tx) {
        if self.bookmark_import.running.is_some() {
            return;
        }
        if let Some(setup) = self.setup.as_mut() {
            setup.transfer = None;
        }
        self.bookmark_import.status = None;
        if !self.reduced_motion() {
            tx.animated();
            tx.motion(crate::ui::theme::SETUP_TRANSFER_FLIGHT);
        }
    }

    pub(crate) fn setup_step(&mut self, next: Option<Step>, tx: &mut Tx) {
        let reduced = self.reduced_motion();
        if self.setup.as_ref().is_none_or(|setup| setup.finishing) {
            return;
        }
        if next == Some(Step::DefaultBrowser) {
            self.refresh_default_browser();
        }
        let Some(setup) = self.setup.as_mut() else {
            return;
        };
        #[cfg(elaris_ui = "macos")]
        if next.is_none() || setup.intro() {
            setup.launch = None;
        }
        if let Some(step) = next {
            // The setup clock drives the entrance. Rune’s default crossfade would
            // superimpose the previous page on the new controls.
            tx.instant();
            setup.previous = Some(setup.step);
            setup.step = step;
            setup.intro = false;
            setup.started = None;
            setup.progress = if reduced { 1. } else { 0. };
            tx.wake_after(std::time::Duration::ZERO);
        } else {
            if let Some(path) = &setup.pending
                && let Err(error) = fs::remove_file(path)
            {
                elaris_core::log::error!("setup", "Cannot finish setup: {error}");
            }
            if reduced {
                let should_ask_default = setup.make_default && !self.is_known_default_browser();
                self.setup = None;
                tx.instant();
                if should_ask_default {
                    self.make_default_browser();
                }
            } else {
                setup.intro = false;
                setup.finishing = true;
                setup.started = None;
                setup.progress = 0.;
                tx.instant();
                tx.wake_after(std::time::Duration::ZERO);
            }
            tx.set_window_size_limits(Some(crate::ui::WINDOW_MIN_SIZE), None);
            #[cfg(elaris_ui = "macos")]
            if let Some(window) = super::native_window(self.window_id) {
                crate::platform::macos::window::finish_setup(&window);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[test]
    fn step_animation_requests_display_frames_only_until_settled() {
        let mut state =
            crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
        state.settings.reduce_motion = false;
        state.setup = Some(Setup {
            progress: 0.,
            ..setup_at(Step::Preferences)
        });
        let mut ui = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            crate::ui::theme::SETUP_SIZE,
            elaris_ui::Env::default(),
        );
        ui.poll = Some(crate::app::AppState::poll_setup);
        for _ in 0..4 {
            ui.frame(1. / 120.);
            assert!(ui.wake_deadline().is_some_and(|at| at <= ui.clock));
        }
        for _ in 0..70 {
            ui.frame(1. / 120.);
        }
        assert_eq!(ui.state.setup.as_ref().unwrap().progress, 1.);
        assert!(ui.wake_deadline().is_none_or(|at| at > ui.clock));
    }

    #[test]
    fn transfer_lands_after_the_read_and_the_minimum_hand_over() {
        let mut state = crate::app::AppState::new(None);
        state.settings.reduce_motion = false;
        state.setup = Some(Setup {
            pending: None,
            #[cfg(elaris_ui = "macos")]
            launch: None,
            step: Step::Bookmarks,
            progress: 1.,
            started: None,
            intro: false,
            finishing: false,
            transfer: Some(Transfer {
                source: elaris_bookmark_import::Source::Chrome,
                started: None,
                elapsed: 0.,
                landed: None,
            }),
            make_default: true,
            sources: vec![],
            selected: None,
            options: ImportOptions::ALL,
            previous: None,
        });
        let landed = |state: &crate::app::AppState| {
            state
                .setup
                .as_ref()
                .unwrap()
                .transfer
                .as_ref()
                .unwrap()
                .landed
        };
        let mut tx = Tx::default();
        state.bookmark_import.running = Some("Chrome".to_owned());
        state.poll_setup(0., &mut tx);
        state.poll_setup(2., &mut tx);
        assert_eq!(landed(&state), None, "still reading");
        state.bookmark_import.running = None;
        state.poll_setup(2.1, &mut tx);
        assert!(landed(&state).is_some_and(|at| (at - 2.1).abs() < 1e-3));

        // A read that finishes at once still plays the minimum hand-over.
        let transfer = state.setup.as_mut().unwrap().transfer.as_mut().unwrap();
        (transfer.started, transfer.landed) = (None, None);
        state.poll_setup(10., &mut tx);
        state.poll_setup(10.5, &mut tx);
        assert_eq!(landed(&state), None);
        state.poll_setup(10. + f64::from(TRANSFER_MIN_SECONDS), &mut tx);
        assert!(landed(&state).is_some());
    }

    #[test]
    fn exit_keeps_setup_mounted_during_expansion_unless_motion_is_reduced() {
        for reduced in [false, true] {
            let mut state = crate::app::AppState::new(None);
            state.settings.reduce_motion = reduced;
            state.setup = Some(Setup {
                pending: None,
                #[cfg(elaris_ui = "macos")]
                launch: None,
                step: Step::Bookmarks,
                progress: 1.,
                started: None,
                intro: false,
                finishing: false,
                transfer: None,
                make_default: false,
                sources: vec![],
                selected: None,
                options: ImportOptions::ALL,
                previous: None,
            });
            let mut tx = Tx::default();
            state.setup_step(None, &mut tx);
            assert_eq!(state.setup.is_none(), reduced);
            state.poll_setup(0., &mut tx);
            state.poll_setup(0.3, &mut tx);
            assert_eq!(state.setup.is_some(), !reduced);
            state.poll_setup(1.8, &mut tx);
            assert!(state.setup.is_none());
        }
    }

    #[test]
    fn alpha_profile_migrates_in_place_and_gets_setup_once() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::for_profile_root(dir.path());
        let config = "[general]\nconfirm_quit = false\n";
        let session = r#"{"version":4,"tabs":[{"url":"https://alpha.test/","title":"Alpha"}],"active_tab":0}"#;
        fs::write(&paths.config_file, config).unwrap();
        fs::write(&paths.session_file, session).unwrap();

        let first = Setup::detect(&paths, false).expect("offer setup on upgrade");
        assert!(first.step == Step::Welcome);
        #[cfg(elaris_ui = "macos")]
        assert!(first.launch.is_some());
        drop(first);
        let profiles = crate::profiles::Profiles::open(paths.clone()).unwrap();
        let profile = profiles
            .services(elaris_core::context::ProfileId::DEFAULT)
            .unwrap();
        let storage = profile.storage();
        let settings = storage.take_config_load().unwrap().unwrap().settings;
        assert!(!settings.confirm_quit);
        assert_eq!(
            storage.take_sessions().unwrap()[0].tabs[0].url,
            "https://alpha.test/"
        );

        let mut resumed = Setup::detect(&paths, false).unwrap();
        #[cfg(elaris_ui = "macos")]
        assert!(resumed.launch.is_some());
        resumed.make_default = false;
        let mut state = crate::app::AppState::new_in(profile.shared(), None);
        state.setup = Some(resumed);
        state.setup_step(None, &mut Tx::default());
        assert!(Setup::detect(&paths, false).is_none());
        assert_eq!(fs::read_to_string(&paths.config_file).unwrap(), config);
        assert_eq!(fs::read_to_string(&paths.session_file).unwrap(), session);
    }

    #[test]
    fn setup_resumes_until_completed_and_skips_existing_installations() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::resolve_with(
            elaris_core::paths::Platform::Linux,
            Some(dir.path()),
            None,
            None,
            None,
            None,
            false,
        )
        .unwrap();
        let setup = Setup::detect(&paths, false).unwrap();
        assert!(setup.selected.is_none());
        fs::write(&paths.history_file, []).unwrap();
        assert!(Setup::detect(&paths, false).is_some());
        fs::remove_file(setup.pending.unwrap()).unwrap();
        assert!(Setup::detect(&paths, false).is_none());
        let replay = Setup::detect(&paths, true).unwrap();
        assert!(replay.pending.is_none());
        assert!(replay.selected.is_none());
        assert!(Setup::detect(&paths, false).is_none());
    }

    pub(crate) fn setup_at(step: Step) -> Setup {
        Setup {
            pending: None,
            #[cfg(elaris_ui = "macos")]
            launch: None,
            step,
            progress: 1.,
            started: None,
            intro: false,
            finishing: false,
            transfer: None,
            make_default: true,
            sources: vec![Source::Arc, Source::Chrome, Source::Firefox, Source::Safari],
            selected: None,
            options: ImportOptions::ALL,
            previous: None,
        }
    }

    #[cfg(elaris_ui = "macos")]
    #[test]
    fn desktop_reveal_runs_until_setup_finishes_and_on_explicit_replay() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::resolve_with(
            elaris_core::paths::Platform::MacOs,
            Some(dir.path()),
            None,
            None,
            None,
            None,
            false,
        )
        .unwrap();
        let first = Setup::detect(&paths, false).unwrap();
        assert!(first.launch.is_some());
        assert!(Setup::detect(&paths, false).unwrap().launch.is_some());
        fs::write(&paths.history_file, []).unwrap();
        fs::remove_file(first.pending.unwrap()).unwrap();
        assert!(Setup::detect(&paths, false).is_none());
        let replay = Setup::detect(&paths, true).unwrap();
        assert!(replay.launch.is_some());
        assert!(replay.pending.is_none());
    }

    #[test]
    #[cfg(elaris_ui = "macos")]
    fn music_can_finish_without_restarting_the_reveal_or_delaying_the_next_step() {
        let mut state =
            crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
        let mut setup = setup_at(Step::Welcome);
        setup.intro = true;
        setup.launch = Some(Default::default());
        state.setup = Some(setup);
        let mut tx = Tx::default();
        assert!(!state.poll_setup(10.1, &mut tx));
        state.setup_step(Some(Step::Look), &mut tx);
        state.poll_setup(10.2, &mut tx);
        state.poll_setup(11.2, &mut tx);
        let setup = state.setup.as_ref().unwrap();
        assert!(setup.launch.is_some());
        assert!(setup.step == Step::Look);
        assert_eq!(setup.progress, 1.);
    }

    #[test]
    fn welcome_title_stays_put_when_the_button_appears() {
        let mut state =
            crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
        let mut setup = setup_at(Step::Welcome);
        setup.intro = true;
        setup.progress = 0.5;
        state.setup = Some(setup);
        let mut ui = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            crate::ui::theme::SETUP_SIZE,
            elaris_ui::Env::new(false, 2.),
        );
        ui.frame(0.);
        let title = ui.presented("welcome-title").unwrap().0;
        assert!(ui.presented("setup-Get started").is_none());
        for progress in [0.8, 0.92, 1.] {
            ui.update(|state, tx| {
                tx.instant();
                state.setup.as_mut().unwrap().progress = progress;
            });
            ui.frame(0.016);
            assert_eq!(ui.presented("welcome-title").unwrap().0, title);
            assert_eq!(ui.presented("setup-Get started").is_some(), progress > 0.84);
        }
    }

    #[test]
    fn browser_replaces_setup_in_the_current_window_bounds() {
        let mut state =
            crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
        let mut setup = setup_at(Step::DefaultBrowser);
        setup.make_default = false;
        state.settings.reduce_motion = false;
        state.setup = Some(setup);
        let mut ui = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            crate::ui::theme::SETUP_SIZE,
            elaris_ui::Env::new(false, 2.),
        );
        ui.frame(0.);
        ui.set_viewport((967., 625.), 2.);
        ui.frame(0.016);
        let bounds = ui.presented("onboarding").unwrap().0;
        assert_eq!(bounds, [0., 0., 967., 625.]);
        ui.update(|state, tx| state.setup_step(None, tx));
        for clock in [0., 0.45, 1.] {
            ui.update(|state, tx| {
                state.poll_setup(clock, tx);
            });
            ui.frame(0.016);
            assert_eq!(ui.presented("window").unwrap().0, bounds);
            assert_eq!(
                ui.presented("onboarding").map(|(rect, _)| rect),
                (clock < 1.).then_some(bounds)
            );
        }
    }

    /// The sidebar is not there during setup, so its list has yet to scroll when setup ends.
    #[test]
    fn the_tab_list_opens_at_the_active_tab_after_setup() {
        for reduce_motion in [false, true] {
            let mut state = crate::app::AppState::new(Some("tab-0.example"));
            state.settings.reduce_motion = reduce_motion;
            for index in 1..40 {
                let url = format!("tab-{index}.example");
                state.browser.open_tab(&url).unwrap();
            }
            let last = state.browser.space_tabs().last().unwrap().id();
            state.activate(last);
            state.setup = Some(Setup {
                make_default: false,
                ..setup_at(Step::Look)
            });
            let mut ui = elaris_ui::Runtime::new(
                state,
                crate::ui::view,
                (960., 640.),
                elaris_ui::Env::new(false, 1.),
            );
            ui.poll = Some(crate::app::poll);
            for _ in 0..10 {
                ui.frame(0.016);
            }
            assert!(ui.presented("tabs-scroll").is_none());

            ui.update(|state, tx| state.setup_step(None, tx));
            for frame in 0..120 {
                ui.update(|state, tx| {
                    state.poll_setup(f64::from(frame) * 0.016, tx);
                });
                ui.frame(0.016);
            }
            assert!(ui.state.setup.is_none());
            let [_, top, _, height] = ui.presented("tabs-scroll").unwrap().0;
            let row = format!("tab-{}", last.raw());
            let [_, y, _, h] = ui.presented(&row).unwrap().0;
            assert!(y >= top - 0.5 && y + h <= top + height + 0.5);
        }
    }

    #[test]
    fn setup_morph_keeps_sidebar_controls_stationary_in_both_directions() {
        let mut state =
            crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
        state.settings.reduce_motion = false;
        state.setup = Some(setup_at(Step::Look));
        let mut ui = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            crate::ui::theme::SETUP_SIZE,
            elaris_ui::Env::new(true, 2.),
        );
        ui.add_font(include_bytes!("../../assets/fonts/allo/AlloVariable.ttf").as_slice());
        for _ in 0..4 {
            ui.frame(0.016);
        }
        let bounds = |ui: &elaris_ui::Runtime<crate::app::AppState>| {
            [
                "setup-sidebar",
                "setup-step-badge",
                "setup-Back",
                "setup-Continue",
            ]
            .map(|key| ui.presented(key).unwrap().0)
        };
        let initial = bounds(&ui);
        for step in [Step::Preferences, Step::Look] {
            ui.update(|s, tx| s.setup_step(Some(step), tx));
            for progress in [0., 0.1, 0.18, 0.25, 0.5, 1.] {
                ui.update(|s, tx| {
                    tx.instant();
                    s.setup.as_mut().unwrap().progress = progress;
                });
                ui.frame(0.016);
                assert_eq!(bounds(&ui), initial);
            }
        }
    }

    #[test]
    fn setup_sidebar_and_actions_stay_aligned_after_welcome() {
        for size in [crate::ui::theme::SETUP_SIZE, (1280., 800.)] {
            let mut state =
                crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
            state.setup = Some(setup_at(Step::Look));
            let mut ui =
                elaris_ui::Runtime::new(state, crate::ui::view, size, elaris_ui::Env::default());
            let mut bounds = None;
            for (step, action) in [
                (Step::Look, "Continue"),
                (Step::Preferences, "Continue"),
                (Step::Bookmarks, "Skip"),
                (Step::DefaultBrowser, "Start browsing"),
            ] {
                ui.update(|s, tx| {
                    s.setup = Some(setup_at(step));
                    tx.instant();
                });
                for _ in 0..3 {
                    ui.frame(0.016);
                }
                let sidebar = ui.presented("setup-sidebar").unwrap().0;
                let button = ui.presented(&format!("setup-{action}")).unwrap().0;
                assert_eq!(sidebar[0] + sidebar[2], size.0);
                assert_eq!(button[1] + button[3], size.1 - 24.);
                assert_eq!(*bounds.get_or_insert((sidebar, button)), (sidebar, button));
            }
        }
    }

    #[test]
    fn setup_import_selects_one_browser_before_confirming_all_data() {
        let mut state =
            crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
        state.setup = Some(setup_at(Step::Bookmarks));
        let size = crate::ui::theme::SETUP_SIZE;
        let mut ui =
            elaris_ui::Runtime::new(state, crate::ui::view, size, elaris_ui::Env::new(false, 1.));
        ui.set_system_reduced_motion(true);
        for _ in 0..10 {
            ui.frame(0.016);
        }
        for removed in [
            "Include open tabs",
            "Include browsing history",
            "Choose file…",
        ] {
            assert!(ui.presented(&format!("setup-{removed}")).is_none());
        }
        assert!(ui.presented("setup-Skip").is_some());
        for (source, expected) in [
            (Source::Arc, Some(Source::Arc)),
            (Source::Chrome, Some(Source::Chrome)),
            (Source::Chrome, None),
        ] {
            let [x, y, w, h] = ui
                .presented(&format!("setup-{}", source.label()))
                .unwrap()
                .0;
            let (x, y) = (x + w / 2., y + h / 2.);
            ui.pointer_move(x, y);
            ui.pointer_down(x, y);
            ui.pointer_up(x, y);
            ui.frame(0.016);
            assert_eq!(ui.state.setup.as_ref().unwrap().selected, expected);
            assert!(ui.state.bookmark_import.running.is_none());
            assert_eq!(ui.presented("setup-Import").is_some(), expected.is_some());
        }
        ui.update(|s, tx| s.setup_confirm_import(tx));
        assert!(ui.state.setup.as_ref().unwrap().step == Step::DefaultBrowser);
    }

    #[test]
    fn setup_tab_import_can_be_disabled_without_enabling_history() {
        let mut state =
            crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
        let mut setup = setup_at(Step::Bookmarks);
        setup.selected = Some(Source::Chrome);
        assert_eq!(
            setup.import_selection(),
            Some((Source::Chrome, ImportOptions::ALL))
        );
        state.setup = Some(setup);
        let mut ui = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            crate::ui::theme::SETUP_SIZE,
            elaris_ui::Env::default(),
        );
        ui.set_system_reduced_motion(true);
        for _ in 0..10 {
            ui.frame(0.016);
        }
        for name in ["Include browsing history", "Include open tabs", "Bookmarks"] {
            let [x, y, w, h] = ui.presented(&format!("setup-{name}")).unwrap().0;
            let (x, y) = (x + w / 2., y + h / 2.);
            ui.pointer_move(x, y);
            ui.pointer_down(x, y);
            ui.pointer_up(x, y);
            ui.frame(0.016);
            let setup = ui.state.setup.as_ref().unwrap();
            assert!(!setup.options.history);
            assert_eq!(setup.options.tabs, name == "Include browsing history");
            assert_eq!(setup.import_selection().is_some(), name != "Bookmarks");
        }
        assert!(!ui.state.bookmark_import.skip_tabs);
        assert!(!ui.state.bookmark_import.include_history);
        ui.update(|s, tx| s.setup_confirm_import(tx));
        assert!(ui.state.setup.as_ref().unwrap().step == Step::DefaultBrowser);
    }

    #[test]
    fn setup_applies_tab_presets_and_only_offers_compatible_styles() {
        use elaris_core::settings::{LayoutPresetId, SidebarSide};
        let mut state =
            crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
        state.setup = Some(setup_at(Step::Look));
        let mut ui = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            crate::ui::theme::SETUP_SIZE,
            elaris_ui::Env::default(),
        );
        ui.set_system_reduced_motion(true);
        ui.frame(0.016);
        let click = |ui: &mut elaris_ui::Runtime<crate::app::AppState>, name: &str| {
            let [x, y, w, h] = ui.presented(&format!("setup-{name}")).unwrap().0;
            let (x, y) = (x + w / 2., y + h / 2.);
            ui.pointer_move(x, y);
            ui.pointer_down(x, y);
            ui.pointer_up(x, y);
            for _ in 0..20 {
                ui.frame(0.016);
            }
        };
        click(&mut ui, "Right");
        click(&mut ui, "Horizontal");
        assert_eq!(ui.state.layout_preset(), Some(LayoutPresetId::Horizontal));
        click(&mut ui, "Dynamic");
        assert_eq!(ui.state.layout_preset(), Some(LayoutPresetId::Dynamic));
        click(&mut ui, "Connected");
        assert!(ui.state.connected_tabs());
        click(&mut ui, "Compact");
        assert_eq!(ui.state.layout_preset(), Some(LayoutPresetId::Compact));
        assert!(ui.presented("setup-Connected").is_none());
        click(&mut ui, "Standard");
        click(&mut ui, "Separate");
        assert!(!ui.state.connected_tabs());
        click(&mut ui, "Vertical");
        assert_eq!(ui.state.layout_preset(), Some(LayoutPresetId::Vertical));
        assert_eq!(ui.state.settings.sidebar_side, SidebarSide::Right);
        assert!(ui.presented("setup-Connected").is_none());
    }

    #[test]
    fn setup_switches_accept_row_clicks_switch_clicks_and_return() {
        use elaris_ui::{Env, Key, KeyEvent, Mods, Runtime};

        for (step, name) in [
            (Step::Preferences, "Content blocking"),
            (Step::DefaultBrowser, "Make Elaris my default browser"),
            (Step::Bookmarks, "Include browsing history"),
        ] {
            let mut state =
                crate::app::AppState::new_in(&crate::profiles::ProfileShared::detached(), None);
            state.setup = Some(setup_at(step));
            if step == Step::Bookmarks {
                state.setup.as_mut().unwrap().selected = Some(Source::Chrome);
            }
            state.default_browser = Some(false);
            let mut ui = Runtime::new(state, crate::ui::view, (960., 720.), Env::new(false, 1.));
            let value = |s: &crate::app::AppState| match step {
                Step::Preferences => s.settings.content_blocking.enabled,
                Step::DefaultBrowser => s.setup.as_ref().unwrap().make_default,
                Step::Bookmarks => s.setup.as_ref().unwrap().options.history,
                _ => unreachable!(),
            };
            let before = value(&ui.state);
            ui.set_system_reduced_motion(true);
            ui.frame(0.);
            ui.frame(0.016);
            let key = format!("setup-{name}");
            let [x, y, w, h] = ui.presented(&key).unwrap().0;
            assert_eq!([w, h], [44., 20.], "{name}");
            let [left, top, width, height] = ui.presented(&format!("setup-row-{name}")).unwrap().0;
            assert!((y + h / 2. - top - height / 2.).abs() <= 1., "{name}");
            assert!(
                x > left + width / 2. && x + w <= left + width + 1.,
                "{name}"
            );
            for (px, expected) in [(left + width / 2., !before), (x + w / 2., before)] {
                let py = y + h / 2.;
                ui.pointer_move(px, py);
                ui.pointer_down(px, py);
                ui.pointer_up(px, py);
                ui.frame(0.016);
                assert_eq!(value(&ui.state), expected, "{name}");
            }
            ui.update(|_, tx| tx.focus(key, true));
            ui.frame(0.016);
            ui.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            ui.frame(0.016);
            assert_eq!(value(&ui.state), !before, "{name}");
        }
    }

    #[test]
    fn escape_skips_setup_without_asking_to_become_default_browser() {
        let mut state = crate::app::AppState::new(None);
        state.settings.reduce_motion = false;
        state.setup = Some(setup_at(Step::Look));
        let mut tx = Tx::default();
        let escape = elaris_ui::KeyEvent {
            key: elaris_ui::Key::Escape,
            mods: elaris_ui::Mods::default(),
        };
        assert!(crate::shortcuts::on_key(&mut state, &escape, &mut tx));
        let setup = state.setup.as_ref().unwrap();
        assert!(setup.finishing);
        assert!(!setup.make_default);

        let mut state = crate::app::AppState::new(None);
        state.settings.reduce_motion = false;
        let mut committed = setup_at(Step::DefaultBrowser);
        committed.finishing = true;
        state.setup = Some(committed);
        assert!(crate::shortcuts::on_key(&mut state, &escape, &mut tx));
        assert!(state.setup.as_ref().unwrap().make_default);
    }

    #[test]
    fn holding_enter_advances_only_one_setup_step() {
        use elaris_ui::{Env, Key, KeyEvent, Mods, Runtime};

        let mut state = crate::app::AppState::new(None);
        state.setup = Some(setup_at(Step::Welcome));
        let mut ui = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::default());
        ui.on_key = Some(crate::shortcuts::on_key);
        let enter = || KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        };
        ui.frame(0.0);
        ui.key(enter());
        ui.frame(1.0);
        assert!(ui.state.setup.as_ref().unwrap().step == Step::Look);
        ui.repeat_key(enter());
        ui.frame(1.0);
        assert!(ui.state.setup.as_ref().unwrap().step == Step::Look);
        ui.key(enter());
        ui.frame(1.0);
        assert!(ui.state.setup.as_ref().unwrap().step == Step::Preferences);
    }

    #[test]
    fn tab_during_setup_reaches_focus_traversal() {
        let mut state = crate::app::AppState::new(None);
        state.setup = Some(setup_at(Step::Welcome));
        let mut tx = Tx::default();
        let tab = elaris_ui::KeyEvent {
            key: elaris_ui::Key::Tab,
            mods: elaris_ui::Mods::default(),
        };
        assert!(!crate::shortcuts::on_key(&mut state, &tab, &mut tx));
        assert!(state.setup.as_ref().unwrap().step == Step::Welcome);
    }
}
