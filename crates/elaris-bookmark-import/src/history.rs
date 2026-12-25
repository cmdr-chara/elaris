// SPDX-License-Identifier: GPL-3.0-only

//! Browsing history from other browsers: Chromium's `History`, Firefox's `places.sqlite` and
//! Safari's `History.db`, each read from a copy so a running browser's lock doesn't matter.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, params};

use crate::source::{Layout, chromium_file, protected};
use crate::{Error, Source};

/// The most addresses one import brings over, most recent first.
pub const MAX_VISITS: usize = 50_000;

/// Microseconds between 1601, which Chromium counts from, and the Unix epoch.
const CHROMIUM_EPOCH_US: i64 = 11_644_473_600_000_000;
/// Seconds between the Unix epoch and 2001, which Safari counts from.
const SAFARI_EPOCH_S: f64 = 978_307_200.;

/// One address another browser visited.
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub url: String,
    pub title: String,
    /// The latest visit, in microseconds since the Unix epoch.
    pub last_visited: i64,
    pub visit_count: i64,
}

impl Source {
    /// Whether this browser's history is on this device.
    pub fn has_history(self) -> bool {
        self.history_file().is_some()
    }

    /// Reads up to [`MAX_VISITS`] of this browser's most recently visited addresses.
    pub fn load_history(self) -> Result<Vec<Visit>, Error> {
        let (path, read) = self.history_file().ok_or(Error::NotFound(self.label()))?;
        let scratch = tempfile::tempdir().map_err(Error::invalid)?;
        let database = open_copy(&path, scratch.path()).map_err(|error| match error {
            Error::Invalid(_)
                if fs::File::open(&path)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) =>
            {
                Error::Denied(self.label())
            }
            other => other,
        })?;
        read(&database).map_err(Error::invalid)
    }

    fn history_file(self) -> Option<(PathBuf, HistoryReader)> {
        match self.layout() {
            Layout::Safari => {
                let home = PathBuf::from(std::env::var_os("HOME")?);
                Some((protected(home.join("Library/Safari/History.db"))?, safari))
            }
            Layout::Firefox(..) => {
                let path = self.firefox_profile()?.join("places.sqlite");
                path.is_file().then_some((path, firefox))
            }
            Layout::Ardia => None,
            layout => Some((
                chromium_file(&layout.chromium_data()?, "History")?,
                chromium,
            )),
        }
    }
}

type HistoryReader = fn(&Connection) -> rusqlite::Result<Vec<Visit>>;

/// Copies a database and its write-ahead log aside and opens the copy read-only.
pub(crate) fn open_copy(path: &Path, dir: &Path) -> Result<Connection, Error> {
    let name = path
        .file_name()
        .ok_or_else(|| Error::invalid("no file name"))?;
    let copy = dir.join(name);
    fs::copy(path, &copy).map_err(Error::invalid)?;
    for suffix in ["-wal", "-shm"] {
        let mut side = path.as_os_str().to_owned();
        side.push(suffix);
        let side = PathBuf::from(side);
        if side.is_file() {
            let mut target = copy.as_os_str().to_owned();
            target.push(suffix);
            fs::copy(&side, PathBuf::from(target)).map_err(Error::invalid)?;
        }
    }
    Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(Error::invalid)
}

fn collect(
    database: &Connection,
    sql: &str,
    time: impl Fn(f64) -> i64,
) -> rusqlite::Result<Vec<Visit>> {
    let mut statement = database.prepare(sql)?;
    let rows = statement.query_map(params![MAX_VISITS as i64], |row| {
        Ok(Visit {
            url: row.get(0)?,
            title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
            last_visited: time(row.get(2)?),
            visit_count: row.get::<_, i64>(3)?.max(1),
        })
    })?;
    Ok(rows
        .flatten()
        .filter(|visit| visit.url.starts_with("http://") || visit.url.starts_with("https://"))
        .collect())
}

pub(crate) fn chromium(database: &Connection) -> rusqlite::Result<Vec<Visit>> {
    collect(
        database,
        "SELECT url, title, CAST(last_visit_time AS REAL), visit_count FROM urls
         WHERE last_visit_time > 0 AND hidden = 0
         ORDER BY last_visit_time DESC LIMIT ?1",
        |time| time as i64 - CHROMIUM_EPOCH_US,
    )
}

