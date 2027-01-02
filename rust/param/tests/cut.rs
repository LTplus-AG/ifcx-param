// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cut contract (`spec/cuts.md`) over every state of a small model: a wall of two thicknesses and two
//! openings at one of two places each, written by two parties that do not wait for each other, up to three
//! edits. The stamps, the recuts and the status are those of `ifcx_param::cut`; what the wall then looks like is
//! the model's. Each rule broken on purpose must give a wall that is shown as current and is not right.
//! `spec/vectors/cuts.json` holds the cases one by one.

use std::collections::{BTreeMap, VecDeque};

use ifcx_param::cut::{differences, is_current, recut, sorted, Change, CutFrom, Recut};
use ifcx_param::definition::Cut;

/// A rule that the model breaks.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Broken {
    /// The stamp names what stands in the file when the recut is written.
    StampAtWrite,
    /// Only the paths of the openings are compared.
    PathsOnly,
    /// The wall is cut from its `Body` although it has a base.
    FromBody,
    /// A void is removed or moved without a base.
    UnknownBase,
    /// A cut that does not finish is stamped.
    StampOnStop,
    /// Openings that are stale are not looked at.
    StaleOpening,
}

/// The matrix of an opening `place` metres along the wall.
fn at(place: u8) -> [[f64; 4]; 4] {
    let x = f64::from(place);
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [x, 0.0, 0.0, 1.0],
    ]
}

/// An opening of the model: its place, and the wall its void was made for.
type Opening = Option<(u8, u8)>;

/// What a recut read and will write.
type Job = (u8, [Opening; 2]);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct State {
    edits: u8,
    base_known: bool,
    wall: u8,
    openings: [Opening; 2],
    /// The wall and the openings that the record names.
    stamp: Job,
    /// The wall that the stored `Body` has, and every void that is missing from it.
    body: (u8, Vec<(usize, u8, u8)>),
    job: Option<Job>,
}

fn cuts(openings: &[Opening; 2]) -> Vec<Cut> {
    let cut = |(i, o): (usize, &Opening)| {
        let (place, wall) = (*o)?;
        Some(Cut {
            child: ["a", "b"][i].to_string(),
            void: "Void".to_string(),
            digest: format!("{i} for wall {wall}"),
            transform: at(place),
        })
    };
    openings.iter().enumerate().filter_map(cut).collect()
}

/// The voids of `openings` that `cuts` names.
fn holes(openings: &[Opening; 2], cuts: &[Cut]) -> Vec<(usize, u8, u8)> {
    let named = |i: usize| cuts.iter().any(|c| c.child == ["a", "b"][i]);
    let there = openings.iter().enumerate().filter(|(i, _)| named(*i));
    there
        .filter_map(|(i, o)| o.map(|(place, wall)| (i, place, wall)))
        .collect()
}

impl State {
    fn start(base_known: bool) -> Self {
        let openings = [Some((1, 1)), None];
        Self {
            edits: 3,
            base_known,
            wall: 1,
            openings,
            stamp: (1, openings),
            body: (1, vec![(0, 1, 1)]),
            job: None,
        }
    }

    fn current(&self, broken: Option<Broken>) -> bool {
        let (stored, composed) = (cuts(&self.stamp.1), cuts(&self.openings));
        let mut openings = self.openings.iter().flatten();
        let stale = openings.any(|(_, wall)| *wall != self.wall);
        let stale = stale && broken != Some(Broken::StaleOpening);
        if broken == Some(Broken::PathsOnly) {
            let found = differences(&stored, &composed);
            let paths = found.iter().all(|d| d.change == Change::Changed);
            return self.stamp.0 == self.wall && paths && !stale;
        }
        is_current(self.stamp.0 != self.wall, &stored, &composed, stale)
    }

    /// The `Body` is that of the wall as it is, without every void of its openings and nothing else.
    fn right(&self) -> bool {
        let all = holes(&self.openings, &cuts(&self.openings));
        let fits = all.iter().all(|(_, _, wall)| *wall == self.wall);
        self.body == (self.wall, all) && fits
    }

    /// Every step from here, with its name.
    fn steps(&self, broken: Option<Broken>) -> Vec<(String, Self)> {
        let mut out = Vec::new();
        let mut to = |name: String, change: &dyn Fn(&mut Self)| {
            let mut next = self.clone();
            change(&mut next);
            out.push((name, next));
        };
        if self.edits > 0 {
            // A wall without a base is not evaluated again.
            if self.base_known {
                to("wall".into(), &|s| {
                    s.edits -= 1;
                    s.wall = 3 - s.wall;
                });
            }
            for i in 0..2 {
                for place in [None, Some(1), Some(2)] {
                    if self.openings[i].map(|(place, _)| place) != place {
                        to(format!("opening {i} to {place:?}"), &|s| {
                            s.edits -= 1;
                            s.openings[i] = place.map(|place| (place, s.wall));
                        });
                    }
                }
            }
        }
        for i in 0..2 {
            if let Some((place, wall)) = self.openings[i] {
                if wall != self.wall {
                    to(format!("evaluate {i}"), &|s| {
                        s.openings[i] = Some((place, s.wall));
                    });
                }
            }
        }
        let refused = self.plan(&self.openings).is_none() && broken != Some(Broken::UnknownBase);
        let pending = !differences(&cuts(&self.stamp.1), &cuts(&self.openings)).is_empty();
        let due = pending || self.stamp.0 != self.wall;
        if self.job.is_none() && due && !refused {
            to("read".into(), &|s| s.job = Some((s.wall, s.openings)));
        }
        if let Some(job) = self.job {
            to("write".into(), &|s| {
                let (from, voids) = match s.plan(&job.1) {
                    Some(Recut { from, voids, .. }) => (from, voids),
                    None => (CutFrom::Body, cuts(&job.1)),
                };
                let mut missing = holes(&job.1, &voids);
                if from == CutFrom::Body || broken == Some(Broken::FromBody) {
                    missing.extend(s.body.1.iter().copied());
                }
                missing.sort_unstable();
                missing.dedup();
                s.body = (job.0, missing);
                s.stamp = match broken {
                    Some(Broken::StampAtWrite) => (s.wall, s.openings),
                    _ => job,
                };
                s.job = None;
            });
            to("stop".into(), &|s| {
                s.job = None;
                if broken == Some(Broken::StampOnStop) {
                    s.stamp = job;
                }
            });
        }
        out
    }

