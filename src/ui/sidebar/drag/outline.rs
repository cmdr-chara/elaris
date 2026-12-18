// SPDX-License-Identifier: GPL-3.0-only

//! Places in a section's folder outline: which rows a drag leaves, where a folder's entries are,
//! and the row position an entry slot stands for.

use crate::browser::folders::{Line, LineKind};
use crate::tab::{FolderId, TabId};

/// `lines` without the dragged tabs, or without the dragged folder and everything inside it.
pub(super) fn prune(lines: &[Line], tabs: &[TabId], folder: Option<FolderId>) -> Vec<Line> {
    let mut kept = Vec::with_capacity(lines.len());
    let mut skip_deeper = None;
    for line in lines {
        if skip_deeper.is_some_and(|depth| line.depth > depth) {
            continue;
        }
        skip_deeper = None;
        match line.kind {
            LineKind::Header(id) if Some(id) == folder => skip_deeper = Some(line.depth),
            LineKind::Tab(id) if tabs.contains(&id) => {}
            _ => kept.push(*line),
        }
    }
    kept
}

pub(super) fn header(lines: &[Line], folder: FolderId) -> Option<usize> {
    lines
        .iter()
        .position(|line| line.kind == LineKind::Header(folder))
}

/// How many folders deep `container`'s entries sit: 0 at the root.
pub(super) fn inner_depth(lines: &[Line], container: Option<FolderId>) -> usize {
    container
        .and_then(|folder| header(lines, folder))
        .map_or(0, |at| lines[at].depth + 1)
}

/// The positions of `container`'s own entries.
pub(super) fn entries(lines: &[Line], container: Option<FolderId>) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.parent == container)
        .map(|(at, _)| at)
        .collect()
}

/// Whether `folder` shows any row inside: not when shut with nothing peeking, or empty.
pub(super) fn shows_inside(lines: &[Line], folder: FolderId) -> bool {
    entries(lines, Some(folder))
        .into_iter()
        .any(|at| !lines[at].hidden)
}

/// The row position entry `slot` of `container` stands for: before its `slot`th entry, or past
/// everything inside it.
pub(super) fn position(lines: &[Line], container: Option<FolderId>, slot: usize) -> usize {
    if let Some(at) = entries(lines, container).get(slot) {
        return *at;
    }
    let Some(start) = container.and_then(|folder| header(lines, folder)) else {
        return lines.len();
    };
    let depth = lines[start].depth;
    lines[start + 1..]
        .iter()
        .position(|line| line.depth <= depth)
        .map_or(lines.len(), |end| start + 1 + end)
}

/// The tabs before row position `at`.
pub(super) fn tabs_before(lines: &[Line], at: usize) -> usize {
    lines[..at.min(lines.len())]
        .iter()
        .filter(|line| matches!(line.kind, LineKind::Tab(_)))
        .count()
}

/// The folders holding the row at `at`, nearest first. A header's own folder comes first when
/// `opens`.
pub(super) fn chain(lines: &[Line], at: usize, opens: bool) -> Vec<FolderId> {
    let mut chain = Vec::new();
    if opens && let LineKind::Header(folder) = lines[at].kind {
        chain.push(folder);
    }
    let mut parent = lines[at].parent;
    while let Some(folder) = parent {
        if chain.contains(&folder) {
            break;
        }
        chain.push(folder);
        parent = header(lines, folder).and_then(|at| lines[at].parent);
    }
    chain
}

/// The entry slot of `container` just past the entry that holds the row at `at`.
pub(super) fn slot_after(lines: &[Line], container: Option<FolderId>, at: usize) -> usize {
    if container.is_some_and(|folder| lines[at].kind == LineKind::Header(folder)) {
        return 0;
    }
    let mut row = at;
    while lines[row].parent != container {
        let Some(up) = lines[row].parent.and_then(|folder| header(lines, folder)) else {
            break;
        };
        row = up;
    }
    entries(lines, container)
        .iter()
        .position(|entry| *entry == row)
        .map_or(0, |slot| slot + 1)
}

/// How many folder levels the dragged folder's rows span, itself included.
pub(super) fn height(lines: &[Line], folder: FolderId) -> usize {
    let Some(start) = header(lines, folder) else {
        return 1;
    };
    let depth = lines[start].depth;
    lines[start..]
        .iter()
        .enumerate()
        .take_while(|(offset, line)| *offset == 0 || line.depth > depth)
        .filter(|(_, line)| matches!(line.kind, LineKind::Header(_)))
        .map(|(_, line)| line.depth - depth + 1)
        .max()
        .unwrap_or(1)
}
