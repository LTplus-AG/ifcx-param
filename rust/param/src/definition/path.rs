// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Field paths that share their common beginnings. A path repeats every name above its member, so
//! thousands of paths under one long name, each held as its own string, take the product of the
//! two sizes. A [`Paths`] keeps each name once, so the paths it gives take memory in proportion
//! to the names.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::iter::once;
use std::sync::Arc;

/// A field path or a JSON Pointer (`/representations/0/ops/1`). It compares and prints as its
/// text.
#[derive(Clone)]
pub struct FieldPath(Arc<Segment>);

struct Segment {
    parent: Option<FieldPath>,
    /// The text after the parent's and a `/`.
    text: Arc<str>,
}

impl FieldPath {
    /// Its segments, the first one first.
    fn segments(&self) -> Vec<&Arc<Segment>> {
        let mut out = vec![&self.0];
        while let Some(parent) = &out[out.len() - 1].parent {
            out.push(&parent.0);
        }
        out.reverse();
        out
    }

    /// The length of its text in bytes.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        let segments = self.segments();
        segments.iter().map(|s| s.text.len()).sum::<usize>() + segments.len() - 1
    }

    /// Orders two paths by the UTF-16 code units of their text, as the spec orders diagnostics.
    pub(super) fn cmp_utf16(&self, other: &Self) -> Ordering {
        let (a, b) = (self.segments(), other.segments());
        // What both hold is equal.
        let shared = a
            .iter()
            .zip(&b)
            .take_while(|(a, b)| Arc::ptr_eq(a, b))
            .count();
        units(&a[shared..]).cmp(units(&b[shared..]))
    }

    /// The address of each of its beginnings that end at a `/`, the whole path first. Two paths
    /// of one [`Paths`] have an address in common exactly when they share that beginning.
    pub(super) fn addresses(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(self), |p| p.0.parent.as_ref())
            .map(|p| Arc::as_ptr(&p.0) as usize)
    }
}

/// The UTF-16 code units of `segments`, a `/` before each.
fn units<'s>(segments: &'s [&Arc<Segment>]) -> impl Iterator<Item = u16> + 's {
    let of = |s: &'s &Arc<Segment>| once(u16::from(b'/')).chain(s.text.encode_utf16());
    segments.iter().flat_map(of)
}

impl From<&str> for FieldPath {
    fn from(text: &str) -> Self {
        let text = text.into();
        Self(Arc::new(Segment { parent: None, text }))
    }
}

impl From<String> for FieldPath {
    fn from(text: String) -> Self {
        text.as_str().into()
    }
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, s) in self.segments().into_iter().enumerate() {
            if i > 0 {
                f.write_char('/')?;
            }
            f.write_str(&s.text)?;
        }
        Ok(())
    }
}

impl fmt::Debug for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.to_string(), f)
    }
}

impl PartialEq for FieldPath {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.cmp_utf16(other) == Ordering::Equal
    }
}

impl Eq for FieldPath {}

impl PartialEq<str> for FieldPath {
    fn eq(&self, other: &str) -> bool {
        let mut rest = Some(other);
        for (i, s) in self.segments().into_iter().enumerate() {
            rest = match i {
                0 => rest,
                _ => rest.and_then(|r| r.strip_prefix('/')),
            }
            .and_then(|r| r.strip_prefix(&*s.text));
        }
        rest == Some("")
    }
}

impl PartialEq<&str> for FieldPath {
    fn eq(&self, other: &&str) -> bool {
        *self == **other
    }
}

/// Every path given out, as a tree of segments.
#[derive(Default)]
pub(crate) struct Paths {
    roots: BTreeMap<Arc<str>, usize>,
    /// Each path and the index of each path one segment longer.
    nodes: Vec<(FieldPath, BTreeMap<Arc<str>, usize>)>,
}

impl Paths {
    /// The path with the text `path`, sharing what it has in common with the paths before it.
    pub(crate) fn share(&mut self, path: &str) -> FieldPath {
        let mut at: Option<usize> = None;
        for text in path.split('/') {
            let children = match at {
                Some(i) => &self.nodes[i].1,
                None => &self.roots,
            };
            let next = match children.get(text) {
                Some(&i) => i,
                None => {
                    let i = self.nodes.len();
                    let text: Arc<str> = text.into();
                    let segment = Segment {
                        parent: at.map(|p| self.nodes[p].0.clone()),
                        text: Arc::clone(&text),
                    };
                    self.nodes
                        .push((FieldPath(Arc::new(segment)), BTreeMap::new()));
                    match at {
                        Some(p) => self.nodes[p].1.insert(text, i),
                        None => self.roots.insert(text, i),
                    };
                    i
                }
            };
            at = Some(next);
        }
        self.nodes[at.expect("a split gives one part at least")]
            .0
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXTS: [&str; 9] = [
        "",
        "/",
        "/a",
        "/a/b",
        "/a-b",
        "/a/b/c",
        "#/a/b",
        "/\u{ff5e}",
        "/\u{1f600}/x",
    ];

    /// A path is its text, whether shared or not, and orders by its UTF-16 code units.
    #[test]
    fn a_path_compares_as_its_text() {
        let mut paths = Paths::default();
        for a in TEXTS {
            let shared = paths.share(a);
            assert_eq!(shared, a);
            assert_eq!(shared, FieldPath::from(a));
            assert_eq!(shared.len(), a.len());
            for b in TEXTS {
                let want = a.encode_utf16().cmp(b.encode_utf16());
                assert_eq!(shared.cmp_utf16(&paths.share(b)), want, "{a} {b}");
                assert_eq!(shared.cmp_utf16(&b.into()), want, "{a} {b}");
            }
        }
    }

    /// Paths under one name hold that name once, whatever order they come in.
    #[test]
    fn paths_share_the_name_above_them() {
        let mut paths = Paths::default();
        let long = "n".repeat(1000);
        let first = paths.share(&format!("/{long}/a"));
        paths.share("/other/a");
        let second = paths.share(&format!("/{long}/b"));
        let parent = |p: &FieldPath| p.addresses().nth(1);
        assert_eq!(parent(&first), parent(&second));
        assert!(Arc::ptr_eq(&first.0, &paths.share(&first.to_string()).0));
        let held: usize = paths.nodes.iter().map(|(p, _)| p.0.text.len()).sum();
        assert!(held < 1100, "{held} bytes of names");
    }
}
