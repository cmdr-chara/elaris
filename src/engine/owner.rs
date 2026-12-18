// SPDX-License-Identifier: GPL-3.0-only

//! Which window owns which engine view, and which commands it may send, checked as a command is
//! queued.
//!
//! Every window sends through its own [`Engine`](super::Engine) handle, which carries the owner it
//! was given. Opening a view registers the tab to that owner. A later command for the tab from any
//! other owner is refused before it is queued, so it cannot reach another profile's page, and a
//! view cannot open in a session its window does not belong to. Tab identities are never reused,
//! so a command for a tab that has closed finds no entry and is left for the engine to drop.

use std::collections::HashMap;
use std::sync::Mutex;

use elaris_core::context::{ContainerId, ContextKey, ProfileId};

use super::Command;
use crate::tab::TabId;

/// The profile, container and browsing mode a window's views belong to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Owner {
    pub(crate) profile: ProfileId,
    pub(crate) container: ContainerId,
    pub(crate) private: bool,
}

impl Owner {
    /// What the engine is asked to create this owner's views in.
    pub(crate) fn key(self) -> ContextKey {
        if self.private {
            ContextKey::Private(self.profile)
        } else {
            ContextKey::Persistent(self.profile, self.container)
        }
    }

    /// Whether the engine's own sessions serve this owner without being told which to use.
    pub(super) fn is_engine_default(self) -> bool {
        self.profile == ProfileId::DEFAULT && self.container == ContainerId::DEFAULT
    }

    /// Whether this is the default profile's ordinary session, whose data and settings the
    /// engine-wide commands change. A private window of that profile is not.
    pub(super) fn default_session(self) -> bool {
        self.is_engine_default() && !self.private
    }

    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(crate) const DEFAULT: Self = Self {
        profile: ProfileId::DEFAULT,
        container: ContainerId::DEFAULT,
        private: false,
    };
}

/// How a command is authorized. Which windows may send it is decided here, at the boundary of the
/// engine, and never by what a window's interface happens to offer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scope {
    /// Looks of the whole application, such as the colour scheme. Any window may send it.
    Appearance,
    /// State kept for the whole application and the default profile: filter lists, quit-time
    /// cleanup. Needs the application's authority and a window that is not private.
    Application,
    /// Reads or ends engine processes for the Task Manager, or stops the engine. Needs the
    /// application's authority; a private window may hold it, since nothing here is stored.
    Diagnostic,
    /// The extensions the default profile installed. Needs the application's authority and the
    /// default profile's ordinary window, since no other session has extensions.
    Extensions,
    /// A setting, permission or data of the default profile's own session. Only that profile's
    /// ordinary windows may change it.
    DefaultSession,
    /// An action on a transfer of the engine's own sessions, ordinary or private.
    Transfer,
    /// One profile's own session, which the command names and holds the lease for.
    Session,
    /// A view, which only the tab's owner may command.
    View,
}

impl Command {
    fn scope(&self) -> Scope {
        match self {
            Self::ColorScheme(_) | Self::SelectionColors { .. } => Scope::Appearance,
            Self::SetCustomContentBlockerFilters(..)
            | Self::AddContentBlockerSubscription { .. }
            | Self::ImportContentBlockerList { .. }
            | Self::RemoveContentBlockerList { .. }
            | Self::GetContentBlockerLists(_) => Scope::Application,
            #[cfg(feature = "ladybird-bridge")]
            Self::ClearOnQuit(..) => Scope::Application,
            Self::Processes(_) | Self::EndProcess(..) | Self::Shutdown => Scope::Diagnostic,
            Self::Extensions(..) => Scope::Extensions,
            Self::StartDownload(..) | Self::DownloadAction(..) => Scope::Transfer,
            Self::SetDownloadDirectory(_)
            | Self::SetAutoplay(..)
            | Self::SetForceDark(..)
            | Self::SetContentBlocking(..)
            | Self::ClearBrowsingData(..)
            | Self::SetPermissionDefault(..)
            | Self::SetPermission(..) => Scope::DefaultSession,
            #[cfg(feature = "ladybird-bridge")]
            Self::SetPermissions(_) => Scope::DefaultSession,
            Self::InSession(..) => Scope::Session,
            _ => Scope::View,
        }
    }

    /// The one tab a command acts on, when it acts on exactly one.
    fn tab(&self) -> Option<TabId> {
        match self {
            Self::View(tab, _)
            | Self::CloseForReset(tab, _)
            | Self::ForgetSleep(tab)
            | Self::PreflightClose(tab)
            | Self::ClearCacheAndReload(tab)
            | Self::GetContentBlockerLists(tab)
            | Self::PrivateSitePermissions(tab, ..)
            | Self::PrivateSiteForceDark(tab, ..)
            | Self::Processes(tab)
            | Self::EndProcess(tab, ..)
            | Self::Extensions(tab, _)
            | Self::AddContentBlockerSubscription { tab, .. }
            | Self::ImportContentBlockerList { tab, .. }
            | Self::RemoveContentBlockerList { tab, .. } => Some(*tab),
            _ => None,
        }
    }
}

