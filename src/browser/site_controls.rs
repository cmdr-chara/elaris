// SPDX-License-Identifier: GPL-3.0-only

//! The presentation data and edits shared by the native and Rune site controls.

use elaris::engine_api::BrowsingData;
use elaris_ui::Tx;

use crate::app::{self, AppState};
use crate::platform::haptics::{self, Haptic};
use crate::shields::{self, Action as ShieldsAction};
use crate::tab::TabId;
use crate::ui::theme;
use elaris_core::permissions::{
    AutoplayPolicy, PermissionDecision, PermissionKind, PermissionState, PermissionStore,
};
use elaris_core::settings::SiteForceDark;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum SiteControlsPage {
    #[default]
    Main,
    Security,
    Shields,
    /// The site's less common actions.
    More,
    Extension(u64),
    InstalledExtension(String),
}

/// One edit from the site controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SiteControlEvent {
    Page(SiteControlsPage),
    Action(SiteControlAction),
    Shields(ShieldsAction),
    Permission(PermissionKind, PermissionState),
    Autoplay(Option<AutoplayPolicy>),
    ForceDark(SiteForceDark),
    /// Returns the site's permissions and autoplay to their defaults.
    Reset,
    CopyAddress,
    /// Empties the browser's cache.
    ClearCache,
    ManageExtensions,
    OpenExtension(u64),
    PinExtension(String, u64, bool),
    RemoveExtension(u64),
    Close,
}

impl SiteControlEvent {
    /// The page the controls show after the event: choosing returns to the main page.
    pub(crate) fn page(&self, current: &SiteControlsPage) -> SiteControlsPage {
        match self {
            Self::Page(page) => page.clone(),
            Self::Permission(..)
            | Self::Autoplay(_)
            | Self::ForceDark(_)
            | Self::Reset
            | Self::CopyAddress
            | Self::ManageExtensions
            | Self::OpenExtension(_)
            | Self::PinExtension(..)
            | Self::RemoveExtension(_)
            | Self::ClearCache
            | Self::Close => SiteControlsPage::Main,
            Self::Action(_) | Self::Shields(_) => current.clone(),
        }
    }
}

/// A useful action available from the site controls action strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SiteControlAction {
    CopyUrl,
    Reload,
    DuplicateTab,
    Settings,
}

impl SiteControlAction {
    pub(crate) const ALL: [Self; 4] = [
        Self::CopyUrl,
        Self::Reload,
        Self::DuplicateTab,
        Self::Settings,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::CopyUrl => "Copy page URL",
            Self::Reload => "Reload page",
            Self::DuplicateTab => "Duplicate tab",
            Self::Settings => "Open settings",
        }
    }

    /// The tooltip shown while the action's confirmation shows, or `None` when it has none.
    pub(crate) fn confirmation(self) -> Option<&'static str> {
        match self {
            Self::CopyUrl => Some("Copied"),
            Self::DuplicateTab | Self::Reload | Self::Settings => None,
        }
    }
}

/// A page and its current saved settings, ready to render in either platform host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SiteControlPresentation {
    pub(crate) horizontal: bool,
    pub(crate) tab: Option<TabId>,
    pub(crate) extensions: Option<Vec<std::sync::Arc<crate::tab::TabExtensionButton>>>,
    pub(crate) pins: elaris_core::pinned_extensions::PinnedExtensions,
    pub(crate) url: Option<String>,
    pub(crate) origin: Option<String>,
    /// The committed page loaded over HTTPS. Ladybird's RequestServer fails any load whose
    /// certificate does not verify and offers no bypass, so this implies a validated certificate.
    /// It does not cover subresources or certificate details, which Ladybird does not expose.
    pub(crate) https_scheme: bool,
    pub(crate) shields: Option<shields::Site>,
    pub(crate) permissions: [(PermissionKind, PermissionState); 4],
    pub(crate) private: bool,
    pub(crate) permissions_ready: bool,
    /// The site's autoplay exception, or `None` when it follows the browser default.
    pub(crate) autoplay: Option<AutoplayPolicy>,
    pub(crate) autoplay_default: AutoplayPolicy,
    /// The site's force-dark choice, or the global setting when it follows the browser.
    pub(crate) force_dark: SiteForceDark,
}

impl SiteControlPresentation {
    pub(crate) fn matches_active_site(&self, state: &AppState) -> bool {
        self.private == state.browser.private
            && self.tab == state.browser.active_tab().map(|tab| tab.id())
            && self.origin == state.current_permission_origin()
    }

    pub(crate) fn allows_shields(&self, action: ShieldsAction) -> bool {
        let Some(site) = &self.shields else {
            return false;
        };
        match action {
            ShieldsAction::ToggleSite => !self.private && site.enabled,
            ShieldsAction::TogglePause => site.enabled && !site.excluded,
            ShieldsAction::ToggleLog => !self.private,
            ShieldsAction::Pick => site.picker,
            ShieldsAction::Restore => site.hidden && !self.private,
            ShieldsAction::Settings => true,
        }
    }

