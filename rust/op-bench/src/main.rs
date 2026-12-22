// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Counts the wasm instructions each op of a definition executes, as the engine's fuel, and next to
//! them rough native times. `op-bench <guest.wasm> <counts file> <times file>`: the counts are the
//! same on every run and machine that builds the same wasm; the times are not.

use std::fs::File;
use std::io::Write as _;
use std::time::Instant;

use ifcx_param::definition::{FileLimits, FileRun};
use ifcx_param::jcs::{parse, Value};
use op_bench_guest as guest;
use wasmtime::{Config, Engine, Instance, Module, Store, TypedFunc};

/// The sizes of a family, each twice the last. A `revolve` bakes up to 2,048 points, so it gets
/// fewer.
const OPS: [u32; 4] = [20, 40, 80, 160];
const REVOLVES: [u32; 4] = [5, 10, 20, 40];
const NODES: [u32; 4] = [500, 1000, 2000, 4000];
const SITES: [u32; 4] = [50, 100, 200, 400];
const ENTRIES: [u32; 4] = [50, 100, 200, 400];
const LAYERS: [u32; 4] = [2, 4, 8, 16];

/// The most instructions one phase may execute, those of 10,000,000 units: a case past it is reported
/// with the sizes counted until then, and the next one runs.
const FUEL: u64 = 40_000_000_000;

struct Guest {
    store: Store<()>,
    prepare: TypedFunc<(u32, u32), ()>,
    evaluate: TypedFunc<(), ()>,
    bake: TypedFunc<(), ()>,
    points: TypedFunc<(), u32>,
}

#[derive(Clone, Copy)]
struct Count {
    load: u64,
    evaluate: u64,
    bake: u64,
    points: u32,
}

impl Guest {
    /// A new instance for each count, so none depends on what ran before it.
    fn new(engine: &Engine, module: &Module) -> wasmtime::Result<Self> {
        let mut store = Store::new(engine, ());
        store.set_fuel(FUEL)?;
        let instance = Instance::new(&mut store, module, &[])?;
        Ok(Self {
            prepare: instance.get_typed_func(&mut store, "prepare")?,
            evaluate: instance.get_typed_func(&mut store, "evaluate")?,
            bake: instance.get_typed_func(&mut store, "bake")?,
            points: instance.get_typed_func(&mut store, "points")?,
            store,
        })
    }

    /// The instructions `f` executes.
    fn count(
        &mut self,
        f: impl FnOnce(&mut Self) -> wasmtime::Result<()>,
    ) -> wasmtime::Result<u64> {
        self.store.set_fuel(FUEL)?;
        f(self)?;
        Ok(FUEL - self.store.get_fuel()?)
    }
}

fn measure(engine: &Engine, module: &Module, case: u32, n: u32) -> wasmtime::Result<Count> {
    let mut g = Guest::new(engine, module)?;
    let load = g.count(|g| g.prepare.call(&mut g.store, (case, n)))?;
    let evaluate = g.count(|g| g.evaluate.call(&mut g.store, ()))?;
    let bake = g.count(|g| g.bake.call(&mut g.store, ()))?;
    let points = g.points.call(&mut g.store, ())?;
    Ok(Count {
        load,
        evaluate,
        bake,
        points,
    })
}

/// The AST nodes in `v`, as `limitAstNodes` counts them.
fn nodes(v: &Value) -> u64 {
    match v {
        Value::Array(a) => a.iter().map(nodes).sum(),
        Value::Object(m) => {
            // A `lit`'s arguments and the names a `ref` or `get` takes are no nodes.
            let own = u64::from(m.contains_key("op") && m.contains_key("args"));
            own + m.values().map(nodes).sum::<u64>()
        }
        _ => 0,
    }
}

/// The nodes one iteration, or one copy, holds: those of a `repeat`'s body, or of the ops over `n`.
fn nodes_each(case: u32, n: u32) -> f64 {
    fn get<'a>(v: &'a Value, k: &str) -> &'a Value {
        match v {
            Value::Object(m) => &m[k],
            _ => panic!("an object"),
        }
    }
    let loaded = guest::load(case, n);
    let document = parse(loaded.document.canonical()).expect("canonical");
    let Value::Array(entries) = get(&document, "representations") else {
        panic!("entries")
    };
    let Value::Array(ops) = get(&entries[0], "ops") else {
        panic!("ops")
    };
    match ops.as_slice() {
        [Value::Object(op)] if op.contains_key("body") => {
            nodes(&op["body"]) as f64 + op.get("key").map_or(0, nodes) as f64
        }
        ops => ops.iter().map(nodes).sum::<u64>() as f64 / f64::from(n),
    }
}

