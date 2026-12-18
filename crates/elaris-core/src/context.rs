// SPDX-License-Identifier: GPL-3.0-only

//! Identity in a single application storage namespace. Spaces never key engine state.
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::rc::{Rc, Weak};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ProfileId(u64);

impl ProfileId {
    /// The profile that adopted the legacy storage layout in place.
    pub const DEFAULT: Self = Self(1);

    /// The number the profile registry stores. Never a path component a caller may build alone.
    pub fn raw(self) -> u64 {
        self.0
    }

    /// Only the registry mints identities, and only for numbers it allocated.
    pub(crate) fn from_raw(raw: u64) -> Option<Self> {
        (raw != 0).then_some(Self(raw))
    }
}
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SpaceId(u64);
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ContainerId(u64);

impl ContainerId {
    /// The container every profile starts with.
    pub const DEFAULT: Self = Self(1);

    pub fn raw(self) -> u64 {
        self.0
    }

    /// Numbers are nonzero. Nothing allocates them yet, so callers name them explicitly.
    pub fn from_raw(raw: u64) -> Option<Self> {
        (raw != 0).then_some(Self(raw))
    }
}
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct EphemeralSessionId(u64);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BrowsingContextId {
    Persistent(ProfileId, ContainerId),
    Ephemeral(ProfileId, EphemeralSessionId),
}

pub const INITIAL_SPACE: SpaceId = SpaceId(1);
pub const INITIAL_CONTEXT: BrowsingContextId =
    BrowsingContextId::Persistent(ProfileId(1), ContainerId(1));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    Regular,
    Private,
}

impl BrowsingContextId {
    /// The key a host view of this context is opened and routed by.
    pub fn key(self) -> ContextKey {
        match self {
            Self::Persistent(profile, container) => ContextKey::Persistent(profile, container),
            Self::Ephemeral(profile, _) => ContextKey::Private(profile),
        }
    }

    pub fn kind(self) -> SessionKind {
        match self {
            Self::Persistent(..) => SessionKind::Regular,
            Self::Ephemeral(..) => SessionKind::Private,
        }
    }
}

/// What a host view asks to be created in. Whether a private generation exists, and which, is for
/// the engine to decide, so a private request names only the profile it is for.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ContextKey {
    Persistent(ProfileId, ContainerId),
    Private(ProfileId),
}

impl ContextKey {
    pub const DEFAULT: Self = Self::Persistent(ProfileId::DEFAULT, ContainerId::DEFAULT);

    pub fn profile(self) -> ProfileId {
        match self {
            Self::Persistent(profile, _) | Self::Private(profile) => profile,
        }
    }
}

/// A process-local handle returned by the native engine. Never a storage key.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct NativeSessionId(pub NonZeroU64);

/// Serialized by the Ladybird owner thread. An expired weak lease still requires
/// native reset before another generation can start, even after failed view setup.
#[derive(Default)]
pub struct Contexts {
    persistent: HashMap<NativeSessionId, Rc<BrowsingContextId>>,
    regular: Weak<BrowsingContextId>,
    private: Option<Weak<BrowsingContextId>>,
    /// The profile whose generation the one native private session is serving. It serves one at a
    /// time, so two profiles never share private storage.
    private_owner: Option<ProfileId>,
    generation: u64,
}

impl Contexts {
    /// Reserve a persistent context only after its native stores opened successfully. The default
    /// profile's default container is the engine's own session, not one opened here.
    pub fn open_persistent(
        &mut self,
        id: BrowsingContextId,
        open: impl FnOnce() -> Result<NativeSessionId, String>,
    ) -> Result<NativeSessionId, String> {
        if !matches!(id, BrowsingContextId::Persistent(..)) || id == INITIAL_CONTEXT {
            return Err("not an openable persistent context".into());
        }
        if self.persistent.values().any(|lease| **lease == id) {
            return Err("context already open".into());
        }
        let native = open()?;
        if self.persistent.contains_key(&native) {
            return Err("duplicate native session".into());
        }
        self.persistent.insert(native, Rc::new(id));
        Ok(native)
    }

    /// The native handle and lease of an open persistent context, found by what it is. The handle
    /// is a runtime identifier and is never stored.
    pub fn persistent_for(
        &self,
        id: BrowsingContextId,
    ) -> Option<(NativeSessionId, Rc<BrowsingContextId>)> {
        self.persistent
            .iter()
            .find(|(_, lease)| ***lease == id)
            .map(|(native, lease)| (*native, Rc::clone(lease)))
    }

    pub fn persistent_lease(
        &self,
        native: NativeSessionId,
    ) -> Result<Rc<BrowsingContextId>, String> {
        self.persistent
            .get(&native)
            .cloned()
            .ok_or_else(|| "unknown session".into())
    }

    pub fn close_persistent(
        &mut self,
        native: NativeSessionId,
        close: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let lease = self.persistent.get(&native).ok_or("unknown session")?;
        if Rc::strong_count(lease) != 1 {
            return Err("session in use".into());
        }
        close()?;
        self.persistent.remove(&native);
        Ok(())
    }

