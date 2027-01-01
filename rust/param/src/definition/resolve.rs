// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Value resolution of an occurrence (`spec/value-resolution.md`): the carrier checks on the
//! composed nodes, then the resolution table, then evaluation with the values it resolves.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::eval::{Failure, Trace};
use super::{
    row_index::RowIndex,
    slot::{Form, SlotValue},
    step4, token,
    type_node::{Given, RowCells, Selected, ROW_FIELDS},
    Catalog, Catalogs, Definition, Host, LoadError, Member, OtherRow, Resolve,
};
use crate::carrier::{
    catalog_pin, pinned, CatalogError, Composed, Composition, NodeError, NodeFailure, CATALOG, REF,
    ROW, TYPE_NAME,
};
use crate::definition::Evaluation;
use crate::expr::Type;
use crate::jcs::Value;

impl Definition {
    /// Resolves the values of the occurrence `composition` composes and evaluates it, under the
    /// bake profile `profile`. This definition must be the one [`Composition::pin`] names:
    /// another pin is [`NodeFailure::OtherDefinition`].
    ///
    /// Value resolution checks the stored values of the type node's composed node and of the
    /// occurrence's own attributes, the type node's row and the catalog fields it gives, and the
    /// type node's values against their value tests; any failure leaves the instance not evaluable,
    /// with every validation error found. Each input then resolves to the occurrence's own key (an
    /// instance-scoped one, or any without a type node), else the type node's key, else its
    /// default. A value an own key holds is tested at step 4, in input id order, and a failure
    /// names that key. Use [`Definition::evaluate_node_with`] when a slot or the type node's
    /// catalog package requires a resolver.
    pub fn evaluate_node(
        &self,
        composition: &Composition<'_>,
        profile: &[String],
    ) -> Result<Evaluation, NodeFailure> {
        self.evaluate_node_with(composition, profile, &|_: &str, _: &str| None)
    }

    /// As [`Definition::evaluate_node`], resolving the candidates of stored and default slots and the
    /// catalog package the type node pins. Each call reads and checks the whole package again: use
    /// [`Definition::evaluate_node_in`] for more than one occurrence, or a [`FileRun`](super::FileRun).
    pub fn evaluate_node_with(
        &self,
        composition: &Composition<'_>,
        profile: &[String],
        resolver: &dyn Resolve,
    ) -> Result<Evaluation, NodeFailure> {
        let context = super::Context::default();
        self.evaluate_node_within(composition, profile, &context, resolver)
    }

    /// As [`Definition::evaluate_node_with`], in the context `context`: that of
    /// [`Definition::context_from`] for an occurrence of a definition that declares a context.
    pub fn evaluate_node_within(
        &self,
        composition: &Composition<'_>,
        profile: &[String],
        context: &super::Context,
        resolver: &dyn Resolve,
    ) -> Result<Evaluation, NodeFailure> {
        let host = Host::new(resolver);
        let trace = &mut Trace::default();
        self.evaluate_node_traced(composition, profile, context, &host, trace)
    }

    /// As [`Definition::evaluate_node_with`], with the catalog packages `catalogs` holds, which
    /// takes those it does not hold yet.
    pub fn evaluate_node_in(
        &self,
        composition: &Composition<'_>,
        profile: &[String],
        resolver: &dyn Resolve,
        catalogs: &Catalogs,
    ) -> Result<Evaluation, NodeFailure> {
        let mut trace = Trace {
            catalogs: Some(catalogs),
            ..Trace::default()
        };
        let host = Host::new(resolver);
        let context = super::Context::default();
        self.evaluate_node_traced(composition, profile, &context, &host, &mut trace)
    }

