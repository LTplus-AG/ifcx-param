// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ordinary upright walls with rectangular openings, cut with the real kernel in one call and in rounds (README.md).

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};
use ifcx_param_cut_check::solid::Solid;
use ifcx_param_cut_check::{compare, in_rounds, mesh, turn, IfcLite, Random};

/// Left, right, foot, head.
type Rect = [f64; 4];

/// What a way to cut gave: nothing wrong, a refusal, or a result that is not the one defined.
fn outcome(
    left: Result<Mesh, KernelFailure>,
    host: &Solid,
    voids: &[Solid],
    random: &mut Random,
) -> &'static str {
    match left {
        Err(KernelFailure::Rejected(why)) if why.contains("not closed") => "not closed",
        Err(KernelFailure::Rejected(why)) if why.contains("volume") => "volume",
        Err(KernelFailure::Rejected(why)) if why.contains("split") => "not split",
        Err(_) => "refused otherwise",
        Ok(mesh) => match compare(&mesh, std::slice::from_ref(host), voids, random) {
            Ok(_) => "right",
            Err(why) => {
                println!("WRONG {why}: {host:?} {voids:?}");
                "wrong"
            }
        },
    }
}

type Counts = BTreeMap<(String, &'static str, &'static str), usize>;

fn both(
    kind: &str,
    host: &Solid,
    voids: &[Solid],
    random: &mut Random,
    counts: &mut Counts,
) -> [&'static str; 2] {
    let first = mesh(std::slice::from_ref(host));
    let others: Vec<Mesh> = voids
        .iter()
        .map(|v| mesh(std::slice::from_ref(v)))
        .collect();
    let kernel = &mut IfcLite::default();
    let at_once = kernel.at_once(&first, &others);
    let rounds = in_rounds(kernel, &first, &others);
    let got = [at_once, rounds].map(|left| outcome(left, host, voids, random));
    for (way, got) in ["one call", "rounds"].into_iter().zip(got) {
        *counts.entry((kind.to_string(), way, got)).or_default() += 1;
    }
    got
}

