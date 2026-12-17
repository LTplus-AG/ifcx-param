// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Evaluation of a typed expression (`spec/types-numerics.md`, `spec/builtins.md`,
//! `spec/evaluation.md`).
//!
//! [`evaluate`] walks a [`Typed`] tree from [`super::typecheck`] against [`Values`], the values of
//! the names in scope, and gives a [`Val`] or an [`EvalError`] with its registry code. Operands
//! and arguments evaluate left to right, so of two failing operands the left one's error is the
//! result; `&&`, `||` and `if` evaluate only what they need. Typing fixed every type at load, so
//! evaluation reads the types it needs (an integer result, a promotion) from the tree.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::ast::{Lit, Node, NodeKind};
use super::types::{Table, Type, Typed};
use super::units::{norm, Big, MAX_INTEGER};
use super::{nfc, Span};
use crate::math;

/// The string cap of the spec sketch's Resource limits, in code points.
const MAX_STRING: usize = 4096;

/// A value of an expression. Its type is the [`Typed`] node's: a quantity is its SI double and
/// carries no dimension.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Val {
    /// An integer within ±(2^53 − 1).
    Integer(i64),
    /// A quantity's finite SI double; never `-0`.
    Number(f64),
    /// `true` or `false`.
    Boolean(bool),
    /// A string.
    String(String),
    /// An enum member, by its id.
    Enum(String),
    /// A list, one value per element.
    List(Vec<Val>),
}

impl Val {
    pub(crate) fn from_lit(lit: &Lit) -> Val {
        match lit {
            Lit::Integer(n) => Val::Integer(*n),
            Lit::Bool(b) => Val::Boolean(*b),
            Lit::String(s) => Val::String(s.clone()),
            Lit::Enum { member, .. } => Val::Enum(member.clone()),
            Lit::Quantity { value, .. } => Val::Number(*value),
        }
    }

    /// This value with every `-0` in it read as `+0` (open item T3).
    fn normalised(self) -> Val {
        match self {
            Val::Number(x) => Val::Number(norm(x)),
            Val::List(items) => Val::List(items.into_iter().map(Val::normalised).collect()),
            other => other,
        }
    }

    /// This value, when it keeps the invariants of its variant: an integer within the range, a
    /// finite number. A value given through [`Values`] may break them.
    fn checked(&self) -> Result<&Val, EvalError> {
        let ok = match self {
            Val::Integer(n) => n.unsigned_abs() <= MAX_INTEGER as u64,
            Val::Number(x) => x.is_finite(),
            Val::List(items) => {
                return items
                    .iter()
                    .try_for_each(|v| v.checked().map(drop))
                    .map(|()| self)
            }
            _ => true,
        };
        if ok {
            Ok(self)
        } else {
            Err(unsupported(format!("{self:?} is no value of its kind")))
        }
    }

    /// This value as an expression reads it: [`Val::checked`], and each string in it within the
    /// cap of `limitString`.
    fn read(&self) -> Result<Val, EvalError> {
        fn strings_capped(v: &Val) -> Result<(), EvalError> {
            match v {
                Val::String(s) => capped_ref(s),
                Val::List(items) => items.iter().try_for_each(strings_capped),
                _ => Ok(()),
            }
        }
        strings_capped(self.checked()?).map(|()| self.clone())
    }

    /// A number as a double, an integer promoted; promotion is exact within the integer range.
    pub(crate) fn num(&self) -> Result<f64, EvalError> {
        match self {
            Val::Integer(n) => Ok(*n as f64),
            Val::Number(x) => Ok(*x),
            _ => Err(mismatch(self, "a number")),
        }
    }

    fn int(&self) -> Result<i64, EvalError> {
        match self {
            Val::Integer(n) => Ok(*n),
            _ => Err(mismatch(self, "an integer")),
        }
    }

    fn boolean(&self) -> Result<bool, EvalError> {
        match self {
            Val::Boolean(b) => Ok(*b),
            _ => Err(mismatch(self, "a boolean")),
        }
    }

    fn str(&self) -> Result<&str, EvalError> {
        match self {
            Val::String(s) => Ok(s),
            _ => Err(mismatch(self, "a string")),
        }
    }

    /// This value at `ty`: an integer promoted where `ty` is a quantity, element by element in a
    /// list (`spec/types-numerics.md`, Promotion and unification). A value of another kind than
    /// its type, or a list of another length, is a mismatch. A material or slot input's value is
    /// only a presence marker, which `isSet` reads, so any value passes at those types.
    fn at_type(self, ty: &Type) -> Result<Val, EvalError> {
        Ok(match (self, ty) {
            (Val::Integer(n), Type::Quantity(_)) => Val::Number(n as f64),
            (Val::List(items), Type::List(tys)) if items.len() == tys.len() => {
                // A plain loop, as in `evaluate_all`: nested lists recurse through here.
                let mut out = Vec::with_capacity(items.len());
                for (v, t) in items.into_iter().zip(tys.iter()) {
                    match v.at_type(t) {
                        Ok(v) => out.push(v),
                        Err(e) => return Err(e),
                    }
                }
                Val::List(out)
            }
            (v @ Val::List(_), _) | (v, Type::List(_)) => {
                return Err(mismatch(&v, "a list of its type"))
            }
            (v @ Val::Integer(_), Type::Integer)
            | (v @ Val::Number(_), Type::Quantity(_))
            | (v @ Val::Boolean(_), Type::Boolean)
            | (v @ Val::String(_), Type::String)
            | (v @ Val::Enum(_), Type::Enum(_))
            | (v, Type::Material | Type::Slot) => v,
            (v, _) => return Err(mismatch(&v, "a value of its kind")),
        })
    }
}

/// One table row: its cells by column id. A `null` cell is left out.
pub type Row = BTreeMap<String, Val>;

#[derive(Debug, Clone, PartialEq)]
struct TableRows {
    keys: Vec<String>,
    rows: Vec<Row>,
}

impl TableRows {
    fn new(keys: Vec<String>, rows: Vec<Row>) -> Self {
        let rows = rows
            .into_iter()
            .map(|r| r.into_iter().map(|(k, v)| (k, v.normalised())).collect())
            .collect();
        Self { keys, rows }
    }
}

