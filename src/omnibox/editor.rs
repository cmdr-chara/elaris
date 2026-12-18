// SPDX-License-Identifier: GPL-3.0-only

//! Editing, scope changes, selection and inline completion lifetimes.
use elaris_core::address::SearchEngineRef;
use elaris_ui::TextEdit;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Current,
    New,
}

/// What the omnibox searches: everything, only bookmarks, the browser's commands, or one search
/// engine.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    All,
    Bookmarks,
    /// The command palette: every browser action, run by name.
    Commands,
    /// The search engine whose keyword was typed ([`State::keyword`]).
    Engine,
}

impl Scope {
    /// Tab swaps everything and bookmarks; other scopes go back to everything.
    pub(crate) fn toggled(self) -> Scope {
        match self {
            Scope::All => Scope::Bookmarks,
            Scope::Bookmarks | Scope::Commands | Scope::Engine => Scope::All,
        }
    }
}

/// A site whose address starts with what was typed, completed inline after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Completion {
    /// The rest of the site's address, such as "ube.com/" after "yout".
    pub(crate) rest: String,
    /// The site's root, which Enter opens.
    pub(crate) url: String,
    /// Its home page's title, or else its address.
    pub(crate) title: String,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) open: bool,
    pub(crate) from_compact_launcher: bool,
    pub(crate) mode: Mode,
    pub(crate) scope: Scope,
    pub(crate) input: TextEdit,
    pub(crate) selected: usize,
    pub(crate) selection_moved: bool,
    /// The keyword that led to [`Scope::Engine`], as it was typed.
    keyword: String,
    /// That keyword's engine, which stays the one searched if the keyword moves.
    engine: SearchEngineRef,
    /// The input as typed, before any completion.
    typed: String,
    /// The site completing what was typed, its rest selected after the caret.
    completion: Option<Completion>,
    /// A completion taken as typed: Enter still opens its site until the text changes.
    accepted: Option<Completion>,
    /// The history search for what was typed is still running and may complete it, or complete
    /// it with a more visited site than the one shown.
    completion_pending: bool,
}

impl State {
    pub(crate) fn open(&mut self, query: &str, select_all: bool) {
        self.selection_moved = false;
        self.open = true;
        self.from_compact_launcher = false;
        self.scope = Scope::All;
        self.input.replace_text(query.to_owned());
        if select_all {
            self.input.anchor = 0;
            self.input.focus = self.input.text.len();
        }
        self.selected = 0;
        self.typed = query.to_owned();
        self.completion = None;
        self.accepted = None;
        self.completion_pending = false;
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.completion = None;
        self.accepted = None;
        self.completion_pending = false;
    }

    /// Switches what is searched, from the top result. Bookmarks are searched for what was typed,
    /// without its completion. Leaving an engine puts its keyword back before the query, as an
    /// edit of its own, so the query's undo steps survive.
    pub(crate) fn set_scope(&mut self, scope: Scope) {
        if self.completion().is_some() {
            self.input.insert("");
        }
        self.completion = None;
        self.accepted = None;
        self.completion_pending = false;
        if self.scope == Scope::Engine && scope != Scope::Engine {
            let keyword = std::mem::take(&mut self.keyword) + " ";
            let (anchor, focus) = (self.input.anchor, self.input.focus);
            self.input.undo_group(|input| {
                input.set_caret(0);
                input.insert(&keyword);
                input.set_selection(keyword.len() + anchor, keyword.len() + focus);
            });
        }
        self.typed = self.input.text.clone();
        self.scope = scope;
        self.selected = 0;
        self.selection_moved = false;
    }

    /// Where the text splits into a keyword and a query: the bytes before its first space, and
    /// where the query after that space starts. Only an edit that put that space there splits it,
    /// however it came (typed, pasted, committed by an input method or redone), so deleting
    /// up to a space, or editing text that already had one, searches nothing.
    pub(crate) fn keyword_split(&self) -> Option<(usize, usize)> {
        if self.scope != Scope::All || self.input.is_composing() {
            return None;
        }
        let text = &self.input.text;
        // Japanese and Chinese input methods type the wide space.
        let at = text.find([' ', '\u{3000}'])?;
        let after = at + text[at..].chars().next()?.len_utf8();
        let (start, end) = inserted(&self.typed, text);
        (start <= at && after <= end).then_some((at, after))
    }

    /// Searches the text after the keyword that ends at `at` with `engine`, the query starting
    /// at `after`, as [`Self::keyword_split`] gives them. The caret and selection stay on the
    /// same text.
    pub(crate) fn enter_engine(&mut self, (at, after): (usize, usize), engine: SearchEngineRef) {
        let keyword = self.input.text[..at].to_owned();
        let query = self.input.text[after..].to_owned();
        let anchor = self.input.anchor.saturating_sub(after);
        let focus = self.input.focus.saturating_sub(after);
        self.set_scope(Scope::Engine);
        self.keyword = keyword;
        self.engine = engine;
        self.input.replace_text(query.clone());
        self.input.set_selection(anchor, focus);
        self.typed = query;
    }

