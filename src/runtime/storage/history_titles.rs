// SPDX-License-Identifier: GPL-3.0-only

//! Title changes on their way to the history database. A page can change its title each second, so
//! new titles wait for their turn, and only the latest one for each address is written.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use elaris_core::history::History;

use super::history_cache::{SharedHistory, refresh_history};

/// How long after one title write the next may follow.
#[cfg(not(test))]
const WRITE_INTERVAL: Duration = Duration::from_secs(5);
#[cfg(test)]
const WRITE_INTERVAL: Duration = Duration::from_millis(100);

/// How many addresses can have a title waiting before all of them are written.
const WAITING_LIMIT: usize = 32;

#[derive(Default)]
pub(super) struct HistoryTitles {
    waiting: HashMap<String, String>,
    /// When titles last reached the database, or failed to.
    written_at: Option<Instant>,
    retrying: bool,
}

impl HistoryTitles {
    /// Writes a title at once, or keeps it as the latest for its address while an earlier write is
    /// less than `WRITE_INTERVAL` old.
    pub(super) fn update(
        &mut self,
        history: &History,
        shared: &SharedHistory,
        url: String,
        title: String,
    ) {
        // An empty title is never saved, so it must not replace one that is waiting.
        if title.is_empty() {
            return;
        }
        // A failed transaction can leave a full batch. Never grow it without bound or
        // repeatedly attempt a failing write for each arriving title.
        if self.waiting.len() >= WAITING_LIMIT && !self.waiting.contains_key(&url) {
            self.write_if_due(history, shared);
            if self.waiting.len() >= WAITING_LIMIT {
                return;
            }
        }
        self.waiting.insert(url, title);
        if self.waiting.len() >= WAITING_LIMIT {
            self.write(history, shared);
        } else {
            self.write_if_due(history, shared);
        }
    }

    /// How long until the waiting titles are due, or `None` when there are none.
    pub(super) fn due_in(&self) -> Option<Duration> {
        (!self.waiting.is_empty()).then(|| {
            self.written_at.map_or(Duration::ZERO, |at| {
                WRITE_INTERVAL.saturating_sub(at.elapsed())
            })
        })
    }

    pub(super) fn write_if_due(&mut self, history: &History, shared: &SharedHistory) {
        if self.due_in().is_some_and(|wait| wait.is_zero()) {
            self.write(history, shared);
        }
    }

    /// Forget a title superseded by a new visit or deletion.
    pub(super) fn forget(&mut self, url: &str) {
        self.waiting.remove(url);
    }

    /// A successful history clear invalidates any outstanding titles.
    pub(super) fn clear(&mut self) {
        self.waiting.clear();
    }

    /// Writes waiting titles, respecting the retry interval after a failed transaction.
    pub(super) fn write(&mut self, history: &History, shared: &SharedHistory) {
        if self.retrying && self.due_in().is_some_and(|wait| !wait.is_zero()) {
            return;
        }
        self.write_now(history, shared);
    }