/// The first row whose key tuple an earlier row has, among the rows whose key cells are all
/// set, the values compared as `lookup` reads them, `-0` as `+0` (`spec/builtins.md`, Rows).
/// With no keys every row has the empty tuple, so only one row may.
pub(crate) fn duplicate_key(keys: &[String], rows: &[Row]) -> Option<usize> {
    /// A cell as an ordered key: a number by the bits of its normalised double.
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Key<'a> {
        Integer(i64),
        Number(u64),
        Boolean(bool),
        String(&'a str),
        Enum(&'a str),
        List(Vec<Key<'a>>),
    }
    fn key(v: &Val) -> Key<'_> {
        match v {
            Val::Integer(n) => Key::Integer(*n),
            Val::Number(x) => Key::Number(norm(*x).to_bits()),
            Val::Boolean(b) => Key::Boolean(*b),
            Val::String(s) => Key::String(s),
            Val::Enum(m) => Key::Enum(m),
            Val::List(items) => Key::List(items.iter().map(key).collect()),
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    rows.iter().position(|row| {
        let tuple: Option<Vec<Key<'_>>> = keys.iter().map(|k| row.get(k).map(key)).collect();
        tuple.is_some_and(|t| !seen.insert(t))
    })
}

/// The values of the names in scope at one expression position, as [`super::TypeEnv`] holds
/// their types. `handedness` is `"normal"` unless set. Every `-0` given reads as `+0` (open item
/// T3), so a stored value, a table cell or a binding is normalised on the way in.
#[derive(Debug, Clone, PartialEq)]
pub struct Values {
    /// Each name's value.
    names: BTreeMap<String, Slot>,
    /// Inputs read where `names` has no value: a definition's defaults, shared by every use of
    /// it.
    defaults: Defaults,
    /// Derived values whose own evaluation failed: reading one raises its error.
    failed: BTreeMap<String, EvalError>,
    tables: BTreeMap<String, TableRows>,
    /// What the first read of a derived value charges the `limitLookup` meter.
    owed: BTreeMap<String, Owed>,
}

/// The `lookup` units a derived value's own evaluation charged and the derived values it read.
/// A derived value is evaluated on demand (`spec/evaluation.md`, rule 3), so these are charged
/// at its first read, once, and never if nothing reads it.
#[derive(Debug)]
struct Owed {
    units: u64,
    reads: Vec<String>,
    /// Atomic only so that [`Values`] stays `Sync`; one evaluation reads it at a time.
    paid: AtomicBool,
}

impl Owed {
    fn paid(&self) -> bool {
        self.paid.load(Ordering::Relaxed)
    }
}

impl Clone for Owed {
    fn clone(&self) -> Self {
        Self {
            units: self.units,
            reads: self.reads.clone(),
            paid: AtomicBool::new(self.paid()),
        }
    }
}

impl PartialEq for Owed {
    fn eq(&self, other: &Self) -> bool {
        (self.units, &self.reads, self.paid()) == (other.units, &other.reads, other.paid())
    }
}

/// Input values and tables shared by every evaluation that starts from them, such as a
/// definition's defaults and its lookup tables at each of its use sites.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Defaults {
    inputs: Arc<BTreeMap<String, Slot>>,
    tables: Arc<BTreeMap<String, TableRows>>,
}

impl Defaults {
    /// Each input's resolved value, `None` when it is unset (see [`Values::input`]).
    pub(crate) fn new<'a>(inputs: impl IntoIterator<Item = (&'a str, Option<Val>)>) -> Self {
        let slots = inputs
            .into_iter()
            .map(|(name, v)| (name.to_string(), Slot::Input(v.map(Val::normalised))))
            .collect();
        Self {
            inputs: Arc::new(slots),
            tables: Arc::default(),
        }
    }

    /// With the tables `lookup` reads: each one's name, key columns and rows.
    pub(crate) fn with_tables(
        mut self,
        tables: impl IntoIterator<Item = (String, Vec<String>, Vec<Row>)>,
    ) -> Self {
        self.tables = Arc::new(
            tables
                .into_iter()
                .map(|(name, keys, rows)| (name, TableRows::new(keys, rows)))
                .collect(),
        );
        self
    }
}

/// A name's value in [`Values`].
#[derive(Debug, Clone, PartialEq)]
enum Slot {
    /// An input's resolved value, `None` when it is unset and has no default. Reading a string
    /// applies `limitString` (`spec/limits.md`).
    Input(Option<Val>),
    /// A derived value, `handedness` or a repeat index. Reading it skips `limitString`: a
    /// derived string was capped where it was made, or is a literal the load limits bound.
    Computed(Val),
}

impl Default for Values {
    fn default() -> Self {
        Self::new()
    }
}

impl Values {
    /// Values with `handedness` only, `"normal"`.
    pub fn new() -> Self {
        let names = BTreeMap::from([(
            "handedness".to_string(),
            Slot::Computed(Val::String("normal".into())),
        )]);
        Self {
            names,
            defaults: Defaults::default(),
            failed: BTreeMap::new(),
            tables: BTreeMap::new(),
            owed: BTreeMap::new(),
        }
    }

    /// As [`Values::new`], reading each input it is not given from `defaults`.
    pub(crate) fn over(defaults: &Defaults) -> Self {
        Self {
            defaults: defaults.clone(),
            ..Self::new()
        }
    }

    /// An input's resolved value: its stored value or else its default, in SI, or `None` when it
    /// is unset and has no default (`spec/value-resolution.md`, Unset and optional inputs). A
    /// material or slot input, which no expression reads but `isSet`, takes any value when set.
    pub fn input(&mut self, name: &str, value: Option<Val>) {
        self.names
            .insert(name.to_string(), Slot::Input(value.map(Val::normalised)));
    }