    pub(crate) fn keyword(&self) -> &str {
        &self.keyword
    }

    /// The engine being searched, in [`Scope::Engine`].
    pub(crate) fn engine(&self) -> Option<&SearchEngineRef> {
        (self.scope == Scope::Engine).then_some(&self.engine)
    }

    /// Whether Enter opens the selected result: once something is typed or the selection moved.
    /// An empty field's first result only suggests, so the highlight waits for this too.
    pub(crate) fn armed(&self) -> bool {
        !self.input.text.trim().is_empty() || self.selection_moved
    }

    /// The inline completion, while its rest is still selected after what was typed. Moving the
    /// caret accepts it as typed text.
    pub(crate) fn completion(&self) -> Option<&Completion> {
        let len = self.input.text.len();
        self.completion
            .as_ref()
            .filter(|_| self.input.range() == (self.typed.len(), len))
    }

    /// Takes a completion whose selection has moved, as a click or arrow key does, as typed, so
    /// deleting from it afterwards doesn't complete it again. Runs before each key the field takes.
    pub(crate) fn settle_completion(&mut self) {
        if self.completion.is_some() && self.completion().is_none() {
            self.accepted = self.completion.take();
            self.completion_pending = false;
            self.typed = self.input.text.clone();
        }
    }

    /// The site Enter opens for the text: the completion offered, or one accepted as typed, until
    /// the text changes. Its own address keeps the scheme and host history has, which retyping
    /// it as an address would not.
    pub(crate) fn site(&self) -> Option<&Completion> {
        // Any edit clears both, so a completion whose selection moved still matches the text.
        self.completion.as_ref().or(self.accepted.as_ref())
    }

    /// Accepts the inline completion as typed, with the caret after it, as Tab and → do.
    /// Reports whether there was one.
    pub(crate) fn accept_completion(&mut self) -> bool {
        if self.completion().is_none() {
            return false;
        }
        let len = self.input.text.len();
        self.input.set_caret(len);
        self.settle_completion();
        true
    }

    /// What the suggestions answer: what was typed, without its completion.
    pub(crate) fn query(&self) -> &str {
        match self.completion() {
            Some(_) => &self.typed,
            None => &self.input.text,
        }
    }

    /// Notes an edit of the input and reports whether it may complete: only typing that leaves
    /// the caret at the end does. Deleting never does, so a completion can be removed.
    pub(crate) fn note_edit(&mut self) -> bool {
        let len = self.input.text.len();
        let grew = len > self.typed.len();
        self.typed = self.input.text.clone();
        self.completion = None;
        self.accepted = None;
        self.completion_pending = false;
        grew && self.scope == Scope::All
            && self.input.range() == (len, len)
            && !self.input.is_composing()
    }

    /// Whether completion is waiting for a history search, with the input as it was: still as
    /// typed, or with its completion still selected. Once a result is picked with the keyboard or
    /// pointer, a late completion would move the rows under it, so none arrives.
    pub(crate) fn completion_pending(&self) -> bool {
        let len = self.input.text.len();
        self.completion_pending
            && !self.selection_moved
            && (self.completion().is_some()
                || (len == self.typed.len() && self.input.range() == (len, len)))
    }

    /// Completes the typed input with `completion`, selecting its rest so typing on replaces
    /// it. While `pending`, the history search for what was typed is still running: when it
    /// arrives with a more visited site, that replaces the completion shown. Finding none keeps
    /// the one shown.
    pub(crate) fn complete(&mut self, completion: Option<Completion>, pending: bool) {
        self.completion_pending = pending;
        let Some(completion) = completion else {
            return;
        };
        if self.completion().is_some() {
            if self.completion.as_ref() == Some(&completion) {
                return;
            }
            self.input.insert("");
        }
        let typed = self.typed.len();
        self.input.insert(&completion.rest);
        self.input.set_selection(typed, self.input.text.len());
        self.completion = Some(completion);
    }

    pub(crate) fn move_selection(&mut self, count: usize, direction: isize) {
        if count == 0 {
            self.selected = 0;
            return;
        }
        // Unarmed, nothing is highlighted yet, so Down lands on the first result.
        let from = if self.armed() || direction < 0 {
            self.selected as isize
        } else {
            -1
        };
        self.selection_moved = true;
        self.selected = (from + direction).rem_euclid(count as isize) as usize;
    }
}

/// The byte range of `new` that an edit of `old` put there: what lies between the start and end
/// the two share. Empty when the edit only deleted.
fn inserted(old: &str, new: &str) -> (usize, usize) {
    fn shared(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
        a.zip(b)
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum()
    }
    let start = shared(old.chars(), new.chars());
    let end = shared(old[start..].chars().rev(), new[start..].chars().rev());
    (start, new.len() - end)
}
