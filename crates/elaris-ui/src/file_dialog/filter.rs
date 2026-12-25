//! Shared filter-entry classification across desktop file-dialog backends.
//!
//! [`FileDialogOptions::filter`](super::FileDialogOptions::filter) accepts both file extensions
//! (`"png"`, `".png"`, `"*.png"`) and MIME patterns (`"image/*"`, `"image/png"`,
//! `"application/pdf"`). Linux's XDG desktop portal forwards MIME patterns natively as type `1`,
//! and macOS takes them as uniform type identifiers. Windows' extension-only `IFileDialog` skips
//! them instead of formatting bogus `*.image/*` globs.

#![cfg_attr(
    not(all(
        feature = "native-file-dialog",
        any(target_os = "linux", target_os = "windows", target_os = "macos")
    )),
    allow(dead_code)
)]

/// One normalized entry from a [`FileDialogOptions::filters`](super::FileDialogOptions::filters)
/// list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FilterPattern {
    /// Matches any file (`"*"`, `"*.*"`, `"*/*"`).
    Wildcard,
    /// A validated lowercase MIME type or media range without parameters (e.g. `"image/*"`,
    /// `"image/png"`).
    Mime(#[cfg_attr(not(all(feature = "native-file-dialog", any(target_os = "linux", target_os = "macos"))), allow(dead_code))] String),
    /// A file extension stripped of leading wildcards and dots (e.g. `"png"`).
    Extension(String),
}

/// Parses one raw filter entry into a [`FilterPattern`], returning `None` for empty entries,
/// entries containing interior NULs, or malformed slash strings that are not valid MIME patterns.
pub(crate) fn parse_filter_pattern(raw: &str) -> Option<FilterPattern> {
    if raw.contains('\0') {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "*" || trimmed == "*.*" || trimmed == "*/*" {
        return Some(FilterPattern::Wildcard);
    }
    if trimmed.contains('/') {
        return parse_mime_pattern(trimmed).map(FilterPattern::Mime);
    }
    let ext = trimmed.trim_start_matches('*').trim_start_matches('.').trim();
    if ext.is_empty() || ext == "*" {
        Some(FilterPattern::Wildcard)
    } else {
        Some(FilterPattern::Extension(ext.to_owned()))
    }
}

/// Returns a normalized lowercase MIME pattern (`type/subtype` or `type/*`) when `trimmed` is a
/// valid MIME token pair without parameters, whitespace, or a wildcard type (`*/*`).
fn parse_mime_pattern(trimmed: &str) -> Option<String> {
    let (ty, sub) = trimmed.split_once('/')?;
    if ty.is_empty() || sub.is_empty() || ty == "*" || sub.contains('/') {
        return None;
    }
    let is_token = |s: &str| {
        s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'+' | b'-' | b'.' | b'^' | b'_'
                        | b'`' | b'|' | b'~'
                )
        })
    };
    if !is_token(ty) || (sub != "*" && !is_token(sub)) {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// The types macOS's panel may choose for `filters`, which it applies as one list: extensions as
/// they are, and MIME patterns as the uniform type `identifier` gives. Empty allows every file. A
/// wildcard does that, and so does a MIME pattern with no identifier, since listing only the other
/// entries would hide files the caller accepts.
#[cfg_attr(not(all(feature = "native-file-dialog", target_os = "macos")), allow(dead_code))]
pub(crate) fn panel_types(
    filters: &[(String, Vec<String>)],
    identifier: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    filters
        .iter()
        .flat_map(|(_, entries)| entries)
        .filter_map(|raw| parse_filter_pattern(raw))
        .map(|pattern| match pattern {
            FilterPattern::Extension(ext) => Some(ext),
            FilterPattern::Mime(mime) => identifier(&mime),
            FilterPattern::Wildcard => None,
        })
        .collect::<Option<_>>()
        .unwrap_or_default()
}