    /// The value of a name that is not an input: a derived value, `handedness`, a repeat index.
    /// Reading it does not apply `limitString`.
    pub fn value(&mut self, name: &str, value: Val) {
        let slot = Slot::Computed(value.normalised());
        // A repeat index is set once per iteration: overwrite rather than allocate its name.
        match self.names.get_mut(name) {
            Some(old) => *old = slot,
            None => {
                self.names.insert(name.to_string(), slot);
            }
        }
    }

    /// A derived value whose evaluation raised `error`. An expression that reads it raises the
    /// same error, path included; one that does not, such as a branch not taken, is unaffected
    /// (`spec/evaluation.md`, rules 1 and 3).
    pub(crate) fn failed(&mut self, name: &str, error: EvalError) {
        self.names.remove(name);
        self.failed.insert(name.to_string(), error);
    }

    /// What the first read of the derived value `name` charges: the `lookup` `units` its own
    /// evaluation charged and the derived values in `reads` it read, as
    /// [`evaluate_recorded`] gave them.
    pub(crate) fn owe(&mut self, name: &str, units: u64, reads: Vec<String>) {
        if units > 0 || !reads.is_empty() {
            let paid = AtomicBool::new(false);
            (self.owed).insert(name.to_string(), Owed { units, reads, paid });
        }
    }

    /// Charges `meter` what reading `name` costs: on its first read a derived value's own
    /// units, and those of each derived value it read that nothing has read yet.
    fn pay(&self, name: &str, meter: &mut LookupMeter) -> Result<(), EvalError> {
        // A worklist, not recursion: a chain of derived values may be long.
        let mut due = vec![name];
        while let Some(name) = due.pop() {
            match self.owed.get(name) {
                Some(owed) if !owed.paid.swap(true, Ordering::Relaxed) => {
                    if owed.units > 0 {
                        meter.charge(owed.units)?;
                    }
                    due.extend(owed.reads.iter().map(String::as_str));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// A table `lookup` reads: the table as typing sees it, whose `keys` give the key columns,
    /// and its rows.
    pub fn table(&mut self, name: &str, table: &Table, rows: Vec<Row>) {
        self.tables
            .insert(name.to_string(), TableRows::new(table.keys.clone(), rows));
    }

    /// A name's value: its own, or for an input it is not given, the shared default.
    fn slot(&self, name: &str) -> Option<&Slot> {
        self.names
            .get(name)
            .or_else(|| self.defaults.inputs.get(name))
    }

    fn read(&self, name: &str) -> Result<Val, EvalError> {
        if let Some(e) = self.failed.get(name) {
            return Err(e.clone());
        }
        match self.slot(name) {
            Some(Slot::Computed(v)) => v.checked().cloned(),
            Some(Slot::Input(Some(v))) => v.read(),
            Some(Slot::Input(None)) => Err(EvalError::new(
                EvalErrorCode::UnsetInput,
                format!("{name} is unset and has no default"),
            )),
            None => Err(unbound(name)),
        }
    }
}

/// An evaluation error: a registry code, the field path of the member whose expression raised
/// it once the caller sets one, and a message.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EvalError {
    /// The condition.
    pub code: EvalErrorCode,
    /// The field path of the member where the failure arose (`spec/evaluation.md`, Field paths).
    /// [`evaluate`] does not know which member it evaluates and leaves it `None`; the caller sets
    /// it with [`EvalError::with_path`].
    pub path: Option<String>,
    /// Where the failure arose in the expression text: the span of the innermost node that has
    /// one ([`Node::span`]). `None` for an expression read from JSON; in a JSON array of expression
    /// strings, relative to one element's string. An error raised by a derived
    /// value an expression reads keeps that value's path and span.
    pub span: Option<Span>,
    /// A human-readable description.
    pub message: String,
}

impl EvalError {
    fn new(code: EvalErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            path: None,
            span: None,
            message: message.into(),
        }
    }

    /// This error, at `span` unless it has a span or a path already: a failure read from a
    /// derived value keeps its own location.
    fn within(self, span: Option<Span>) -> Self {
        if self.path.is_some() {
            return self;
        }
        Self {
            span: self.span.or(span),
            ..self
        }
    }

    /// This error located at the field path `path`.
    pub fn with_path(self, path: impl Into<String>) -> Self {
        Self {
            path: Some(path.into()),
            ..self
        }
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.code.registry_code();
        match (&self.path, self.span) {
            (Some(path), _) => write!(f, "{code} at {path}: {}", self.message),
            (None, Some(span)) => write!(f, "{code} at {span}: {}", self.message),
            (None, None) => write!(f, "{code}: {}", self.message),
        }
    }
}

impl std::error::Error for EvalError {}

/// The condition of an [`EvalError`]. Each maps to one row of the spec's registry
/// (`spec/error-codes.md`): a code of kind evaluation, or `unsupported` for
/// [`EvalErrorCode::Unsupported`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum EvalErrorCode {
    /// A quantity result that is not finite: `nonFinite`.
    NonFinite,
    /// `/`, `div` or `mod` by zero: `divisionByZero`.
    DivisionByZero,
    /// `sqrt` of a negative: `sqrtNegative`.
    SqrtNegative,
    /// An integer result past ±(2^53 − 1): `integerOverflow`.
    IntegerOverflow,
    /// `roundTo` with a step that is not positive: `roundToStep`.
    RoundToStep,
    /// Reading an unset input outside `isSet`: `unsetInput`.
    UnsetInput,
    /// A `lookup` that selects no row: `lookupMiss`.
    LookupMiss,
    /// A string result longer than 4,096 code points: `limitString`.
    LimitString,
    /// `lookup` work past the meter of [`evaluate_metered`]: `limitLookup`.
    LimitLookup,
    /// Registry code `unsupported`: the expression is valid, as far as this evaluator checked
    /// it, and reaches what it does not evaluate yet: a node typing leaves pending, or an outcome
    /// the spec leaves open, as for a `null` cell in a lookup's result column (Annex C item 60).
    /// Also given when the [`Values`] lack a name or a table the expression reads, or hold a
    /// value of another type than the expression was typed against. Not a failure of the
    /// document.
    Unsupported,
}

impl EvalErrorCode {
    /// The registry code.
    pub fn registry_code(self) -> &'static str {
        match self {
            Self::NonFinite => "nonFinite",
            Self::DivisionByZero => "divisionByZero",
            Self::SqrtNegative => "sqrtNegative",
            Self::IntegerOverflow => "integerOverflow",
            Self::RoundToStep => "roundToStep",
            Self::UnsetInput => "unsetInput",
            Self::LookupMiss => "lookupMiss",
            Self::LimitString => "limitString",
            Self::LimitLookup => "limitLookup",
            Self::Unsupported => "unsupported",
        }
    }
}