    /// The default session for the default profile, or the engine's private session for `profile`.
    /// Another profile's persistent contexts are opened with [`Self::open_persistent`], and the
    /// private session never serves two profiles at once.
    pub fn acquire(
        &mut self,
        profile: ProfileId,
        kind: SessionKind,
        reset: impl FnOnce() -> Result<(), String>,
    ) -> Result<Rc<BrowsingContextId>, String> {
        if kind == SessionKind::Regular {
            if profile != ProfileId::DEFAULT {
                return Err("profile has no default session".into());
            }
            return Ok(self.regular.upgrade().unwrap_or_else(|| {
                let lease = Rc::new(INITIAL_CONTEXT);
                self.regular = Rc::downgrade(&lease);
                lease
            }));
        }
        if let Some(lease) = self.private.as_ref().and_then(Weak::upgrade) {
            if self.private_owner != Some(profile) {
                return Err("private session is in use by another profile".into());
            }
            return Ok(lease);
        }
        self.end_private(reset)?;
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("private session IDs exhausted")?;
        let lease = Rc::new(BrowsingContextId::Ephemeral(
            profile,
            EphemeralSessionId(self.generation),
        ));
        self.private = Some(Rc::downgrade(&lease));
        self.private_owner = Some(profile);
        Ok(lease)
    }

    pub fn end_private(
        &mut self,
        reset: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if let Some(active) = &self.private {
            if active.strong_count() != 0 {
                return Err("private views still active".into());
            }
            reset()?;
            self.private = None;
            self.private_owner = None;
        }
        Ok(())
    }
}

/// Bind the original platform paths to the reserved persistent identity.
pub fn adopt_storage(
    paths: &crate::paths::Paths,
    create: impl FnOnce(&std::path::Path, &[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    elaris_migrator::adopt_initial_layout(&paths.application_dir, create)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other_profile() -> ProfileId {
        ProfileId::from_raw(2).unwrap()
    }

    fn context(profile: ProfileId, container: u64) -> BrowsingContextId {
        BrowsingContextId::Persistent(profile, ContainerId::from_raw(container).unwrap())
    }

    #[test]
    fn persistent_registration_requires_success_and_drained_leases() {
        let mut contexts = Contexts::default();
        let native = NativeSessionId(NonZeroU64::new(9).unwrap());
        let id = context(ProfileId::DEFAULT, 2);
        assert!(contexts.open_persistent(id, || Err("busy".into())).is_err());
        assert!(contexts.persistent_lease(native).is_err());
        contexts.open_persistent(id, || Ok(native)).unwrap();
        assert!(contexts.open_persistent(id, || unreachable!()).is_err());
        let lease = contexts.persistent_lease(native).unwrap();
        assert!(
            contexts
                .close_persistent(native, || unreachable!())
                .is_err()
        );
        drop(lease);
        contexts.close_persistent(native, || Ok(())).unwrap();
        assert!(contexts.persistent_lease(native).is_err());
    }

    #[test]
    fn the_default_context_and_ephemeral_ids_cannot_be_opened_as_persistent() {
        let mut contexts = Contexts::default();
        assert!(
            contexts
                .open_persistent(INITIAL_CONTEXT, || unreachable!())
                .is_err()
        );
        let ephemeral = BrowsingContextId::Ephemeral(ProfileId::DEFAULT, EphemeralSessionId(1));
        assert!(
            contexts
                .open_persistent(ephemeral, || unreachable!())
                .is_err()
        );
    }

    #[test]
    fn two_profiles_hold_the_same_container_number_apart() {
        let mut contexts = Contexts::default();
        let [a, b] = [(ProfileId::DEFAULT, 9), (other_profile(), 10)].map(|(profile, native)| {
            let native = NativeSessionId(NonZeroU64::new(native).unwrap());
            contexts
                .open_persistent(context(profile, 2), || Ok(native))
                .unwrap()
        });
        assert_ne!(
            contexts.persistent_lease(a).unwrap(),
            contexts.persistent_lease(b).unwrap()
        );
        let (native, found) = contexts
            .persistent_for(context(other_profile(), 2))
            .unwrap();
        assert_eq!(native, b);
        assert!(Rc::ptr_eq(&found, &contexts.persistent_lease(b).unwrap()));
        assert!(
            contexts
                .persistent_for(context(other_profile(), 3))
                .is_none()
        );
    }

    #[test]
    fn private_leases_require_successful_retirement() {
        let mut contexts = Contexts::default();
        let me = ProfileId::DEFAULT;
        let regular = contexts
            .acquire(me, SessionKind::Regular, || unreachable!())
            .unwrap();
        let first = contexts
            .acquire(me, SessionKind::Private, || unreachable!())
            .unwrap();
        let id = *first;
        let second = contexts
            .acquire(me, SessionKind::Private, || unreachable!())
            .unwrap();
        assert!(Rc::ptr_eq(&first, &second));
        drop(first);
        assert!(contexts.end_private(|| unreachable!()).is_err());
        drop(second);
        assert!(
            contexts
                .acquire(me, SessionKind::Private, || Err("busy".into()))
                .is_err()
        );
        let fresh = contexts
            .acquire(me, SessionKind::Private, || Ok(()))
            .unwrap();
        assert_ne!(id, *fresh);
        assert_eq!(*regular, INITIAL_CONTEXT);
    }

    #[test]
    fn the_private_session_never_serves_two_profiles_at_once() {
        let mut contexts = Contexts::default();
        let first = contexts
            .acquire(ProfileId::DEFAULT, SessionKind::Private, || unreachable!())
            .unwrap();
        assert!(
            contexts
                .acquire(other_profile(), SessionKind::Private, || unreachable!())
                .is_err()
        );
        assert_eq!(
            contexts
                .acquire(other_profile(), SessionKind::Regular, || unreachable!())
                .unwrap_err(),
            "profile has no default session"
        );
        drop(first);
        let second = contexts
            .acquire(other_profile(), SessionKind::Private, || Ok(()))
            .unwrap();
        assert!(
            matches!(*second, BrowsingContextId::Ephemeral(profile, _) if profile == other_profile())
        );
    }
}
