// SPDX-License-Identifier: GPL-3.0-only

//! Profile-owned services and the host that hands them out by identity.
//!
//! Nothing here picks a profile for its caller. A window, a background job or an internal page asks
//! for the services of the profile it belongs to and keeps the handle. The default profile stays
//! loaded for the life of the process. Any other profile loads on first use and releases its
//! database connections and worker when the last handle drops.

mod shared;

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use elaris_core::context::ProfileId;
use elaris_core::profiles::{ProfileInfo, ProfileLease, ProfileRegistry};

use crate::storage::{Paths, Storage};
pub(crate) use shared::ProfileShared;

/// Everything one profile owns for as long as a window or job holds this handle.
pub(crate) struct ProfileServices {
    #[cfg_attr(test, allow(dead_code))]
    storage: Arc<Storage>,
    shared: Arc<ProfileShared>,
    // Declared last so the lease outlives the storage that uses its directory.
    _lease: Arc<ProfileLease>,
}

impl ProfileServices {
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(crate) fn id(&self) -> ProfileId {
        self._lease.id()
    }

    /// The lease that keeps this profile's storage from deletion. The engine holds it for as long
    /// as native sessions of the profile exist, which can be longer than any window does.
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(crate) fn lease(&self) -> Arc<ProfileLease> {
        Arc::clone(&self._lease)
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(crate) fn storage(&self) -> &Arc<Storage> {
        &self.storage
    }

    pub(crate) fn shared(&self) -> &Arc<ProfileShared> {
        &self.shared
    }

    pub(crate) fn paths(&self) -> &Paths {
        self._lease.paths()
    }
}

enum Slot {
    Resident(Arc<ProfileServices>),
    Loaded(Weak<ProfileServices>),
}

pub(crate) struct Profiles {
    registry: ProfileRegistry,
    #[cfg_attr(test, allow(dead_code))]
    default_paths: Paths,
    slots: Mutex<HashMap<ProfileId, Slot>>,
}

impl Profiles {
    pub(crate) fn open(default_paths: Paths) -> io::Result<Self> {
        // The registry lives in the data directory, so that has to be private first.
        default_paths.create_directories()?;
        Ok(Self {
            registry: ProfileRegistry::open(default_paths.clone())?,
            default_paths,
            slots: Mutex::default(),
        })
    }

    /// The services of `id`, opened now if no one holds them. A deleted, fenced or unknown profile
    /// is an error and never falls back to another.
    pub(crate) fn services(&self, id: ProfileId) -> io::Result<Arc<ProfileServices>> {
        let mut slots = self
            .slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let loaded = match slots.get(&id) {
            Some(Slot::Resident(services)) => Some(Arc::clone(services)),
            Some(Slot::Loaded(weak)) => weak.upgrade(),
            None => None,
        };
        if let Some(services) = loaded {
            return Ok(services);
        }
        let lease = self.registry.acquire(id)?;
        let storage = Arc::new(Storage::open(lease.paths().clone())?);
        let services = Arc::new(ProfileServices {
            storage,
            shared: Arc::default(),
            _lease: Arc::new(lease),
        });
        slots.insert(
            id,
            if id == ProfileId::DEFAULT {
                Slot::Resident(Arc::clone(&services))
            } else {
                Slot::Loaded(Arc::downgrade(&services))
            },
        );
        Ok(services)
    }

    #[allow(dead_code)]
    pub(crate) fn registry(&self) -> &ProfileRegistry {
        &self.registry
    }

    /// Every profile, the default first.
    #[allow(dead_code)]
    pub(crate) fn list(&self) -> io::Result<Vec<ProfileInfo>> {
        self.registry.list()
    }

    /// Makes a profile.
    #[allow(dead_code)]
    pub(crate) fn create(&self, name: &str) -> io::Result<ProfileId> {
        let created = self.registry.create(name);
        directory_changed();
        created
    }

    /// Renames a profile. The default one may be renamed like any other.
    #[allow(dead_code)]
    pub(crate) fn rename(&self, id: ProfileId, name: &str) -> io::Result<()> {
        let renamed = self.registry.rename(id, name);
        directory_changed();
        renamed
    }

    pub(crate) fn save_details(
        &self,
        id: Option<ProfileId>,
        name: &str,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> io::Result<()> {
        let changed = match id {
            Some(id) => self.registry.update_details(id, Some(name), color, icon),
            None => self.registry.create_styled(name, color, icon).map(|_| ()),
        };
        directory_changed();
        changed
    }

    /// Deletes a profile once no window, session or job holds it. The registry refuses the default
    /// profile and waits for every lease.
    #[allow(dead_code)]
    pub(crate) fn delete(&self, id: ProfileId) -> io::Result<()> {
        if id == ProfileId::DEFAULT {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the default profile cannot be deleted",
            ));
        }
        self.slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&id);
        let deleted = self.registry.delete(id);
        directory_changed();
        deleted
    }
}

static DIRECTORY_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Changes whenever a profile is made, renamed, restyled or deleted, in any window. Windows keep
/// the revision they last read and read the directory again when it moves.
pub(crate) fn directory_revision() -> u64 {
    DIRECTORY_REVISION.load(std::sync::atomic::Ordering::Acquire)
}

fn directory_changed() {
    DIRECTORY_REVISION.fetch_add(1, std::sync::atomic::Ordering::Release);
    crate::engine::wake_all_windows();
}

static HOST: OnceLock<Result<Profiles, String>> = OnceLock::new();

/// The process's profiles, opened beside the default profile's paths on first use. This holds every
/// profile. It does not say which one is current, and nothing may ask it that.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn host(default_paths: Paths) -> io::Result<&'static Profiles> {
    match HOST.get_or_init(|| Profiles::open(default_paths.clone()).map_err(|e| e.to_string())) {
        Ok(profiles) if profiles.default_paths == default_paths => Ok(profiles),
        Ok(_) => Err(io::Error::other(
            "profiles already bound to different storage paths",
        )),
        Err(error) => Err(io::Error::other(error.clone())),
    }
}

/// The profiles of this process once a window has opened them, else none.
pub(crate) fn opened() -> Option<&'static Profiles> {
    HOST.get().and_then(|host| host.as_ref().ok())
}

/// The default profile's quit confirmation, which is application behaviour until configuration is
/// split into application and profile settings. Answers yes before the host exists.
#[cfg(target_os = "macos")]
pub(crate) fn quit_confirmation_enabled() -> bool {
    let Some(Ok(profiles)) = HOST.get() else {
        return true;
    };
    let slots = profiles
        .slots
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match slots.get(&ProfileId::DEFAULT) {
        Some(Slot::Resident(services)) => services.shared.confirm_quit(),
        _ => true,
    }
}

#[cfg(test)]
mod tests;