fn unsupported(message: impl Into<String>) -> EvalError {
    EvalError::new(EvalErrorCode::Unsupported, message)
}

fn unbound(name: &str) -> EvalError {
    unsupported(format!("no value for {name}"))
}

fn mismatch(v: &Val, want: &str) -> EvalError {
    unsupported(format!("{v:?} where {want} is typed"))
}

/// A quantity result: not finite is an error, `-0` reads as `+0`.
fn checked_f64(x: f64) -> Result<f64, EvalError> {
    if x.is_finite() {
        Ok(norm(x))
    } else {
        Err(EvalError::new(
            EvalErrorCode::NonFinite,
            "a result that is not finite",
        ))
    }
}

fn finite(x: f64) -> Result<Val, EvalError> {
    checked_f64(x).map(Val::Number)
}

/// An integer result, computed exactly, then range-checked.
fn checked_int(n: i128) -> Result<i64, EvalError> {
    if n.unsigned_abs() <= MAX_INTEGER as u128 {
        Ok(n as i64)
    } else {
        Err(EvalError::new(
            EvalErrorCode::IntegerOverflow,
            format!("{n} is past the integer range"),
        ))
    }
}

fn integer(n: i128) -> Result<Val, EvalError> {
    checked_int(n).map(Val::Integer)
}

/// Evaluates a typed expression against the values in scope.
///
/// `expr` comes from [`super::typecheck`] against a [`super::TypeEnv`] whose names [`Values`]
/// gives values of the same types. Integer results are exact and range-checked, quantity results
/// are binary64 with no `-0`, and `sin`, `cos`, `tan` and `atan2` are those of [`crate::math`],
/// so results are bit-identical on every target. A mismatch between `values` and the types gives
/// [`EvalErrorCode::Unsupported`], never a panic.
///
/// Limits:
/// - `evaluate` does not meter `limitLookup`; [`evaluate_metered`] does.
/// - Strings are capped at 4,096 code points. `format` checks a lower bound of its
///   result's length before building the digits and the exact length after, so it may build a
///   result of up to two code points over the cap before it rejects it.
/// - The recursion follows the tree. At [`super::MAX_AST_DEPTH`] `evaluate` itself fits in a
///   1 MiB stack in a debug build. Lowering and typing the same expression may need more.
pub fn evaluate(expr: &Typed<'_>, values: &Values) -> Result<Val, EvalError> {
    evaluate_metered(expr, values, &mut LookupMeter::new(u64::MAX))
}

/// [`evaluate`], with every `lookup` charged to `meter` before it scans its table: R × (K + L)
/// units for R rows, K key columns and L the code points of the string keys it passes
/// (`spec/limits.md`, `limitLookup`). A charge past what is left is
/// [`EvalErrorCode::LimitLookup`]. The limit is per instance, so an instance evaluator charges
/// all of an instance's expressions to one meter.
pub fn evaluate_metered(
    expr: &Typed<'_>,
    values: &Values,
    meter: &mut LookupMeter,
) -> Result<Val, EvalError> {
    let reads = None;
    eval(
        expr,
        &mut Cx {
            values,
            meter,
            reads,
        },
    )
}

/// As [`evaluate_metered`], for a derived value evaluated before anything reads it: the derived
/// values it reads are put in `reads`, not charged (see [`Values::owe`]).
pub(crate) fn evaluate_recorded(
    expr: &Typed<'_>,
    values: &Values,
    meter: &mut LookupMeter,
    reads: &mut Vec<String>,
) -> Result<Val, EvalError> {
    let reads = Some(reads);
    eval(
        expr,
        &mut Cx {
            values,
            meter,
            reads,
        },
    )
}

/// The units of `limitLookup` left to charge. Once it refuses a charge the meter is spent, and
/// refuses every later one, even of zero units.
#[derive(Debug, PartialEq, Eq)]
pub struct LookupMeter {
    left: u64,
    spent: bool,
}

impl LookupMeter {
    /// A meter with `units` to charge, the spec's `limitLookup` for an instance.
    pub fn new(units: u64) -> Self {
        Self {
            left: units,
            spent: false,
        }
    }

    /// The units left; 0 once the meter is spent.
    pub fn left(&self) -> u64 {
        self.left
    }

    /// A meter in this one's state, which charges apart from it.
    pub(crate) fn fork(&self) -> Self {
        Self { ..*self }
    }

    fn charge(&mut self, units: u64) -> Result<(), EvalError> {
        match self.left.checked_sub(units).filter(|_| !self.spent) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => {
                let message = format!("a lookup of {units} units, over the {} left", self.left());
                (self.left, self.spent) = (0, true);
                Err(EvalError::new(EvalErrorCode::LimitLookup, message))
            }
        }
    }
}

/// What every level of the recursion reads: one pointer, so frames stay small.
struct Cx<'a> {
    values: &'a Values,
    meter: &'a mut LookupMeter,
    /// Where the derived values an expression reads are recorded, when they are not charged.
    reads: Option<&'a mut Vec<String>>,
}

/// The recursion behind [`evaluate_metered`].
fn eval(expr: &Typed<'_>, cx: &mut Cx<'_>) -> Result<Val, EvalError> {
    let v = match &expr.node.kind {
        NodeKind::Call { op, args } => call(expr, op.name, args, cx),
        NodeKind::List(_) => evaluate_all(expr, cx).map(Val::List),
        _ => leaf(expr, cx),
    };
    // An integer where the node's type is a quantity is promoted: the taken branch of an `if`
    // whose branches unify to `Q({})`, a lookup cell, a value given for a quantity input.
    v.and_then(|v| v.at_type(&expr.ty))
        .map_err(|e| e.within(expr.node.span))
}

