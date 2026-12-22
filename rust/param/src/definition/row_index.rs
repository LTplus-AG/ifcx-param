// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rows of a table as value resolution compares them (`spec/value-resolution.md`, Rows): the
//! cells of its `input` columns, those of materials and slots left out. The same for an inline
//! table and for a catalog package. Rows are found by id and by their values without a scan, and
//! take memory for the cells that are set only, so a wide table of empty cells stays small.

use std::borrow::{Borrow, Cow};
use std::cmp::Ordering;
use std::collections::BTreeMap;

use super::{eval, Input};
use crate::expr::{norm, Type, Val};
use crate::jcs::Value;

#[derive(Debug, Clone, Default)]
pub(super) struct RowIndex {
    /// The columns compared, in name order.
    columns: Vec<Compared>,
    /// The rows in id order.
    rows: Vec<Row>,
    /// The places in `rows`, ordered by the values of the row, then by its id.
    by_values: Vec<u32>,
}

#[derive(Debug, Clone)]
struct Compared {
    input: String,
    /// The value a row leaves out of its `values`: the input's default, or unset without one.
    left_out: Key,
    /// The number of each value a cell holds, unless it is `left_out`: rows compare by these, so a
    /// long string that many rows hold is kept once.
    numbers: BTreeMap<Key, u32>,
}

#[derive(Debug, Clone)]
struct Row {
    id: String,
    /// The cells whose value is not `left_out`, by the place of their column,
    /// each with the number of its value: all that tells rows apart.
    values: Box<[(u32, u32)]>,
    /// The columns whose cell writes the input's default. A `null` cell is unset, of an input
    /// without one.
    defaults: Box<[u32]>,
}

/// The number of the value `left_out`.
const LEFT_OUT: u32 = 0;

/// A place in a list one document holds.
fn place(n: usize) -> u32 {
    u32::try_from(n).expect("a document holds fewer")
}

impl RowIndex {
    /// Adds the column of `input`, whose id is `id`, after those before it in name order, and
    /// gives its place; `None` when its cells are not compared.
    pub(super) fn column(&mut self, id: &str, input: &Input) -> Option<u32> {
        if matches!(input.ty, Type::Material | Type::Slot) {
            return None;
        }
        let default = input.default.as_ref().map(Val::from_lit);
        let left_out = key(default.as_ref().map(eval::json).as_ref()).unwrap_or(Key::Unset);
        self.columns.push(Compared {
            input: id.to_string(),
            left_out,
            numbers: BTreeMap::new(),
        });
        Some(place(self.columns.len() - 1))
    }

    /// The number of `value` in the column at `column`.
    pub(super) fn number(&mut self, column: u32, value: &Val) -> u32 {
        let key = key(Some(&eval::json(value))).expect("an input's value is a scalar");
        let column = &mut self.columns[column as usize];
        if key == column.left_out {
            return LEFT_OUT;
        }
        let next = place(column.numbers.len() + 1);
        *column.numbers.entry(key).or_insert(next)
    }

    /// Adds the row `id`, after those before it in id order, with the places and numbers of the
    /// cells that are set, in column order.
    pub(super) fn row(&mut self, id: &str, cells: Vec<(u32, u32)>) {
        let (defaults, values): (Vec<_>, Vec<_>) =
            cells.into_iter().partition(|(_, n)| *n == LEFT_OUT);
        self.rows.push(Row {
            id: id.to_string(),
            values: values.into(),
            defaults: defaults.into_iter().map(|(column, _)| column).collect(),
        });
    }

    /// Orders the rows by their values, once all are added.
    pub(super) fn finish(&mut self) {
        let rows = &self.rows;
        self.by_values = (0..place(rows.len())).collect();
        // Stable, so rows of the same values stay in id order.
        self.by_values
            .sort_by(|a, b| Ord::cmp(&*rows[*a as usize].values, &*rows[*b as usize].values));
    }

    /// The inputs compared, in name order.
    pub(super) fn inputs(&self) -> impl Iterator<Item = &str> {
        self.columns.iter().map(|c| c.input.as_str())
    }

