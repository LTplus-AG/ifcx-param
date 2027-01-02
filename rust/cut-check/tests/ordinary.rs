// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ordinary upright walls with rectangular openings, cut with the real kernel: how many of each layout it refuses (README.md).

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use ifcx_param::cut::{cut_parts, CutError, HostVoid};
use ifcx_param::definition::Cut;
use ifcx_param::kernel::Mesh;
use ifcx_param_cut_check::solid::Solid;
use ifcx_param_cut_check::{compare, meet, mesh, on_all_cores, turn, IfcLite, Random, NOT_CLOSED};

/// Left, right, foot, head.
type Rect = [f64; 4];

/// Cuts `voids`, each in a frame of its own, from `host`: whether the kernel made the cut. Fails for a wrong result, for any other refusal
/// and for one where no two voids meet.
fn cut(host: &Solid, voids: &[(Solid, Placed)], random: &mut Random) -> Result<bool, String> {
    let first = mesh(std::slice::from_ref(host));
    let stored = voids.iter().map(|(own, _)| mesh(std::slice::from_ref(own)));
    let stored: Vec<Mesh> = stored.collect();
    let mut given = Vec::new();
    for (n, (mesh, (_, at))) in stored.iter().zip(voids).enumerate() {
        let cut = Cut {
            child: format!("opening-{n}"),
            void: "Void".to_string(),
            digest: String::new(),
            transform: at.matrix(),
        };
        given.push(HostVoid { cut, mesh });
    }
    let parts = BTreeMap::from([("BodyBase".to_string(), &first)]);
    let voids = voids.iter().map(|(own, at)| own.map(|p| at.of(p)));
    let voids: Vec<Solid> = voids.collect();
    let left = match cut_parts(&parts, &given, &mut IfcLite::default()) {
        Ok(mut parts) => parts.remove("BodyBase").unwrap_or_default(),
        Err(CutError::Rejected { reason, .. }) if reason == NOT_CLOSED && meet(&voids) => {
            return Ok(false)
        }
        Err(why) => return Err(format!("{why}, {} voids", voids.len())),
    };
    compare(&left, std::slice::from_ref(host), &voids, random)?;
    Ok(true)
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

/// The layouts, and how many of 1,000 walls of each the kernel refuses (README.md, What the kernel refuses). The numbers may only go down.
/// Openings that are apart or touch are never refused, but for those of the last way to draw them, [`ANY`].
const KINDS: [(&str, usize); 10] = [
    ("apart", 0),
    ("apart, one sill and head", 0),
    ("side by side, one sill and head", 0),
    ("side by side, own sills", 0),
    ("side by side, one head", 0),
    ("one above the other", 0),
    ("overlapping along, one sill and head", 730),
    ("overlapping along, one head", 741),
    ("overlapping in two axes", 273),
    ("one in the other", 236),
];
/// Of 600 walls with openings side by side, those refused when each opening is drawn in a frame that stands anyhow: what was one
/// line is then rounded in two frames.
const ANY: usize = 14;

/// Whether two of `rects` share more than a line.
fn overlap(rects: &[Rect]) -> bool {
    let over = |a: &Rect, b: &Rect| {
        [0, 2]
            .iter()
            .all(|&i| a[i].max(b[i]) + 1e-6 < a[i + 1].min(b[i + 1]))
    };
    let mut pairs = rects.iter().enumerate();
    pairs.any(|(i, a)| rects[..i].iter().any(|b| over(a, b)))
}

/// Wall `scene` of layout `k`, its openings the same or not in how far they reach past it. Fails when the kernel refuses it although no
/// two openings overlap, but for those that share a line and are drawn in any frame.
fn wall(k: usize, own_gaps: bool, drawn: usize, scene: u64) -> Result<bool, String> {
    let random = &mut Random::new(20_270_101 + k as u64, scene);
    let (long, high) = (mm(random.within(2.5, 10.0)), mm(random.within(2.4, 4.0)));
    let deep = mm(random.within(0.1, 0.5));
    let n = 1 + random.below(5);
    let rects = layout(random, KINDS[k].0, n, long, high);
    let angle = match drawn {
        0 | 1 => 0.0,
        _ => random.within(0.0, TAU),
    };
    let wall = Placed {
        turn: turn(angle),
        ..Placed::HERE
    };
    let host = Solid::block([0.0; 3], [long, deep, high]).map(|p| wall.of(p));
    let known = overlap(&rects) || (drawn == 4 && KINDS[k].0.starts_with("side by side"));
    let mut voids = Vec::new();
    for (i, [x0, x1, z0, z1]) in rects.into_iter().enumerate() {
        let gap = if own_gaps {
            0.01 + 0.005 * i as f64
        } else {
            0.01
        };
        let at = match drawn {
            0 | 2 => Placed {
                turn: wall.turn,
                at: wall.of([x0, 0.0, z0]),
            },
            1 => Placed {
                turn: (0.0, -1.0),
                at: [x1, deep, z0],
            },
            3 => Placed::HERE,
            _ => Placed {
                turn: turn(random.within(0.0, TAU)),
                at: [0; 3].map(|_| mm(random.within(-3.0, 3.0))),
            },
        };
        let own = Solid::block([x0, -gap, z0], [x1, deep + gap, z1]);
        voids.push((own.map(|p| at.back(wall.of(p))), at));
    }
    match cut(&host, &voids, random)? {
        false if !known => Err(format!("refused, and no two of {n} openings overlap")),
        made => Ok(made),
    }
}

/// The wall in param/tests/layer/openings.rs. Both openings go through the wall.
/// The door opening extends 10 mm below the wall. The window sill is 900 mm up.
#[test]
fn door_and_casement_in_one_wall() {
    let wall = Solid::block([0.0; 3], [5.0, 0.3, 3.0]);
    let door = Solid::block([0.0, -0.01, -0.01], [0.985, 0.31, 2.11]);
    let window = Solid::block([0.0, -0.01, 0.0], [0.9, 0.31, 1.2]);
    let placed = |at| Placed { at, ..Placed::HERE };
    let voids = [
        (door, placed([1.0, 0.0, 0.0])),
        (window, placed([3.0, 0.0, 0.9])),
    ];
    assert!(
        cut(&wall, &voids, &mut Random::new(1, 0)).unwrap(),
        "the kernel refused two separate openings"
    );
}

#[test]
fn ordinary_walls() {
    let all = KINDS.len() * DRAWN.len() * 2 * 100;
    let results = on_all_cores(0..all as u64, |n| {
        let (scene, n) = (n % 100, n as usize / 100);
        let (drawn, n) = (n % DRAWN.len(), n / DRAWN.len());
        let (own_gaps, k) = (n % 2 == 1, n / 2);
        (k, drawn, wall(k, own_gaps, drawn, scene))
    });
    let (mut refused, mut any) = ([[0; DRAWN.len()]; KINDS.len()], 0);
    for (n, (k, drawn, result)) in results {
        let made = result.unwrap_or_else(|why| panic!("wall {n}, {}: {why}", KINDS[k].0));
        refused[k][drawn] += usize::from(!made);
        if !made && drawn == 4 && KINDS[k].0.starts_with("side by side") {
            any += 1;
            refused[k][drawn] -= 1;
        }
    }
    println!("of 1000 walls each refused, {DRAWN:?}:");
    for ((kind, most), refused) in KINDS.iter().zip(&refused) {
        println!("  {kind}: {refused:?}");
        assert!(
            refused.iter().sum::<usize>() <= *most,
            "{kind}: {refused:?}"
        );
    }
    println!("  side by side, openings in any frame: {any} of 600");
    assert!(any <= ANY, "{any} walls with openings side by side");
}

/// Every pair of rectangles with corners on the same few lines, so that lines and corners fall together as often as they can.
#[test]
fn pairs_on_a_grid() {
    let spans = || (1..4).flat_map(|a| (a + 1..=4).map(move |b| (a, b)));
    let rects: Vec<[usize; 4]> = spans()
        .flat_map(|(a, b)| spans().map(move |(c, d)| [a, b, c, d]))
        .collect();
    let count = rects.len();
    let host = Solid::block([0.0; 3], [6.0, 1.0, 6.0]);
    let solid = |r: [usize; 4]| {
        let [x0, x1, z0, z1] = r.map(|v| v as f64);
        (Solid::block([x0, -1.0, z0], [x1, 2.0, z1]), Placed::HERE)
    };
    let results = on_all_cores(0..(count * count) as u64, |n| {
        let (a, b) = (rects[n as usize / count], rects[n as usize % count]);
        let voids = [solid(a), solid(b)];
        (a, b, cut(&host, &voids, &mut Random::new(1, n)))
    });
    let mut refused = Vec::new();
    for (_, (a, b, result)) in results {
        let made = result.unwrap_or_else(|why| panic!("{a:?} and {b:?}: {why}"));
        if !made {
            let over = |i: usize| a[i].max(b[i]) < a[i + 1].min(b[i + 1]);
            assert!(over(0) && over(2), "{a:?} and {b:?} do not overlap");
            refused.push((a, b));
        }
    }
    println!("{} of {} pairs refused", refused.len(), count * count);
    println!("{refused:?}");
    assert!(refused.len() <= 270);
}