/// A node with no typed arguments to evaluate.
#[inline(never)]
fn leaf(expr: &Typed<'_>, cx: &mut Cx<'_>) -> Result<Val, EvalError> {
    let values = cx.values;
    match &expr.node.kind {
        NodeKind::Lit(lit) => Ok(Val::from_lit(lit)),
        NodeKind::Ref(path) if path.len() == 1 => {
            let name = &path[0];
            match cx.reads.as_deref_mut() {
                Some(reads) if values.owed.contains_key(name) && !reads.contains(name) => {
                    reads.push(name.clone());
                }
                Some(_) => {}
                None => values.pay(name, cx.meter)?,
            }
            values.read(name)
        }
        NodeKind::Ref(_) => Err(unsupported("a field path, which typing leaves pending")),
        NodeKind::Get(..) | NodeKind::Lambda(..) => {
            Err(unsupported("get or a lambda, which typing leaves pending"))
        }
        NodeKind::Call { .. } | NodeKind::List(_) => Err(unsupported("a node with arguments")),
    }
}

/// The typed arguments' values, left to right; the first error is the result.
fn evaluate_all(expr: &Typed<'_>, cx: &mut Cx<'_>) -> Result<Vec<Val>, EvalError> {
    // A plain loop: in a debug build `map` and `collect` put several frames per level on the
    // recursion.
    let mut vals = Vec::with_capacity(expr.args.len());
    for a in &expr.args {
        match eval(a, cx) {
            Ok(v) => vals.push(v),
            Err(e) => return Err(e),
        }
    }
    Ok(vals)
}

fn arg<'t, 'n>(expr: &'t Typed<'n>, i: usize) -> Result<&'t Typed<'n>, EvalError> {
    expr.args
        .get(i)
        .ok_or_else(|| unsupported("a node with fewer typed arguments than its op takes"))
}

/// The recursion's own step for a call: it evaluates the arguments an op selects and hands their
/// values on, with [`lazy_call`] for the lazy ops. Everything else is out of line in [`lazy`],
/// [`second`], [`special`], [`lookup`] and [`apply`], so that each level of the recursion costs
/// little stack in a debug build; the depth-limit test in `tests/eval.rs` guards that.
fn call(expr: &Typed<'_>, op: &str, args: &[Node], cx: &mut Cx<'_>) -> Result<Val, EvalError> {
    match op {
        "&&" | "||" | "if" => lazy_call(expr, op, cx),
        "isSet" | "isBound" => special(op, args, cx.values),
        "lookup" => evaluate_all(expr, cx).and_then(|keys| lookup(args, &keys, cx)),
        _ => evaluate_all(expr, cx).and_then(|vals| apply(expr, op, args, &vals)),
    }
}

/// `&&`, `||` and `if`, which evaluate only the arguments they select.
fn lazy_call(expr: &Typed<'_>, op: &str, cx: &mut Cx<'_>) -> Result<Val, EvalError> {
    // `match` rather than `?`, whose temporaries make this frame twice as large in a debug build.
    let first = match arg(expr, 0) {
        Ok(a) => eval(a, cx),
        Err(e) => Err(e),
    };
    match first.and_then(|first| lazy(expr, op, &first)) {
        Ok(Some(next)) => eval(next, cx).and_then(|v| second(op, v)),
        // `false &&` and `true ||`.
        Ok(None) => Ok(Val::Boolean(op == "||")),
        Err(e) => Err(e),
    }
}

/// For `&&`, `||` and `if` with the first argument's value, the argument to evaluate next, or
/// `None` when the first value decides.
#[inline(never)]
fn lazy<'t, 'n>(
    expr: &'t Typed<'n>,
    op: &str,
    first: &Val,
) -> Result<Option<&'t Typed<'n>>, EvalError> {
    let c = first.boolean()?;
    let i = match op {
        "&&" if !c => return Ok(None),
        "||" if c => return Ok(None),
        "if" if !c => 2,
        _ => 1,
    };
    arg(expr, i).map(Some)
}

/// The selected argument's value as the result: of `&&` and `||` it must be a boolean.
#[inline(never)]
fn second(op: &str, v: Val) -> Result<Val, EvalError> {
    if op != "if" {
        v.boolean()?;
    }
    Ok(v)
}

/// The ops whose argument is a name rather than a value.
#[inline(never)]
fn special(op: &str, args: &[Node], values: &Values) -> Result<Val, EvalError> {
    match (op, args) {
        (
            "isSet",
            [Node {
                kind: NodeKind::Ref(path),
                ..
            }],
        ) => match values.slot(&path[0]) {
            Some(v) => Ok(Val::Boolean(!matches!(v, Slot::Input(None)))),
            None => Err(unbound(&path[0])),
        },
        ("isSet", _) => Err(unsupported("isSet of something other than a name")),
        ("isBound", _) => Err(unsupported(
            "isBound (1.1), whose contexts are not evaluated yet",
        )),
        _ => Err(unsupported(format!("{op}, which typing leaves pending"))),
    }
}