    /// The recut for `openings` as read.
    fn plan(&self, openings: &[Opening; 2]) -> Option<Recut> {
        recut(self.base_known, &cuts(&self.stamp.1), &cuts(openings)).ok()
    }
}

/// The states reached, or the shortest way to a wall that is shown as current and is not right.
fn search(broken: Option<Broken>) -> Result<usize, Vec<String>> {
    let starts = [true, false].map(State::start);
    let mut seen: BTreeMap<State, Vec<String>> =
        starts.iter().map(|s| (s.clone(), Vec::new())).collect();
    let mut queue = VecDeque::from(starts);
    while let Some(state) = queue.pop_front() {
        let path = seen[&state].clone();
        if state.current(broken) && !state.right() {
            return Err(path);
        }
        for (name, next) in state.steps(broken) {
            if !seen.contains_key(&next) {
                let mut path = path.clone();
                path.push(name);
                seen.insert(next.clone(), path);
                queue.push_back(next);
            }
        }
    }
    Ok(seen.len())
}

#[test]
fn a_host_shown_as_current_is_right_in_every_state() {
    let states = search(None).expect("the rules hold");
    assert!(states > 1_000, "{states} states");
}

#[test]
fn every_rule_is_needed() {
    for (broken, want) in [
        (Broken::StampAtWrite, "wall, read, wall, write"),
        (Broken::PathsOnly, "opening 0 to Some(2)"),
        (Broken::FromBody, "opening 0 to None, read, write"),
        (Broken::UnknownBase, "opening 0 to None, read, write"),
        (Broken::StampOnStop, "opening 0 to None, read, stop"),
        (Broken::StaleOpening, "wall, read, write"),
    ] {
        let path = search(Some(broken)).expect_err("a wrong rule is found");
        assert_eq!(path.join(", "), want, "{broken:?}");
    }
}

/// `-0` is `0` in a transform, and JSON has no case for it.
#[test]
fn a_zero_has_no_sign() {
    let one = cuts(&[Some((0, 1)), None]);
    let mut other = one.clone();
    other[0].transform[3][1] = -0.0;
    assert_eq!(differences(&one, &other), []);
    assert_eq!(sorted(&other), other);
}

/// A stamp is sorted (`spec/cuts.md`, The stamp). The openings have no order.
#[test]
fn a_stamp_out_of_order_is_never_current() {
    let inner = cuts(&[Some((1, 1)), Some((2, 1))]);
    let turned = [inner[1].clone(), inner[0].clone()];
    assert!(is_current(false, &inner, &turned, false));
    for openings in [&inner[..], &turned[..]] {
        assert!(!is_current(false, &turned, openings, false));
        let diff = differences(&turned, openings);
        assert_eq!(diff.len(), 1);
        assert_eq!(
            (diff[0].child.as_str(), diff[0].change),
            (inner[0].child.as_str(), Change::Changed)
        );
        let repaired = recut(true, &turned, openings).unwrap();
        assert!(is_current(false, &repaired.cuts, openings, false));
        assert_eq!(
            recut(false, &turned, openings).unwrap_err().code,
            "baseUnknown"
        );
    }
}

#[test]
fn duplicate_void_keys_are_never_current() {
    let one = cuts(&[Some((1, 1)), None]);
    let mut other = one[0].clone();
    other.digest = "different".into();
    for first in [other, one[0].clone()] {
        let two = [first, one[0].clone()];
        for known in [true, false] {
            assert!(recut(known, &one, &two).is_err());
        }
        let repaired = recut(true, &two, &one).unwrap();
        assert!(is_current(false, &repaired.cuts, &one, false));
        assert!(recut(false, &two, &one).is_err());
        for (stamp, openings) in [
            (&two[..], &one[..]),
            (&one[..], &two[..]),
            (&two[..], &two[..]),
        ] {
            assert!(!is_current(false, stamp, openings, false));
            let diff = differences(stamp, openings);
            assert_eq!(diff.len(), 1);
            assert_eq!(diff[0].change, Change::Changed);
        }
    }
}

#[test]
fn a_transform_without_a_source_hash_is_never_current() {
    let mut stamp = cuts(&[Some((1, 1)), None]);
    for coordinate in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        stamp[0].transform[3][1] = coordinate;
        assert_eq!(ifcx_param::cut::plain_source_hash(None, &stamp), None);
        assert!(!is_current(false, &stamp, &stamp, false));
    }
}
