// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Composing an occurrence takes memory in proportion to the nodes and their attributes, also where no node has the
//! keys of another: a set as wide as all keys for each node would pass the cap several times over. The allocator
//! refuses anything past the cap, which aborts the test. It is the only test of this binary, so nothing else
//! allocates meanwhile.

use std::alloc::System;
use std::collections::BTreeMap;

use cap::Cap;

use ifcx_param::carrier::{Composition, Node, REF};
use ifcx_param::jcs::Value;

#[global_allocator]
static MEMORY: Cap<System> = Cap::new(System, usize::MAX);

/// Nodes with a key each that no other node has. A bit for each key on each node is 200 MB.
const NODES: usize = 40_000;
/// What a composition may add to the live bytes: 1,600 bytes for each such node.
const CAP: usize = 64_000_000;

fn node(key: Option<String>, inherits: Vec<String>) -> Node {
    Node {
        attributes: key.map(|k| (k, Value::Number(1.0))).into_iter().collect(),
        inherits: (inherits.into_iter().enumerate())
            .map(|(i, to)| (format!("e{i:06}"), to))
            .collect(),
    }
}

#[test]
fn nodes_with_keys_of_their_own_take_memory_by_their_number() {
    // What is below each of the nodes: nothing, a leaf with another key, or two leaves with the same one.
    for leaves in 0..3 {
        let mut nodes = BTreeMap::new();
        for i in 0..NODES {
            let below: Vec<String> = (0..leaves).map(|l| format!("leaf{l}-{i}")).collect();
            for leaf in &below {
                nodes.insert(leaf.clone(), node(Some(format!("b::k{i:06}")), vec![]));
            }
            nodes.insert(format!("m{i}"), node(Some(format!("a::k{i:06}")), below));
        }
        let all = (0..NODES).map(|i| format!("m{i}")).collect();
        nodes.insert("occurrence".into(), node(Some(REF.into()), all));
        MEMORY
            .set_limit(MEMORY.allocated() + CAP)
            .expect("above the live bytes");
        let composed = Composition::new(&nodes, "occurrence").is_ok();
        MEMORY.set_limit(usize::MAX).expect("no cap");
        assert!(composed);
    }
}
