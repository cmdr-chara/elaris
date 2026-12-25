// SPDX-License-Identifier: GPL-3.0-only

use crate::ui::components::menu::{
    Menu, MenuItem, SEARCH_RESULTS, Submenu, context_menu as menu_at, layout_presets,
};
use elaris_ui::tok::type_;
use elaris_ui::{El, Key, PointerPress, Tx, el, row, text_input};

use crate::app::{self, AppState};
use crate::browser::folders::{FolderSort, Node};
use crate::tab::{FolderId, Tab, TabId, TabSection};
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

/// Opens the tab menu from a tab keyed `own_key`. The Menu key and Shift+F10 open it from the
/// focused tab, so the menu takes focus; a click leaves focus be.
pub(in crate::ui) fn open_tab_menu(
    state: &mut AppState,
    tab: TabId,
    press: PointerPress,
    own_key: &str,
    tx: &mut Tx,
) {
    state.open_context_menu(Some(tab), press);
    if tx.focused() == Some(own_key) {
        tx.focus("sidebar-context-menu-menu", true);
    }
}

pub(crate) fn context_menu(state: &AppState, theme: &Theme, layer: &mut Vec<El>) {
    let Some((tab, point)) = state.context_menu() else {
        return;
    };
    let window_height = crate::ui::window::size(state)[1];
    let mut menu = menu_at("sidebar-context-menu", el(), Some(point), window_height)
        .native()
        .on_close(|state: &mut AppState| state.dismiss_context_menu());
    if let Some(folder) = state.context_folder() {
        let menu = menu.focus_return(super::folder_key(folder));
        folder_menu(state, theme, menu, folder).build(state, theme, layer);
        return;
    }
    if let Some(tab) = tab {
        let section = state
            .browser
            .tab(tab)
            .map_or(TabSection::Regular, Tab::section);
        menu = menu.focus_return(super::tab_key(state, tab, section));
        let section_action = match section {
            TabSection::Favourite => ("Remove from Favourites", TabSection::Regular),
            TabSection::Pinned | TabSection::Regular => {
                ("Add to Favourites", TabSection::Favourite)
            }
        };
        let pin_action = match section {
            TabSection::Pinned => ("Unpin Tab", TabSection::Regular),
            TabSection::Favourite | TabSection::Regular => ("Pin Tab", TabSection::Pinned),
        };
        // Replace is offered for any other address, a different fragment included.
        let left_pinned_page = state.browser.tab(tab).map(|tab| {
            tab.pinned_page()
                .is_some_and(|pinned| pinned.url != tab.url)
        });
        menu = menu
            .item(
                MenuItem::new("Reload").on_select(move |state: &mut AppState| {
                    state.dismiss_context_menu();
                    state.reload(tab);
                }),
            )
            .item(
                MenuItem::new("Duplicate")
                    .disabled(
                        state
                            .browser
                            .internal_tab(elaris_session::internal::InternalPage::Settings)
                            == Some(tab),
                    )
                    .on_select(move |state: &mut AppState| {
                        state.dismiss_context_menu();
                        state.duplicate(tab);
                    }),
            )
            .item(MenuItem::new("Rename Tab").on_select_tx(
                move |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    state.start_tab_rename(tab, tx);
                },
            ));
        if let Some(muted) = state
            .browser
            .tab(tab)
            .filter(|candidate| !candidate.is_internal())
            .map(|candidate| candidate.muted)
        {
            menu = menu.item(
                MenuItem::new(if muted { "Unmute Tab" } else { "Mute Tab" }).on_select(
                    move |state: &mut AppState| {
                        state.dismiss_context_menu();
                        state.browser.toggle_muted(tab);
                    },
                ),
            );
        }
        menu = menu.separator();
        if let Some(sleepable) = state
            .browser
            .tab(tab)
            .filter(|candidate| !candidate.is_internal() && !candidate.asleep)
        {
            let bookmarked = state
                .bookmarks()
                .find_url(&sleepable.url)
                .map(|bookmark| bookmark.id);
            menu = menu
                .item(
                    MenuItem::new(if bookmarked.is_some() {
                        "Remove Bookmark"
                    } else {
                        "Bookmark Tab"
                    })
                    .on_select_tx(move |state: &mut AppState, tx| {
                        state.dismiss_context_menu();
                        match bookmarked {
                            Some(id) => state.remove_bookmark_with_toast(id, tx),
                            None => state.bookmark_tab_with_toast(tab, false, tx),
                        }
                    }),
                )
                .item(
                    MenuItem::new("Hibernate")
                        .disabled(state.browser.private)
                        .on_select(move |state: &mut AppState| {
                            state.dismiss_context_menu();
                            state.sleep_now(tab);
                        }),
                )
                .separator();
        }
        // Private windows keep no favourites or pinned tabs.
        if !state.browser.private {
            menu = menu.item(MenuItem::new(section_action.0).on_select_tx(
                move |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    state.move_tab_to_section_animated(tab, section_action.1, tx);
                },
            ));
            menu = menu.item(MenuItem::new(pin_action.0).on_select_tx(
                move |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    state.move_tab_to_section_animated(tab, pin_action.1, tx);
                },
            ));
        }
        if section != TabSection::Favourite {
            menu = space_submenu(state, menu, tab);
        }
        // Only the vertical sidebar draws folders.
        if section != TabSection::Favourite {
            menu = folder_items(state, theme, menu, tab, section);
        }
        if let Some(left) = left_pinned_page.filter(|_| section != TabSection::Regular) {
            menu = menu
                .item(
                    MenuItem::new("Reset Pinned Tab").on_select(move |state: &mut AppState| {
                        state.dismiss_context_menu();
                        state.reset_pinned(tab);
                    }),
                )
                .item(
                    MenuItem::new("Replace Pinned URL with Current")
                        .disabled(!left)
                        .on_select(move |state: &mut AppState| {
                            state.dismiss_context_menu();
                            if let Some(tab) = state.browser.tab_mut(tab) {
                                tab.pin_current_page();
                                state.browser.mark_session_changed();
                            }
                        }),
                );
        }
        // `split_items` always adds the Split View submenu, so the separator before Close Tab
        // never doubles against an earlier separator in any tab or window mode.
        menu = split_items(state, menu, tab);
        menu = menu
            .separator()
            .item(
                MenuItem::new("Close Tab").on_select(move |state: &mut AppState| {
                    state.dismiss_context_menu();
                    state.close(tab);
                }),
            )
            .item(
                MenuItem::new("Close Other Tabs").on_select(move |state: &mut AppState| {
                    state.dismiss_context_menu();
                    state.close_others(tab);
                }),
            );
    } else {
        menu = menu.item(MenuItem::new("New Tab").on_select_tx(
            |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                app::new_tab(state, tx);
            },
        ));
        menu = profile_submenu(state, menu);
        menu = new_folder_items(state, menu);
        if state.has_spaces() {
            menu = menu.item(
                MenuItem::new("New Space…")
                    .disabled(!state.can_add_space())
                    .on_select_tx(|state: &mut AppState, tx| {
                        state.dismiss_context_menu();
                        state.open_space_editor(None, tx);
                    }),
            );
        }
        menu = sidebar_side_item(state, menu.separator())
            .item(
                MenuItem::new("Open File…").on_select_tx(|state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    crate::shortcuts::open_file(state, tx);
                }),
            )
            .separator();
        menu = layout_presets(state, menu, |state| state.dismiss_context_menu())
            .separator()
            .item(
                MenuItem::new("Customize…").on_select_tx(|state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    state.open_customize();
                    tx.animated();
                }),
            )
            .item(MenuItem::new("Customize Toolbar…").on_select_tx(
                |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    state.open_toolbar_customize(tx);
                },
            ))
            .separator()
            .item(MenuItem::new("Task Manager").on_select_tx(
                |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    app::open_task_manager(state, tx);
                },
            ))
            .item(MenuItem::new("Performance Inspector").on_select_tx(
                |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    app::open_performance_inspector(state, tx);
                },
            ));
        if app::feedback::available(state) {
            menu = menu.item(
                MenuItem::new("Send feedback").on_select(|state: &mut AppState| {
                    state.dismiss_context_menu();
                    app::feedback::open(state);
                }),
            );
        }
        menu = menu.item(MenuItem::new("Settings").on_select_tx(
            |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                app::open_settings(state, tx);
            },
        ));
    }
    menu.build(state, theme, layer);
}

