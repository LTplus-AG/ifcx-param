// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Random walls with random openings, cut by `cut_parts` with the real kernel (README.md).

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use ifcx_param::cut::{cut_parts, CutError, HostVoid};
use ifcx_param::definition::Cut;
use ifcx_param::kernel::Mesh;
use ifcx_param_cut_check::solid::{Point, Solid};
use ifcx_param_cut_check::{
    compare, meet, mesh, scenes, turn, Failed, IfcLite, Random, NOT_CLOSED,
};

/// An opening in the frame of its wall: a polygon in the plane of the wall, x and z, that may grow with the depth y, between
/// two ends that may slope along x and z.
#[derive(Debug, Clone)]
struct Opening {
    ring: Vec<[f64; 2]>,
    middle: [f64; 2],
    grows: f64,
    ends: [End; 2],
}

/// The plane y = at + x * along[0] + z * along[1], x and z from the middle of the opening.
#[derive(Debug, Clone, Copy)]
struct End {
    at: f64,
    along: [f64; 2],
}

impl Opening {
    /// The corners at the two ends. An edge from front to back runs along a line, on which the end is a linear equation.
    fn rings(&self) -> [Vec<Point>; 2] {
        self.ends.map(|end| {
            let corner = |&[x, z]: &[f64; 2]| {
                let (dx, dz) = (x - self.middle[0], z - self.middle[1]);
                let slope = end.along[0] * dx + end.along[1] * dz;
                let y = (end.at + slope) / (1.0 - slope * self.grows);
                let by = 1.0 + self.grows * y;
                [self.middle[0] + dx * by, y, self.middle[1] + dz * by]
            };
            self.ring.iter().map(corner).collect()
        })
    }

    fn solid(&self) -> Solid {
        let [front, back] = self.rings();
        Solid::between(&front, &back)
    }
}

/// What a scene had, so that the test can say it met each kind.
#[derive(Debug, Default, Clone, Copy)]
struct Kinds {
    refused: bool,
    oblique: bool,
    mirrored: bool,
    several: bool,
    touching: bool,
    nested: bool,
    overlapping: bool,
    niche: bool,
    sloping: bool,
    gone: bool,
    points: usize,
    volume: f64,
}

/// The gaps between an end and a face that are right, and those that are not, in metres.
const ENOUGH: [f64; 5] = [0.001, 0.0011, 0.002, 0.01, 0.05];
const SHORT: [f64; 7] = [
    0.000_99, 0.0005, 0.000_01, 0.0, -0.000_01, -0.0005, -0.000_99,
];

