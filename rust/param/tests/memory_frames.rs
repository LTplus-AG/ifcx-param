// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frames around many records are held once: an evaluation in 60 frames takes hardly more memory
//! than the same one in none, though each record and each shared child lists all 60. The allocator
//! refuses anything past the cap, which aborts the test. It is the only test of this binary, so
//! nothing else allocates meanwhile.

mod common;

use std::alloc::System;
use std::collections::BTreeMap;

use cap::Cap;
use common::{canon, load, ZEROS};
use ifcx_param::definition::Evaluation;
use ifcx_param::document::Document;

#[global_allocator]
static MEMORY: Cap<System> = Cap::new(System, usize::MAX);

const FRAMES: usize = 60;
/// What the frames may add.
const ROOM: usize = 4 << 20;

fn definition(name: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "inputs": {{}}, "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

/// `ops` in [`FRAMES`] nested groups, each with an `at` when `placed`.
fn grouped(ops: &str, placed: bool) -> Document {
    let at = |i: usize| match placed {
        true => format!(r#""at": {{"origin": "= [{i} mm, 0 m, 0 m]"}}, "#),
        false => String::new(),
    };
    let open = |i| format!(r#"{{"op": "group", "id": "g{i}", {}"ops": ["#, at(i));
    let groups: String = (1..=FRAMES).map(open).collect();
    let root = definition("root", &format!("{groups}{ops}{}", "]}".repeat(FRAMES)));
    load(&root, &[("leaf", definition("leaf", BLOCK))]).expect("loads")
}

const BLOCK: &str =
    r#"{"op": "block", "id": "b", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;

/// The evaluation of `ops` in frames, whose live bytes and those on the way to it are compared with
/// the same without frames.
fn evaluated(ops: &str) -> Evaluation {
    let [plain, placed] = [false, true].map(|placed| grouped(ops, placed));
    let evaluate = |doc: &Document| {
        let before = MEMORY.allocated();
        let evaluation = doc.definition().evaluate(&BTreeMap::new(), &[]);
        (evaluation.expect("evaluates"), MEMORY.allocated() - before)
    };
    // What the first evaluation in the process keeps for the next counts for neither.
    drop(evaluate(&plain));
    let (alone, held) = evaluate(&plain);
    drop(alone);
    // On the way an evaluation holds lists it has not joined yet, so the cap is twice the result.
    let cap = MEMORY.allocated() + 2 * held + ROOM;
    MEMORY.set_limit(cap).expect("above the live bytes");
    let (evaluation, with_frames) = evaluate(&placed);
    MEMORY.set_limit(usize::MAX).expect("no cap");
    println!("{held} bytes without frames, {with_frames} with");
    assert!(with_frames < held + ROOM, "{with_frames} after {held}");
    evaluation
}

#[test]
fn frames_are_held_once() {
    // 2,000 blocks, which a union takes and another copies: 4,004 records in all.
    let repeat = format!(
        r#"{{"op": "repeat", "id": "r", "index": "i", "count": 2000, "max": 2000, "body": {BLOCK}}}"#
    );
    let union = |id| format!(r#"{{"op": "union", "id": "{id}", "of": ["r"]}}"#);
    let ops = format!("{repeat}, {}, {}", union("u"), union("v"));
    let bodies = evaluated(&ops);
    assert_eq!(
        canon(bodies.partition()),
        r#"{"Body":{"inherits":{},"records":[0,1],"representation":"Body"}}"#
    );
    assert_eq!(bodies.frame_count(), 4_004 * FRAMES);
    drop(bodies);

    // 3,000 shared children, each placed by all the frames.
    let using = |i| {
        format!(
            r#"{{"op": "use", "id": "u{i}", "shared": true,
            "ref": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{ZEROS}"}}}}"#
        )
    };
    let uses: Vec<String> = (0..3000).map(using).collect();
    let children = evaluated(&uses.join(", "));
    assert_eq!(children.frame_count(), 3_000 * FRAMES);
    let children = children.shared_children().values();
    assert_eq!(children.len(), 3000);
    for (frames, _) in children {
        assert_eq!(frames.len(), FRAMES);
    }
}