fn mm(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Openings of one layout in a wall `long` by `high`.
fn layout(random: &mut Random, kind: &str, n: usize, long: f64, high: f64) -> Vec<Rect> {
    let w = mm((long - 0.4) / n as f64);
    let size = |random: &mut Random, most: f64| mm(random.within(0.3, most.max(0.35)));
    let sill = mm(random.within(0.2, 1.0));
    let head = mm(random.within(1.4, high - 0.3));
    let middle = mm((sill + head) / 2.0);
    (0..n)
        .map(|k| {
            let from = mm(0.2 + w * k as f64);
            let to = mm(from + w);
            let own = mm(random.within(0.2, 1.2));
            match kind {
                // Like windows along a wall, each with its own size.
                "apart" => {
                    let x = mm(from + 0.05);
                    [
                        x,
                        mm((x + size(random, w - 0.1)).min(to - 0.01)),
                        own,
                        mm(own + 1.0),
                    ]
                }
                "apart, one sill and head" => [mm(from + 0.05), mm(to - 0.05), sill, head],
                "side by side, one sill and head" => [from, to, sill, head],
                "side by side, own sills" => [from, to, own, mm(own + 1.1)],
                // A door and a window beside it, from the same line, with one head.
                "side by side, one head" => [from, to, if k % 2 == 0 { -0.01 } else { sill }, head],
                "overlapping along, one sill and head" => [from, mm(to + 0.1), sill, head],
                "overlapping along, one head" => [from, mm(to + 0.1), own, mm(high - 0.2)],
                "overlapping in two axes" => [from, mm(to + 0.1), own, mm(own + 1.1)],
                "one in the other" => {
                    let by = mm(0.03 * k as f64);
                    [
                        mm(0.5 + by),
                        mm(1.1 - by),
                        mm(sill + by),
                        mm(sill + 0.6 - by),
                    ]
                }
                "one above the other" => match k % 2 {
                    0 => [from, mm(to - 0.1), sill, middle],
                    _ => [mm(from - w), mm(to - w - 0.1), middle, head],
                },
                other => panic!("no layout {other}"),
            }
        })
        .collect()
}

const KINDS: [&str; 10] = [
    "apart",
    "apart, one sill and head",
    "side by side, one sill and head",
    "side by side, own sills",
    "side by side, one head",
    "one above the other",
    "overlapping along, one sill and head",
    "overlapping along, one head",
    "overlapping in two axes",
    "one in the other",
];

#[test]
fn ordinary_walls() {
    let mut counts = Counts::new();
    for (k, kind) in KINDS.into_iter().enumerate() {
        for gaps in ["same gaps", "own gaps"] {
            for turned in ["straight", "turned"] {
                for scene in 0..250 {
                    let random = &mut Random::new(20_270_101 + k as u64, scene);
                    let (long, high) = (mm(random.within(2.5, 10.0)), mm(random.within(2.4, 4.0)));
                    let deep = mm(random.within(0.1, 0.5));
                    let n = 1 + random.below(5);
                    let rects = layout(random, kind, n, long, high);
                    let angle = if turned == "turned" {
                        random.within(0.0, TAU)
                    } else {
                        0.0
                    };
                    let (sin, cos) = turn(angle);
                    let place = |[x, y, z]: [f64; 3]| [x * cos - y * sin, x * sin + y * cos, z];
                    let host = Solid::block([0.0; 3], [long, deep, high]).map(place);
                    let voids: Vec<Solid> = rects
                        .iter()
                        .enumerate()
                        .map(|(i, [x0, x1, z0, z1])| {
                            let gap = if gaps == "own gaps" {
                                0.01 + 0.005 * i as f64
                            } else {
                                0.01
                            };
                            Solid::block([*x0, -gap, *z0], [*x1, deep + gap, *z1]).map(place)
                        })
                        .collect();
                    let name = format!("{kind}, {gaps}, {turned}");
                    both(&name, &host, &voids, random, &mut counts);
                }
            }
        }
    }
    for ((kind, way, got), n) in counts {
        println!("ORDINARY {kind} | {way} | {got} | {n}");
    }
}

/// Rectangles on a coarse grid, so that lines and corners fall together as often as they can.
#[test]
fn whole_numbers() {
    let mut counts = Counts::new();
    let host = Solid::block([0.0; 3], [6.0, 1.0, 6.0]);
    let solid = |r: &[usize; 4]| {
        let [x0, x1, z0, z1] = r.map(|v| v as f64);
        Solid::block([x0, -1.0, z0], [x1, 2.0, z1])
    };
    let spans = || (1..5).flat_map(|a| (a + 1..=5).map(move |b| (a, b)));
    let rects: Vec<[usize; 4]> = spans()
        .flat_map(|(a, b)| spans().map(move |(c, d)| [a, b, c, d]))
        .collect();
    let random = &mut Random::new(1, 0);
    let mut failing = Vec::new();
    for a in &rects {
        for b in &rects {
            let share = |i: usize| a[i].max(b[i]) as i64 - a[i + 1].min(b[i + 1]) as i64;
            let same = (0..4).filter(|&i| a[i] == b[i]).count();
            let kind = match (share(0).max(share(2)), a == b) {
                (_, true) => "the same twice".to_string(),
                (1.., _) => "apart".to_string(),
                (0, _) => format!("touching, {same} sides on one line"),
                _ => format!("overlapping, {same} sides on one line"),
            };
            let got = both(&kind, &host, &[solid(a), solid(b)], random, &mut counts);
            if got[0] != "right" {
                let pair = [mesh(&[solid(a)]), mesh(&[solid(b)])];
                let united = IfcLite::default().union(&pair).is_ok();
                failing.push((a.iter().chain(b).sum::<usize>(), *a, *b, got, united));
            }
        }
    }
    failing.sort();
    let united = failing.iter().filter(|f| f.4).count();
    println!(
        "PAIRS {} fail in one call, the union of the two alone is right in {united}",
        failing.len()
    );
    for f in failing.iter().take(12) {
        println!("PAIR {f:?}");
    }
    if let Some((_, a, b, ..)) = failing.first() {
        println!(
            "MESHES {:?}",
            [&host, &solid(a), &solid(b)].map(|s| mesh(std::slice::from_ref(s)))
        );
    }
    for n in [3, 4, 5, 8] {
        for _ in 0..1500 {
            let some: Vec<Solid> = (0..n).map(|_| solid(&random.of(&rects))).collect();
            both(&format!("{n} at random"), &host, &some, random, &mut counts);
        }
    }
    for ((kind, way, got), n) in counts {
        println!("WHOLE {kind} | {way} | {got} | {n}");
    }
}
