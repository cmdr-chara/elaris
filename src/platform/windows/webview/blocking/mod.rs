// SPDX-License-Identifier: GPL-3.0-only

//! One ruleset per WebView2 profile. Only the UI thread touches the COM objects.
//! Downloads, storage and filter compilation run on a separate thread.
mod lists;
mod requests;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use adblock::Engine;
use elaris_core::settings::ContentBlocking;

use crate::engine::{self, Update};
use crate::profiles::{ProfileServices, ProfileShared};
use crate::tab::TabId;

pub(super) use requests::listen;

pub(super) type Rules = Rc<RefCell<Option<Engine>>>;

pub(super) struct Blocker {
    pub(super) rules: Rules,
    revision: u64,
    settings: Option<ContentBlocking>,
    jobs: Sender<Job>,
    compiled: Receiver<(u64, Engine)>,
    generation: u64,
    pending: bool,
}

pub(super) enum Edit {
    Read,
    Subscribe(String),
    Import(String, String),
    Remove(String),
}

enum Job {
    Configure(u64, ContentBlocking),
    Lists(TabId, Edit),
}

impl Blocker {
    pub(super) fn new(profile: &ProfileServices, updates: Sender<Update>) -> Self {
        let (jobs, work) = mpsc::channel();
        let (results, compiled) = mpsc::channel();
        let lease = profile.lease();
        if let Err(error) = std::thread::Builder::new()
            .name("content-blocking".into())
            .spawn(move || {
                let path = lease.paths().profile_dir.join("content-blocking.sqlite");
                if let Err(error) = lists::run(&path, work, results, updates) {
                    elaris_core::log::error!("engine", "Content blocking failed: {error}");
                    engine::wake_all_windows();
                }
            })
        {
            elaris_core::log::error!("engine", "Could not start content blocking: {error}");
        }
        Self {
            rules: Rules::default(),
            revision: u64::MAX,
            settings: None,
            jobs,
            compiled,
            generation: 0,
            pending: false,
        }
    }

    pub(super) fn lists(&self, tab: TabId, edit: Edit) {
        let _ = self.jobs.send(Job::Lists(tab, edit));
    }

    pub(super) fn ready(&self) -> bool {
        !self.pending
    }

    pub(super) fn poll(&mut self, shared: &ProfileShared) {
        // The profile publishes the full settings, including list choices for non-default
        // profiles. Session-scoped engine commands only carry the on/off switch.
        if let Some((settings, revision)) = shared.settings_since(self.revision) {
            self.revision = revision;
            let blocking = settings.content_blocking;
            if self.settings.as_ref() != Some(&blocking) {
                self.generation += 1;
                self.pending = blocking.enabled;
                if !blocking.enabled {
                    self.rules.take();
                }
                self.settings = Some(blocking.clone());
                let _ = self.jobs.send(Job::Configure(self.generation, blocking));
            }
        }
        loop {
            match self.compiled.try_recv() {
                Ok((generation, engine)) if generation == self.generation => {
                    self.rules.replace(Some(engine));
                    self.pending = false;
                }
                Ok(_) => {} // A previous build finished after a settings change.
                Err(TryRecvError::Disconnected) => {
                    self.pending = false;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
    }
}