fn split_items(state: &AppState, mut menu: Menu, tab: TabId) -> Menu {
    if state
        .splittable_selection()
        .is_some_and(|tabs| tabs.contains(&tab))
    {
        menu = menu.item(
            MenuItem::new("Split Tabs").on_select_tx(|state: &mut AppState, tx| {
                state.dismiss_context_menu();
                state.split_selected_tabs();
                tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
            }),
        );
    }
    let mut sub = Submenu::new("Split View");
    for (side, label) in ["Split Left", "Split Right"].into_iter().enumerate() {
        sub = sub.item(
            MenuItem::new(label).on_select_tx(move |state: &mut AppState, tx| {
                state.dismiss_context_menu();
                state.dismiss_find();
                if state.split_to_side(tab, side == 0) {
                    tx.focus(crate::ui::viewport::PICKER, false);
                } else {
                    tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
                }
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
            }),
        );
    }
    if state.browser.splits().any(|split| split.contains(tab)) {
        sub = sub
            .separator()
            .item(
                MenuItem::new("Swap Panes").on_select_tx(move |state: &mut AppState, tx| {
                    state.dismiss_context_menu();
                    state.browser.swap_split_of(tab);
                    tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
                    tx.animated();
                }),
            )
            .item(
                MenuItem::new("Remove Pane").on_select_tx(move |state: &mut AppState, tx| {
                    state.dismiss_context_menu();
                    state.remove_split_pane(tab, tx);
                    tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
                    tx.animated();
                }),
            )
            .item(MenuItem::new("Exit Split View").on_select_tx(
                move |state: &mut AppState, tx| {
                    state.dismiss_context_menu();
                    state.exit_split_of(tab, tx);
                    tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
                    tx.animated();
                },
            ));
    }
    menu.nested(sub)
}