    pub(crate) fn from_state(state: &AppState) -> Self {
        let url = state
            .browser
            .active_tab()
            .map(|tab| tab.committed_url.clone())
            .filter(|url| !url.is_empty() && url != "about:blank");
        let origin = url.as_deref().and_then(PermissionStore::origin);
        let https_scheme = url
            .as_deref()
            .is_some_and(|url| url.starts_with("https://"));
        let private = state.browser.private;
        let private_permissions = state
            .browser
            .active_tab()
            .and_then(|tab| tab.private_site_permissions);
        let permissions = PermissionKind::ALL.map(|kind| {
            let permission = if private {
                private_permissions.map_or(PermissionState::Ask, |states| states[kind.index()])
            } else {
                origin.as_deref().map_or(PermissionState::Ask, |origin| {
                    match state.permission_decision(origin, kind) {
                        PermissionDecision::Prompt => PermissionState::Ask,
                        PermissionDecision::Allow => PermissionState::Allow,
                        PermissionDecision::Block => PermissionState::Block,
                    }
                })
            };
            (kind, permission)
        });
        let autoplay = if private {
            None
        } else {
            origin
                .as_deref()
                .and_then(|origin| state.permission_store.autoplay(origin))
        };
        let force_dark = if private {
            state
                .browser
                .active_tab()
                .map_or(SiteForceDark::FollowGlobal, |tab| {
                    tab.private_site_force_dark
                })
        } else {
            origin
                .as_deref()
                .and_then(PermissionStore::host)
                .and_then(|host| state.settings.site_force_dark.get(&host).copied())
                .unwrap_or(SiteForceDark::FollowGlobal)
        };
        let permissions_ready = origin.is_some() && (!private || private_permissions.is_some());
        Self {
            autoplay,
            autoplay_default: state.settings.autoplay,
            force_dark,
            horizontal: state.horizontal_tabs(),
            pins: state.settings.pinned_extensions.clone(),
            extensions: state
                .extension_actions_allowed()
                .then(|| {
                    state
                        .extension_source_tab()
                        .and_then(|tab| tab.extensions.clone())
                        .or_else(|| {
                            // An Elaris page has no web view whose buttons to show, so it names the
                            // installed extensions, which a website runs, and the manager is always
                            // there to add one.
                            let internal = state
                                .browser
                                .active_tab()
                                .is_some_and(|tab| tab.is_internal());
                            (internal && !private && state.browser.engine_ready()).then(|| {
                                state
                                    .extensions_page
                                    .list
                                    .iter()
                                    .flatten()
                                    .filter(|extension| {
                                        extension.enabled && !extension.removal_pending
                                    })
                                    .map(|extension| {
                                        std::sync::Arc::new(crate::tab::TabExtensionButton {
                                            serial: elaris::ladybird::ExtensionButton::INSTALLED,
                                            id: extension.id.clone(),
                                            name: extension.name.clone(),
                                            enabled: false,
                                            icon: state
                                                .pinned_extension_icon(&extension.id)
                                                .cloned(),
                                        })
                                    })
                                    .collect()
                            })
                        })
                })
                .flatten()
                .filter(|buttons| !private || !buttons.is_empty()),
            tab: state.browser.active_tab().map(|tab| tab.id()),
            url,
            origin,
            https_scheme,
            shields: state.site_shields(),
            permissions,
            private,
            permissions_ready,
        }
    }
}

impl AppState {
    /// The tab whose extension buttons the site controls show: the active tab, or on a native
    /// page, which has no web view of its own, the first website tab that has them.
    pub(crate) fn extension_source_tab(&self) -> Option<&crate::tab::Tab> {
        let active = self.browser.active_tab()?;
        if !active.is_internal() {
            return Some(active);
        }
        if self.browser.private {
            return None;
        }
        self.browser
            .tabs()
            .iter()
            .find(|tab| !tab.is_internal() && tab.extensions.is_some())
    }

