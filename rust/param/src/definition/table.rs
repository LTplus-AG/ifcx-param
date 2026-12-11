// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Inline lookup tables (`docs/spec-sketch.md`, Tables and data packages; `spec/builtins.md`,
//! `lookup`): a table whose columns all have the role `lookup` loads with its rows, which
//! `lookup` reads. Each column has a value type, each cell is `null` or a literal of its
//! column's type, and the key tuples of the rows whose key cells are all set are unique.

use std::collections::BTreeMap;

use super::{coded, expr_error, invalid, later_type, obj, token, Loader, Member};
use crate::expr::{cell_literal, duplicate_key, Column, Row, Table, Type, Val};
use crate::jcs::Value;

/// `limitTable` (`spec/limits.md`): the rows of one table.
pub(super) const MAX_ROWS: usize = 10_000;
/// `limitTable`: the cells of one table, rows times columns.
pub(super) const MAX_CELLS: usize = 1_000_000;

/// Whether `columns` and `rows` fit `limitTable`; reports a load error at `path` if not.
pub(super) fn within_limit(
    loader: &mut Loader,
    columns: &BTreeMap<String, Value>,
    rows: &BTreeMap<String, Value>,
    path: &str,
) -> bool {
    let cells = rows.len().saturating_mul(columns.len());
    if rows.len() <= MAX_ROWS && cells <= MAX_CELLS {
        return true;
    }
    loader.report(coded(
        "limitTable",
        path,
        format!("{} rows and {cells} cells", rows.len()),
    ));
    false
}

/// Whether every column of `columns` has the role `lookup`.
pub(super) fn is_lookup(columns: &BTreeMap<String, Value>) -> bool {
    !columns.is_empty()
        && (columns.values())
            .all(|c| matches!(c.get_member("role"), Some(Value::String(r)) if r == "lookup"))
}

/// Loads the lookup table at `path`, reporting each load error: the table as typing sees it and
/// its rows, `None` if it has a load error.
pub(super) fn lookup_table(
    loader: &mut Loader,
    keys: Option<&Value>,
    columns: &BTreeMap<String, Value>,
    rows: &BTreeMap<String, Value>,
    path: &str,
) -> Option<(Table, Vec<Row>)> {
    let before = loader.errors.len();
    // An array of ids, as the schema checked, each naming a column (`spec/wire-schemas.md`,
    // What the schemas do not check).
    // Without `keys` no row is unique, as in docs/examples/tools/lower.mjs.
    let keyed = matches!(keys, Some(Value::Array(_)));
    let keys: Vec<String> = match keys {
        Some(Value::Array(ks)) => (ks.iter())
            .filter_map(|k| match k {
                Value::String(k) => Some(k.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    for (i, k) in keys.iter().enumerate() {
        if !columns.contains_key(k) {
            loader.report(invalid(&format!("{path}/keys/{i}"), "names no column"));
        }
    }
    let mut types = BTreeMap::new();
    let mut broken_enum = false;
    for (id, c) in columns {
        let at = format!("{path}/columns/{}/type", token(id));
        let ty_json = c.get_member("type").unwrap_or(&Value::Null);
        match Type::declared(ty_json) {
            // As for an input of a broken enum, its error is already reported.
            Some(Type::Enum(e)) if loader.broken.contains(&e) => broken_enum = true,
            Some(Type::Enum(e)) if !loader.enums.contains_key(&e) => {
                loader.report(invalid(&at, format!("no enum {e:?}")));
            }
            Some(
                ty @ (Type::Quantity(_)
                | Type::Integer
                | Type::Boolean
                | Type::String
                | Type::Enum(_)),
            ) => {
                types.insert(id.clone(), ty);
            }
            None if later_type(ty_json) => {
                let e = loader.beyond("1.2", &at, "a column type");
                loader.report(e);
            }
            _ => loader.report(invalid(&at, "not a value type")),
        }
    }
    let mut cells = Vec::with_capacity(rows.len());
    for (row, r) in rows {
        let at = format!("{path}/rows/{}", token(row));
        let Some(r) = loader.keep(obj(r, &at)) else {
            continue;
        };
        let mut out = Row::new();
        for (column, cell) in r {
            let at = format!("{at}/{}", token(column));
            let Some(ty) = types.get(column) else {
                if !columns.contains_key(column) {
                    loader.report(invalid(&at, "a cell of no column"));
                }
                continue;
            };
            if *cell == Value::Null {
                continue;
            }
            let lit = cell_literal(cell, ty, &loader.scope).map_err(|e| expr_error(&at, e));
            if let Some(lit) = loader.keep(lit) {
                out.insert(column.clone(), Val::from_lit(&lit));
            }
        }
        cells.push(out);
    }
    if broken_enum || loader.errors.len() != before {
        return None;
    }
    // Key tuples are unique among the rows whose key cells are all set.
    if let Some(i) = duplicate_key(&keys, &cells).filter(|_| keyed) {
        let row = rows.keys().nth(i).expect("a row per object member");
        let at = format!("{path}/rows/{}", token(row));
        loader.report(invalid(&at, "a key tuple another row has"));
        return None;
    }
    let columns = types
        .into_iter()
        .map(|(id, ty)| (id, Column::new(true, Some(ty))))
        .collect();
    Some((Table::new(keys, columns), cells))
}