/// Moves the sidebar between the window's edges without a trip to Settings.
fn sidebar_side_item(state: &AppState, menu: Menu) -> Menu {
    if state.horizontal_tabs() {
        return menu;
    }
    let side = state.settings.sidebar_side.opposite();
    menu.item(
        MenuItem::new(format!("Move Sidebar {}", side.label())).on_select_tx(
            move |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                state.set_sidebar_side(side);
                tx.animated();
                tx.motion(theme::SIDEBAR_TOGGLE);
            },
        ),
    )
}

/// What a "Move to" submenu moves.
#[derive(Clone, Copy)]
enum Moving {
    Tab(TabId),
    Folder(FolderId),
}

/// The search field of a long "Move to" list.
const MOVE_SEARCH: &str = "sidebar-move-search";

/// The "Move to" submenu: "Top Level" for a nested folder, then the section's folders in sidebar
/// order, indented by depth and drawn with their own icon and colour. Where it is now shows ticked
/// and can't be picked; a folder is never offered itself or what it holds. A long list gains a
/// search field, and a search lists its matches flat with each one's parent path. `None` when
/// nothing could be picked.
fn move_to(
    state: &AppState,
    theme: &Theme,
    section: TabSection,
    moving: Moving,
) -> Option<Submenu> {
    let (title, current, top_level) = match moving {
        Moving::Tab(tab) => (
            "Move to Folder",
            state.browser.tab(tab).and_then(Tab::folder),
            false,
        ),
        Moving::Folder(folder) => {
            let parent = state.browser.parent_of(Node::Folder(folder));
            ("Move to", parent, parent.is_some())
        }
    };
    let offered: Vec<(FolderId, usize)> = state
        .browser
        .section_folders(section)
        .into_iter()
        .filter(|(target, _)| match moving {
            Moving::Tab(_) => true,
            Moving::Folder(folder) => {
                Some(*target) == current
                    || state.browser.can_move_folder_into(folder, Some(*target))
            }
        })
        .collect();
    if !top_level && offered.iter().all(|(target, _)| Some(*target) == current) {
        return None;
    }
    let place = move |label: String, target: Option<FolderId>| {
        MenuItem::new(label).on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
            state.dismiss_context_menu();
            match (moving, target) {
                (Moving::Tab(tab), Some(target)) => state.move_tab_into_folder(tab, target),
                (Moving::Tab(tab), None) => state.move_tab_out_of_folder(tab),
                (Moving::Folder(folder), target) => state.move_folder_into(folder, target),
            }
            tx.animated();
            tx.motion(theme::TAB_REORDER_MOTION);
        })
    };
    let mut submenu = Submenu::new(title);
    let searchable = offered.len() as f32 > theme::MENU_SEARCH_ROWS;
    let needle = state.folder_move_search.text.trim().to_lowercase();
    if searchable {
        submenu = submenu.search(move_search(state, theme));
    }
    if top_level && needle.is_empty() {
        submenu = submenu
            .item(place("Top Level".to_owned(), None).icon(&icons::FOLDER))
            .separator();
    }
    for (target, depth) in offered {
        let Some(found) = state.browser.folder(target) else {
            continue;
        };
        let glyph = super::folder_glyph(found, theme::MENU_ICON, None)
            .key(format!("move-to-{}", target.raw()))
            .color(theme.text_muted);
        #[cfg(test)]
        let glyph = glyph.test_id(format!(
            "{} {}",
            found.icon.map_or("folder", |icon| icon.label()),
            found.color.map_or("default", |color| color.label())
        ));
        let mut item = place(found.name.clone(), Some(target)).lead(glyph);
        if needle.is_empty() {
            item = item.indent(depth - 1);
        } else if found.name.to_lowercase().contains(&needle) {
            let path = state.browser.folder_ancestors(target);
            if !path.is_empty() {
                item = item.hint(
                    path.into_iter()
                        .rev()
                        .filter_map(|id| state.browser.folder(id))
                        .map(|parent| parent.name.as_str())
                        .collect::<Vec<_>>()
                        .join(" / "),
                );
            }
        } else {
            continue;
        }
        if Some(target) == current {
            item = item.checked(true).disabled(true);
        }
        submenu = submenu.item(item);
    }
    Some(submenu)
}

