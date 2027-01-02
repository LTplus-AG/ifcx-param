// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Python bindings of [`ifcx_param::document`] and [`ifcx_param::layer`] (ADR 0022), the module
//! `ifcx_param._native`. Every value crosses as JSON text, which the package's wrapper parses. No
//! kernel: an instance with a boolean is pending when it bakes.
//!
//! Each call releases the GIL. It ends early at its time limit, past its memory, or when a signal handler
//! of Python raises, as Ctrl-C does ([`Watch`]).

use std::alloc::System;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cap::Cap;
use ifcx_param::conformance;
use ifcx_param::definition::{Catalogs, FileLimits, Handedness, Meshes, Resolve};
use ifcx_param::document::{report, report_within, Document, Flex, Form};
use ifcx_param::jcs::{canonical_string, parse, parse_document, Value};
use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};
use ifcx_param::layer;
use pyo3::exceptions::{PyTimeoutError, PyValueError};
use pyo3::prelude::*;

/// Counts the live bytes of this module, Python's own not among them.
#[global_allocator]
static LIVE: Cap<System> = Cap::new(System, usize::MAX);

/// How often a call lets Python handle its signals.
const SIGNALS: Duration = Duration::from_millis(50);

/// How long a call waits before it looks again whether the document's catalogs are free.
const TURN: Duration = Duration::from_millis(1);

/// The seconds a call may take, `None` for any, and the live bytes it may add.
type Limits = (Option<f64>, usize);

/// Why a call ended early.
enum Stop {
    Memory,
    Time,
    Signal(PyErr),
}

/// The watchdogs of one call, asked at each step of a load or an evaluation (`spec/limits.md`,
/// Watchdogs). What stopped it once stops the rest of the call.
struct Watch {
    deadline: Option<Instant>,
    /// The live bytes past which the call stops. Calls that run at the same time count together.
    memory: usize,
    signals: Cell<Instant>,
    stop: RefCell<Option<Stop>>,
}

impl Watch {
    fn look(&self) -> Option<Stop> {
        if LIVE.allocated() > self.memory {
            return Some(Stop::Memory);
        }
        let now = Instant::now();
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            return Some(Stop::Time);
        }
        if now.duration_since(self.signals.get()) < SIGNALS {
            return None;
        }
        self.signals.set(now);
        let raised = Python::attach(|py| py.check_signals());
        raised.err().map(Stop::Signal)
    }

    fn stopped(&self) -> bool {
        if self.stop.borrow().is_none() {
            *self.stop.borrow_mut() = self.look();
        }
        self.stop.borrow().is_some()
    }
}

/// Runs `work` without the GIL under `limits`. Raises `TimeoutError` when the time ran out, what a signal
/// handler raised, or `ValueError` with the message `work` fails with. Work that ran out of memory gives
/// what it found, which says it is pending.
fn run<T: Send>(
    py: Python<'_>,
    limits: Limits,
    work: impl FnOnce(&Watch) -> Result<T, String> + Send,
) -> PyResult<T> {
    let (seconds, memory) = limits;
    let start = Instant::now();
    let deadline = match seconds.map(Duration::try_from_secs_f64) {
        None => None,
        // A time past what the clock can hold is none.
        Some(Ok(time)) => start.checked_add(time),
        Some(Err(e)) => return Err(PyValueError::new_err(format!("timeout: {e}"))),
    };
    let (result, stop) = py.detach(move || {
        let watch = Watch {
            deadline,
            memory: LIVE.allocated().saturating_add(memory),
            signals: Cell::new(start),
            stop: RefCell::new(None),
        };
        let result = work(&watch);
        (result, watch.stop.into_inner())
    });
    match stop {
        Some(Stop::Signal(raised)) => Err(raised),
        Some(Stop::Time) => {
            let seconds = seconds.unwrap_or_default();
            let message = format!("the call did not finish within {seconds} s and was stopped");
            Err(PyTimeoutError::new_err(message))
        }
        Some(Stop::Memory) | None => result.map_err(PyValueError::new_err),
    }
}

/// Documents and supplied meshes by digest, every mesh given on the pin list.
struct Documents(BTreeMap<String, String>, Meshes);