/// A strict op on its arguments' values.
#[inline(never)]
fn apply(expr: &Typed<'_>, op: &str, args: &[Node], vals: &[Val]) -> Result<Val, EvalError> {
    let int_result = expr.ty == Type::Integer;
    match (op, vals) {
        ("!", [a]) => Ok(Val::Boolean(!a.boolean()?)),
        ("neg", [Val::Integer(n)]) => Ok(Val::Integer(-n)),
        ("neg", [a]) => finite(-a.num()?),
        ("abs", [Val::Integer(n)]) => Ok(Val::Integer(n.abs())),
        ("abs", [a]) => finite(a.num()?.abs()),
        ("+" | "-" | "*", [a, b]) if int_result => {
            let (a, b) = (i128::from(a.int()?), i128::from(b.int()?));
            integer(match op {
                "+" => a + b,
                "-" => a - b,
                _ => a * b,
            })
        }
        ("+" | "-" | "*", [a, b]) => {
            let (a, b) = (a.num()?, b.num()?);
            finite(match op {
                "+" => a + b,
                "-" => a - b,
                _ => a * b,
            })
        }
        ("/", [a, b]) => {
            let (a, b) = (a.num()?, b.num()?);
            if b == 0.0 {
                return Err(division_by_zero());
            }
            finite(a / b)
        }
        ("<" | "<=" | ">" | ">=", [a, b]) => {
            let ord = match (a, b) {
                (Val::Integer(x), Val::Integer(y)) => x.partial_cmp(y),
                _ => a.num()?.partial_cmp(&b.num()?),
            };
            let ord = ord.ok_or_else(|| unsupported("an unordered comparison"))?;
            Ok(Val::Boolean(match op {
                "<" => ord.is_lt(),
                "<=" => ord.is_le(),
                ">" => ord.is_gt(),
                _ => ord.is_ge(),
            }))
        }
        ("==", [a, b]) => Ok(Val::Boolean(equal(a, b)?)),
        ("!=", [a, b]) => Ok(Val::Boolean(!equal(a, b)?)),
        ("min" | "max", [first, rest @ ..]) if int_result => {
            let mut acc = first.int()?;
            for v in rest {
                let v = v.int()?;
                acc = if op == "min" { acc.min(v) } else { acc.max(v) };
            }
            Ok(Val::Integer(acc))
        }
        ("min" | "max", [first, rest @ ..]) => {
            // Finite and never `-0`, so `f64::min` and `max` pick the least or greatest.
            let mut acc = first.num()?;
            for v in rest {
                let v = v.num()?;
                acc = if op == "min" { acc.min(v) } else { acc.max(v) };
            }
            Ok(Val::Number(acc))
        }
        ("floor" | "ceil" | "round", [Val::Integer(n)]) => Ok(Val::Integer(*n)),
        ("floor" | "ceil" | "round", [a]) => {
            let x = a.num()?;
            let r = norm(match op {
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                _ => x.round_ties_even(),
            });
            if int_result {
                // `r` is integral and finite, and the cast saturates past the range.
                integer(r as i128)
            } else {
                finite(r)
            }
        }
        ("roundTo", [x, step]) => round_to(x, step, int_result),
        ("approx", [a, b, tol]) => approx(expr, a, b, tol),
        ("sqrt", [a]) => {
            let x = a.num()?;
            if x < 0.0 {
                return Err(EvalError::new(
                    EvalErrorCode::SqrtNegative,
                    "sqrt of a negative",
                ));
            }
            finite(x.sqrt())
        }
        ("pow", [a, _]) => {
            let Some(NodeKind::Lit(Lit::Integer(n))) = args.get(1).map(|a| &a.kind) else {
                return Err(unsupported("pow without an integer literal exponent"));
            };
            let x = a.num()?;
            // 1 * x * x ..., each product rounded (spec/types-numerics.md, pow).
            let mut r = 1.0;
            for _ in 0..*n {
                r *= x;
            }
            finite(r)
        }
        ("div" | "mod", [a, b]) => {
            let (a, b) = (a.int()?, b.int()?);
            if b == 0 {
                return Err(division_by_zero());
            }
            let q = a.div_euclid(b) - i64::from(b < 0 && a.rem_euclid(b) != 0);
            Ok(Val::Integer(if op == "div" { q } else { a - b * q }))
        }
        ("sin", [a]) => finite(math::sin(a.num()?)),
        ("cos", [a]) => finite(math::cos(a.num()?)),
        ("tan", [a]) => finite(math::tan(a.num()?)),
        ("atan2", [y, x]) => finite(math::atan2(y.num()?, x.num()?)),
        ("concat", parts) => {
            let mut joined = String::new();
            for p in parts {
                joined.push_str(p.str()?);
            }
            capped(nfc(&joined))
        }
        ("format", [x, _]) => match args.get(1).map(|a| &a.kind) {
            Some(NodeKind::Lit(Lit::String(pattern))) => format(x, pattern),
            _ => Err(unsupported("format without a pattern literal")),
        },
        _ => Err(unsupported(format!("{op}, which typing leaves pending"))),
    }
}

fn division_by_zero() -> EvalError {
    EvalError::new(EvalErrorCode::DivisionByZero, "division by zero")
}

/// `==` on two values of types that unify: numbers compare as their doubles, an integer
/// promoted, which is exact; strings code point by code point; members by id.
fn equal(a: &Val, b: &Val) -> Result<bool, EvalError> {
    Ok(match (a, b) {
        (Val::Integer(x), Val::Integer(y)) => x == y,
        (Val::Integer(_) | Val::Number(_), _) => a.num()? == b.num()?,
        (Val::Boolean(x), Val::Boolean(y)) => x == y,
        (Val::String(x), Val::String(y)) | (Val::Enum(x), Val::Enum(y)) => x == y,
        _ => return Err(mismatch(b, "a value comparable with the left operand")),
    })
}

/// `roundTo(x, step)` (`spec/builtins.md`, Rounding).
fn round_to(x: &Val, step: &Val, int_result: bool) -> Result<Val, EvalError> {
    let not_positive = || {
        EvalError::new(
            EvalErrorCode::RoundToStep,
            "roundTo with a step that is not positive",
        )
    };
    if int_result {
        let (x, s) = (i128::from(x.int()?), i128::from(step.int()?));
        if s <= 0 {
            return Err(not_positive());
        }
        // The exact quotient rounded half to even.
        let (mut q, r) = (x.div_euclid(s), x.rem_euclid(s));
        if 2 * r > s || (2 * r == s && q % 2 != 0) {
            q += 1;
        }
        return integer(q * s);
    }
    let (x, s) = (x.num()?, step.num()?);
    if s <= 0.0 {
        return Err(not_positive());
    }
    // The integral quotient is no integer result and is not range-checked (open item B1).
    finite((x / s).round_ties_even() * s)
}