/// A sender: the owner a handle was given, and whether it holds the application's authority.
#[derive(Clone, Copy)]
pub(super) struct Caller {
    pub(super) owner: Owner,
    pub(super) application: bool,
}

#[derive(Default)]
pub(super) struct Ownership {
    /// Every tab that has opened a view, closed or not, and who it belongs to. An identity is
    /// never reused, so it stays its owner's for good, which is what lets a sleeping tab wake.
    tabs: Mutex<Registry>,
}

#[derive(Default)]
struct Registry {
    owners: HashMap<TabId, Owner>,
    /// Tabs whose context has been named to the engine and whose view has not opened yet, with
    /// who named it. The naming is used up by one `Open`, so it cannot be replayed.
    pending: HashMap<TabId, Owner>,
}

impl Registry {
    /// Who the tab belongs to, if anyone has claimed it.
    fn owner(&self, tab: &TabId) -> Option<Owner> {
        self.owners
            .get(tab)
            .or_else(|| self.pending.get(tab))
            .copied()
    }

    /// Whether `owner` may command the tab: it is theirs, or nobody's, in which case no view
    /// exists for the engine to act on and the command is dropped there.
    fn owns(&self, owner: Owner, tab: &TabId) -> bool {
        self.owner(tab).is_none_or(|current| current == owner)
    }

    /// Whether `owner` may take a tab nobody has opened, or take it again after a reset or sleep.
    /// Only identities the browser issued can be claimed.
    fn claimable(&self, owner: Owner, tab: &TabId) -> bool {
        tab.is_live() && self.owner(tab).is_none_or(|current| current == owner)
    }
}

impl Ownership {
    /// Whether the caller may send `command`. Registers tabs as they bind and open.
    pub(super) fn admit(&self, caller: Caller, command: &Command) -> bool {
        let Caller { owner, application } = caller;
        let mut registry = self
            .tabs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match command {
            Command::BindTab(tab, key, lease) => {
                // The lease must be of the profile the context is in, or it protects another's.
                let leased = lease
                    .as_ref()
                    .is_none_or(|lease| lease.id() == key.profile());
                // One naming at a time: a second one is a duplicate, or a replay.
                if *key != owner.key()
                    || !leased
                    || !registry.claimable(owner, tab)
                    || registry.pending.contains_key(tab)
                {
                    return false;
                }
                registry.pending.insert(*tab, owner);
                true
            }
            Command::Open(tab, _, private, ..) => {
                // An owner the engine does not serve by default must have named its context, so
                // a view can never open in the default session by omission. A naming is used up
                // by the open it was for, whether or not that open is admitted.
                let named = registry.pending.get(tab) == Some(&owner);
                if named {
                    registry.pending.remove(tab);
                }
                let admitted = *private == owner.private
                    && registry.claimable(owner, tab)
                    && (owner.is_engine_default() || named);
                if admitted {
                    registry.owners.insert(*tab, owner);
                }
                admitted
            }
            Command::AdoptPopup { source, tab, .. } => {
                // A popup joins its opener's session, so the opener has to be this owner's, and
                // the popup's identity must be a new one.
                let admitted = registry.owners.get(source) == Some(&owner)
                    && tab.is_live()
                    && registry.owner(tab).is_none();
                if admitted {
                    registry.owners.insert(*tab, owner);
                }
                admitted
            }
            Command::Close(tab) => {
                if !registry.owns(owner, tab) {
                    return false;
                }
                registry.pending.remove(tab);
                true
            }
            Command::SetDisplay(many, _) => many.iter().all(|tab| registry.owns(owner, tab)),
            _ => match command.scope() {
                Scope::Appearance => true,
                // Held by a handle for the application's own interface, never by default.
                Scope::Diagnostic => {
                    application && command.tab().is_none_or(|tab| registry.owns(owner, &tab))
                }
                Scope::Application => {
                    application
                        && !owner.private
                        && command.tab().is_none_or(|tab| registry.owns(owner, &tab))
                        // A ruleset's rejection goes back to the window that sent it, so it
                        // cannot name another.
                        && !matches!(command, Command::SetCustomContentBlockerFilters(_, key) if *key != owner.key())
                }
                Scope::Extensions => {
                    application
                        && owner.default_session()
                        && command.tab().is_none_or(|tab| registry.owns(owner, &tab))
                }
                Scope::DefaultSession => owner.default_session(),
                // The default profile starts and acts on its own transfers, and a private window
                // only on private ones, whichever identifier it names.
                Scope::Transfer => match command {
                    Command::DownloadAction(_, _, private) => {
                        owner.is_engine_default() && *private == owner.private
                    }
                    _ => owner.default_session(),
                },
                // A session's downloads are for the profile whose session it is, and no other's.
                Scope::Session => match command {
                    Command::InSession(scope, _) => {
                        scope.key == owner.key()
                            && !owner.private
                            && !owner.is_engine_default()
                            && scope.lease.id() == owner.profile
                    }
                    _ => false,
                },
                Scope::View => command.tab().is_none_or(|tab| registry.owns(owner, &tab)),
            },
        }
    }
}