impl Documents {
    /// Those with these JSON texts. The message of a text that is no JSON, or no mesh.
    fn read(documents: &[String], meshes: &[String]) -> Result<Self, String> {
        let mut found = Self(BTreeMap::new(), Meshes::new());
        for text in documents {
            let (digest, canonical) = canonical(text).map_err(|e| format!("documents: {e}"))?;
            found.0.insert(digest, canonical);
        }
        for text in meshes {
            let (digest, canonical) = canonical(text).map_err(|e| format!("meshes: {e}"))?;
            found.1.pin(digest.clone());
            (found.1.insert(digest, &canonical)).map_err(|code| format!("meshes: {code}"))?;
        }
        Ok(found)
    }
}

/// The digest and the canonical form of a JSON text.
fn canonical(text: &str) -> Result<(String, String), String> {
    let canonical = json(&parse_document(text).map_err(|e| e.to_string())?)?;
    Ok((ifcx_param::hash::digest(canonical.as_bytes()), canonical))
}

/// What one call resolves pins with, and what stops it.
struct Call<'c>(&'c Documents, &'c Watch);

impl Resolve for Call<'_> {
    fn resolve(&self, _: &str, digest: &str) -> Option<String> {
        self.0 .0.get(digest).cloned()
    }

    fn meshes(&self) -> Option<&Meshes> {
        Some(&self.0 .1)
    }

    fn exhausted(&self) -> bool {
        self.1.stopped()
    }
}

/// There is no boolean kernel here, which says nothing about the object: it stays pending.
struct NoKernel;

impl Kernel for NoKernel {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Pending)
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Pending)
    }
}

/// A loaded definition document, the documents given with it, and the catalog packages it has read
/// from them.
#[pyclass(frozen, module = "ifcx_param._native")]
struct ParamDocument {
    document: Document,
    documents: Documents,
    catalogs: Mutex<Catalogs>,
}

impl ParamDocument {
    /// The catalogs, once no other call holds them. `None` when `watch` stops the call first.
    fn catalogs(&self, watch: &Watch) -> Option<MutexGuard<'_, Catalogs>> {
        loop {
            match self.catalogs.try_lock() {
                Ok(held) => return Some(held),
                Err(TryLockError::Poisoned(held)) => return Some(held.into_inner()),
                Err(TryLockError::WouldBlock) if watch.stopped() => return None,
                Err(TryLockError::WouldBlock) => sleep(TURN),
            }
        }
    }

    /// The evaluation with `values`, the JSON text of an object.
    fn evaluate(
        &self,
        watch: &Watch,
        values: &str,
        representations: &[String],
        handedness: &str,
        context: &str,
    ) -> Result<Flex, String> {
        let values = object(values)?;
        let bound = self.document.context(&Value::Object(object(context)?));
        let mut context = bound.map_err(|at| format!("context: {at} binds nothing"))?;
        let side = Handedness::parse(handedness).ok_or("handedness: not normal or mirrored")?;
        // The one in `context` stands unless another than the default is given.
        if side != Handedness::default() {
            context.handedness = side;
        }
        let call = Call(&self.documents, watch);
        Ok(self
            .document
            .flex_in(&values, representations, &context, &call))
    }
}

