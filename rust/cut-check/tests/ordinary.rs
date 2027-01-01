// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ordinary upright walls with rectangular openings, cut with the real kernel (README.md).

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use ifcx_param::cut::{cut_parts, CutError, HostVoid};
use ifcx_param::definition::Cut;
use ifcx_param::kernel::{Kernel, Mesh};
use ifcx_param_cut_check::solid::Solid;
use ifcx_param_cut_check::{compare, mesh, turn, IfcLite, Random};

/// Left, right, foot, head.
type Rect = [f64; 4];

/// What a way to cut gave: nothing wrong, a refusal, or a result that is not the one defined.
fn outcome(
    left: Result<Mesh, CutError>,
    host: &Solid,
    voids: &[Solid],
    random: &mut Random,
) -> &'static str {
    match left {
        Err(CutError::Rejected { reason, .. }) if reason.contains("not closed") => "not closed",
        Err(why) => {
            println!("OTHER {why}");
            "refused otherwise"
        }
        Ok(mesh) => match compare(&mesh, std::slice::from_ref(host), voids, random) {
            Ok(_) => "right",
            Err(why) => {
                println!("WRONG {why}");
                "wrong"
            }
        },
    }
}

type Counts = BTreeMap<(String, &'static str), usize>;

fn cut(
    kind: &str,
    host: &Solid,
    voids: &[(Solid, Placed)],
    random: &mut Random,
    counts: &mut Counts,
) -> &'static str {
    let first = mesh(std::slice::from_ref(host));
    let stored: Vec<Mesh> = voids
        .iter()
        .map(|(own, _)| mesh(std::slice::from_ref(own)))
        .collect();
    let of = |(n, (mesh, (_, at))): (usize, (_, &(Solid, Placed)))| HostVoid {
        cut: Cut {
            child: format!("opening-{n}"),
            void: "Void".to_string(),
            digest: String::new(),
            transform: at.matrix(),
        },
        mesh,
    };
    let given: Vec<HostVoid<'_>> = stored.iter().zip(voids).enumerate().map(of).collect();
    let parts = BTreeMap::from([("BodyBase".to_string(), &first)]);
    let left = cut_parts(&parts, &given, &mut IfcLite::default());
    let left = left.map(|mut parts| parts.remove("BodyBase").unwrap_or_default());
    let voids: Vec<Solid> = voids
        .iter()
        .map(|(own, at)| own.map(|p| at.of(p)))
        .collect();
    let got = outcome(left, host, &voids, random);
    *counts.entry((kind.to_string(), got)).or_default() += 1;
    got
}

/// Where an opening stands: turned about z and then moved.
#[derive(Clone, Copy)]
struct Placed {
    turn: (f64, f64),
    at: [f64; 3],
}

impl Placed {
    const HERE: Self = Self {
        turn: (0.0, 1.0),
        at: [0.0; 3],
    };

    fn of(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let ((sin, cos), at) = (self.turn, self.at);
        [
            at[0] + x * cos - y * sin,
            at[1] + x * sin + y * cos,
            at[2] + z,
        ]
    }

    fn back(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let ((sin, cos), at) = (self.turn, self.at);
        let (x, y) = (x - at[0], y - at[1]);
        [x * cos + y * sin, y * cos - x * sin, z - at[2]]
    }

    fn matrix(&self) -> [[f64; 4]; 4] {
        let ((sin, cos), at) = (self.turn, self.at);
        [
            [cos, sin, 0.0, 0.0],
            [-sin, cos, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [at[0], at[1], at[2], 1.0],
        ]
    }
}

/// How the wall and its openings are drawn: the wall along x, or at an angle in its own frame; the openings each from its lower left
/// corner along the wall, or in the frame of the wall, or each in a frame that stands anyhow.
const DRAWN: [&str; 5] = [
    "along x",
    "along x, openings turned round",
    "at an angle",
    "at an angle, openings in its frame",
    "at an angle, openings in any frame",
];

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
            for drawn in DRAWN {
                for scene in 0..100 {
                    let random = &mut Random::new(20_270_101 + k as u64, scene);
                    let (long, high) = (mm(random.within(2.5, 10.0)), mm(random.within(2.4, 4.0)));
                    let deep = mm(random.within(0.1, 0.5));
                    let n = 1 + random.below(5);
                    let rects = layout(random, kind, n, long, high);
                    let angle = match drawn.starts_with("along x") {
                        true => 0.0,
                        false => random.within(0.0, TAU),
                    };
                    let wall = Placed {
                        turn: turn(angle),
                        ..Placed::HERE
                    };
                    let host = Solid::block([0.0; 3], [long, deep, high]).map(|p| wall.of(p));
                    let voids: Vec<(Solid, Placed)> = rects
                        .iter()
                        .enumerate()
                        .map(|(i, &[x0, x1, z0, z1])| {
                            let gap = match gaps {
                                "own gaps" => 0.01 + 0.005 * i as f64,
                                _ => 0.01,
                            };
                            let (low, high) = ([x0, -gap, z0], [x1, deep + gap, z1]);
                            let at = match drawn {
                                "along x" | "at an angle" => Placed {
                                    turn: wall.turn,
                                    at: wall.of([x0, 0.0, z0]),
                                },
                                "along x, openings turned round" => Placed {
                                    turn: (0.0, -1.0),
                                    at: [x1, deep, z0],
                                },
                                "at an angle, openings in its frame" => Placed::HERE,
                                _ => Placed {
                                    turn: turn(random.within(0.0, TAU)),
                                    at: [0; 3].map(|_| mm(random.within(-3.0, 3.0))),
                                },
                            };
                            let own = Solid::block(low, high).map(|p| at.back(wall.of(p)));
                            (own, at)
                        })
                        .collect();
                    let name = format!("{kind}, {gaps}, {drawn}");
                    cut(&name, &host, &voids, random, &mut counts);
                }
            }
        }
    }
    for ((kind, got), n) in counts {
        println!("ORDINARY {kind} | {got} | {n}");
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
    let spans = || (1..4).flat_map(|a| (a + 1..=4).map(move |b| (a, b)));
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
            let got = cut(
                &kind,
                &host,
                &[(solid(a), Placed::HERE), (solid(b), Placed::HERE)],
                random,
                &mut counts,
            );
            if got != "right" {
                let pair = [mesh(&[solid(a)]), mesh(&[solid(b)])];
                let united = IfcLite::default().union(&pair).is_ok();
                failing.push((a.iter().chain(b).sum::<usize>(), *a, *b, got, united));
            }
        }
    }
    failing.sort();
    let united = failing.iter().filter(|f| f.4).count();
    println!(
        "PAIRS {} fail, the union of the two alone is right in {united}",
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
        for _ in 0..400 {
            let some: Vec<_> = (0..n)
                .map(|_| (solid(&random.of(&rects)), Placed::HERE))
                .collect();
            cut(&format!("{n} at random"), &host, &some, random, &mut counts);
        }
    }
    for ((kind, got), n) in counts {
        println!("WHOLE {kind} | {got} | {n}");
    }
}
