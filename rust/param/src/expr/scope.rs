// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The names in scope at one expression position (lowering rule 5).

use std::collections::BTreeMap;
use std::sync::Arc;

use super::{is_id, is_identifier, Error, ErrorCode};

/// What a declared name is. It decides whether a field path may follow it (rule 5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NameKind {
    /// An input of any value type other than `layerSet` and `profileSet`.
    Input,
    /// A `layerSet` or `profileSet` input: a field path on it is pending (Annex C item 37) and
    /// lowers.
    SetInput,
    /// A derived value.
    Derived,
    /// A table.
    Table,
    /// A datum (1.1).
    Datum,
    /// A context name (1.1): the one kind a field path is allowed on.
    Context,
    /// `handedness`, always in scope.
    Handedness,
    /// A `repeat` index, in scope in that repeat's `key` and `body`.
    RepeatIndex,
}

impl NameKind {
    /// The kind of an input of that value type name.
    pub fn input(value_type: &str) -> Self {
        match value_type {
            "layerSet" | "profileSet" => Self::SetInput,
            _ => Self::Input,
        }
    }

    /// Whether the name is an input.
    pub fn is_input(self) -> bool {
        matches!(self, Self::Input | Self::SetInput)
    }

    /// Whether a field path may follow the name (rule 5.4).
    pub fn takes_fields(self) -> bool {
        matches!(self, Self::Context | Self::SetInput)
    }
}

/// The names in scope at one expression position: the definition's shared namespace (inputs,
/// derived values, tables, enums, datums, contexts), `handedness`, and any repeat indices
/// around the position. Lambda variables are not here; lowering binds them itself.
///
/// The scopes of a definition's repeats share one copy of the namespace and each hold only their
/// index, so a scope per repeat costs the same however many names the definition declares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scope {
    shared: Arc<Namespace>,
    /// The innermost enclosing repeat's index, linked to the ones around it.
    index: Option<Arc<Index>>,
    /// The release of the document, whose text may not call a later builtin; none for any release.
    pub(super) release: Option<&'static str>,
}

/// The shared namespace: every declared name but the repeat indices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Namespace {
    names: BTreeMap<String, NameKind>,
    enums: BTreeMap<String, Members>,
}

/// The member ids of an enum as declared, and their positions in the order of the ids, for a
/// search: a table may name a member in each of its cells.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Members {
    ids: Vec<String>,
    order: Vec<usize>,
}

/// Whether release `since` comes after `release`; both are `major.minor`.
pub(crate) fn after(since: &str, release: &str) -> bool {
    let parse = |r: &str| {
        let (major, minor) = r.split_once('.').unwrap_or((r, "0"));
        (
            major.parse::<u32>().unwrap_or(0),
            minor.parse::<u32>().unwrap_or(0),
        )
    };
    parse(since) > parse(release)
}

/// A repeat index and the enclosing ones. Dropping, comparing and printing walk the chain in a
/// loop, so a chain as long as a caller makes it never overflows the stack.
struct Index {
    name: String,
    outer: Option<Arc<Index>>,
}

impl Index {
    fn chain(&self) -> impl Iterator<Item = &Index> {
        std::iter::successors(Some(self), |i| i.outer.as_deref())
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        let mut outer = self.outer.take();
        while let Some(i) = outer {
            outer = Arc::into_inner(i).and_then(|mut i| i.outer.take());
        }
    }
}

impl PartialEq for Index {
    fn eq(&self, other: &Self) -> bool {
        self.chain()
            .map(|i| &i.name)
            .eq(other.chain().map(|i| &i.name))
    }
}

impl Eq for Index {}

impl std::fmt::Debug for Index {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.chain().map(|i| &i.name))
            .finish()
    }
}

const HANDEDNESS: &str = "handedness";

impl Scope {
    /// A scope with `handedness` only.
    pub fn new() -> Self {
        Self::default()
    }

    /// Names the release of the document. The arguments of a builtin of a later one are then not
    /// checked, since the call is an error whatever it is given, which the loader reports.
    pub(crate) fn in_release(&mut self, release: &'static str) {
        self.release = Some(release);
    }

    /// Whether the document's release has the builtins of release `since`.
    pub(super) fn has(&self, since: &str) -> bool {
        !self.release.is_some_and(|release| after(since, release))
    }

    /// Declares a name of the shared namespace. A name declared twice, `handedness`, and a name
    /// outside the id grammar `[A-Za-z][A-Za-z0-9_]*` (Annex C item 46) are errors.
    pub fn declare(&mut self, name: &str, kind: NameKind) -> Result<(), Error> {
        self.check_new(name)?;
        Arc::make_mut(&mut self.shared)
            .names
            .insert(name.to_string(), kind);
        Ok(())
    }

    /// Holds `name`, any name text can write that nothing holds yet, as `kind` without the id
    /// check: the conformance runner's stand-in for a name whose declaration failed, so an
    /// expression that reads it still lowers. False when the name cannot be held.
    #[cfg(feature = "conformance")]
    pub(crate) fn stand_in(&mut self, name: &str, kind: NameKind) -> bool {
        let free = match self.check_new(name) {
            Ok(()) => true,
            // The id check comes before the duplicate check: repeat that one.
            Err(e) => {
                e.code == ErrorCode::InvalidId
                    && is_identifier(name)
                    && self.get(name).is_none()
                    && !self.shared.enums.contains_key(name)
            }
        };
        if free {
            Arc::make_mut(&mut self.shared)
                .names
                .insert(name.to_string(), kind);
        }
        free
    }