/// `approx(a, b, tol)`: `abs(a - b) <= tol` at the unified type, with the errors of `-`.
fn approx(expr: &Typed<'_>, a: &Val, b: &Val, tol: &Val) -> Result<Val, EvalError> {
    if expr.args.iter().all(|t| t.ty == Type::Integer) {
        let d = checked_int(i128::from(a.int()?) - i128::from(b.int()?))?;
        return Ok(Val::Boolean(d.abs() <= tol.int()?));
    }
    let d = checked_f64(a.num()? - b.num()?)?;
    Ok(Val::Boolean(d.abs() <= tol.num()?))
}

/// `lookup(table, keys, column, mode)` with the keys' values (`spec/builtins.md`, `lookup`, Rows).
#[inline(never)]
fn lookup(args: &[Node], keys: &[Val], cx: &mut Cx<'_>) -> Result<Val, EvalError> {
    let [table, _, column, mode] = args else {
        return Err(unsupported("lookup with arguments of the wrong forms"));
    };
    let (
        NodeKind::Ref(table),
        NodeKind::Lit(Lit::String(column)),
        NodeKind::Lit(Lit::String(mode)),
    ) = (&table.kind, &column.kind, &mode.kind)
    else {
        return Err(unsupported("lookup with arguments of the wrong forms"));
    };
    let values = cx.values;
    let t = (values.tables.get(&table[0]))
        .or_else(|| values.defaults.tables.get(&table[0]))
        .ok_or_else(|| unbound(&table[0]))?;
    if keys.len() != t.keys.len() {
        return Err(unsupported(format!(
            "{} keys for a table with {} key columns",
            keys.len(),
            t.keys.len()
        )));
    }
    // Charged before the scan: R × (K + L).
    let l: u64 = keys
        .iter()
        .map(|k| match k {
            Val::String(s) => s.chars().count() as u64,
            _ => 0,
        })
        .sum();
    let units = (t.rows.len() as u64).saturating_mul(t.keys.len() as u64 + l);
    cx.meter.charge(units)?;
    // Every key cell is checked first, so a bad one fails the lookup whatever the row order.
    for cell in t
        .rows
        .iter()
        .flat_map(|r| t.keys.iter().filter_map(|k| r.get(k)))
    {
        cell.checked()?;
    }
    // Only the rows whose key cells are all set take part.
    let rows = (t.rows.iter()).filter(|row| t.keys.iter().all(|k| row.contains_key(k)));
    let miss = |why: &str| EvalError::new(EvalErrorCode::LookupMiss, why.to_string());
    let selected = match mode.as_str() {
        "exact" => {
            let mut found = None;
            'rows: for row in rows {
                for (k, key) in t.keys.iter().zip(keys) {
                    if !equal(&row[k], key)? {
                        continue 'rows;
                    }
                }
                found = Some(row);
                break;
            }
            found.ok_or_else(|| miss("no row has these keys"))?
        }
        "nearest" | "range" => {
            let k = keys
                .first()
                .ok_or_else(|| unsupported("a lookup with no key"))?
                .num()?;
            // The selected row and its key cell.
            let mut best: Option<(&Row, f64)> = None;
            for row in rows {
                let c = row[&t.keys[0]].num()?;
                let better = match (mode.as_str(), best) {
                    (_, None) => mode == "nearest" || c <= k,
                    // Distances rounded once in binary64; an infinite one ties with another
                    // infinite one, and a tie selects the smaller key cell (open item B1).
                    ("nearest", Some((_, b))) => {
                        let (dc, db) = ((c - k).abs(), (b - k).abs());
                        dc < db || (dc == db && c < b)
                    }
                    (_, Some((_, b))) => c <= k && c > b,
                };
                if better {
                    best = Some((row, c));
                }
            }
            match best {
                Some((row, _)) => row,
                None if mode == "range" => return Err(miss("no key at or below the value")),
                None => return Err(miss("no row with a set key")),
            }
        }
        _ => return Err(unsupported(format!("lookup mode {mode:?}"))),
    };
    match selected.get(column) {
        Some(v) => v.read(),
        None => Err(unsupported(format!(
            "a null cell in column {column:?}, which Annex C item 60 leaves open"
        ))),
    }
}

fn over_cap(len: usize) -> EvalError {
    EvalError::new(
        EvalErrorCode::LimitString,
        format!("a string of {len} code points, over the cap of {MAX_STRING}"),
    )
}

fn capped_ref(s: &str) -> Result<(), EvalError> {
    // A string has no more code points than bytes.
    if s.len() > MAX_STRING {
        let len = s.chars().count();
        if len > MAX_STRING {
            return Err(over_cap(len));
        }
    }
    Ok(())
}

fn capped(s: String) -> Result<Val, EvalError> {
    capped_ref(&s).map(|()| Val::String(s))
}

