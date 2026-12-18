// SPDX-License-Identifier: GPL-3.0-only

//! What extensions add to the page menu, such as a password manager's fill entries. The engine
//! decides which items apply to what the menu was opened on, and Elaris shows them as other
//! browsers do: an extension with one top-level item shows it in the menu itself, and one with
//! more shows them in a submenu of its name.

use elaris::engine_api::{ExtensionMenu, ExtensionMenuItem, ExtensionMenuItemKind};

use super::item;
use crate::engine::ViewCommand;
use crate::tab::TabId;
use crate::ui::components::menu::{Menu, MenuItem, Submenu};

/// An item or submenu of an extension, with the items under it.
enum Node {
    Item(Box<MenuItem>),
    Separator,
    Submenu(String, Vec<Node>),
}

/// Adds every extension's items to the end of `menu`. `nested` says whether the menu can show a
/// submenu inside a submenu, as a platform menu can and the window's cannot.
pub(super) fn add(mut menu: Menu, tab: TabId, extensions: &[ExtensionMenu], nested: bool) -> Menu {
    for extension in extensions {
        let mut nodes = tree(tab, &extension.items, None);
        if nodes.is_empty() {
            continue;
        }
        menu = menu.separator();
        if nodes.len() > 1 {
            menu = menu.nested(submenu(extension.name.clone(), nodes, nested, 0));
            continue;
        }
        match nodes.remove(0) {
            Node::Item(row) => menu = menu.item(*row),
            Node::Separator => {}
            Node::Submenu(title, children) => {
                menu = menu.nested(submenu(title, children, nested, 0));
            }
        }
    }
    menu
}

/// The items whose parent is `parent`, each with its own children.
fn tree(tab: TabId, items: &[ExtensionMenuItem], parent: Option<u64>) -> Vec<Node> {
    items
        .iter()
        .filter(|entry| entry.parent == parent)
        .map(|entry| {
            if entry.kind == ExtensionMenuItemKind::Separator {
                return Node::Separator;
            }
            if items.iter().any(|child| child.parent == Some(entry.id)) {
                return Node::Submenu(entry.title.clone(), tree(tab, items, Some(entry.id)));
            }
            let id = entry.id;
            let row = item(tab, &entry.title, move |s, _| {
                s.browser.send(tab, ViewCommand::ExtensionMenuItem(id))
            })
            .disabled(!entry.enabled);
            Node::Item(Box::new(match entry.kind {
                ExtensionMenuItemKind::Checkbox | ExtensionMenuItemKind::Radio => {
                    row.checked(entry.checked)
                }
                _ => row,
            }))
        })
        .collect()
}

/// A submenu of `nodes`. Without `nested`, a submenu under it becomes a heading with its rows
/// stepped in beneath, which the window's menu can show. `depth` is how far in the rows are.
fn submenu(title: String, nodes: Vec<Node>, nested: bool, depth: usize) -> Submenu {
    fill(Submenu::new(title), nodes, nested, depth)
}

fn fill(mut menu: Submenu, nodes: Vec<Node>, nested: bool, depth: usize) -> Submenu {
    for node in nodes {
        menu = match node {
            Node::Item(row) => menu.item(row.indent(depth)),
            Node::Separator => menu.separator(),
            Node::Submenu(title, children) if nested => {
                menu.nested(submenu(title, children, nested, 0))
            }
            Node::Submenu(title, children) => fill(
                menu.item(MenuItem::new(title).indent(depth).disabled(true)),
                children,
                nested,
                depth + 1,
            ),
        };
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, parent: Option<u64>, title: &str) -> ExtensionMenuItem {
        ExtensionMenuItem {
            id,
            parent,
            kind: ExtensionMenuItemKind::Normal,
            title: title.to_owned(),
            enabled: true,
            checked: false,
        }
    }

    #[test]
    fn parent_links_become_a_tree() {
        let items = [
            entry(1, None, "Auto-fill login"),
            entry(2, Some(1), "Work"),
            entry(3, None, "Copy password"),
        ];
        let nodes = tree(TabId::from_raw(1), &items, None);
        assert!(matches!(
            &nodes[0],
            Node::Submenu(title, rows) if title == "Auto-fill login" && rows.len() == 1
        ));
        assert!(matches!(nodes[1], Node::Item(_)));
    }

    #[test]
    fn parses_the_engines_list_and_skips_what_is_unreadable() {
        let json = r#"[{"id":"a","name":"Bitwarden","items":[
            {"id":1,"type":"normal","title":"Auto-fill login","enabled":true,"checked":false},
            {"id":2,"parent":1,"type":"checkbox","title":"Work","enabled":false,"checked":true},
            {"id":3,"type":"separator","title":"","enabled":true,"checked":false},
            {"title":"no id"}]},
            {"id":"b","name":"Empty","items":[]}]"#;
        let menus = ExtensionMenu::parse_list(json);
        assert_eq!(menus.len(), 1);
        assert_eq!(menus[0].name, "Bitwarden");
        assert_eq!(menus[0].items.len(), 3);
        assert_eq!(menus[0].items[1].parent, Some(1));
        assert_eq!(menus[0].items[1].kind, ExtensionMenuItemKind::Checkbox);
        assert_eq!(menus[0].items[2].kind, ExtensionMenuItemKind::Separator);
        assert!(ExtensionMenu::parse_list("nonsense").is_empty());
    }
}