fn scene(random: &mut Random) -> Result<Kinds, Failed> {
    let mut kinds = Kinds::default();
    // The wall: its layers from front to back.
    let (long, high) = (random.within(1.5, 8.0), random.within(2.0, 4.0));
    let count = random.of(&[1, 1, 2, 3]);
    let mut faces = vec![0.0];
    for _ in 0..count {
        let whole = (random.within(0.03, 0.3) * 1000.0).round() / 1000.0;
        faces.push(faces[faces.len() - 1] + whole);
    }
    let deep = faces[count];
    // Mitred ends, that leave more than half of the wall, and a sloping top.
    let most = (0.2 * long / deep).min(1.0);
    let mitre = [0, 1].map(|_| {
        if random.one_in(3) {
            random.within(-1.0, 1.0) * most
        } else {
            0.0
        }
    });
    let pitch = if random.one_in(3) {
        random.within(-0.15, 0.15)
    } else {
        0.0
    };
    let top = |x: f64| high + pitch * (x - long / 2.0);
    let layer = |front: f64, back: f64| {
        let ring = [
            [mitre[0] * front, front],
            [long + mitre[1] * front, front],
            [long + mitre[1] * back, back],
            [mitre[0] * back, back],
        ];
        let low: Vec<Point> = ring.iter().map(|[x, y]| [*x, *y, 0.0]).collect();
        let high: Vec<Point> = ring.iter().map(|[x, y]| [*x, *y, top(*x)]).collect();
        Solid::between(&low, &high)
    };
    let mut parts: BTreeMap<String, Vec<Solid>> = BTreeMap::new();
    let mut names = Vec::new();
    for sides in faces.windows(2) {
        let name = if random.one_in(2) {
            "BodyBase.a"
        } else {
            "BodyBase.b"
        };
        let solid = layer(sides[0], sides[1]);
        parts.entry(name.to_string()).or_default().push(solid);
        names.push(name);
    }
    if random.one_in(4) {
        // A second leg, apart from the first, that no opening reaches.
        let leg = Solid::block([0.0, -3.0, 0.0], [0.2, -1.0, high]);
        parts.entry("BodyBase.a".to_string()).or_default().push(leg);
    }

    // What an opening has to keep to: clear of the ends and the top of the wall, however it grows.
    let low_x = deep * mitre[0].abs() + 0.02;
    let high_x = long - deep * mitre[1].abs() - 0.02;
    let high_z = high - pitch.abs() * (long / 2.0 + deep) - 0.02;
    let mut openings: Vec<Opening> = Vec::new();
    let wanted = random.of(&[1, 1, 2, 3, 4]);
    // The opening that falls short and the face it does so at.
    let short = random.one_in(3).then(|| random.below(wanted));
    for n in 0..wanted {
        let mut opening = polygon(random, &openings, [low_x, high_x, high_z], &mut kinds);
        let niche = short != Some(n) && random.one_in(4);
        let gap = |random: &mut Random| random.of(&ENOUGH);
        opening.ends[0].at = -gap(random);
        opening.ends[1].at = match niche {
            // Well inside the last layer, or of a wall of one layer.
            true => faces[count - 1] + (deep - faces[count - 1]) * random.within(0.3, 0.7),
            false => deep + gap(random),
        };
        kinds.niche |= niche;
        // An end that slopes keeps its distance at every corner.
        for (k, way) in [(0, -1.0), (1, 1.0)] {
            if random.one_in(4) && !niche {
                let along = [random.within(-0.05, 0.05), random.within(-0.05, 0.05)];
                let face = [0.0, deep][k];
                opening.ends[k].along = along;
                let ring = &opening.rings()[k];
                let least = ring
                    .iter()
                    .map(|p| (p[1] - face) * way)
                    .fold(f64::INFINITY, f64::min);
                // Twice what is missing: the corners move with the end.
                opening.ends[k].at += way * 2.0 * (0.001 - least).max(0.0);
                kinds.sloping = true;
            }
        }
        if short == Some(n) {
            let k = random.below(2);
            let way = [-1.0, 1.0][k];
            let face = [0.0, deep][k];
            opening.ends[k] = match random.one_in(3) {
                // It crosses the face, so that its corners are far from it on both sides.
                true => End {
                    at: face,
                    along: [random.of(&[-0.04, 0.04]), 0.02],
                },
                false => End {
                    at: face + way * random.of(&SHORT),
                    along: [0.0; 2],
                },
            };
        }
        openings.push(opening);
    }
    if random.one_in(40) && short.is_none() {
        // One that takes the whole wall.
        let ends = [-0.05, deep + 0.05].map(|at| End {
            at,
            along: [0.0; 2],
        });
        let (left, right) = (-deep - 1.0, long + deep + 1.0);
        let (foot, head) = (-0.05, high + 1.0);
        let ring = vec![[left, foot], [right, foot], [right, head], [left, head]];
        let middle = [long / 2.0, high / 2.0];
        openings.push(Opening {
            ring,
            middle,
            grows: 0.0,
            ends,
        });
        kinds.gone = true;
    }
    kinds.several = openings.len() > 1;

    // The wall in the frame of its object, turned and perhaps mirrored.
    let angle = random.of(&[0.0, 0.25, 1.0, 1.0]) * random.within(0.0, TAU);
    let (sin, cos) = turn(angle);
    let way = if random.one_in(3) { -1.0 } else { 1.0 };
    let origin = [
        random.within(-5.0, 5.0),
        random.within(-5.0, 5.0),
        random.within(-3.0, 3.0),
    ];
    let place = |[x, y, z]: Point| {
        let x = x * way;
        [
            origin[0] + x * cos - y * sin,
            origin[1] + x * sin + y * cos,
            origin[2] + z,
        ]
    };
    kinds.oblique = angle != 0.0;
    kinds.mirrored = way < 0.0;
    let parts: BTreeMap<String, Vec<Solid>> = parts
        .into_iter()
        .map(|(name, solids)| (name, solids.iter().map(|s| s.map(place)).collect()))
        .collect();
    let solids: Vec<Solid> = openings.iter().map(|o| o.solid().map(place)).collect();

    // Each opening stands in the wall turned by itself: its stored mesh is in its own frame.
    let stored: Vec<(Mesh, [[f64; 4]; 4])> = solids
        .iter()
        .map(|solid| {
            let angle = random.of(&[0.0, 1.0]) * random.within(0.0, TAU);
            let (sin, cos) = turn(angle);
            let at = [0; 3].map(|_| (random.within(-3.0, 3.0) * 1000.0).round() / 1000.0);
            let own = solid.map(|[x, y, z]| {
                let (x, y) = (x - at[0], y - at[1]);
                [x * cos + y * sin, y * cos - x * sin, z - at[2]]
            });
            let transform = [
                [cos, sin, 0.0, 0.0],
                [-sin, cos, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [at[0], at[1], at[2], 1.0],
            ];
            (mesh(&[own]), transform)
        })
        .collect();
    let voids: Vec<HostVoid<'_>> = stored
        .iter()
        .enumerate()
        .map(|(n, (mesh, transform))| HostVoid {
            cut: Cut {
                child: format!("opening-{n}"),
                void: "Void".to_string(),
                digest: String::new(),
                transform: *transform,
            },
            mesh,
        })
        .collect();

    let uncut: BTreeMap<String, Mesh> = parts.iter().map(|(n, s)| (n.clone(), mesh(s))).collect();
    let given = uncut
        .iter()
        .map(|(name, mesh)| (name.clone(), mesh))
        .collect();
    let result = cut_parts(&given, &voids, &mut IfcLite::default());
    if let Some(short) = short {
        kinds.refused = true;
        // An end along a face is near that one only. One that crosses it can come near to the face of another layer too.
        let fits = |part: &str| {
            let of = |k: usize, name: &str| {
                let end = openings[short].ends[k];
                end.along != [0.0; 2] || (name == part && (end.at - [0.0, deep][k]).abs() < 0.001)
            };
            of(0, names[0]) || of(1, names[count - 1])
        };
        return match result {
            Err(CutError::Overshoot { child, void, part })
                if child == format!("opening-{short}") && void == "Void" && fits(&part) =>
            {
                Ok(kinds)
            }
            other => Err(format!(
                "opening {short} falls short, and the cut gave {:?}: {:?}",
                other.map(|_| "a result"),
                openings[short]
            )
            .into()),
        };
    }
    let left = result.map_err(|e| {
        let why = format!("{e}: {openings:?} in {deep} m");
        match e {
            CutError::Rejected { reason, .. } if reason == NOT_CLOSED && meet(&solids) => {
                Failed::Refused(why)
            }
            _ => Failed::Wrong(why),
        }
    })?;
    for (name, solids) in &parts {
        let none = Mesh::default();
        let seen = compare(
            left.get(name).unwrap_or(&none),
            solids,
            &all(&openings, &place),
            random,
        )
        .map_err(|why| format!("{name}: {why}: {openings:?}"))?;
        kinds.points += seen.points;
        kinds.volume = kinds.volume.max(seen.volume);
    }
    Ok(kinds)
}

fn all(openings: &[Opening], place: &impl Fn(Point) -> Point) -> Vec<Solid> {
    openings.iter().map(|o| o.solid().map(place)).collect()
}

/// The polygon of a new opening: by itself, touching one before it, in one before it, or over one.
fn polygon(
    random: &mut Random,
    before: &[Opening],
    [low_x, high_x, high_z]: [f64; 3],
    kinds: &mut Kinds,
) -> Opening {
    let ends = [End {
        at: 0.0,
        along: [0.0; 2],
    }; 2];
    let bounds = |o: &Opening| {
        let of = |k: usize| {
            let values = o.ring.iter().map(move |p| p[k]);
            let low = values.clone().fold(f64::INFINITY, f64::min);
            (low, values.fold(f64::NEG_INFINITY, f64::max))
        };
        (of(0), of(1))
    };
    let rectangle = |x: [f64; 2], z: [f64; 2], grows: f64| Opening {
        ring: vec![[x[0], z[0]], [x[1], z[0]], [x[1], z[1]], [x[0], z[1]]],
        middle: [(x[0] + x[1]) / 2.0, (z[0] + z[1]) / 2.0],
        grows,
        ends,
    };
    if let Some(other) = before.last() {
        let ((x0, x1), (z0, z1)) = bounds(other);
        let straight = other.ring.len() == 4 && other.grows == 0.0;
        match random.below(4) {
            // Beside it, from the very line where it ends.
            0 if straight && high_x - x1 > 0.1 => {
                kinds.touching = true;
                let to = x1 + random.within(0.05, high_x - x1);
                return rectangle([x1, to], [z0, z1], 0.0);
            }
            // In it, a third of its size at most.
            1 => {
                kinds.nested = true;
                let [cx, cz] = other.middle;
                let by = random.within(0.1, 0.3) * (x1 - x0).min(z1 - z0) / 2.0;
                return rectangle([cx - by, cx + by], [cz - by, cz + by], 0.0);
            }
            // Over a corner of it.
            2 if high_x - x1 > 0.1 && high_z - z1 > 0.1 => {
                kinds.overlapping = true;
                let x = [x1 - (x1 - x0) * 0.4, x1 + random.within(0.03, high_x - x1)];
                let z = [z1 - (z1 - z0) * 0.4, z1 + random.within(0.03, high_z - z1)];
                return rectangle(x, z, 0.0);
            }
            _ => {}
        }
    }
    let grows = if random.one_in(3) {
        random.within(-0.15, 0.15)
    } else {
        0.0
    };
    // It may be a tenth larger somewhere in the depth of the wall.
    let size = |random: &mut Random, most: f64| random.within(0.1, (most / 1.2).clamp(0.11, 2.0));
    if random.one_in(2) {
        let (w, h) = (size(random, high_x - low_x), size(random, high_z - 0.02));
        let x = random.within(low_x + w * 0.1, high_x - w * 1.1);
        // A door goes past the foot of the wall.
        let door = grows == 0.0 && random.one_in(3);
        let z = match door {
            true => -random.of(&ENOUGH),
            false => random.within(0.02 + h * 0.1, high_z - h * 1.1),
        };
        return rectangle([x, x + w], [z, z + h], grows);
    }
    let corners = 3 + random.below(10);
    let r = size(random, (high_x - low_x).min(high_z - 0.02)) / 2.0;
    let middle = [
        random.within(low_x + r * 1.2, high_x - r * 1.2),
        random.within(0.02 + r * 1.2, high_z - r * 1.2),
    ];
    let first = random.within(0.0, TAU);
    let corner = |k: usize| {
        let (sin, cos) = turn(first + TAU * k as f64 / corners as f64);
        [middle[0] + r * cos, middle[1] + r * sin]
    };
    Opening {
        ring: (0..corners).map(corner).collect(),
        middle,
        grows,
        ends,
    }
}

/// The scenes of the fixed seed that the kernel refuses (README.md, What the kernel refuses). The list may only get shorter.
const REFUSED: [u64; 116] = [
    43, 51, 90, 109, 124, 135, 176, 200, 207, 220, 244, 257, 296, 311, 373, 399, 406, 416, 441,
    450, 486, 504, 549, 556, 566, 568, 582, 605, 620, 625, 629, 649, 698, 762, 768, 795, 796, 826,
    843, 884, 932, 936, 975, 1078, 1087, 1117, 1133, 1140, 1159, 1289, 1300, 1316, 1336, 1368,
    1381, 1384, 1404, 1405, 1470, 1472, 1506, 1515, 1529, 1547, 1606, 1665, 1689, 1706, 1732, 1772,
    1773, 1804, 1908, 1942, 1993, 1998, 2011, 2018, 2091, 2118, 2129, 2166, 2184, 2185, 2260, 2295,
    2297, 2305, 2339, 2357, 2411, 2414, 2441, 2470, 2550, 2569, 2580, 2598, 2614, 2617, 2667, 2685,
    2688, 2714, 2744, 2746, 2771, 2793, 2796, 2803, 2847, 2883, 2941, 2963, 2977, 2996,
];

#[test]
fn random_walls_are_cut_as_defined() {
    let seen = scenes(3000, &REFUSED, scene);
    let count = |kind: fn(&Kinds) -> bool| seen.iter().filter(|k| kind(k)).count();
    let kinds = [
        ("refused", count(|k| k.refused)),
        ("oblique", count(|k| k.oblique && !k.refused)),
        ("mirrored", count(|k| k.mirrored && !k.refused)),
        ("several openings", count(|k| k.several && !k.refused)),
        ("touching", count(|k| k.touching && !k.refused)),
        ("nested", count(|k| k.nested && !k.refused)),
        ("overlapping", count(|k| k.overlapping && !k.refused)),
        ("niches", count(|k| k.niche && !k.refused)),
        ("sloping ends", count(|k| k.sloping && !k.refused)),
        ("walls taken whole", count(|k| k.gone)),
    ];
    let points: usize = seen.iter().map(|k| k.points).sum();
    let volume = seen.iter().map(|k| k.volume).fold(0.0, f64::max);
    println!("{kinds:?}, {points} points, at most {volume:.3} of the volume allowed");
    if seen.len() == 3000 - REFUSED.len() {
        for (kind, count) in kinds {
            assert!(count >= 20, "only {count} scenes of kind {kind}");
        }
    }
}