/// `format(x, pattern)` (`spec/builtins.md`, `format`): the exact value of `x` times 10^F,
/// rounded half to even, as decimal digits.
fn format(x: &Val, pattern: &str) -> Result<Val, EvalError> {
    let (int_zeros, frac) = match pattern.split_once('.') {
        Some((i, f)) => (i.len(), f.len()),
        None => (pattern.len(), 0),
    };
    // Metered before anything is computed: the result is at least this long.
    let least = int_zeros + frac + usize::from(frac > 0);
    if least > MAX_STRING {
        return Err(over_cap(least));
    }
    // |x| is mantissa × 2^exp exactly.
    let (negative, mut mantissa, mut exp) = match x {
        Val::Integer(n) => (*n < 0, n.unsigned_abs(), 0),
        Val::Number(v) => {
            let bits = v.to_bits();
            let biased = ((bits >> 52) & 0x7ff) as i32;
            let fraction = bits & ((1 << 52) - 1);
            let (m, e) = match biased {
                0 => (fraction, -1074),
                _ => (fraction | 1 << 52, biased - 1075),
            };
            (*v < 0.0, m, e)
        }
        _ => return Err(mismatch(x, "a number")),
    };
    if exp < 0 && mantissa != 0 {
        let shift = mantissa.trailing_zeros().min(exp.unsigned_abs());
        mantissa >>= shift;
        exp += shift as i32;
    }
    // Still before the digits are built: |x| >= 2^k has at least floor(k log10 2) + 1 integer
    // digits, and 30102/100000 is below log10 2. The bound is short of the exact length by at
    // most one digit, and rounding may add one, so the exact check at the end can find a result
    // up to two code points over the cap after building it.
    let k = i64::from(64 - mantissa.leading_zeros() as i32 - 1 + exp);
    if k >= 0 {
        let digits = (k * 30102 / 100000 + 1) as usize;
        let least = digits.max(int_zeros) + frac + usize::from(frac > 0) + usize::from(negative);
        if least > MAX_STRING {
            return Err(over_cap(least));
        }
    }
    // |x| is digits × 10^-scale: m × 2^-k is m × 5^k / 10^k. Multiplied in steps of 5^12 or
    // 2^29, the largest powers below the limb base.
    let mut big = Big::from(mantissa);
    let (factor, step, chunk) = if exp < 0 {
        (5u32, 244_140_625u32, 12)
    } else {
        (2, 536_870_912, 29)
    };
    let mut left = exp.unsigned_abs();
    while left >= chunk {
        big.mul_add(step, 0);
        left -= chunk;
    }
    big.mul_add(factor.pow(left), 0);
    let scale = if exp < 0 {
        exp.unsigned_abs() as usize
    } else {
        0
    };
    let mut digits = big.to_decimal();
    if frac >= scale {
        if digits != "0" {
            digits.push_str(&"0".repeat(frac - scale));
        }
    } else {
        // Drop the last `scale - frac` digits, rounding half to even on the exact decimal.
        let drop = scale - frac;
        if digits.len() < drop + 1 {
            digits = format!("{}{digits}", "0".repeat(drop + 1 - digits.len()));
        }
        let (kept, dropped) = digits.split_at(digits.len() - drop);
        let (first, rest) = (dropped.as_bytes()[0], &dropped.as_bytes()[1..]);
        let odd = kept.as_bytes().last().is_some_and(|d| d % 2 == 1);
        let up = first > b'5' || (first == b'5' && (rest.iter().any(|&d| d != b'0') || odd));
        let mut kept = kept.trim_start_matches('0').to_string();
        if up {
            kept = increment(&kept);
        }
        digits = if kept.is_empty() { "0".into() } else { kept };
    }
    let zero = digits == "0";
    let width = int_zeros + frac;
    if digits.len() < width {
        digits = format!("{}{digits}", "0".repeat(width - digits.len()));
    }
    if frac > 0 {
        digits.insert(digits.len() - frac, '.');
    }
    if negative && !zero {
        digits.insert(0, '-');
    }
    capped(digits)
}

/// Decimal digits plus one; empty is zero.
fn increment(digits: &str) -> String {
    let mut out = digits.as_bytes().to_vec();
    for d in out.iter_mut().rev() {
        if *d == b'9' {
            *d = b'0';
        } else {
            *d += 1;
            return String::from_utf8(out).expect("ASCII digits");
        }
    }
    let mut s = String::from("1");
    s.push_str(std::str::from_utf8(&out).expect("ASCII digits"));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(x: Val, pattern: &str) -> String {
        match format(&x, pattern) {
            Ok(Val::String(s)) => s,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn format_rounds_the_exact_decimal() {
        assert_eq!(fmt(Val::Number(2.675), "0.00"), "2.67");
        assert_eq!(fmt(Val::Number(0.125), "0.00"), "0.12");
        assert_eq!(fmt(Val::Number(9.995), "0.00"), "9.99");
        assert_eq!(fmt(Val::Number(9.5), "0"), "10");
        assert_eq!(fmt(Val::Number(0.5), "0"), "0");
        assert_eq!(fmt(Val::Number(-0.005), "0.00"), "-0.01");
        assert_eq!(fmt(Val::Number(5e-324), "0.0"), "0.0");
        assert_eq!(fmt(Val::Integer(-7), "000"), "-007");
        assert_eq!(fmt(Val::Integer(0), "0.00"), "0.00");
        assert_eq!(fmt(Val::Number(1e21), "0"), "1000000000000000000000");
        assert_eq!(fmt(Val::Number(f64::MAX), "0").len(), 309);
    }

    #[test]
    fn a_failed_derived_value_keeps_its_own_span() {
        use crate::expr::{lower, typecheck, NameKind, Scope, TypeEnv};
        let mut scope = Scope::new();
        scope.declare("d", NameKind::Derived).unwrap();
        let mut env = TypeEnv::new();
        env.value("d", Type::Integer);
        let mut values = Values::new();
        let failure =
            EvalError::new(EvalErrorCode::DivisionByZero, "1 / 0").with_path("#/derived/d/expr");
        values.failed("d", failure);
        let text = crate::jcs::Value::String("= d + 1".into());
        let node = lower(&text, &scope).unwrap();
        let e = evaluate(&typecheck(&node, &env).unwrap().unwrap(), &values).unwrap_err();
        assert_eq!(e.path.as_deref(), Some("#/derived/d/expr"));
        assert_eq!(e.span, None, "no span from the expression that read d");
    }

    #[test]
    fn a_refused_charge_spends_the_meter() {
        let mut meter = LookupMeter::new(5);
        assert!(meter.charge(4).is_ok());
        assert!(meter.charge(2).is_err());
        assert_eq!(meter.left(), 0);
        assert!(
            meter.charge(0).is_err(),
            "even a charge that would have fit"
        );
    }

    #[test]
    fn format_meters_the_pattern_first() {
        let pattern = format!("0.{}", "0".repeat(MAX_STRING));
        let err = format(&Val::Number(f64::MAX), &pattern).unwrap_err();
        assert_eq!(err.code, EvalErrorCode::LimitString);
        // A value whose integer digits alone pass the cap fails before its digits are built.
        let err = format(&Val::Number(1e300), &format!("0.{}", "0".repeat(4000))).unwrap_err();
        assert_eq!(err.code, EvalErrorCode::LimitString);
        assert_eq!(
            fmt(Val::Number(1e300), &format!("0.{}", "0".repeat(3794))).len(),
            4096
        );
    }
}
