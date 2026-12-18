// SPDX-License-Identifier: GPL-3.0-only

//! `theme.toml`, beside `config.toml`: which theme is the default and any themes of the user's
//! own. Reading never fails outright: a problem is reported and the rest still applies.
//! Writing keeps the comments and spacing the user left.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use toml_edit::{DocumentMut, Item, value};

use super::book::ThemeBook;
use super::presets;
use super::spec::ThemeSpec;
use crate::config::write_atomic;

pub const FILE_NAME: &str = "theme.toml";

/// What a new `theme.toml` holds: every key explained, nothing active but the default.
pub const TEMPLATE: &str = r##"# Elaris themes.
#
# Pick the theme every space starts with. A space can choose its own in its editor
# (right-click a space > Edit Space > Theme).
#
# Built in: elaris, midnight, graphite, nord, aurora, sunset, forest, paper, rose, snow.
# "elaris" changes nothing, so Settings > Appearance decides the look.
# Run "Reload Configuration" (Settings > Advanced) after editing this file.
default = "elaris"

# Your own themes. The name after "themes." is the id; spaces refer to it.
# Every key is optional: leave one out and that part of the look stays as it is underneath.
#
# [themes.work]
# name = "Work"                     # shown in the picker
# description = "Calm and bright."
# extends = "paper"                 # start from another theme, then change what follows
# mode = "light"                    # auto | light | dark
# accent = "#3b82f6"                # blue, purple, pink, orange, green, gray, or #rrggbb
# background = "#e8eefc"            # the window's colour
# background_strength = 80          # how much of it shows, 0 to 100
# gradient_to = "#cfd9f7"           # fade to this colour from top to bottom
# glass = true                      # see-through window, where the system can
# glass_style = "frosted"           # frosted | liquid (liquid is macOS 26+)
# tint = 30                         # how much colour covers the glass, 0 to 100
# grain = 10                        # film grain, 0 (off) to 100
#
# Pin single colours when the derived ones aren't right. Colours are #rgb, #rrggbb or
# #rrggbbaa. Available: window, page, text, text_muted, icon, accent, separator,
# address_field, control_border, focus, danger, selection, hover, press, tab_active,
# tab_drag, overlay_panel, overlay_border, overlay_selected.
#
# [themes.work.overrides]
# text_muted = "#4b5575"
# tab_active = "#ffffffcc"
"##;

/// `theme.toml` next to the given `config.toml`.
pub fn path_beside(config_file: &Path) -> PathBuf {
    config_file.with_file_name(FILE_NAME)
}

/// Reads theme text. Returns the book and the problems found, in file order.
pub fn parse(contents: &str) -> (ThemeBook, Vec<String>) {
    let document: DocumentMut = match contents.parse() {
        Ok(document) => document,
        Err(error) => {
            return (
                ThemeBook::default(),
                vec![format!("{FILE_NAME} is not valid TOML: {error}")],
            );
        }
    };
    let mut issues = Vec::new();
    let mut default = presets::DEFAULT_ID.to_owned();
    let mut user = BTreeMap::new();
    for (key, item) in document.as_table() {
        match (key, item) {
            ("default", item) => match item.as_str().map(str::trim) {
                Some(id) if !id.is_empty() => default = id.to_owned(),
                _ => issues.push("default: expected a theme id".to_owned()),
            },
            ("themes", Item::Table(themes)) => {
                for (id, item) in themes {
                    match item {
                        Item::Table(table) => {
                            let context = format!("themes.{id}");
                            let spec = ThemeSpec::from_table(table, &context, &mut issues);
                            user.insert(id.to_owned(), spec);
                        }
                        _ => issues.push(format!("themes.{id}: expected a table")),
                    }
                }
            }
            ("themes", _) => issues.push("themes: expected tables like [themes.work]".to_owned()),
            (other, _) => issues.push(format!("{other}: unknown key")),
        }
    }
    let book = ThemeBook::new(default, user);
    issues.extend(book.problems());
    (book, issues)
}

/// Loads `theme.toml`, writing the template first when there is none. A file that can't be
/// read or written leaves the built-in themes and reports why.
pub fn load_or_create(path: &Path) -> (ThemeBook, Vec<String>) {
    match fs::read_to_string(path) {
        Ok(contents) => parse(&contents),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut issues = Vec::new();
            if let Err(error) = write_atomic(path, TEMPLATE.as_bytes()) {
                issues.push(format!("cannot create {FILE_NAME}: {error}"));
            }
            (ThemeBook::default(), issues)
        }
        Err(error) => (
            ThemeBook::default(),
            vec![format!("cannot read {FILE_NAME}: {error}")],
        ),
    }
}