    /// As [`Definition::evaluate_node`], filling `trace`.
    pub(crate) fn evaluate_node_traced(
        &self,
        composition: &Composition<'_>,
        profile: &[String],
        context: &super::Context,
        host: &Host<'_>,
        trace: &mut Trace<'_>,
    ) -> Result<Evaluation, NodeFailure> {
        let pin = composition.pin().map_err(NodeFailure::NotEvaluable)?;
        if pin != self.pin {
            return Err(NodeFailure::OtherDefinition(pin.to_string()));
        }
        let read = Catalogs::default();
        let catalogs = trace.catalogs.unwrap_or(&read);
        let Resolved {
            values,
            own,
            other_row,
        } = Resolver::new(self, composition, catalogs).resolve(host)?;
        let slot_location = |id: &str| {
            let attr = format!("ifcxparam::slot::{}::{id}", self.key);
            let holder = if composition.occurrence.own.contains_key(attr.as_str()) {
                composition.instance
            } else {
                composition
                    .type_node
                    .as_ref()
                    .and_then(|(_, t)| t.holder.get(attr.as_str()).copied())
                    .unwrap_or(composition.instance)
            };
            (holder.to_string(), attr)
        };
        // A step-4 failure at `#/inputs/<id>` is an own key's: the type node's values passed
        // their tests on the type node.
        self.run(&values, None, profile, context, host, trace)
            .map_err(|f| match f {
                Failure::Evaluation { code, ref path, .. } if own.contains_key(path) => {
                    NodeFailure::Value(Box::new(NodeError {
                        kind: "evaluation",
                        code,
                        path: Some(path.clone()),
                        node: composition.instance.to_string(),
                        attribute: own[path].clone(),
                        pointer: None,
                        inherited: None,
                        row: None,
                    }))
                }
                Failure::SlotMember {
                    code,
                    path,
                    key,
                    pointer,
                } => {
                    let (node, attribute) = slot_location(&key);
                    NodeFailure::Value(Box::new(NodeError {
                        kind: "evaluation",
                        code,
                        path: Some(path),
                        node,
                        attribute,
                        pointer: Some(pointer),
                        inherited: None,
                        row: None,
                    }))
                }
                Failure::Validation(errors) => NodeFailure::NotEvaluable(
                    errors
                        .into_iter()
                        .map(|e| {
                            let (node, attribute) = slot_location(&e.input);
                            NodeError {
                                kind: "validation",
                                code: e.code,
                                path: None,
                                node,
                                attribute,
                                pointer: e.pointer,
                                inherited: None,
                                row: None,
                            }
                        })
                        .collect(),
                ),
                f => NodeFailure::Evaluation(f),
            })
            .map(|mut evaluation| {
                evaluation.other_row = other_row;
                evaluation
            })
    }
}

/// The values an occurrence resolves to.
struct Resolved {
    /// Each input's stored value, an input left out at its default.
    values: BTreeMap<String, Value>,
    /// The key of each value an own key supplies, by its step-4 path `#/inputs/<id>`.
    own: BTreeMap<String, String>,
    other_row: Option<OtherRow>,
}

/// A table whose rows are known: an inline table, or the catalog table with those of a package.
struct Table<'t> {
    name: &'t str,
    must_match: bool,
    /// The digest of the package that holds its rows, empty for an inline table.
    package: &'t str,
    index: &'t RowIndex,
    /// What its rows write on a type node.
    cells: &'t RowCells,
    /// Whether the type node leaves an instance-scoped input the table compares without a value, so
    /// that only its occurrences are checked.
    open: bool,
}

/// The checks of one occurrence against one definition, gathering their validation errors.
struct Resolver<'d, 'c, 'n> {
    def: &'d Definition,
    catalogs: &'d Catalogs,
    instance: &'n str,
    occurrence: &'c Composed<'n>,
    type_node: Option<(&'n str, &'c Composed<'n>)>,
    /// [`Composition::other_name`].
    other_name: bool,
    value_prefix: String,
    slot_prefix: String,
    /// At most one per node and key, the first reported.
    errors: Vec<NodeError>,
    /// The node and key of each of `errors`.
    reported: BTreeSet<(String, String)>,
}

impl<'d, 'c, 'n> Resolver<'d, 'c, 'n> {
    fn new(def: &'d Definition, c: &'c Composition<'n>, catalogs: &'d Catalogs) -> Self {
        Resolver {
            def,
            catalogs,
            instance: c.instance,
            occurrence: &c.occurrence,
            type_node: c.type_node.as_ref().map(|(name, t)| (*name, t)),
            other_name: c.other_name,
            value_prefix: format!("ifcxparam::value::{}::", def.key),
            slot_prefix: format!("ifcxparam::slot::{}::", def.key),
            errors: Vec::new(),
            reported: BTreeSet::new(),
        }
    }