/// The search field above a long "Move to" list.
fn move_search(state: &AppState, theme: &Theme) -> El {
    let input = text_input(&state.folder_move_search, type_::BODY)
        .key(MOVE_SEARCH)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .placeholder("Search folders", theme.text_muted)
        .label("Search folders")
        .on_edit(|state: &mut AppState| &mut state.folder_move_search)
        .on_input_key(|_: &mut AppState, event, tx| {
            if event.key != Key::Down {
                return false;
            }
            tx.focus(SEARCH_RESULTS, true);
            true
        });
    row()
        .h(theme::FIELD_HEIGHT)
        .min_h(theme::FIELD_HEIGHT)
        .center_y()
        .px(theme::FIELD_PADDING)
        .radius(theme::FIELD_RADIUS)
        .continuous_corners()
        .fill(theme.overlay_control)
        .child(input)
}

/// Puts the tab, with its split, in a new folder, into another folder of its section, or out of
/// its folder.
fn folder_items(
    state: &AppState,
    theme: &Theme,
    menu: Menu,
    tab: TabId,
    section: TabSection,
) -> Menu {
    let current = state.browser.tab(tab).and_then(Tab::folder);
    let mut menu = menu.item(
        MenuItem::new("New Folder with Tab")
            .disabled(current.is_some_and(|folder| !state.browser.can_add_subfolder(folder)))
            .on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                state.new_folder_with_tab(tab, tx);
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
            }),
    );
    if let Some(places) = move_to(state, theme, section, Moving::Tab(tab)) {
        menu = menu.nested(places);
    }
    if current.is_some() {
        menu = menu.item(MenuItem::new("Remove from Folder").on_select_tx(
            move |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                state.move_tab_out_of_folder(tab);
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
            },
        ));
    }
    menu
}

