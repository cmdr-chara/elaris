// SPDX-License-Identifier: GPL-3.0-only

//! The worker owns the profile database. A refresh only replaces a usable list
//! after the complete response has been checked. Local lists never need a fetch.

use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use adblock::{Engine, FilterSet};
use elaris_core::settings::{ContentBlockList, ContentBlocking, MAX_CONTENT_BLOCKER_LIST_BYTES};
use rusqlite::{Connection, params};

use super::{Edit, Job};
use crate::engine::{
    self, ContentBlockerListAction, CustomContentBlockerList, CustomContentBlockerListsUpdate,
    Update,
};

const DAY: Duration = Duration::from_secs(86400);

fn url(list: ContentBlockList) -> &'static str {
    match list {
        ContentBlockList::EasyList => "https://easylist.to/easylist/easylist.txt",
        ContentBlockList::EasyPrivacy => "https://easylist.to/easylist/easyprivacy.txt",
        ContentBlockList::CookieNotices => "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
        ContentBlockList::Annoyances => "https://easylist.to/easylist/fanboy-annoyance.txt",
    }
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS lists (
            id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
            builtin INTEGER NOT NULL DEFAULT 0,
            name TEXT NOT NULL, url TEXT UNIQUE, rules TEXT, updated INTEGER NOT NULL DEFAULT 0
        )",
    )?;
    for list in ContentBlockList::ALL {
        db.execute(
            "INSERT OR IGNORE INTO lists(id, builtin, name, url) VALUES (?, 1, ?, ?)",
            params![list.identifier(), list.label(), url(list)],
        )?;
    }
    Ok(db)
}

pub(super) fn run(
    path: &Path,
    jobs: Receiver<Job>,
    results: Sender<(u64, Engine)>,
    updates: Sender<Update>,
) -> Result<(), Box<dyn std::error::Error>> {
    let db = open(path)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut settings = ContentBlocking::default();
    let mut generation = 0;
    let mut next_check = Instant::now() + DAY;
    loop {
        let mut rebuild = true;
        match jobs.recv_timeout(next_check.saturating_duration_since(Instant::now())) {
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                next_check = Instant::now() + DAY;
                rebuild = false;
            }
            Ok(Job::Configure(version, config)) => {
                settings = config;
                generation = version;
            }
            Ok(Job::Lists(tab, edit)) => {
                let action = match edit {
                    Edit::Read => None,
                    Edit::Subscribe(_) => Some(ContentBlockerListAction::SubscriptionAdded),
                    Edit::Import(..) => Some(ContentBlockerListAction::FileImported),
                    Edit::Remove(_) => Some(ContentBlockerListAction::ListRemoved),
                };
                let result = edit_lists(&db, edit);
                rebuild = action.is_some() && result.is_ok();
                let _ = updates.send(Update::ContentBlockerLists(
                    CustomContentBlockerListsUpdate {
                        tab,
                        action,
                        result,
                    },
                ));
                engine::wake_all_windows();
                if !rebuild {
                    continue;
                }
            }
        }
        if !settings.enabled || generation == 0 {
            continue;
        }
        let publish = || -> rusqlite::Result<()> {
            let engine = compile(&db, &settings)?;
            let _ = results.send((generation, engine));
            engine::wake_all_windows();
            Ok(())
        };
        let stale = stale_lists(&db, &settings)?;
        // On subsequent launches use the last good copy while updating it.
        let missing = stale.iter().any(|list| list.missing);
        if rebuild && !missing {
            publish()?;
        }
        if !stale.is_empty() {
            let changed = runtime.block_on(refresh(&db, stale))?;
            next_check = Instant::now() + DAY;
            if changed || (rebuild && missing) {
                publish()?;
            }
        }
    }
    Ok(())
}