    fn report(&mut self, code: &'static str, node: &str, key: &str) {
        if self.reported.insert((node.to_string(), key.to_string())) {
            self.errors.push(NodeError::validation(code, node, key));
        }
    }

    /// Whether value resolution reads `key`.
    fn resolved(&self, key: &str) -> bool {
        [REF, ROW, CATALOG].contains(&key)
            || key.starts_with(&self.value_prefix)
            || key.starts_with(&self.slot_prefix)
    }

    /// The carrier checks, then the resolution table.
    fn resolve(mut self, host: &Host<'_>) -> Result<Resolved, NodeFailure> {
        let conflicts: Vec<(&str, &str)> = (self.occurrence.conflicts.iter())
            .filter(|(_, k)| self.resolved(k))
            .copied()
            .collect();
        for (node, key) in &conflicts {
            self.report("inheritsConflict", node, key);
        }
        // A key the type edge and another edge of the occurrence both supply: the occurrence
        // reads it from neither, while the type node is still checked on its own composed node.
        let unread: BTreeSet<&str> = conflicts
            .iter()
            .filter(|(n, k)| {
                *n == self.instance && self.type_node.is_some_and(|(_, t)| t.attrs.contains_key(k))
            })
            .map(|(_, k)| *k)
            .collect();
        // Keys a conflict removed from the type node's composed node.
        let removed: BTreeSet<&str> = self
            .type_node
            .map(|(_, t)| t.conflicts.iter().map(|(_, k)| *k).collect())
            .unwrap_or_default();
        let def = self.def;
        let package;
        let mut tables: Vec<Table> = (def.rows.iter())
            .map(|t| Table {
                name: &t.name,
                must_match: t.must_match,
                package: "",
                index: &t.index,
                cells: &t.cells,
                open: false,
            })
            .collect();
        // The table of the row the type node names, and its place there.
        let mut named = None;
        if self.type_node.is_none() && def.catalog.is_some() {
            self.report("catalogMissing", self.instance, CATALOG);
        }
        if let Some((name, t)) = self.type_node {
            self.check_keys(&t.attrs, |k| t.holder[k], false)?;
            package = self.catalog(t, host)?;
            match (&def.catalog, &package) {
                // The row is one of the package, which a type node without a pin leaves open.
                (Some(_), None) => {
                    if !removed.contains(CATALOG) {
                        let holder = t.holder.get(CATALOG).copied().unwrap_or(name);
                        self.report("catalogMissing", holder, CATALOG);
                    }
                }
                (Some(table), Some(package)) => {
                    let products = Table {
                        name: &table.name,
                        must_match: table.must_match,
                        package: package.digest(),
                        index: &package.index,
                        cells: &package.cells,
                        open: false,
                    };
                    let row = self.rows(name, t, &removed, &[&products]);
                    let at = tables.partition_point(|t| t.name < products.name);
                    named = row.map(|(_, row)| (at, row));
                    tables.insert(at, products);
                }
                (None, _) => {
                    named = self.rows(name, t, &removed, &tables.iter().collect::<Vec<_>>());
                }
            }
            for table in &mut tables {
                table.open = table.index.inputs().any(|id| {
                    let key = format!("{}{id}", self.value_prefix);
                    def.inputs[id].instance && !t.attrs.contains_key(key.as_str())
                });
            }
            // The type's own slot values are checked even when an occurrence overrides them.
            let slots: BTreeMap<_, _> = t
                .attrs
                .iter()
                .filter_map(|(key, v)| {
                    let id = key.strip_prefix(&self.slot_prefix)?;
                    self.def.inputs.get(id)?.slot.as_ref()?;
                    Some((id.to_string(), SlotValue::parse(v, Form::Stored)))
                })
                .collect();
            if !slots.is_empty() {
                let (_, errors) =
                    step4::walk(self.def, slots, host).map_err(NodeFailure::Evaluation)?;
                for e in errors {
                    let key = format!("{}{}", self.slot_prefix, e.input);
                    let mut err = NodeError::validation(e.code, t.holder[key.as_str()], &key);
                    err.pointer = e.pointer;
                    self.errors.push(err);
                }
            }
            for id in self.def.inputs.keys() {
                let key = format!("{}{id}", self.value_prefix);
                let code = (t.attrs.get(key.as_str())).and_then(|v| self.def.value_test(id, v));
                if let Some(code) = code {
                    self.report(code, t.holder[key.as_str()], &key);
                }
            }
            let prefix = self.value_prefix.clone();
            let held = |id: &str| t.attrs.get(format!("{prefix}{id}").as_str()).copied();
            self.check_tables(&tables, named, name, &t.own, held);
            let row = named.map(|(at, row)| (&tables[at], row));
            self.check_fields(name, t, &removed, row);
        }
        let occ = self.occurrence;
        let instance = self.instance;
        self.check_keys(&occ.own, |_| instance, self.type_node.is_some())?;
        // A name of another edge that differs from the type node's conflicts with it, and an own one is
        // an override, unless the type node's is the wrong one.
        if !self.errors.iter().any(|e| e.attribute == TYPE_NAME) {
            if self.other_name {
                self.report("inheritsConflict", instance, TYPE_NAME);
            }
            let theirs = self.type_node.and_then(|(_, t)| t.attrs.get(TYPE_NAME));
            if let (Some(theirs), Some(own)) = (theirs, occ.own.get(TYPE_NAME)) {
                if own != theirs {
                    self.report("typeOverride", instance, TYPE_NAME);
                }
            }
        }
        // An own `ref` that differs from the type node's well-formed one is an override (V4).
        if let (Some((_, t)), Some(own)) = (self.type_node, occ.own.get(REF)) {
            if let Some(theirs) = t.attrs.get(REF).filter(|r| pinned(r).is_some()) {
                if own != theirs {
                    self.report("typeOverride", instance, REF);
                }
            }
        }
        // The resolution table: own key, key inherited from the type node, default; without a
        // type node, own keys of every scope (V3).
        let mut values = BTreeMap::new();
        let mut own = BTreeMap::new();
        for (id, input) in &self.def.inputs {
            let prefix = match input.slot {
                Some(_) => &self.slot_prefix,
                None => &self.value_prefix,
            };
            let key = format!("{prefix}{id}");
            let k = key.as_str();
            let from_type = self.type_node.and_then(|(_, t)| t.attrs.get(k));
            if let Some(v) = occ
                .own
                .get(k)
                .filter(|_| input.instance || self.type_node.is_none())
            {
                values.insert(id.clone(), (*v).clone());
                own.insert(format!("#/inputs/{}", token(id)), key);
            } else if unread.contains(k) {
                // Read from neither edge.
            } else if let Some(v) = from_type {
                values.insert(id.clone(), (*v).clone());
            } else if removed.contains(k) {
                // Read from neither edge below the type node.
            } else if input.ty == Type::Material {
                // On the type node for a type-scoped input, else on the occurrence.
                let node = match self.type_node {
                    Some((name, _)) if !input.instance => name,
                    _ => instance,
                };
                self.report("missingMaterial", node, &key);
            }
        }
        let held = |id: &str| values.get(id);
        self.check_tables(&tables, named, instance, &occ.own, held);
        if !self.errors.is_empty() {
            return Err(NodeFailure::NotEvaluable(self.errors));
        }
        let other_row = named.and_then(|(table, row)| {
            let Table { name, index, .. } = tables[table];
            let rows = index.matching_set(held);
            let first = rows.first().filter(|_| rows.binary_search(&row).is_err())?;
            Some(OtherRow {
                table: name.to_string(),
                row: index.id(*first).to_string(),
            })
        });
        Ok(Resolved {
            values,
            own,
            other_row,
        })
    }

