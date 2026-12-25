// SPDX-License-Identifier: GPL-3.0-only

mod manager;
mod worker;

use elaris::engine_api::CustomContentBlockerList;
use elaris_core::profiles::ProfileLease;
use elaris_core::settings::ContentBlocking;
use std::collections::BTreeSet;
use std::ffi::CString;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Instant;

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Site {
    pub enabled: bool,
    pub excluded: bool,
    pub paused: bool,
    pub aggressive: bool,
    pub blocked: Option<u64>,
    pub logging: bool,
    pub log: Vec<String>,
    pub picker: bool,
    pub hidden: bool,
}

impl std::fmt::Debug for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Site")
            .field("enabled", &self.enabled)
            .field("blocked", &self.blocked)
            .field("logging", &self.logging)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    ToggleSite,
    TogglePause,
    ToggleLog,
    Pick,
    Restore,
    Settings,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Policy {
    pub enabled: bool,
    pub exceptions: Vec<String>,
    pub rules: Arc<CString>,
}

impl std::fmt::Debug for Policy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Policy")
            .field("enabled", &self.enabled)
            .field("exceptions", &self.exceptions.len())
            .field("bytes", &self.rules.as_bytes().len())
            .finish()
    }
}

pub(crate) enum Job {
    Configure(ContentBlocking, bool),
    Subscribe(String),
    Import(String, String),
    Remove(String),
    Refresh,
}

#[derive(Default)]
struct Published {
    revision: u64,
    rules: Arc<CString>,
    lists: Vec<CustomContentBlockerList>,
    status: String,
    pauses: [BTreeSet<String>; 2],
}

#[derive(Default)]
pub(crate) struct Service {
    sender: OnceLock<mpsc::Sender<Job>>,
    state: Arc<Mutex<Published>>,
}

#[derive(Default)]
pub(crate) struct Window {
    #[cfg(feature = "ladybird-bridge")]
    pub starting: bool,
    pub next_poll: Option<Instant>,
    pub status: String,
    revision: u64,
}

impl Service {
    pub fn configure(&self, lease: Arc<ProfileLease>, config: &ContentBlocking, private: bool) {
        if private && self.sender.get().is_some() {
            return;
        }
        let sender = self.sender.get_or_init(|| {
            let (sender, receiver) = mpsc::channel();
            let state = Arc::clone(&self.state);
            if std::thread::Builder::new()
                .name("shields".into())
                .spawn(move || worker::run(lease, receiver, state))
                .is_err()
            {
                let mut state = self.state.lock().unwrap();
                state.status = "Cannot start the filter updater".into();
                state.revision += 1;
            }
            sender
        });
        let _ = sender.send(Job::Configure(config.clone(), private));
    }

    pub fn submit(&self, job: Job) -> bool {
        self.sender.get().is_some_and(|s| s.send(job).is_ok())
    }

    pub fn paused(&self, private: bool, host: &str) -> bool {
        self.state.lock().unwrap().pauses[usize::from(private)].contains(host)
    }

    pub fn pause(&self, private: bool, host: String) {
        let mut state = self.state.lock().unwrap();
        let paused = &mut state.pauses[usize::from(private)];
        if !paused.remove(&host) {
            paused.insert(host);
        }
        state.revision += 1;
        drop(state);
        crate::engine::wake_all_windows();
    }

    pub fn clear_private(&self) {
        self.state.lock().unwrap().pauses[1].clear();
    }

    pub fn policy(&self, config: &ContentBlocking, private: bool) -> Policy {
        let state = self.state.lock().unwrap();
        Policy {
            enabled: config.enabled,
            exceptions: config
                .disabled_sites
                .union(&state.pauses[usize::from(private)])
                .cloned()
                .collect(),
            rules: state.rules.clone(),
        }
    }

    pub fn poll(&self, window: &mut Window, lists: &mut Vec<CustomContentBlockerList>) -> bool {
        let state = self.state.lock().unwrap();
        // A new window can poll the shared policy before its on-ready callback asks to
        // start the engine. An already published policy must satisfy that request too.
        #[cfg(feature = "ladybird-bridge")]
        let starting_with_policy = window.starting && state.revision != 0;
        #[cfg(not(feature = "ladybird-bridge"))]
        let starting_with_policy = false;
        if state.revision == window.revision && !starting_with_policy {
            return false;
        }
        window.revision = state.revision;
        window.status.clone_from(&state.status);
        lists.clone_from(&state.lists);
        true
    }
}

#[cfg(all(test, feature = "ladybird-bridge"))]
mod tests {
    use super::*;

    #[test]
    fn starting_a_window_after_it_polled_the_policy_does_not_wait_for_another_revision() {
        let service = Service::default();
        let mut window = Window::default();
        let mut lists = Vec::new();
        // A window waiting on the first publication must not start with an empty policy.
        window.starting = true;
        assert!(!service.poll(&mut window, &mut lists));

        // A window may observe an existing profile's policy before its on-ready callback.
        window.starting = false;
        service.state.lock().unwrap().revision = 1;
        assert!(service.poll(&mut window, &mut lists));
        assert!(!service.poll(&mut window, &mut lists));
        window.starting = true;
        assert!(service.poll(&mut window, &mut lists));
        // Consuming the start request must not keep producing change notifications.
        window.starting = false;
        assert!(!service.poll(&mut window, &mut lists));
    }
}
