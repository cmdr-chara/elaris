// SPDX-License-Identifier: GPL-3.0-only

//! The registry of profiles and the lifecycle of their storage.
//!
//! A profile's identity is a number the registry allocates once and never reuses. Its name is
//! display metadata, so renaming never moves data. The default profile adopted the legacy layout in
//! place and keeps those paths. Every other profile owns `profiles/<id>`.
//!
//! Registration, deletion and recovery serialize on a lock file, so several processes agree on the
//! registry. A lease is a shared lock on the profile's own lock file. Deletion first fences the
//! profile in the registry, so nothing new can acquire it, and removes data only once it holds the
//! exclusive lock, which means every lease in every process has been released.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::context::ProfileId;
use crate::paths::Paths;

const VERSION: u32 = 1;
const OWNER_FILE: &str = ".elaris-profile-owner";
const MAX_NAME_CHARS: usize = 64;
const MAX_TOKEN_CHARS: usize = 24;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileState {
    /// Allocated, storage not yet complete. Recovery removes it if its creator is gone.
    Creating,
    Active,
    /// Fenced against new leases. Data is removed once every lease is released.
    Deleting,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Record {
    id: u64,
    name: String,
    state: ProfileState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<[u8; 16]>,
    /// A token the interface resolves to a colour. Unknown tokens fall back to the interface's
    /// default for the profile, so an older or newer build never fails on one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    /// A token the interface resolves to an icon, with the same fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Document {
    version: u32,
    next_id: u64,
    profiles: Vec<Record>,
}

/// The directories a native browsing session keeps its website data and its caches in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeRoots {
    pub data: PathBuf,
    pub cache: PathBuf,
}

/// What callers see of a registered profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileInfo {
    pub id: ProfileId,
    pub name: String,
    pub state: ProfileState,
    pub color: Option<String>,
    pub icon: Option<String>,
}

#[derive(Clone)]
pub struct ProfileRegistry {
    default_paths: Paths,
    directory: PathBuf,
}

/// Keeps a profile's storage from being deleted, in this process and in others, until dropped.
pub struct ProfileLease {
    id: ProfileId,
    paths: Paths,
    /// Beside the registry for the default profile, whose own directory is the legacy layout.
    native_base: PathBuf,
    /// Asked whether the profile is still active before native storage opens in it.
    registry: ProfileRegistry,
    _lock: File,
}

impl ProfileLease {
    pub fn id(&self) -> ProfileId {
        self.id
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// Where the native session of `container` keeps its data, or `None` for the default container
    /// of the default profile, which is the engine's own session on the legacy layout. Each
    /// container of each profile has roots of its own, so no two sessions share a directory. The
    /// parents are created private to this user. The engine creates and locks the last component,
    /// which it requires to be named `Identity-<container>`.
    pub fn native_roots(
        &self,
        container: crate::context::ContainerId,
    ) -> io::Result<Option<NativeRoots>> {
        if self.id == ProfileId::DEFAULT && container == crate::context::ContainerId::DEFAULT {
            return Ok(None);
        }
        // A lease taken before deletion began still holds the files, but must not open new
        // native storage in a profile that is being removed.
        if self.registry.get(self.id)?.state != ProfileState::Active {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "profile is not available",
            ));
        }
        let name = format!("Identity-{}", container.raw());
        let [data, cache] = ["data", "cache"].map(|kind| self.native_base.join(kind));
        crate::paths::create_private_dir(&data)?;
        crate::paths::create_private_dir(&cache)?;
        Ok(Some(NativeRoots {
            data: data.join(&name),
            cache: cache.join(&name),
        }))
    }
}

/// Two leases of one profile protect the same storage, so they compare equal.
impl PartialEq for ProfileLease {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl std::fmt::Debug for ProfileLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProfileLease")
            .field("id", &self.id)
            .finish()
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// A token is short ASCII, so it can never be a path or markup whatever a caller passes.
fn valid_token(token: &str) -> io::Result<()> {
    if token.is_empty()
        || token.len() > MAX_TOKEN_CHARS
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a colour or icon is 1 to 24 lowercase letters, digits or dashes",
        ));
    }
    Ok(())
}

fn valid_name(name: &str) -> io::Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_NAME_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a profile name is 1 to 64 characters without control characters",
        ));
    }
    Ok(())
}