fn profile_submenu(state: &AppState, mut menu: Menu) -> Menu {
    if let Some(current) = state.window_profile_info() {
        let mut profiles = Submenu::new("Switch Profile");
        for profile in state.profile_list() {
            let id = profile.id;
            profiles = profiles.item(
                MenuItem::new(profile.name.clone())
                    .checked(id == current.id)
                    .disabled(profile.state != elaris_core::profiles::ProfileState::Active)
                    .on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                        state.dismiss_context_menu();
                        state.switch_to_profile(id, tx);
                    }),
            );
        }
        menu = menu.nested(
            profiles
                .separator()
                .item(
                    MenuItem::new("New Profile…").on_select(|state: &mut AppState| {
                        state.dismiss_context_menu();
                        state.edit_profile(None);
                    }),
                ),
        );
    }
    menu
}

/// "Move to Space", listing every space with the tab's own checked, for a window with more than
/// one.
fn space_submenu(state: &AppState, menu: Menu, tab: TabId) -> Menu {
    let spaces = state.browser.spaces();
    if !state.has_spaces() || spaces.len() < 2 {
        return menu;
    }
    let current = state.browser.tab(tab).map(Tab::space);
    let mut list = Submenu::new("Move to Space");
    for space in spaces.all() {
        let id = space.id;
        list = list.item(
            MenuItem::new(space.name.clone())
                .checked(Some(id) == current)
                .on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    state.move_tab_to_space(tab, id, tx);
                }),
        );
    }
    menu.nested(list)
}

/// Adds an empty folder to a section's root from the sidebar's empty space.
fn new_folder_items(state: &AppState, menu: Menu) -> Menu {
    let mut sections = vec![("New Folder", TabSection::Regular)];
    // Private windows keep no pinned tabs.
    if !state.browser.private {
        sections.push(("New Pinned Folder", TabSection::Pinned));
    }
    sections.into_iter().fold(menu, |menu, (label, section)| {
        menu.item(
            MenuItem::new(label).on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                state.new_empty_folder(section, None, tx);
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
            }),
        )
    })
}

/// Runs a folder action from the folder menu, with the sidebar's reorder motion.
fn folder_action(
    label: &'static str,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> MenuItem {
    MenuItem::new(label).on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
        state.dismiss_context_menu();
        action(state, tx);
        tx.animated();
        tx.motion(theme::TAB_REORDER_MOTION);
    })
}

/// The menu of a folder's header: add to it, change it, move it, act on its tabs, or end it.
/// Ungroup keeps its tabs; Delete closes them, and says how many.
fn folder_menu(state: &AppState, theme: &Theme, menu: Menu, folder: FolderId) -> Menu {
    let Some(found) = state.browser.folder(folder) else {
        return menu;
    };
    let section = found.section;
    let empty = state.browser.folder_tabs(folder).next().is_none();
    let mut menu = menu;
    if section == TabSection::Regular {
        menu = menu.item(MenuItem::new("New Tab in Folder").on_select_tx(
            move |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                state.new_tab_in_folder(folder, tx);
            },
        ));
    }
    menu = menu
        .item(
            folder_action("New Subfolder", move |state, tx| {
                state.new_empty_folder(section, Some(folder), tx);
            })
            .disabled(!state.browser.can_add_subfolder(folder)),
        )
        .separator()
        .item(
            MenuItem::new("Rename…").on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                state.start_folder_rename(folder, tx);
            }),
        )
        .item(
            MenuItem::new("Customize…").on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                crate::ui::folder_style::open(state, folder, tx);
            }),
        )
        .item(
            MenuItem::new("Duplicate").on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                state.dismiss_context_menu();
                state.duplicate_folder(folder, tx);
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
            }),
        );
    if let Some(places) = move_to(state, theme, section, Moving::Folder(folder)) {
        menu = menu.nested(places);
    }
    if !empty {
        menu = menu.nested(
            Submenu::new("Sort Tabs")
                .item(folder_action("By Site", move |state, _| {
                    state.sort_folder(folder, FolderSort::Site);
                }))
                .item(folder_action("By Title", move |state, _| {
                    state.sort_folder(folder, FolderSort::Title);
                })),
        );
    }
    if state.has_folder_links(folder) {
        let copies =
            [("Copy Links", false), ("Copy as Markdown", true)].map(|(label, markdown)| {
                MenuItem::new(label).on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    state.copy_folder_links(folder, markdown, tx);
                })
            });
        menu = menu
            .separator()
            .nested(Submenu::new("Copy Links").items(copies));
    }
    if !empty {
        menu = menu.separator().item(
            MenuItem::new("Unload Tabs")
                .disabled(state.browser.private || state.folder_unload_targets(folder).is_empty())
                .on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
                    state.dismiss_context_menu();
                    state.unload_folder(folder);
                    tx.animated();
                }),
        );
    }
    menu = menu
        .separator()
        .item(folder_action("Ungroup Folder", move |state, _| {
            state.ungroup_folder(folder);
        }));
    let delete =
        MenuItem::new("Delete Folder").on_select_tx(move |state: &mut AppState, tx: &mut Tx| {
            state.dismiss_context_menu();
            state.ask_delete_folder(folder, tx);
            tx.animated();
            tx.motion(theme::TAB_REORDER_MOTION);
        });
    let delete = match state.folder_close_targets(folder).len() {
        0 => delete,
        1 => delete.hint("1 tab"),
        count => delete.hint(format!("{count} tabs")),
    };
    menu.item(delete)
}