    /// Applies an edit from the site controls. `site` is the page they showed, so a private
    /// site's permissions aren't changed on whichever tab became active since.
    pub(crate) fn apply_site_control(
        &mut self,
        event: SiteControlEvent,
        site: &SiteControlPresentation,
        tx: &mut Tx,
    ) {
        if !self.extension_controls_allowed()
            && matches!(
                event,
                SiteControlEvent::ManageExtensions
                    | SiteControlEvent::PinExtension(..)
                    | SiteControlEvent::RemoveExtension(_)
            )
        {
            return;
        }
        self.site_controls_page = event.page(&self.site_controls_page);
        let current = !site.private || site.matches_active_site(self);
        match event {
            SiteControlEvent::Page(_) => {}
            SiteControlEvent::Shields(action) => {
                if !site.matches_active_site(self) || !site.allows_shields(action) {
                    return;
                }
                if matches!(
                    action,
                    ShieldsAction::Pick | ShieldsAction::Restore | ShieldsAction::Settings
                ) {
                    self.site_permissions_open = false;
                }
                self.apply_shields(action, tx);
            }
            SiteControlEvent::ManageExtensions => {
                if site.extensions.is_some() && site.matches_active_site(self) {
                    self.site_permissions_open = false;
                    crate::app::open_extensions(self, tx);
                }
            }
            SiteControlEvent::PinExtension(id, serial, pinned) => {
                if !site.matches_active_site(self) {
                    return;
                }
                let Some(button) = site
                    .extensions
                    .iter()
                    .flatten()
                    .find(|b| b.serial == serial && b.id == id)
                else {
                    return;
                };
                let current = if serial == elaris::ladybird::ExtensionButton::INSTALLED {
                    self.extensions_page.list.iter().flatten().any(|extension| {
                        extension.id == id && extension.enabled && !extension.removal_pending
                    })
                } else {
                    self.extension_source_tab().is_some_and(|tab| {
                        tab.extensions
                            .iter()
                            .flatten()
                            .any(|live| live.serial == serial && live.id == id)
                    })
                };
                if current {
                    self.set_address_pin(&button.id, &button.name, pinned);
                }
            }
            SiteControlEvent::OpenExtension(serial) | SiteControlEvent::RemoveExtension(serial) => {
                use crate::engine::{ExtensionTarget, ViewCommand};
                use elaris::ladybird::{ExtensionCommand, ExtensionManagement};
                if !site.matches_active_site(self) || site.extensions.is_none() {
                    return;
                }
                let Some(tab) = self.extension_source_tab() else {
                    return;
                };
                let Some(button) = tab.extensions.iter().flatten().find(|b| b.serial == serial)
                else {
                    return;
                };
                let id = tab.id();
                if matches!(event, SiteControlEvent::RemoveExtension(_)) {
                    if !self.extensions_manageable() {
                        return;
                    }
                    self.browser
                        .send(id, ViewCommand::Extension(ExtensionCommand::Remove(serial)));
                    // The view reports only running extensions. Pins also belong to disabled ones.
                    self.browser.manage_extensions(
                        id,
                        ExtensionTarget::Removal(button.id.clone()),
                        ExtensionManagement::List,
                    );
                } else if button.enabled {
                    self.browser
                        .send(id, ViewCommand::Extension(ExtensionCommand::Click(serial)));
                } else {
                    return;
                }
                self.extensions_page.pin_launch = None;
                self.site_permissions_open = false;
            }
            SiteControlEvent::Close => self.site_permissions_open = false,
            SiteControlEvent::Permission(kind, permission) if current => {
                self.set_site_permission(kind, permission);
            }
            SiteControlEvent::ForceDark(choice) if site.matches_active_site(self) => {
                self.set_site_force_dark(choice);
            }
            SiteControlEvent::Reset if current => self.reset_site_permissions(),
            SiteControlEvent::Permission(..)
            | SiteControlEvent::ForceDark(_)
            | SiteControlEvent::Reset => {}
            SiteControlEvent::Autoplay(policy) => self.set_site_autoplay(policy),
            SiteControlEvent::CopyAddress => {
                if let Some(url) = &site.url {
                    tx.copy(crate::clean_link::for_copy(url));
                }
            }
            SiteControlEvent::ClearCache => {
                self.browser.clear_browsing_data(
                    None,
                    BrowsingData {
                        cache: true,
                        ..BrowsingData::default()
                    },
                );
                self.toasts.show(tx, "Cache cleared");
            }
            SiteControlEvent::Action(action) => {
                self.run_site_action(action, site, tx);
            }
        }
    }

    fn run_site_action(
        &mut self,
        action: SiteControlAction,
        site: &SiteControlPresentation,
        tx: &mut Tx,
    ) {
        match action {
            SiteControlAction::CopyUrl => {
                if let Some(url) = site.url.as_deref() {
                    self.toasts.copy_url(tx, url);
                }
            }
            SiteControlAction::Reload => {
                if let Some(tab) = site.tab {
                    self.browser.reload(tab);
                }
            }
            SiteControlAction::DuplicateTab => {
                if let Some(tab) = site.tab {
                    self.duplicate(tab);
                }
            }
            SiteControlAction::Settings => app::open_settings(self, tx),
        }
        if action.confirmation().is_some() {
            haptics::play(Haptic::Tap);
            self.site_action_done = Some((action, tx.clock() + theme::COPY_LINK_CONFIRM));
            tx.wake_after(std::time::Duration::from_secs_f64(theme::COPY_LINK_CONFIRM));
        }
        tx.animated();
    }
}