    /// The places of the rows, in id order, whose values equal those `value` gives by input id: the
    /// resolved value in its stored form, defaults included, and `None` for unset.
    pub(super) fn matching<'v>(&self, value: impl Fn(&str) -> Option<&'v Value>) -> &[u32] {
        let columns = self.columns.iter().enumerate();
        self.equal(columns.map(|(at, c)| (at, key(value(&c.input)))))
    }

    /// As [`RowIndex::matching`], `None` standing for the input's default.
    pub(super) fn matching_set<'v>(&self, value: impl Fn(&str) -> Option<&'v Value>) -> &[u32] {
        let columns = self.columns.iter().enumerate();
        self.equal(columns.filter_map(|(at, c)| Some((at, key(Some(value(&c.input)?))))))
    }

    /// Whether a row holds the values `set` gives by input id and the default of every other
    /// input. It takes time for the columns or for what is set, whichever are fewer: a placed `use`
    /// pays for the columns (`spec/limits.md`, Op weights).
    pub(super) fn holds(&self, set: &BTreeMap<&str, Cow<'_, Key>>) -> bool {
        let found = if self.columns.len() < set.len() {
            let columns = self.columns.iter().enumerate();
            self.equal(columns.filter_map(|(at, c)| Some((at, Some(&**set.get(&*c.input)?)))))
        } else {
            self.equal(set.iter().filter_map(|(id, key)| {
                let at = self.columns.binary_search_by(|c| c.input.as_str().cmp(id));
                Some((at.ok()?, Some(&**key)))
            }))
        };
        !found.is_empty()
    }

    /// The places of the rows, in id order, with these values by the place of their column, in that
    /// order, and `left_out` in the columns it gives none for. `None` is a value no cell equals.
    fn equal<K: Borrow<Key>>(&self, values: impl Iterator<Item = (usize, Option<K>)>) -> &[u32] {
        let mut wanted = Vec::new();
        for (at, key) in values {
            let column = &self.columns[at];
            let Some(key) = key else { return &[] };
            if *key.borrow() != column.left_out {
                let Some(number) = column.numbers.get(key.borrow()) else {
                    return &[];
                };
                wanted.push((place(at), *number));
            }
        }
        let order = |at: u32| Ord::cmp(&*self.rows[at as usize].values, wanted.as_slice());
        let from = (self.by_values).partition_point(|at| order(*at) == Ordering::Less);
        let rest = &self.by_values[from..];
        &rest[..rest.partition_point(|at| order(*at) == Ordering::Equal)]
    }

    /// How many rows it has.
    pub(super) fn count(&self) -> u32 {
        place(self.rows.len())
    }

    /// The id of the row at `row`.
    pub(super) fn id(&self, row: u32) -> &str {
        &self.rows[row as usize].id
    }

    /// The place of the row `id`.
    pub(super) fn find(&self, id: &str) -> Option<u32> {
        let found = self.rows.binary_search_by(|r| r.id.as_str().cmp(id));
        found.ok().map(place)
    }

    /// The inputs, in name order, whose cell in the row at `row` is not the value `value` gives: a
    /// `null` cell matches only `None`.
    pub(super) fn mismatches<'s, 'v: 's>(
        &'s self,
        row: u32,
        value: impl Fn(&str) -> Option<&'v Value> + 's,
    ) -> impl Iterator<Item = &'s str> {
        let row = &self.rows[row as usize];
        let mut values = row.values.iter().copied().peekable();
        let mut defaults = row.defaults.iter().copied().peekable();
        self.columns.iter().enumerate().filter_map(move |(at, c)| {
            let at = place(at);
            let cell = match defaults.next_if_eq(&at) {
                Some(_) => Some(LEFT_OUT),
                None => values.next_if(|(column, _)| *column == at).map(|(_, n)| n),
            };
            let held = value(&c.input);
            let same = match (cell, held) {
                (None, None) => true,
                (Some(number), Some(_)) => key(held).is_some_and(|key| match key == c.left_out {
                    true => number == LEFT_OUT,
                    false => c.numbers.get(&key) == Some(&number),
                }),
                _ => false,
            };
            (!same).then_some(c.input.as_str())
        })
    }

    /// The inputs, in name order, whose value in the row at `row` is not the one `value` gives, `None`
    /// standing for the input's default as in [`RowIndex::matching_set`].
    pub(super) fn differing<'s, 'v: 's>(
        &'s self,
        row: u32,
        value: impl Fn(&str) -> Option<&'v Value> + 's,
    ) -> impl Iterator<Item = &'s str> {
        let mut values = self.rows[row as usize].values.iter().copied().peekable();
        self.columns.iter().enumerate().filter_map(move |(at, c)| {
            let cell = values.next_if(|(column, _)| *column == place(at));
            let held = match value(&c.input) {
                None => Some(LEFT_OUT),
                held => key(held).and_then(|key| match key == c.left_out {
                    true => Some(LEFT_OUT),
                    false => c.numbers.get(&key).copied(),
                }),
            };
            (held != Some(cell.map_or(LEFT_OUT, |(_, n)| n))).then_some(c.input.as_str())
        })
    }

    /// About how many bytes it takes.
    pub(super) fn size(&self) -> usize {
        let rows = self
            .rows
            .iter()
            .map(|r| 96 + r.id.len() + 8 * r.values.len() + 4 * r.defaults.len());
        let columns = self.columns.iter().map(|c| {
            let numbers: usize = c.numbers.keys().map(|k| 80 + k.len()).sum();
            120 + c.input.len() + c.left_out.len() + numbers
        });
        rows.chain(columns).sum()
    }
}

/// A stored value as rows compare it: a number by its bits, `-0` as `0`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Key {
    Unset,
    Boolean(bool),
    Number(u64),
    String(String),
}

impl Key {
    /// The bytes it holds beside itself.
    pub(super) fn len(&self) -> usize {
        match self {
            Self::String(s) => s.len(),
            _ => 0,
        }
    }
}

/// `value` as rows compare it, or `None` when no cell can equal it.
pub(super) fn key(value: Option<&Value>) -> Option<Key> {
    Some(match value {
        None => Key::Unset,
        Some(Value::Bool(b)) => Key::Boolean(*b),
        Some(Value::Number(n)) => Key::Number(norm(*n).to_bits()),
        Some(Value::String(s)) => Key::String(s.clone()),
        Some(Value::Null | Value::Array(_) | Value::Object(_)) => return None,
    })
}