pub(crate) fn firefox(database: &Connection) -> rusqlite::Result<Vec<Visit>> {
    collect(
        database,
        "SELECT url, title, CAST(last_visit_date AS REAL), visit_count FROM moz_places
         WHERE last_visit_date IS NOT NULL AND visit_count > 0 AND hidden = 0
         ORDER BY last_visit_date DESC LIMIT ?1",
        |time| time as i64,
    )
}

pub(crate) fn safari(database: &Connection) -> rusqlite::Result<Vec<Visit>> {
    collect(
        database,
        "SELECT i.url, (SELECT v2.title FROM history_visits v2 WHERE v2.history_item = i.id
                        ORDER BY v2.visit_time DESC LIMIT 1),
                MAX(v.visit_time), i.visit_count
         FROM history_items i JOIN history_visits v ON v.history_item = i.id
         GROUP BY i.id ORDER BY MAX(v.visit_time) DESC LIMIT ?1",
        |time| ((time + SAFARI_EPOCH_S) * 1e6) as i64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database(schema: &str) -> Connection {
        let database = Connection::open_in_memory().unwrap();
        database.execute_batch(schema).unwrap();
        database
    }

    #[test]
    fn chromium_history_converts_times_and_skips_hidden_and_non_web_rows() {
        let database = database(
            "CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
             INSERT INTO urls VALUES ('https://a.example/', 'A', 3, 13350000000000000, 0);
             INSERT INTO urls VALUES ('https://b.example/', 'B', 1, 13340000000000000, 1);
             INSERT INTO urls VALUES ('chrome://settings/', 'S', 9, 13360000000000000, 0);",
        );
        let visits = chromium(&database).unwrap();
        assert_eq!(visits.len(), 1);
        assert_eq!(visits[0].url, "https://a.example/");
        assert_eq!(visits[0].visit_count, 3);
        assert_eq!(
            visits[0].last_visited,
            13_350_000_000_000_000 - CHROMIUM_EPOCH_US
        );
    }

    #[test]
    fn firefox_history_keeps_unix_microseconds_newest_first() {
        let database = database(
            "CREATE TABLE moz_places (url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER, hidden INTEGER);
             INSERT INTO moz_places VALUES ('https://old.example/', NULL, 2, 1000, 0);
             INSERT INTO moz_places VALUES ('https://new.example/', 'New', 5, 2000, 0);
             INSERT INTO moz_places VALUES ('https://never.example/', 'Never', 0, NULL, 0);",
        );
        let visits = firefox(&database).unwrap();
        let urls: Vec<_> = visits.iter().map(|v| v.url.as_str()).collect();
        assert_eq!(urls, ["https://new.example/", "https://old.example/"]);
        assert_eq!(visits[1].title, "");
        assert_eq!(visits[0].last_visited, 2000);
    }

    #[test]
    fn safari_history_takes_the_latest_visit_and_its_title() {
        let database = database(
            "CREATE TABLE history_items (id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
             CREATE TABLE history_visits (id INTEGER PRIMARY KEY, history_item INTEGER, visit_time REAL, title TEXT);
             INSERT INTO history_items VALUES (1, 'https://a.example/', 4);
             INSERT INTO history_visits VALUES (1, 1, 100.0, 'Old title');
             INSERT INTO history_visits VALUES (2, 1, 200.0, 'New title');",
        );
        let visits = safari(&database).unwrap();
        assert_eq!(visits.len(), 1);
        assert_eq!(visits[0].title, "New title");
        assert_eq!(visits[0].visit_count, 4);
        assert_eq!(
            visits[0].last_visited,
            ((200. + SAFARI_EPOCH_S) * 1e6) as i64
        );
    }

    /// Reads the real browsers on this machine: `cargo test -p elaris-bookmark-import -- --ignored`.
    #[test]
    #[ignore]
    fn reads_local_browsers() {
        for source in Source::ALL {
            if source.has_history() {
                match source.load_history() {
                    Ok(visits) => println!("{}: {} visits", source.label(), visits.len()),
                    Err(error) => println!("{}: {error}", source.label()),
                }
            }
        }
    }
}