    /// Declares an enum and its member ids. The enum's name and its member ids follow the id
    /// grammar `[A-Za-z][A-Za-z0-9_]*`, which excludes `true` and `false`.
    pub fn declare_enum<I, S>(&mut self, name: &str, members: I) -> Result<(), Error>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.check_new(name)?;
        let members: Vec<String> = members.into_iter().map(Into::into).collect();
        if let Some(bad) = members.iter().find(|m| !is_id(m)) {
            return Err(Error::new(
                ErrorCode::InvalidId,
                format!("enum member id {bad:?} of {name} is outside the id grammar"),
            ));
        }
        let mut order: Vec<usize> = (0..members.len()).collect();
        order.sort_by(|a, b| members[*a].cmp(&members[*b]));
        let members = Members {
            ids: members,
            order,
        };
        Arc::make_mut(&mut self.shared)
            .enums
            .insert(name.to_string(), members);
        Ok(())
    }

    /// This scope with a repeat index added, for the repeat's `key` and `body`. An index equal to
    /// a name of the shared namespace, `handedness` included, is an error (rule 5.3), and so is
    /// one equal to an enclosing repeat's index (Annex C item 46).
    pub fn with_repeat_index(&self, index: &str) -> Result<Self, Error> {
        let clash = match self.get(index) {
            Some(NameKind::RepeatIndex) => Some("an enclosing repeat's index"),
            Some(_) => Some("a name of the shared namespace"),
            None => self
                .shared
                .enums
                .contains_key(index)
                .then_some("a name of the shared namespace"),
        };
        if let Some(clash) = clash {
            return Err(Error::new(
                ErrorCode::DuplicateName,
                format!("repeat index {index} is {clash}"),
            ));
        }
        if !is_identifier(index) {
            return Err(Error::new(
                ErrorCode::InvalidId,
                format!("repeat index {index:?} is not a name"),
            ));
        }
        Ok(Self {
            shared: Arc::clone(&self.shared),
            index: Some(Arc::new(Index {
                name: index.to_string(),
                outer: self.index.clone(),
            })),
            release: self.release,
        })
    }

    /// What a declared name is; `handedness` is always in scope. Enum names are not values and
    /// are not returned.
    pub fn get(&self, name: &str) -> Option<NameKind> {
        if name == HANDEDNESS {
            return Some(NameKind::Handedness);
        }
        if self
            .index
            .iter()
            .flat_map(|i| i.chain())
            .any(|i| i.name == name)
        {
            return Some(NameKind::RepeatIndex);
        }
        self.shared.names.get(name).copied()
    }

    /// The member ids of a declared enum.
    pub fn enum_members(&self, name: &str) -> Option<&[String]> {
        self.shared.enums.get(name).map(|m| m.ids.as_slice())
    }

    /// Whether `name` is a declared enum and `member` one of its ids.
    pub(crate) fn is_member(&self, name: &str, member: &str) -> bool {
        self.shared.enums.get(name).is_some_and(|m| {
            let at = |i: &usize| m.ids[*i].as_str().cmp(member);
            m.order.binary_search_by(at).is_ok()
        })
    }

    fn check_new(&self, name: &str) -> Result<(), Error> {
        if name == HANDEDNESS || name == "true" || name == "false" {
            return Err(Error::new(
                ErrorCode::ReservedName,
                format!("{name} is reserved"),
            ));
        }
        if !is_id(name) {
            return Err(Error::new(
                ErrorCode::InvalidId,
                format!("{name:?} is outside the id grammar"),
            ));
        }
        if self.get(name).is_some() || self.shared.enums.contains_key(name) {
            return Err(Error::new(
                ErrorCode::DuplicateName,
                format!("{name} is declared twice"),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repeat's scope shares the namespace rather than copying it: thousands of inputs under
    /// thousands of repeats hold the names once.
    #[test]
    fn repeat_scopes_share_the_namespace() {
        let mut scope = Scope::new();
        for i in 0..10_000 {
            scope.declare(&format!("in{i}"), NameKind::Input).unwrap();
        }
        let siblings: Vec<Scope> = (0..10_000)
            .map(|_| scope.with_repeat_index("i").unwrap())
            .collect();
        let nested = siblings[0].with_repeat_index("j").unwrap();
        assert!(siblings
            .iter()
            .all(|s| Arc::ptr_eq(&s.shared, &scope.shared)));
        assert!(Arc::ptr_eq(&nested.shared, &scope.shared));
        assert_eq!(Arc::strong_count(&scope.shared), 10_002);
        assert_eq!(nested.get("i"), Some(NameKind::RepeatIndex));
        assert_eq!(nested.get("in9999"), Some(NameKind::Input));
        assert_eq!(scope.get("i"), None);
    }

    /// A chain of indices far deeper than a document can nest drops, compares and prints in a
    /// loop rather than by recursion.
    #[test]
    fn a_deep_index_chain_never_recurses() {
        // Linked directly: `with_repeat_index` walks the chain for its clash check.
        let deep = |n| {
            let index = (0..n).fold(None, |outer, i| {
                Some(Arc::new(Index {
                    name: format!("i{i}"),
                    outer,
                }))
            });
            Scope {
                shared: Arc::default(),
                index,
                release: None,
            }
        };
        let (a, b) = (deep(200_000), deep(200_000));
        assert_eq!(a, b);
        assert_ne!(a, deep(199_999));
        assert!(format!("{a:?}").contains(r#"["i199999", "i199998", "#));
        assert_eq!(
            a.with_repeat_index("i0").unwrap_err().code,
            ErrorCode::DuplicateName
        );
    }
}