impl ProfileRegistry {
    /// Opens the registry beside the default profile, creating it with only the default profile
    /// when none exists. A damaged registry is an error and is never replaced.
    pub fn open(default_paths: Paths) -> io::Result<Self> {
        let directory = default_paths.application_dir.join("profiles");
        create_private_directory(&directory)?;
        let registry = Self {
            default_paths,
            directory,
        };
        let _guard = registry.lock()?;
        if matches!(
            registry.registry_file().symlink_metadata(),
            Err(error) if error.kind() == io::ErrorKind::NotFound
        ) {
            registry.save(&Document {
                version: VERSION,
                next_id: ProfileId::DEFAULT.raw() + 1,
                profiles: vec![Record {
                    id: ProfileId::DEFAULT.raw(),
                    name: "Default".to_owned(),
                    state: ProfileState::Active,
                    owner: None,
                    color: None,
                    icon: None,
                }],
            })?;
        }
        registry.recover_locked()?;
        drop(_guard);
        Ok(registry)
    }

    pub fn list(&self) -> io::Result<Vec<ProfileInfo>> {
        let _guard = self.lock()?;
        Ok(self.load()?.profiles.iter().map(info).collect())
    }

    pub fn get(&self, id: ProfileId) -> io::Result<ProfileInfo> {
        let _guard = self.lock()?;
        self.record(&self.load()?, id).map(|record| info(&record))
    }

    /// Allocates a profile and its storage root. A crash before the final step leaves a
    /// `Creating` record that recovery removes.
    pub fn create(&self, name: &str) -> io::Result<ProfileId> {
        self.create_styled(name, None, None)
    }