fn edit_lists(db: &Connection, edit: Edit) -> Result<Vec<CustomContentBlockerList>, String> {
    match edit {
        Edit::Read => {}
        Edit::Subscribe(url) => {
            db.execute("INSERT INTO lists(name, url) VALUES (?1, ?1)", [url])
                .map_err(|_| "Could not save subscription. Check for duplicate lists.")?;
        }
        Edit::Import(name, contents) => {
            db.execute(
                "INSERT INTO lists(name, rules) VALUES (?, ?)",
                [name, contents],
            )
            .map_err(|error| error.to_string())?;
        }
        Edit::Remove(id) => {
            db.execute("DELETE FROM lists WHERE builtin = 0 AND id = ?", [id])
                .map_err(|error| error.to_string())?;
        }
    }
    let mut query = db
        .prepare("SELECT id, name, url FROM lists WHERE builtin = 0 ORDER BY rowid")
        .map_err(|error| error.to_string())?;
    query
        .query_map([], |row| {
            Ok(CustomContentBlockerList {
                identifier: row.get(0)?,
                name: row.get(1)?,
                url: row.get(2)?,
            })
        })
        .and_then(|rows| rows.collect())
        .map_err(|error| error.to_string())
}

fn enabled(settings: &ContentBlocking, builtin: bool, id: &str) -> bool {
    !builtin || settings.lists.iter().any(|list| list.identifier() == id)
}

fn compile(db: &Connection, settings: &ContentBlocking) -> rusqlite::Result<Engine> {
    let mut set = FilterSet::new(false);
    let mut query = db.prepare("SELECT id, builtin, rules FROM lists WHERE rules IS NOT NULL")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        if enabled(settings, row.get(1)?, &row.get::<_, String>(0)?) {
            set.add_filter_list(row.get(2)?, Default::default());
        }
    }
    set.add_filter_list(settings.custom_filters.clone(), Default::default());
    Ok(Engine::new_with_filter_set(set))
}

struct Download {
    id: String,
    url: String,
    missing: bool,
}

fn stale_lists(db: &Connection, settings: &ContentBlocking) -> rusqlite::Result<Vec<Download>> {
    let mut query = db.prepare(
        "SELECT id, builtin, url, rules IS NULL FROM lists
         WHERE url IS NOT NULL AND updated <= unixepoch() - ? ORDER BY builtin DESC",
    )?;
    let mut rows = query.query([DAY.as_secs() as i64])?;
    let mut stale = Vec::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        if enabled(settings, row.get(1)?, &id) {
            stale.push(Download {
                id,
                url: row.get(2)?,
                missing: row.get(3)?,
            });
        }
    }
    Ok(stale)
}