/// Cost(d) of a case with the weights the crate has, found by the per-file limit that stops it.
fn cost(case: u32, n: u32) -> u64 {
    let l = guest::load(case, n);
    let passes = |cost| {
        let limits = FileLimits {
            cost,
            ..FileLimits::default()
        };
        FileRun::new(limits)
            .flex(&l.document, &l.values, &[], &*l.resolver)
            .is_some()
    };
    let (mut low, mut high) = (0, 1 << 24);
    while low < high {
        let mid = (low + high) / 2;
        if passes(mid) {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    low
}

/// The median of three native runs of evaluation and bake together, in microseconds.
fn native(case: u32, n: u32) -> f64 {
    let mut runs: Vec<f64> = (0..3)
        .map(|_| {
            guest::prepare(case, n);
            let start = Instant::now();
            guest::evaluate();
            guest::bake();
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    runs.sort_by(f64::total_cmp);
    runs[1]
}

fn main() -> wasmtime::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let [_, wasm, counts_file, times_file] = args.as_slice() else {
        panic!("op-bench <guest.wasm> <counts file> <times file>")
    };
    let mut config = Config::new();
    config.consume_fuel(true).max_wasm_stack(4 << 20);
    let engine = Engine::new(&config)?;
    let module = Module::from_file(&engine, wasm)?;
    // Written as they come, so a run that is stopped keeps what it counted.
    let mut counts = File::create(counts_file)?;
    let mut times = File::create(times_file)?;
    let mut last = "";
    let mut uncounted = Vec::new();
    for (index, (name, group)) in guest::cases().enumerate() {
        let index = index as u32;
        if group != last {
            let head = match group {
                "op" => "op, per iteration or copy | nodes | evaluate | bake | total | points | total at the smaller sizes",
                "node" => "expression | nodes added per step | evaluate per node | at the smaller sizes",
                "placed" => "entry of a placed definition | evaluate and bake, per entry and placement | at the smaller sizes",
                "walk" => "walk | sizes | load | evaluate | evaluate, per step of the size",
                _ => "example | cost | evaluate | bake | total | points | instructions per unit of cost",
            };
            writeln!(counts, "\n{head}")?;
            last = group;
        }
        let sizes: &[u32] = match group {
            "op" if name.starts_with("revolve") => &REVOLVES,
            "op" => &OPS,
            "node" if name.contains("format") => &[25, 50, 100, 200],
            "node" => &NODES,
            // 100 placements of 200 such texts pass `limitValueBytes`.
            "placed" if name.contains("1,000 characters, shared") => &[10, 20, 40, 80],
            "placed" => &ENTRIES,
            "walk" if name.contains("layers") => &LAYERS,
            "walk" => &SITES,
            _ => &[1],
        };
        let start = Instant::now();
        eprintln!("{name}");
        let mut all: Vec<Count> = Vec::new();
        let mut stopped = None;
        for &n in sizes {
            match measure(&engine, &module, index, n) {
                Ok(count) => all.push(count),
                Err(e) => {
                    stopped = Some((n, e));
                    break;
                }
            }
        }
        if let Some((n, e)) = stopped {
            let phases = all.iter().map(|c| (c.load, c.evaluate, c.bake));
            writeln!(
                counts,
                "{name} | not counted at {n}: {} | load, evaluate and bake before: {:?}",
                e.root_cause(),
                phases.collect::<Vec<_>>()
            )?;
            uncounted.push(name);
            continue;
        }
        // The slope between two sizes is what one more iteration takes.
        let slope = |i: usize, f: fn(&Count) -> u64| {
            (f(&all[i + 1]) as f64 - f(&all[i]) as f64) / f64::from(sizes[i + 1] - sizes[i])
        };
        let total = |c: &Count| c.evaluate + c.bake;
        let end = sizes.len() - 1;
        let row = match group {
            "op" => format!(
                "{name} | {} | {:.0} | {:.0} | {:.0} | {} | {:.0}, {:.0}",
                nodes_each(index, sizes[0]),
                slope(end - 1, |c| c.evaluate),
                slope(end - 1, |c| c.bake),
                slope(end - 1, total),
                all[0].points / sizes[0],
                slope(0, total),
                slope(1, total),
            ),
            "node" => {
                let doc = |n| {
                    let l = guest::load(index, n);
                    nodes(&parse(l.document.canonical()).expect("canonical")) as f64
                };
                let per = |i: usize| {
                    (all[i + 1].evaluate as f64 - all[i].evaluate as f64)
                        / (doc(sizes[i + 1]) - doc(sizes[i]))
                };
                format!(
                    "{name} | {:.2} | {:.0} | {:.0}, {:.0}",
                    (doc(sizes[1]) - doc(sizes[0])) / f64::from(sizes[1] - sizes[0]),
                    per(2),
                    per(0),
                    per(1)
                )
            }
            "placed" => {
                let per = |i: usize| slope(i, total) / f64::from(guest::PLACES);
                format!("{name} | {:.0} | {:.0}, {:.0}", per(2), per(0), per(1))
            }
            "walk" => format!(
                "{name} | {sizes:?} | {:?} | {:?} | {:.0}",
                all.iter().map(|c| c.load).collect::<Vec<_>>(),
                all.iter().map(|c| c.evaluate).collect::<Vec<_>>(),
                slope(end - 1, |c| c.evaluate)
            ),
            _ => {
                let (c, cost) = (all[0], cost(index, 1));
                format!(
                    "{name} | {cost} | {} | {} | {} | {} | {:.0}",
                    c.evaluate,
                    c.bake,
                    total(&c),
                    c.points,
                    total(&c) as f64 / cost as f64
                )
            }
        };
        writeln!(counts, "{row}")?;
        let (small, large) = (sizes[0], sizes[end]);
        let each = match small == large {
            true => native(index, small),
            false => (native(index, large) - native(index, small)) / f64::from(large - small),
        };
        writeln!(times, "{name} | {each:.3}")?;
        eprintln!("{name}: {:.1} s", start.elapsed().as_secs_f64());
    }
    // The other cases are written by now, so one that is not counted costs no second run for them.
    if !uncounted.is_empty() {
        eprintln!("not counted: {}", uncounted.join("; "));
        std::process::exit(1);
    }
    Ok(())
}