#[pymethods]
impl ParamDocument {
    /// `source` or `canonical`: the form the document was written in.
    fn form(&self) -> &'static str {
        match self.document.form() {
            Form::Source => "source",
            _ => "canonical",
        }
    }

    /// The canonical form, in the bytes a writer stores.
    fn canonical(&self) -> &str {
        self.document.canonical()
    }

    /// The inputs, derived values, checks and representations.
    fn describe(&self) -> PyResult<String> {
        json(&self.document.describe()).map_err(PyValueError::new_err)
    }

    /// Evaluates with `values`, a JSON object of input ids to values over the defaults. `part` is
    /// `values` or `geometry` for that part only, with each list and map at about `max_bytes` at most.
    #[pyo3(signature = (values, representations, handedness, context, part, max_bytes, limits))]
    #[allow(clippy::too_many_arguments)]
    fn flex(
        &self,
        py: Python<'_>,
        values: &str,
        representations: Vec<String>,
        handedness: &str,
        context: &str,
        part: Option<&str>,
        max_bytes: Option<usize>,
        limits: Limits,
    ) -> PyResult<String> {
        let max = max_bytes.unwrap_or(usize::MAX);
        run(py, limits, |watch| {
            let flex = self.evaluate(watch, values, &representations, handedness, context)?;
            let result = match part {
                None => flex.to_json(),
                Some("values") => flex.values_json(max),
                Some("geometry") => flex.geometry_json(max),
                Some(_) => return Err("part: not values or geometry".into()),
            };
            // Freed first: the text takes memory of its own.
            drop(flex);
            json(&result)
        })
    }

    /// Evaluates as [`Self::flex`] does and bakes ([`layer::bake_json`]).
    fn bake(
        &self,
        py: Python<'_>,
        values: &str,
        representations: Vec<String>,
        handedness: &str,
        context: &str,
        limits: Limits,
    ) -> PyResult<String> {
        run(py, limits, |watch| {
            let flex = self.evaluate(watch, values, &representations, handedness, context)?;
            Ok(layer::bake_json(&flex, &mut NoKernel))
        })
    }

    /// The type node a writer writes from the row `row`, evaluated, or the report without one. `catalog` pins the
    /// package the row is in, by name and digest. `part` is `values` for the values alone.
    #[pyo3(signature = (row, values, catalog, part, max_bytes, limits))]
    #[allow(clippy::too_many_arguments)]
    fn type_node(
        &self,
        py: Python<'_>,
        row: &str,
        values: &str,
        catalog: Option<(String, String)>,
        part: Option<&str>,
        max_bytes: Option<usize>,
        limits: Limits,
    ) -> PyResult<String> {
        run(py, limits, |watch| {
            let values = object(values)?;
            let whole = match part {
                None => true,
                Some("values") => false,
                Some(_) => return Err("part: not values".into()),
            };
            let pin = (catalog.as_ref()).map(|(name, digest)| (name.as_str(), digest.as_str()));
            let call = Call(&self.documents, watch);
            // A call that is stopped while it waits reads into none, and so is pending.
            let (held, none) = (self.catalogs(watch), Catalogs::default());
            let catalogs = held.as_deref().unwrap_or(&none);
            let rows = (self.document).type_nodes(pin, &values, &call, catalogs);
            let node = rows.and_then(|rows| {
                let (attributes, values) = match whole {
                    true => {
                        let node = rows.evaluated(row, &call)?;
                        (Some(node.attributes), node.values)
                    }
                    false => (None, rows.values(row, &call)?),
                };
                let open = unchecked(rows.unchecked(&values));
                Ok((attributes, values, open))
            });
            let result = match node {
                Ok((attributes, values, open)) => {
                    let mut node = BTreeMap::from([
                        ("unchecked".to_string(), Value::Object(open)),
                        ("values".to_string(), Value::Object(values)),
                    ]);
                    node.extend(attributes.map(|a| ("attributes".to_string(), Value::Object(a))));
                    Value::Object(node)
                }
                Err(errors) => report_within(&errors, max_bytes.unwrap_or(usize::MAX)),
            };
            json(&result)
        })
    }

    /// Checks the data package `text` for this definition: `{"catalog"}`, or the report without it.
    #[pyo3(signature = (text, max_bytes, limits))]
    fn check_package(
        &self,
        py: Python<'_>,
        text: &str,
        max_bytes: Option<usize>,
        limits: Limits,
    ) -> PyResult<String> {
        run(py, limits, |watch| {
            let call = Call(&self.documents, watch);
            json(&match self.document.check_package(text, &call) {
                Ok(found) => Value::Object(BTreeMap::from([(
                    "catalog".into(),
                    Value::Bool(found.is_some()),
                )])),
                Err(errors) => errors.report_within(max_bytes.unwrap_or(usize::MAX)),
            })
        })
    }

    /// The source form, or nothing when an expression has no text form.
    fn source(&self, py: Python<'_>, limits: Limits) -> PyResult<Option<String>> {
        run(py, limits, |watch| {
            let source = self.document.to_source(&Call(&self.documents, watch));
            source.map(|v| json(&v)).transpose()
        })
    }

    /// The number of flex cases the definition holds.
    fn case_count(&self) -> usize {
        self.document.case_count()
    }

    /// Flex case `index` run and compared, or nothing past the last.
    #[pyo3(signature = (index, max_bytes, limits))]
    fn run_case(
        &self,
        py: Python<'_>,
        index: usize,
        max_bytes: Option<usize>,
        limits: Limits,
    ) -> PyResult<Option<String>> {
        run(py, limits, |watch| {
            let call = Call(&self.documents, watch);
            let max = max_bytes.unwrap_or(usize::MAX);
            let case = self.document.run_case(index, &call, max);
            case.map(|v| json(&v)).transpose()
        })
    }
}