    /// Writes or retries immediately at an explicit flush or shutdown.
    pub(super) fn write_now(&mut self, history: &History, shared: &SharedHistory) {
        if self.waiting.is_empty() {
            return;
        }
        match history.update_titles(
            self.waiting
                .iter()
                .map(|(url, title)| (url.clone(), title.clone())),
        ) {
            Ok(changed) => {
                self.waiting.clear();
                self.retrying = false;
                if !changed {
                    return;
                }
                refresh_history(history, shared);
            }
            Err(error) => {
                self.retrying = true;
                elaris_core::log::warn!("storage", "cannot update history titles: {error}");
            }
        }
        self.written_at = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::history::HistoryHandle;
    use crate::storage::{HistoryEvent, HistoryMutation, Paths, Storage, tests::TempDir};

    const TIMER: &str = "https://timer.example/";

    fn saved_title(paths: &Paths, url: &str) -> Option<String> {
        rusqlite::Connection::open(&paths.history_file)
            .unwrap()
            .query_row("SELECT title FROM history WHERE url = ?1", [url], |row| {
                row.get(0)
            })
            .ok()
    }

    fn visited(temp: &TempDir) -> (Storage, Paths) {
        let paths = Paths::for_profile_root(&temp.0);
        let storage = Storage::open(paths.clone()).unwrap();
        storage.history().record_visit(TIMER, "0").unwrap();
        storage.flush_on_close().unwrap();
        (storage, paths)
    }

    #[test]
    fn a_burst_of_titles_is_written_together_and_an_unchanged_one_not_at_all() {
        let temp = TempDir::new();
        let (storage, paths) = visited(&temp);
        let history = storage.history();
        let before = history.revision();
        for tick in 1..=50 {
            history.update_title(TIMER, &tick.to_string()).unwrap();
        }
        storage.flush_on_close().unwrap();
        let refreshes = history.revision() - before;
        assert!((1..10).contains(&refreshes), "{refreshes} refreshes");
        assert_eq!(saved_title(&paths, TIMER).as_deref(), Some("50"));

        let before = history.revision();
        history.update_title(TIMER, "50").unwrap();
        history.update_title(TIMER, "").unwrap();
        history
            .update_title("https://never-visited.example/", "New")
            .unwrap();
        storage.flush_on_close().unwrap();
        assert_eq!(history.revision(), before, "nothing changed");
    }

    #[test]
    fn a_waiting_title_is_written_in_turn_while_the_queue_is_idle_or_busy() {
        let temp = TempDir::new();
        let (storage, paths) = visited(&temp);
        let history = storage.history();
        for busy in [false, true] {
            let latest = format!("latest, busy: {busy}");
            history.update_title(TIMER, "first").unwrap();
            history.update_title(TIMER, &latest).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while saved_title(&paths, TIMER).as_deref() != Some(&latest) {
                assert!(Instant::now() < deadline, "never written");
                if busy {
                    history
                        .update_title("https://never-visited.example/", "New")
                        .unwrap();
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[test]
    fn searches_and_pages_include_a_waiting_title() {
        let temp = TempDir::new();
        let (storage, _) = visited(&temp);
        let history = storage.history();
        history.update_title(TIMER, "first").unwrap();
        history.update_title(TIMER, "second").unwrap();
        history.request_search("second").unwrap();
        history.update_title(TIMER, "third").unwrap();
        history.request_page(1, 1, "third", None).unwrap();
        storage.flush_on_close().unwrap();
        assert_eq!(
            history.shared.snapshot.read().unwrap().searches["second"].len(),
            1
        );
        let events = history.take_events(1);
        let [HistoryEvent::Page(_, _, Ok(page))] = &events[..] else {
            panic!("expected one page, got {events:?}");
        };
        assert_eq!(page.entries[0].entry.title, "third");
    }

    #[test]
    fn a_waiting_title_never_returns_after_its_address_is_removed() {
        type Delete = fn(&HistoryHandle) -> Result<(), String>;
        let deletions: [Delete; 3] = [
            |history| history.mutate(1, HistoryMutation::Remove(vec![TIMER.into()])),
            |history| history.mutate(1, HistoryMutation::Clear),
            |history| history.clear_data(1, true, Some(0), None),
        ];
        for delete in deletions {
            let temp = TempDir::new();
            let (storage, paths) = visited(&temp);
            let history = storage.history();
            history.update_title(TIMER, "first").unwrap();
            history.update_title(TIMER, "waiting").unwrap();
            delete(history).unwrap();
            // Without a flush in between, which would drop a leftover title before the new visit.
            history.record_visit(TIMER, "").unwrap();
            storage.flush_on_close().unwrap();
            assert_eq!(saved_title(&paths, TIMER).as_deref(), Some(TIMER));
        }
    }

    #[test]
    fn a_failed_batch_is_retried_without_growing_or_losing_its_latest_titles() {
        let temp = TempDir::new();
        let path = temp.0.join("history.sqlite");
        let history = History::open(&path).unwrap();
        let shared = SharedHistory::default();
        let external = rusqlite::Connection::open(&path).unwrap();
        external
            .execute_batch(
                "CREATE TRIGGER fail_title BEFORE UPDATE OF title ON history
             BEGIN SELECT RAISE(ABORT, 'temporary failure'); END;",
            )
            .unwrap();

        let mut titles = HistoryTitles::default();
        // New visits insert rows; the trigger only rejects subsequent title updates.
        for page in 0..WAITING_LIMIT * 2 {
            let url = format!("https://example.com/{page}");
            history.record_visit(&url, "").unwrap();
            titles.update(&history, &shared, url, format!("Page {page}"));
        }
        assert_eq!(titles.waiting.len(), WAITING_LIMIT);
        assert!(titles.retrying);
        titles.update(
            &history,
            &shared,
            "https://example.com/0".into(),
            "Latest".into(),
        );
        assert_eq!(titles.waiting.len(), WAITING_LIMIT);

        external.execute_batch("DROP TRIGGER fail_title;").unwrap();
        titles.write_now(&history, &shared);
        assert!(titles.waiting.is_empty());
        assert_eq!(history.search("Latest", 100).unwrap().len(), 1);
        assert_eq!(
            history.search("Page ", 100).unwrap().len(),
            WAITING_LIMIT - 1
        );
    }

    #[test]
    fn a_failed_waiting_title_cannot_replace_a_new_visit_or_return_after_clear() {
        let temp = TempDir::new();
        let (storage, paths) = visited(&temp);
        let external = rusqlite::Connection::open(&paths.history_file).unwrap();
        let block = || {
            external
                .execute_batch(
                    "CREATE TRIGGER fail_title BEFORE UPDATE OF title ON history
                 WHEN NEW.title = 'waiting'
                 BEGIN SELECT RAISE(ABORT, 'temporary failure'); END;",
                )
                .unwrap();
        };
        let unblock = || external.execute_batch("DROP TRIGGER fail_title;").unwrap();
        let history = storage.history();

        block();
        history.update_title(TIMER, "waiting").unwrap();
        history.record_visit(TIMER, "new navigation").unwrap();
        storage.flush_on_close().unwrap();
        unblock();
        storage.flush_on_close().unwrap();
        assert_eq!(
            saved_title(&paths, TIMER).as_deref(),
            Some("new navigation")
        );

        type Delete = fn(&HistoryHandle) -> Result<(), String>;
        let deletions: [Delete; 3] = [
            |history| history.mutate(1, HistoryMutation::Remove(vec![TIMER.into()])),
            |history| history.mutate(1, HistoryMutation::Clear),
            |history| history.clear_data(1, true, Some(0), None),
        ];
        for delete in deletions {
            block();
            history.update_title(TIMER, "waiting").unwrap();
            delete(history).unwrap();
            history.record_visit(TIMER, "").unwrap();
            storage.flush_on_close().unwrap();
            unblock();
            storage.flush_on_close().unwrap();
            assert_eq!(saved_title(&paths, TIMER).as_deref(), Some(TIMER));
        }
    }

    #[test]
    fn waiting_titles_stay_bounded() {
        let temp = TempDir::new();
        let history = History::open(&temp.0.join("history.sqlite")).unwrap();
        let shared = SharedHistory::default();
        let mut titles = HistoryTitles::default();
        for page in 0..WAITING_LIMIT * 3 {
            let url = format!("https://example.com/{page}");
            history.record_visit(&url, "").unwrap();
            // Exercise the size limit independently of the timer, even after a batch flush.
            titles.written_at = Some(Instant::now() + Duration::from_secs(60));
            titles.update(&history, &shared, url, format!("Page {page}"));
            assert_eq!(titles.waiting.len(), (page + 1) % WAITING_LIMIT);
        }
        assert_eq!(
            history.search("Page ", 100).unwrap().len(),
            WAITING_LIMIT * 3
        );
    }
}