    /// Store the badge with the initial record, before publishing the profile.
    pub fn create_styled(
        &self,
        name: &str,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> io::Result<ProfileId> {
        valid_name(name)?;
        for token in [color, icon].into_iter().flatten() {
            valid_token(token)?;
        }
        let guard = self.lock()?;
        let mut document = self.load()?;
        let raw = document.next_id;
        let id = ProfileId::from_raw(raw).ok_or_else(|| invalid("profile numbers exhausted"))?;
        document.next_id = raw
            .checked_add(1)
            .ok_or_else(|| invalid("profile numbers exhausted"))?;
        let mut owner = [0; 16];
        getrandom::fill(&mut owner).map_err(|error| {
            io::Error::other(format!("could not create profile ownership token: {error}"))
        })?;
        document.profiles.push(Record {
            id: raw,
            name: name.trim().to_owned(),
            state: ProfileState::Creating,
            owner: Some(owner),
            color: color.map(str::to_owned),
            icon: icon.map(str::to_owned),
        });
        self.save(&document)?;
        // Held until the profile is complete, so recovery in another process leaves it alone.
        let creating = self.exclusive_lease_lock(id)?;
        drop(guard);

        let root = self.root(id);
        let built = (|| {
            fs::create_dir(&root)?;
            restrict(&root)?;
            let mut marker = private_options()
                .write(true)
                .create_new(true)
                .open(root.join(OWNER_FILE))?;
            marker.write_all(&owner)?;
            marker.sync_all()?;
            sync_directory(&root)?;
            Paths::for_profile_root(&root).create_directories()
        })();
        let guard = self.lock()?;
        let mut document = self.load()?;
        match built {
            Ok(()) => {
                if let Some(record) = document.profiles.iter_mut().find(|r| r.id == raw) {
                    record.state = ProfileState::Active;
                }
                self.save(&document)?;
                drop(creating);
                drop(guard);
                Ok(id)
            }
            Err(error) => {
                self.remove_root(id, Some(owner), ProfileState::Creating)?;
                document.profiles.retain(|r| r.id != raw);
                self.save(&document)?;
                Err(error)
            }
        }
    }

    /// Changes the display name only.
    pub fn rename(&self, id: ProfileId, name: &str) -> io::Result<()> {
        valid_name(name)?;
        let _guard = self.lock()?;
        let mut document = self.load()?;
        self.record(&document, id)?;
        if let Some(record) = document
            .profiles
            .iter_mut()
            .find(|record| record.id == id.raw())
        {
            record.name = name.trim().to_owned();
        }
        self.save(&document)
    }

    /// Sets how the interface shows the profile. Neither changes its identity or where it stores
    /// anything. `None` returns that part to the interface's default.
    pub fn set_appearance(
        &self,
        id: ProfileId,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> io::Result<()> {
        self.update_details(id, None, color, icon)
    }

    /// Save the name and badge in one registry write.
    pub fn update_details(
        &self,
        id: ProfileId,
        name: Option<&str>,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> io::Result<()> {
        if let Some(name) = name {
            valid_name(name)?;
        }
        for token in [color, icon].into_iter().flatten() {
            valid_token(token)?;
        }
        let _guard = self.lock()?;
        let mut document = self.load()?;
        self.record(&document, id)?;
        if let Some(record) = document
            .profiles
            .iter_mut()
            .find(|record| record.id == id.raw())
        {
            if let Some(name) = name {
                record.name = name.trim().to_owned();
            }
            record.color = color.map(str::to_owned);
            record.icon = icon.map(str::to_owned);
        }
        self.save(&document)
    }

    /// Takes a lease on an active profile.
    pub fn acquire(&self, id: ProfileId) -> io::Result<ProfileLease> {
        let _guard = self.lock()?;
        let document = self.load()?;
        let record = self.record(&document, id)?;
        if record.state != ProfileState::Active {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "profile is not available",
            ));
        }
        if id != ProfileId::DEFAULT && !self.owns_root(&self.root(id), record.owner)? {
            return Err(invalid("profile storage ownership could not be verified"));
        }
        let lock = self.lease_file(id)?;
        match lock.try_lock_shared() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "profile is being changed",
                ));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
        Ok(ProfileLease {
            id,
            paths: self.paths(id),
            native_base: if id == ProfileId::DEFAULT {
                self.directory.join("default")
            } else {
                self.root(id)
            },
            registry: self.clone(),
            _lock: lock,
        })
    }

    /// Fences the profile, waits for no one, and removes only the directory this registry owns.
    /// Fails with `WouldBlock`, leaving the fence in place, while any lease is held. Retrying is safe.
    pub fn delete(&self, id: ProfileId) -> io::Result<()> {
        if id == ProfileId::DEFAULT {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the default profile cannot be deleted",
            ));
        }
        let guard = self.lock()?;
        let mut document = self.load()?;
        self.record(&document, id)?;
        if let Some(record) = document
            .profiles
            .iter_mut()
            .find(|record| record.id == id.raw())
        {
            record.state = ProfileState::Deleting;
        }
        self.save(&document)?;
        drop(guard);
        self.finish_deletion(id)
    }

    fn finish_deletion(&self, id: ProfileId) -> io::Result<()> {
        let held = self.exclusive_lease_lock(id)?;
        let _guard = self.lock()?;
        let mut document = self.load()?;
        let Some(record) = document
            .profiles
            .iter()
            .find(|record| record.id == id.raw())
        else {
            return Ok(());
        };
        self.remove_root(id, record.owner, record.state)?;
        document.profiles.retain(|record| record.id != id.raw());
        self.save(&document)?;
        let _ = fs::remove_file(self.lease_path(id));
        drop(held);
        Ok(())
    }

    /// Finishes what an earlier process started and left, for profiles nobody holds.
    fn recover_locked(&self) -> io::Result<()> {
        let document = self.load()?;
        for record in document.profiles.iter().filter(|r| r.id != 1) {
            let Some(id) = ProfileId::from_raw(record.id) else {
                continue;
            };
            let abandoned = match record.state {
                ProfileState::Active => continue,
                ProfileState::Creating | ProfileState::Deleting => {
                    match self.exclusive_lease_lock(id) {
                        Ok(lock) => lock,
                        // Its creator or a holder of a lease is still alive.
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                        Err(error) => return Err(error),
                    }
                }
            };
            self.remove_root(id, record.owner, record.state)?;
            let mut document = self.load()?;
            document.profiles.retain(|r| r.id != record.id);
            self.save(&document)?;
            let _ = fs::remove_file(self.lease_path(id));
            drop(abandoned);
        }
        Ok(())
    }

    pub fn paths(&self, id: ProfileId) -> Paths {
        if id == ProfileId::DEFAULT {
            self.default_paths.clone()
        } else {
            Paths::for_profile_root(&self.root(id))
        }
    }

    fn root(&self, id: ProfileId) -> PathBuf {
        self.directory.join(id.raw().to_string())
    }

    /// Refuses unmarked or replaced roots. A crash before writing the marker may leave
    /// an empty directory, but recovery must not guess who created it.
    fn remove_root(
        &self,
        id: ProfileId,
        owner: Option<[u8; 16]>,
        state: ProfileState,
    ) -> io::Result<()> {
        if id == ProfileId::DEFAULT {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the default profile owns the legacy layout",
            ));
        }
        let root = self.root(id);
        match root.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
            Ok(_) if self.owns_root(&root, owner)? => fs::remove_dir_all(&root),
            Ok(_) if state == ProfileState::Creating => Ok(()),
            Ok(_) => Err(invalid("profile storage ownership could not be verified")),
        }
    }

    fn owns_root(&self, root: &Path, owner: Option<[u8; 16]>) -> io::Result<bool> {
        let Some(owner) = owner else { return Ok(false) };
        match root.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
        let path = root.join(OWNER_FILE);
        match path.symlink_metadata() {
            Ok(metadata) if metadata.is_file() && metadata.len() == owner.len() as u64 => {}
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
        let mut file = private_options().read(true).open(path)?;
        let mut marker = [0; 16];
        file.read_exact(&mut marker)?;
        Ok(marker == owner)
    }

    fn record(&self, document: &Document, id: ProfileId) -> io::Result<Record> {
        document
            .profiles
            .iter()
            .find(|record| record.id == id.raw())
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown profile"))
    }

    fn registry_file(&self) -> PathBuf {
        self.directory.join("registry.json")
    }

    fn lease_path(&self, id: ProfileId) -> PathBuf {
        self.directory.join(format!("{}.lease", id.raw()))
    }

    fn lease_file(&self, id: ProfileId) -> io::Result<File> {
        private_options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.lease_path(id))
    }

    fn exclusive_lease_lock(&self, id: ProfileId) -> io::Result<File> {
        let file = self.lease_file(id)?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "profile has active handles",
            )),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// Serializes registry changes across processes. Released when the guard drops.
    fn lock(&self) -> io::Result<File> {
        let file = private_options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.directory.join("registry.lock"))?;
        file.lock()?;
        Ok(file)
    }

    fn load(&self) -> io::Result<Document> {
        let path = self.registry_file();
        if !path.symlink_metadata()?.is_file() {
            return Err(invalid("profile registry is not a regular file"));
        }
        let document: Document = serde_json::from_slice(&fs::read(&path)?)
            .map_err(|error| invalid(format!("profile registry is damaged: {error}")))?;
        if document.version != VERSION {
            return Err(invalid(
                "profile registry is from another version of Elaris",
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for record in &document.profiles {
            if record.id == 0 || record.id >= document.next_id || !seen.insert(record.id) {
                return Err(invalid("profile registry has invalid identities"));
            }
            valid_name(&record.name)
                .map_err(|_| invalid("profile registry has an invalid name"))?;
        }
        let default = document
            .profiles
            .iter()
            .find(|record| record.id == ProfileId::DEFAULT.raw());
        if default.is_none_or(|record| record.state != ProfileState::Active) {
            return Err(invalid("profile registry lost the default profile"));
        }
        Ok(document)
    }

    /// Replaces the registry whole or not at all.
    fn save(&self, document: &Document) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(document).map_err(io::Error::other)?;
        let temporary = self
            .directory
            .join(format!(".registry-{}.tmp", std::process::id()));
        let result = (|| {
            let mut file = private_options()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&temporary, self.registry_file())?;
            sync_directory(&self.directory)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

fn info(record: &Record) -> ProfileInfo {
    ProfileInfo {
        id: ProfileId::from_raw(record.id).expect("loaded records have nonzero identities"),
        name: record.name.clone(),
        state: record.state,
        color: record.color.clone(),
        icon: record.icon.clone(),
    }
}

fn private_options() -> OpenOptions {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    options
}

/// Makes a directory's new entries durable. Windows opens no directory as a file without backup
/// semantics, and NTFS journals the entries itself.
fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn create_private_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    restrict(path)
}

fn restrict(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        // One open directory is inspected and changed, so a path swapped for a symlink in
        // between cannot redirect the change, and a symlink is refused outright.
        crate::paths::restrict_directory(path, false).map_err(|error| match error.kind() {
            io::ErrorKind::NotADirectory => invalid("profile directory is not a directory"),
            _ => error,
        })?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests;