/// Loads a definition document from JSON text, with definitions, packages and supplied meshes it may
/// pin. Gives the document, or the report of one that does not load.
#[pyfunction]
#[pyo3(signature = (text, documents, meshes, max_bytes, limits))]
fn load(
    py: Python<'_>,
    text: &str,
    documents: Vec<String>,
    meshes: Vec<String>,
    max_bytes: Option<usize>,
    limits: Limits,
) -> PyResult<(Option<ParamDocument>, Option<String>)> {
    run(py, limits, move |watch| {
        let documents = Documents::read(&documents, &meshes)?;
        let loaded = Document::load_with(text, &Call(&documents, watch));
        Ok(match loaded {
            Ok(document) => {
                let catalogs = Mutex::default();
                let loaded = ParamDocument {
                    document,
                    documents,
                    catalogs,
                };
                (Some(loaded), None)
            }
            Err(e) => {
                let report = e.report_within(max_bytes.unwrap_or(usize::MAX));
                (None, Some(json(&report)?))
            }
        })
    })
}

/// Writes an IFCX layer ([`layer::write_json`]): the file, if there is one, and the report.
#[pyfunction]
fn write_layer(
    py: Python<'_>,
    input: &str,
    documents: Vec<String>,
    meshes: Vec<String>,
    limits: Limits,
) -> PyResult<(Option<String>, String)> {
    run(py, limits, move |watch| {
        let documents = Documents::read(&documents, &meshes)?;
        let call = Call(&documents, watch);
        let file = FileLimits::default();
        Ok(layer::write_json(input, &call, file, &mut NoKernel))
    })
}

/// Runs a vector file of the conformance suite ([`conformance::run_json`]).
#[pyfunction]
fn run_vectors(
    py: Python<'_>,
    name: &str,
    source: &str,
    carriers: Vec<String>,
) -> PyResult<String> {
    let carriers: Vec<&str> = carriers.iter().map(String::as_str).collect();
    py.detach(|| conformance::run_json(name, source, &carriers))
        .map_err(PyValueError::new_err)
}

/// The document digest of canonical JSON text in any bytes, or the report of a text that does not
/// parse.
#[pyfunction]
fn digest(py: Python<'_>, text: &str) -> PyResult<(Option<String>, Option<String>)> {
    py.detach(|| match ifcx_param::document::digest(text) {
        Ok(digest) => Ok((Some(digest), None)),
        Err(found) => json(&report(&found)).map(|report| (None, Some(report))),
    })
    .map_err(PyValueError::new_err)
}

/// The JSON form of `TypeNodes::unchecked`.
fn unchecked(tables: BTreeMap<String, Vec<String>>) -> BTreeMap<String, Value> {
    let ids = |ids: Vec<String>| Value::Array(ids.into_iter().map(Value::String).collect());
    tables.into_iter().map(|(t, open)| (t, ids(open))).collect()
}

/// `values`, the JSON text of an object.
fn object(values: &str) -> Result<BTreeMap<String, Value>, String> {
    match parse(values) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err("values: not a JSON object".into()),
        Err(e) => Err(format!("values: {e}")),
    }
}

/// `v` as RFC 8785 text; an error message when it holds a number JSON cannot write.
fn json(v: &Value) -> Result<String, String> {
    canonical_string(v).map_err(|e| e.to_string())
}

/// The bindings of `ifcx-param`, wrapped by the package `ifcx_param`.
#[pymodule]
#[pyo3(name = "_native")]
fn native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("VERSION", ifcx_param::VERSION)?;
    module.add_class::<ParamDocument>()?;
    module.add_function(wrap_pyfunction!(load, module)?)?;
    module.add_function(wrap_pyfunction!(write_layer, module)?)?;
    module.add_function(wrap_pyfunction!(run_vectors, module)?)?;
    module.add_function(wrap_pyfunction!(digest, module)?)
}