/// Makes `id` the default theme, leaving everything else in the file as the user wrote it.
pub fn set_default(path: &Path, id: &str) -> Result<(), String> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => TEMPLATE.to_owned(),
        Err(error) => return Err(format!("cannot read {FILE_NAME}: {error}")),
    };
    let mut document: DocumentMut = contents
        .parse()
        .map_err(|error| format!("{FILE_NAME} is not valid TOML: {error}"))?;
    match document.get_mut("default") {
        Some(item) if item.as_str().is_some() => {
            let decor = item.as_value().map(|old| old.decor().clone());
            let mut new = value(id);
            if let (Some(decor), Some(new)) = (decor, new.as_value_mut()) {
                *new.decor_mut() = decor;
            }
            *item = new;
        }
        _ => {
            document.as_table_mut().insert("default", value(id));
        }
    }
    write_atomic(path, document.to_string().as_bytes())
        .map_err(|error| format!("cannot write {FILE_NAME}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::spec::Mode;

    #[test]
    fn the_template_is_valid_and_documents_every_preset_and_token() {
        let (book, issues) = parse(TEMPLATE);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(book.default_id(), "elaris");
        for (id, _) in presets::all() {
            assert!(TEMPLATE.contains(id), "{id} missing from the template");
        }
        for token in crate::theme::TOKENS {
            assert!(
                TEMPLATE.contains(token),
                "{token} missing from the template"
            );
        }
    }

    #[test]
    fn the_commented_example_is_itself_a_valid_theme() {
        let uncommented: String = TEMPLATE
            .lines()
            .map(|line| {
                line.strip_prefix("# ")
                    .filter(|rest| {
                        rest.starts_with(['[', 'n', 'd', 'e', 'm', 'a', 'b', 'g', 't'])
                            && rest.contains(['=', '['])
                    })
                    .unwrap_or(line)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let (book, issues) = parse(&uncommented);
        assert!(issues.is_empty(), "{issues:?}\n{uncommented}");
        assert_eq!(book.spec("work").unwrap().mode, Some(Mode::Light));
    }

    #[test]
    fn user_themes_and_the_default_are_read() {
        let (book, issues) = parse(
            "default = \"work\"\n[themes.work]\nextends = \"midnight\"\ntint = 5\n[themes.play]\nmode = \"dark\"\n",
        );
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(book.default_id(), "work");
        assert_eq!(book.spec("work").unwrap().tint, Some(5));
        assert!(book.contains("play"));
    }

    #[test]
    fn mistakes_are_reported_without_losing_the_good_themes() {
        let (book, issues) = parse(
            "default = \"ghost\"\nextra = 1\n[themes.a]\nmode = \"x\"\n[themes.b]\nmode = \"dark\"\n",
        );
        assert_eq!(issues.len(), 3, "{issues:#?}");
        assert_eq!(book.spec("b").unwrap().mode, Some(Mode::Dark));
        // The ghost default shows the plain look, not nothing.
        assert!(book.effective(None).is_blank());
    }

    #[test]
    fn broken_toml_falls_back_to_the_defaults() {
        let (book, issues) = parse("default = ");
        assert_eq!(book, ThemeBook::default());
        assert_eq!(issues.len(), 1);
    }

    #[test]
    fn set_default_keeps_comments_and_creates_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        set_default(&path, "aurora").unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("default = \"aurora\""));
        assert!(written.contains("# Your own themes."), "{written}");
        assert_eq!(parse(&written).0.default_id(), "aurora");

        fs::write(&path, "# mine\n[themes.x]\nmode = \"dark\"\n").unwrap();
        set_default(&path, "x").unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("# mine") && written.contains("mode = \"dark\""));
        assert_eq!(parse(&written).0.default_id(), "x");
    }

    #[test]
    fn load_or_create_writes_the_template_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let (book, issues) = load_or_create(&path);
        assert!(issues.is_empty());
        assert_eq!(book, ThemeBook::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), TEMPLATE);
        fs::write(&path, "default = \"nord\"\n").unwrap();
        assert_eq!(load_or_create(&path).0.default_id(), "nord");
    }
}