    /// Checks the values `node`, the type node or the occurrence, resolves to against each table
    /// (`spec/value-resolution.md`, Tables that check themselves): `held` gives the stored value of an
    /// input, `None` for its default, and `own` the keys the node holds itself. An occurrence is
    /// checked when one of those is a value the table compares, or when no type node was. Values of
    /// another row than `named`, the table and the row the type node names, are its `rowMismatch`.
    fn check_tables<'v>(
        &mut self,
        tables: &[Table],
        named: Option<(usize, u32)>,
        node: &str,
        own: &BTreeMap<&str, &Value>,
        held: impl Fn(&str) -> Option<&'v Value>,
    ) {
        let row_codes = ["rowUnknown", "rowAmbiguous", "rowMismatch"];
        if self.errors.iter().any(|e| row_codes.contains(&e.code)) {
            return;
        }
        let on_type = node != self.instance;
        let wrong: BTreeSet<String> = (self.errors.iter())
            .filter(|e| e.code != "rowNoMatch")
            .map(|e| e.attribute.clone())
            .collect();
        // The key of the first value a table compares that `node` holds, and the rows with the values, for
        // each table that checks them.
        let mut checked = Vec::new();
        for (at, table) in tables.iter().enumerate() {
            let keyed = |id: &str| format!("{}{id}", self.value_prefix);
            let first = (table.index.inputs())
                .map(keyed)
                .find(|key| own.contains_key(key.as_str()));
            let checks = match on_type {
                true => !table.open,
                false => first.is_some() || table.open || self.type_node.is_none(),
            };
            if table.index.inputs().next().is_none() || !checks {
                continue;
            }
            // An own value that fails its value test is the evaluation error of step 4.
            let fails = |id: &str| held(id).is_some_and(|v| self.def.value_test(id, v).is_some());
            if (table.index.inputs()).any(|id| wrong.contains(&keyed(id)) || fails(id)) {
                continue;
            }
            checked.push((at, first, table.index.matching_set(&held)));
        }
        // The table of the named row comes first: after its `rowMismatch` no other says anything.
        if let Some((at, row)) = named {
            let rows = checked.iter().find(|(table, ..)| *table == at);
            let rows = rows.map_or(&[][..], |(_, _, rows)| *rows);
            if let Some(first) = rows.first().filter(|_| rows.binary_search(&row).is_err()) {
                let index = &tables[at].index;
                let differing: Vec<&str> = index.differing(row, &held).collect();
                if self.other_row(node, own, &differing, index.id(*first)) {
                    return;
                }
            }
        }
        for (at, first, rows) in checked {
            let table = &tables[at];
            if rows.is_empty() {
                let mut e =
                    NodeError::validation("rowNoMatch", node, first.as_deref().unwrap_or(REF));
                e.path = Some(format!("#/tables/{}", token(table.name)));
                // Whatever the node does not hold itself comes through its type node, if any.
                e.inherited = self.type_node.and_then(|(_, t)| {
                    (table.index.inputs())
                        .map(|id| format!("{}{id}", self.value_prefix))
                        .filter(|key| !own.contains_key(key.as_str()))
                        .find_map(|key| Some((t.holder.get(key.as_str())?.to_string(), key)))
                });
                self.errors.push(e);
            }
        }
    }

    /// Reports `rowMismatch` on the value of each input of `differing`, on `node` for a key it holds itself,
    /// one of `own`, and else where the type node has it, and says whether there is one. `fits` is a row that
    /// has the values. An input that the type node leaves open is an occurrence's to set, so it is no error.
    fn other_row(
        &mut self,
        node: &str,
        own: &BTreeMap<&str, &Value>,
        differing: &[&str],
        fits: &str,
    ) -> bool {
        let Some((type_name, t)) = self.type_node else {
            return false;
        };
        let mut found = false;
        for id in differing {
            let key = format!("{}{id}", self.value_prefix);
            let holder = t.holder.get(key.as_str()).copied();
            if self.def.inputs[*id].instance && holder.is_none() {
                continue;
            }
            let at = match own.contains_key(key.as_str()) {
                true => node,
                false => holder.unwrap_or(type_name),
            };
            self.mismatch(at, &key, Some(fits));
            found = true;
        }
        found
    }

    /// Reports `rowMismatch` as [`Resolver::report`] does, `fits` a row that has the values.
    fn mismatch(&mut self, node: &str, key: &str, fits: Option<&str>) {
        if self.reported.insert((node.to_string(), key.to_string())) {
            let mut e = NodeError::validation("rowMismatch", node, key);
            e.row = fits.map(str::to_string);
            self.errors.push(e);
        }
    }

    /// Compares what the type node holds of its row beside the values, its name, the properties and the
    /// members of `ifcxparam::catalog`, with `row`, the row it names, `None` when it names none
    /// (`spec/value-resolution.md`, Catalog fields of a row).
    fn check_fields(
        &mut self,
        type_name: &str,
        t: &Composed<'n>,
        removed: &BTreeSet<&str>,
        row: Option<(&Table<'_>, u32)>,
    ) {
        let unread = [ROW, CATALOG].iter().any(|key| removed.contains(key));
        let wrong =
            |e: &NodeError| e.code == "rowMismatch" || [ROW, CATALOG].contains(&&*e.attribute);
        if unread || self.errors.iter().any(wrong) {
            return;
        }
        let stored = t.attrs.get(CATALOG).copied();
        let member = |name: &str| stored.and_then(|v| v.get_member(name));
        let given: Arc<Given> = match row {
            Some((table, row)) => {
                (self.catalogs).given(self.def, table.package, table.name, table.cells, row)
            }
            None => Arc::default(),
        };
        if let Some((table, row)) = row {
            let id = table.index.id(row);
            let mut compare = |key: &str, same: bool| {
                if !same {
                    let holder = t.holder.get(key).copied().unwrap_or(type_name);
                    self.report("catalogField", holder, key);
                }
            };
            let name = t.attrs.get(TYPE_NAME).copied();
            let same = matches!(name, Some(Value::String(name)) if name == id);
            compare(TYPE_NAME, same);
            // One of the two names is wrong, so nothing says that this is the row to compare with.
            if name.is_some() && !same {
                return;
            }
            for key in table.cells.properties() {
                let held = t.attrs.get(key).copied();
                compare(key, held == given.properties.get(key));
            }
        }
        let mut differ: Vec<&str> = (ROW_FIELDS.into_iter())
            .filter(|field| member(field) != given.product.get(field))
            .collect();
        let prefix = self.value_prefix.clone();
        let key = |input: &str| format!("{prefix}{input}");
        let selected = match row {
            None => Some(Selected::default()),
            // The values that select them are those of a product first.
            Some((table, _)) => {
                let cells = table.cells;
                let wrong: BTreeSet<&str> =
                    self.errors.iter().map(|e| e.attribute.as_str()).collect();
                let known = self.errors.iter().all(|e| e.code != "rowNoMatch")
                    && (cells.selecting()).all(|input| !wrong.contains(key(input).as_str()));
                let held = |input: &str| t.attrs.get(key(input).as_str()).copied();
                known.then(|| cells.selected(self.def, held, &given.accessories))
            }
        };
        if let Some(Selected {
            accessories,
            missing,
        }) = selected
        {
            for input in missing.keys() {
                let key = key(input);
                let holder = t.holder.get(key.as_str()).copied();
                self.report("accessoryNotOffered", holder.unwrap_or(type_name), &key);
            }
            let same = same_accessories(member("accessories"), &accessories);
            if missing.is_empty() && !same {
                differ.push("accessories");
            }
        }
        let holder = t.holder.get(CATALOG).copied().unwrap_or(type_name);
        for field in differ {
            let mut e = NodeError::validation("catalogField", holder, CATALOG);
            e.pointer = Some(format!("/{field}"));
            self.errors.push(e);
        }
    }

    /// The stored-value checks of `keys`, each reported on the node `holder` names; an own key of a
    /// type-scoped input, of a row or of a catalog is `typeOverride` when `overrides`. A list
    /// input's key is unsupported.
    fn check_keys(
        &mut self,
        keys: &BTreeMap<&'n str, &'n Value>,
        holder: impl Fn(&str) -> &'n str,
        overrides: bool,
    ) -> Result<(), NodeFailure> {
        for (&k, &v) in keys {
            let node = holder(k);
            let malformed = match k {
                ROW => !matches!(v, Value::String(_)),
                CATALOG => catalog_pin(v).is_err(),
                REF => pinned(v).is_none(),
                _ => false,
            };
            if malformed {
                self.report("valueType", node, k);
                continue;
            }
            // Which product it is comes from the type node.
            if overrides && [ROW, CATALOG].contains(&k) {
                self.report("typeOverride", node, k);
                continue;
            }
            let (slot, id) = match (
                k.strip_prefix(&self.value_prefix),
                k.strip_prefix(&self.slot_prefix),
            ) {
                (Some(id), _) => (false, id),
                (_, Some(id)) => (true, id),
                _ => continue,
            };
            let code = match self.def.inputs.get(id) {
                Some(input) if (input.ty == Type::Slot) == slot => match v {
                    _ if slot => match v {
                        Value::Null => Some("nullValue"),
                        _ if SlotValue::parse(v, Form::Stored).is_none() => Some("valueType"),
                        _ if overrides && !input.instance => Some("typeOverride"),
                        _ => None,
                    },
                    _ if matches!(input.ty, Type::List(_)) && *v != Value::Null => {
                        return Err(unsupported(
                            format!("#/inputs/{}", token(id)),
                            "the stored value of a list input",
                        ));
                    }
                    v => (self.def.stored_value(input, v).err())
                        .or_else(|| (overrides && !input.instance).then_some("typeOverride")),
                },
                _ => Some("undeclaredKey"),
            };
            if let Some(code) = code {
                self.report(code, node, k);
            }
        }
        Ok(())
    }

    /// The catalog package the type node pins, if it pins one, or why it does not load.
    fn catalog(
        &self,
        t: &Composed<'n>,
        host: &Host<'_>,
    ) -> Result<Option<Arc<Catalog>>, NodeFailure> {
        let pin = t.attrs.get(CATALOG).map(|v| catalog_pin(v));
        let Some(Ok(Some((package, digest)))) = pin else {
            return Ok(None);
        };
        let found = self.catalogs.get(self.def, package, digest, host);
        found.map(Some).map_err(|errors| match &errors[0] {
            LoadError::Pending { .. } => {
                NodeFailure::Evaluation(Failure::Pending { path: "#".into() })
            }
            LoadError::Unsupported { path, what } if errors.total() == 0 => {
                unsupported(format!("#{path}"), what)
            }
            _ => NodeFailure::Catalog(CatalogError {
                node: t.holder[CATALOG].to_string(),
                errors,
            }),
        })
    }

    /// The type node's row (`spec/value-resolution.md`, Rows, V1): found in exactly one of `tables`,
    /// and under `mustMatchRow` each `input` column's cell matching the composed value key. Gives the
    /// table's place in `tables` and the row's in it, when it is.
    fn rows(
        &mut self,
        type_name: &str,
        t: &Composed<'n>,
        removed: &BTreeSet<&str>,
        tables: &[&Table],
    ) -> Option<(usize, u32)> {
        let Some(Value::String(row)) = t.attrs.get(ROW) else {
            return None;
        };
        let mut found = (tables.iter().enumerate())
            .filter_map(|(at, table)| Some((at, table.index.find(row)?)));
        let code = match (found.next(), found.next()) {
            (Some((at, place)), None) => {
                let table = tables[at];
                if table.must_match {
                    let prefix = &self.value_prefix;
                    let held = |id: &str| t.attrs.get(format!("{prefix}{id}").as_str()).copied();
                    let fits = table.index.matching_set(held);
                    let fits = fits.first().map(|row| table.index.id(*row));
                    let keys: Vec<String> = (table.index.mismatches(place, held))
                        .map(|id| format!("{prefix}{id}"))
                        .collect();
                    for key in keys {
                        let holder = t.holder.get(key.as_str()).copied();
                        // A key a conflict removed is not compared.
                        if holder.is_some() || !removed.contains(key.as_str()) {
                            self.mismatch(holder.unwrap_or(type_name), &key, fits);
                        }
                    }
                }
                return Some((at, place));
            }
            (None, _) => "rowUnknown",
            (Some(_), Some(_)) => "rowAmbiguous",
        };
        self.report(code, t.holder[ROW], ROW);
        None
    }
}

/// Whether `held`, the `accessories` of a type node, holds those of `wanted` and no other.
fn same_accessories(
    held: Option<&Value>,
    wanted: &BTreeMap<&str, &BTreeMap<String, Value>>,
) -> bool {
    match held {
        None => wanted.is_empty(),
        Some(Value::Object(held)) => {
            let same = |id: &str, own: &BTreeMap<String, Value>| match held.get(id) {
                Some(Value::Object(held)) => held == own,
                _ => false,
            };
            !held.is_empty()
                && held.len() == wanted.len()
                && wanted.iter().all(|(id, own)| same(id, own))
        }
        Some(_) => false,
    }
}

fn unsupported(path: String, what: &str) -> NodeFailure {
    NodeFailure::Evaluation(Failure::Unsupported {
        path,
        what: what.into(),
        at: None,
        source: None,
    })
}