#[cfg(test)]
mod tests {
    use elaris_ui::{Env, Key, PointerPress, Runtime};

    use super::MOVE_SEARCH;
    use crate::app::AppState;

    fn menu_labels() -> Vec<String> {
        let mut state = AppState::new(Some("one.example"));
        let tab = state.browser.active_tab().unwrap().id();
        state.browser.open_tab("two.example").unwrap();
        state.open_context_menu(Some(tab), PointerPress { x: 120.0, y: 160.0 });
        rendered_labels(state)
    }

    fn rendered_labels(state: AppState) -> Vec<String> {
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        runtime
            .elements()
            .into_iter()
            .filter(|element| {
                element.role == "menuitem"
                    && element
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("sidebar-context-menu"))
            })
            .filter_map(|element| element.label)
            .collect()
    }

    #[test]
    fn folder_actions_show_in_the_sidebar() {
        let labels = menu_labels();
        assert!(labels.iter().any(|label| label == "New Folder with Tab"));
        assert!(labels.iter().any(|label| label == "Close Tab"));
    }

    #[test]
    fn tab_menu_omits_window_chrome_actions_kept_on_empty_sidebar() {
        let tab_labels = menu_labels();
        assert!(tab_labels.iter().any(|label| label == "Close Tab"));
        assert!(tab_labels.iter().any(|label| label == "Split View"));
        for chrome_item in [
            "Switch Profile",
            "Browser Layout",
            "Customize…",
            "Customize Toolbar…",
            "Task Manager",
            "Settings",
        ] {
            assert!(
                !tab_labels.iter().any(|label| label == chrome_item),
                "tab context menu should not show {chrome_item}"
            );
        }

        let mut state = AppState::new(Some("one.example"));
        state.open_context_menu(None, PointerPress { x: 120.0, y: 160.0 });
        let sidebar_labels = rendered_labels(state);
        for chrome_item in [
            "New Space…",
            "Browser Layout",
            "Customize…",
            "Customize Toolbar…",
            "Task Manager",
            "Settings",
        ] {
            assert!(
                sidebar_labels.iter().any(|label| label == chrome_item),
                "empty sidebar menu should show {chrome_item}"
            );
        }
    }

    fn folder_labels(empty: bool) -> Vec<String> {
        let mut state = AppState::new(Some("one.example"));
        let tab = state.browser.active_tab().unwrap().id();
        state.browser.create_folder(&[tab], "Other");
        let folder = if empty {
            state
                .browser
                .create_empty_folder(crate::tab::TabSection::Regular, None, "Empty")
        } else {
            let tab = state.browser.open_tab("two.example").unwrap();
            state.browser.create_folder(&[tab], "Work")
        };
        state.open_folder_menu(folder.unwrap(), PointerPress { x: 120.0, y: 160.0 });
        rendered_labels(state)
    }

    #[test]
    fn the_folder_menu_lists_its_actions_in_order() {
        assert_eq!(
            folder_labels(false),
            [
                "New Tab in Folder",
                "New Subfolder",
                "Rename…",
                "Customize…",
                "Duplicate",
                "Move to",
                "Sort Tabs",
                "Copy Links",
                "Unload Tabs",
                "Ungroup Folder",
                "Delete Folder",
            ]
        );
        assert_eq!(
            folder_labels(true),
            [
                "New Tab in Folder",
                "New Subfolder",
                "Rename…",
                "Customize…",
                "Duplicate",
                "Move to",
                "Ungroup Folder",
                "Delete Folder",
            ]
        );
    }

    type MoveRow = (String, bool, bool, Option<String>, Option<String>);

    /// The rows of the open menu's "Move to" submenu, as (label, can pick, ticked, glyph style,
    /// trailing hint).
    fn move_rows(state: AppState, title: &str) -> Vec<MoveRow> {
        let mut runtime =
            Runtime::new(state, crate::ui::view, (1280.0, 800.0), Env::new(true, 1.0));
        runtime.frame(0.0);
        let trigger = runtime
            .elements()
            .into_iter()
            .find(|element| element.label.as_deref() == Some(title))
            .and_then(|element| element.key)
            .unwrap();
        let index = trigger.rsplit("item").next().unwrap().parse().unwrap();
        runtime.state.open_menu_submenu = Some(("sidebar-context-menu".to_owned(), index));
        runtime.frame(0.1);
        let panel = format!("sidebar-context-menu-submenu{index}-item");
        let elements = runtime.elements();
        elements
            .iter()
            .filter(|element| {
                element.role.starts_with("menuitem")
                    && element
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with(&panel))
            })
            .map(|row| {
                let glyph = elements
                    .iter()
                    .find(|element| {
                        element.path.starts_with(&row.path)
                            && element
                                .key
                                .as_deref()
                                .is_some_and(|key| key.starts_with("move-to-"))
                    })
                    .and_then(|element| element.test_id.clone());
                let label = row.label.clone().unwrap();
                let hint = elements
                    .iter()
                    .filter(|element| element.path.starts_with(&row.path))
                    .filter_map(|element| element.text.clone())
                    .find(|text| *text != label);
                (
                    label,
                    row.focusable,
                    row.role == "menuitemcheckbox",
                    glyph,
                    hint,
                )
            })
            .collect()
    }

    #[test]
    fn move_to_lists_the_folder_tree_with_each_folders_own_look() {
        use elaris_session::folder_style::{FolderColor, FolderIcon};

        use crate::tab::TabSection;

        let mut state = AppState::new(Some("one.example"));
        let tab = state.browser.active_tab().unwrap().id();
        let reading = state.browser.create_folder(&[tab], "Reading").unwrap();
        state
            .browser
            .set_folder_icon(reading, Some(FolderIcon::Book));
        state
            .browser
            .set_folder_color(reading, Some(FolderColor::Blue));
        let moving = state
            .browser
            .create_empty_folder(TabSection::Regular, Some(reading), "Moving")
            .unwrap();
        state
            .browser
            .create_empty_folder(TabSection::Regular, Some(moving), "Inside")
            .unwrap();
        state
            .browser
            .create_empty_folder(TabSection::Regular, None, "Plain")
            .unwrap();
        state.open_folder_menu(moving, PointerPress { x: 120.0, y: 160.0 });
        let rows = move_rows(state, "Move to");
        let style = |name: &str| {
            rows.iter()
                .find(|row| row.0 == name)
                .and_then(|row| row.3.clone())
        };
        assert_eq!(
            rows.iter()
                .map(|(label, pick, ticked, ..)| (label.as_str(), *pick, *ticked))
                .collect::<Vec<_>>(),
            [
                ("Top Level", true, false),
                ("Reading", false, true),
                ("Plain", true, false),
            ]
        );
        assert_eq!(style("Reading").as_deref(), Some("Book Blue"));
        assert_eq!(style("Plain").as_deref(), Some("folder default"));
    }

    #[test]
    fn a_tabs_move_to_ticks_its_folder() {
        let mut state = AppState::new(Some("one.example"));
        let tab = state.browser.active_tab().unwrap().id();
        state.browser.create_folder(&[tab], "Home").unwrap();
        state
            .browser
            .create_empty_folder(crate::tab::TabSection::Regular, None, "Later");
        state.open_context_menu(Some(tab), PointerPress { x: 120.0, y: 160.0 });
        let rows = move_rows(state, "Move to Folder");
        assert_eq!(
            rows.iter()
                .map(|(label, pick, ticked, ..)| (label.as_str(), *pick, *ticked))
                .collect::<Vec<_>>(),
            [("Home", false, true), ("Later", true, false)]
        );
    }

    #[test]
    fn a_long_move_to_list_searches_and_shows_each_matchs_parents() {
        use crate::tab::TabSection;

        let mut state = AppState::new(Some("one.example"));
        let tab = state.browser.active_tab().unwrap().id();
        let mut parent = None;
        for name in ["Projects", "Elaris", "Notes"] {
            parent = state
                .browser
                .create_empty_folder(TabSection::Regular, parent, name);
        }
        for index in 0..10 {
            state
                .browser
                .create_empty_folder(TabSection::Regular, None, &format!("Shelf {index}"));
        }
        state.open_context_menu(Some(tab), PointerPress { x: 120.0, y: 160.0 });
        state.folder_move_search = elaris_ui::TextEdit::new("NOT");
        let rows = move_rows(state, "Move to Folder");
        assert_eq!(
            rows.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(),
            ["Notes"]
        );
        assert_eq!(rows[0].4.as_deref(), Some("Projects / Elaris"));
    }

    /// Focuses the menu row labelled `title`, presses `keys` in turn and returns the key of the
    /// element that has focus after each, with the submenu panel's row-key prefix.
    fn keyboard_focus(state: AppState, title: &str, keys: &[Key]) -> (Vec<Option<String>>, String) {
        let mut runtime =
            Runtime::new(state, crate::ui::view, (1280.0, 800.0), Env::new(true, 1.0));
        runtime.frame(0.0);
        let trigger = runtime
            .elements()
            .into_iter()
            .find(|element| element.label.as_deref() == Some(title))
            .and_then(|element| element.key)
            .unwrap();
        let index: usize = trigger.rsplit("item").next().unwrap().parse().unwrap();
        runtime.update(|_, tx| tx.focus(trigger.clone(), true));
        runtime.frame(0.05);
        let mut focused = Vec::new();
        for (step, key) in keys.iter().cloned().enumerate() {
            runtime.key(elaris_ui::KeyEvent {
                key,
                mods: elaris_ui::Mods::default(),
            });
            runtime.frame(0.1 * (step + 1) as f64);
            focused.push(
                runtime
                    .elements()
                    .into_iter()
                    .find(|element| element.focused)
                    .and_then(|element| element.key),
            );
        }
        (focused, format!("sidebar-context-menu-submenu{index}-item"))
    }

    #[test]
    fn move_to_opens_from_the_keyboard_on_the_first_folder_it_can_pick() {
        let mut state = AppState::new(Some("one.example"));
        let tab = state.browser.active_tab().unwrap().id();
        state.browser.create_folder(&[tab], "Home").unwrap();
        state
            .browser
            .create_empty_folder(crate::tab::TabSection::Regular, None, "Later");
        state.open_context_menu(Some(tab), PointerPress { x: 120.0, y: 160.0 });
        let (focused, rows) = keyboard_focus(state, "Move to Folder", &[Key::Right]);
        assert_eq!(focused, [Some(format!("{rows}1"))]);
    }

    #[test]
    fn down_from_move_search_reaches_the_first_folder_it_can_pick() {
        use crate::tab::TabSection;

        let mut state = AppState::new(Some("one.example"));
        let tab = state.browser.active_tab().unwrap().id();
        state.browser.create_folder(&[tab], "Home").unwrap();
        for index in 0..10 {
            state
                .browser
                .create_empty_folder(TabSection::Regular, None, &format!("Shelf {index}"));
        }
        state.open_context_menu(Some(tab), PointerPress { x: 120.0, y: 160.0 });
        let (focused, rows) = keyboard_focus(state, "Move to Folder", &[Key::Right, Key::Down]);
        assert_eq!(
            focused,
            [Some(MOVE_SEARCH.to_owned()), Some(format!("{rows}1"))]
        );
    }
}