async fn refresh(db: &Connection, lists: Vec<Download>) -> rusqlite::Result<bool> {
    let Ok(client) = reqwest::Client::builder()
        .user_agent(concat!("Elaris/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(8))
        .build()
    else {
        elaris_core::log::error!("engine", "Could not start filter downloads");
        return Ok(false);
    };
    let mut changed = false;
    let mut tasks = tokio::task::JoinSet::new();
    // Bound the total cold-start wait even with many unavailable subscriptions.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut lists = lists.into_iter();
    loop {
        while tasks.len() < 4 {
            let Some(list) = lists.next() else { break };
            let client = client.clone();
            tasks.spawn(async move {
                let text = download(&client, &list.url).await;
                (list.id, text)
            });
        }
        let Ok(Some(result)) = tokio::time::timeout_at(deadline, tasks.join_next()).await else {
            break;
        };
        if let Ok((id, Some(text))) = result {
            db.execute(
                "UPDATE lists SET rules = ?, updated = unixepoch() WHERE id = ?",
                [text, id],
            )?;
            changed = true;
        } else {
            elaris_core::log::warn!("engine", "Filter download failed, keeping cached rules");
        }
    }
    Ok(changed)
}

async fn download(client: &reqwest::Client, url: &str) -> Option<String> {
    let mut response = client.get(url).send().await.ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    if response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/html"))
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if (bytes.len() + chunk.len()) as u64 > MAX_CONTENT_BLOCKER_LIST_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(bytes).ok()?;
    let first = text.trim_start_matches('\u{feff}').trim_start();
    if first.starts_with('<') || text.contains('\0') {
        return None;
    }
    text.lines()
        .any(|line| adblock::lists::parse_filter(line.trim(), false, Default::default()).is_ok())
        .then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use adblock::request::Request;

    fn blocks(engine: &Engine, url: &str, source: &str, kind: &str) -> bool {
        let request = Request::new(url, source, kind, "GET").unwrap();
        engine.check_network_request(&request).should_block()
    }

    #[test]
    fn cached_lists_obey_selection_resource_type_site_and_custom_exceptions() {
        let db = open(Path::new(":memory:")).unwrap();
        let mut config = ContentBlocking::default();
        let stale = stale_lists(&db, &config).unwrap();
        assert_eq!(stale.len(), 2);
        assert!(stale.iter().all(|list| list.missing));
        db.execute(
            "UPDATE lists SET rules = ?, updated = unixepoch() WHERE id = 'easyList'",
            ["||cdn.example.co.uk^$script,third-party"],
        )
        .unwrap();
        config.custom_filters = "@@||cdn.example.co.uk/allowed.js$script".into();
        let engine = compile(&db, &config).unwrap();
        let ad = "https://cdn.example.co.uk/ad.js";
        let site = "https://news.other.co.uk/";
        assert!(blocks(&engine, ad, site, "script"));
        assert!(!blocks(&engine, ad, site, "image"));
        assert!(!blocks(&engine, ad, "https://app.example.co.uk/", "script"));
        assert!(!blocks(
            &engine,
            "https://cdn.example.co.uk/allowed.js",
            site,
            "script"
        ));
        assert_eq!(stale_lists(&db, &config).unwrap().len(), 1);
        config.lists.clear();
        assert!(stale_lists(&db, &config).unwrap().is_empty());
        assert!(!blocks(&compile(&db, &config).unwrap(), ad, site, "script"));
    }

    #[test]
    fn failed_subscription_refresh_preserves_cached_rules() {
        let db = open(Path::new(":memory:")).unwrap();
        let config = ContentBlocking {
            lists: Default::default(),
            ..Default::default()
        };
        let url = "https://filters.test/rules";
        let lists = edit_lists(&db, Edit::Subscribe(url.into())).unwrap();
        assert_eq!(lists[0].url.as_deref(), Some(url));
        assert!(edit_lists(&db, Edit::Subscribe(url.into())).is_err());
        db.execute(
            "UPDATE lists SET rules = ? WHERE url = ?",
            ["||tracker.test^", url],
        )
        .unwrap();
        let mut stale = stale_lists(&db, &config).unwrap();
        assert_eq!(stale.len(), 1);
        assert!(!stale[0].missing);
        // Exercise a failed download without contacting an external server.
        stale[0].url = "invalid URL".into();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(!runtime.block_on(refresh(&db, stale)).unwrap());
        assert!(blocks(
            &compile(&db, &config).unwrap(),
            "https://tracker.test/pixel",
            "https://news.test/",
            "image",
        ));
    }

    #[test]
    fn imports_persist_only_in_the_owning_profile_and_can_be_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.sqlite");
        let db = open(&path).unwrap();
        let lists =
            edit_lists(&db, Edit::Import("Local".into(), "||tracker.test^".into())).unwrap();
        drop(db);
        let db = open(&path).unwrap();
        assert_eq!(edit_lists(&db, Edit::Read).unwrap(), lists);
        let blocked = |db| {
            blocks(
                &compile(db, &ContentBlocking::default()).unwrap(),
                "https://tracker.test/pixel",
                "https://news.test/",
                "image",
            )
        };
        assert!(blocked(&db));
        let other = open(Path::new(":memory:")).unwrap();
        assert!(!blocked(&other));
        assert!(
            edit_lists(&db, Edit::Remove(lists[0].identifier.clone()))
                .unwrap()
                .is_empty()
        );
        assert!(!blocked(&db));
    }
}
