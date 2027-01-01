// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sorted sets of siblings drawn together. Split at the highest differing
//! slot bit, so inserting one slot copies at most one path of machine-word
//! depth. A boolean chain shares both its subtrees and their cost sums.

use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(super) struct Slots {
    first: usize,
    bit: usize,
    len: usize,
    pair: Option<Arc<[Slots; 2]>>,
}

type Sum = [u64; 3];

#[derive(Default)]
pub(super) struct Sums {
    branches: BTreeMap<*const [Slots; 2], Sum>,
    roots: BTreeMap<usize, Sum>,
    scratch: Scratch,
}

/// This is a storage choice, not a document limit. Each charged visit
/// builds at most one branch and remembers at most one union. The same
/// definition therefore also bounds the branch sums in each recurrence.
pub(super) const MAX_WORK: usize = 262_144;

#[derive(Debug)]
pub(super) struct Full;

/// Once the tree budget is used, store each sibling edge once and walk
/// it on demand. Local indices keep the scratch space linear in the entry.
#[derive(Debug)]
pub(super) struct Edges {
    pub(super) base: usize,
    pub(super) next: Vec<Vec<usize>>,
}

#[derive(Default)]
pub(super) struct Scratch {
    #[cfg(test)]
    walks: usize,
    pub(super) seen: Vec<bool>,
    pub(super) slots: Vec<usize>,
}

impl Scratch {
    pub(super) fn collect(&mut self, edges: &Edges, root: usize) {
        #[cfg(test)]
        {
            self.walks += 1;
        }
        for i in self.slots.drain(..) {
            self.seen[i] = false;
        }
        if self.seen.len() < edges.next.len() {
            self.seen.resize(edges.next.len(), false);
        }
        self.slots.push(root);
        self.seen[root] = true;
        let mut pos = 0;
        while let Some(&i) = self.slots.get(pos) {
            pos += 1;
            for &child in &edges.next[i] {
                if !std::mem::replace(&mut self.seen[child], true) {
                    self.slots.push(child);
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(super) enum Members {
    Tree(Slots),
    Walk {
        edges: Arc<Edges>,
        root: usize,
        len: usize,
    },
}

impl Members {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Tree(tree) => tree.len(),
            Self::Walk { len, .. } => *len,
        }
    }

    pub(super) fn reverse(&self, scratch: &mut Scratch, visit: &mut impl FnMut(usize)) {
        match self {
            Self::Tree(tree) => tree.reverse(visit),
            Self::Walk { edges, root, .. } => {
                scratch.collect(edges, *root);
                scratch.slots.sort_unstable();
                for &i in scratch.slots.iter().rev() {
                    visit(edges.base + i);
                }
            }
        }
    }

    pub(super) fn totals(&self, values: [&[u64]; 3], sums: &mut Sums) -> Sum {
        match self {
            Self::Tree(tree) => tree.totals(values, sums),
            Self::Walk { edges, root, .. } => {
                let slot = edges.base + *root;
                if let Some(sum) = sums.roots.get(&slot) {
                    return *sum;
                }
                sums.scratch.collect(edges, *root);
                let sum = sums.scratch.slots.iter().fold([0; 3], |sum, &i| {
                    add(sum, values.map(|v| v[edges.base + i]))
                });
                sums.roots.insert(slot, sum);
                sum
            }
        }
    }
}

pub(super) fn add(a: Sum, b: Sum) -> Sum {
    std::array::from_fn(|i| a[i].saturating_add(b[i]))
}

type Pair = Arc<[Slots; 2]>;
type Merge = ([Pair; 2], Slots);

/// At each split remember the last two subtrees merged there. The
/// interval, independent of its contents, bounds this table to one entry
/// per possible split of the graph slots. Keep both allocations alive so
/// their addresses cannot be reused while the entry is present.
#[derive(Default)]
pub(super) struct Unions {
    pub(super) work: usize,
    merged: BTreeMap<(usize, usize), Merge>,
}

impl Unions {
    pub(super) fn new(work: usize) -> Self {
        Self {
            work,
            ..Self::default()
        }
    }

    fn visit(&mut self) -> Result<(), Full> {
        #[cfg(test)]
        let limit = super::boolean::tests::TREE_LIMIT.with(std::cell::Cell::get);
        #[cfg(not(test))]
        let limit = MAX_WORK;
        if self.work >= limit {
            return Err(Full);
        }
        self.work += 1;
        Ok(())
    }
}

impl Slots {
    pub(super) fn one(slot: usize) -> Self {
        Self {
            first: slot,
            bit: 0,
            len: 1,
            pair: None,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    fn join(left: Self, right: Self, bit: usize) -> Self {
        #[cfg(test)]
        super::boolean::tests::BRANCHES.with(|n| n.set(n.get() + 1));
        Self {
            first: left.first,
            bit,
            len: left.len + right.len,
            pair: Some(Arc::new([left, right])),
        }
    }

    pub(super) fn union(&self, other: &Self, cache: &mut Unions) -> Result<Self, Full> {
        cache.visit()?;
        let diff = self.first ^ other.first;
        if diff > 0 {
            let split = 1 << (usize::BITS - 1 - diff.leading_zeros());
            if split > self.bit.max(other.bit) {
                return Ok(if self.first < other.first {
                    Self::join(self.clone(), other.clone(), split)
                } else {
                    Self::join(other.clone(), self.clone(), split)
                });
            }
        }
        if self.bit < other.bit {
            return other.union(self, cache);
        }
        let Some(pair) = &self.pair else {
            return Ok(self.clone());
        };
        let [a, b] = pair.as_ref();
        Ok(if self.bit == other.bit {
            let right = other.pair.as_ref().expect("same split");
            if Arc::ptr_eq(pair, right) {
                return Ok(self.clone());
            }
            // Interleaved sets meet at every split, even when only one
            // path changed since the last union. Reuse all other paths.
            let key = (self.first & !(self.bit | (self.bit - 1)), self.bit);
            if let Some(([x, y], merged)) = cache.merged.get(&key) {
                if (Arc::ptr_eq(x, pair) && Arc::ptr_eq(y, right))
                    || (Arc::ptr_eq(y, pair) && Arc::ptr_eq(x, right))
                {
                    return Ok(merged.clone());
                }
            }
            let merged = Self::join(
                a.union(&right[0], cache)?,
                b.union(&right[1], cache)?,
                self.bit,
            );
            cache
                .merged
                .insert(key, ([Arc::clone(pair), Arc::clone(right)], merged.clone()));
            merged
        } else if other.first & self.bit == 0 {
            Self::join(a.union(other, cache)?, b.clone(), self.bit)
        } else {
            Self::join(a.clone(), b.union(other, cache)?, self.bit)
        })
    }

    /// Keep only the requirements another root still needs to meet.
    pub(super) fn without(&self, other: &Self, cache: &mut Unions) -> Result<Option<Self>, Full> {
        cache.visit()?;
        let diff = self.first ^ other.first;
        if diff >> 1 >= self.bit.max(other.bit) && diff != 0 {
            return Ok(Some(self.clone()));
        }
        if self.bit < other.bit {
            let pair = other.pair.as_ref().expect("split");
            return self.without(&pair[usize::from(self.first & other.bit != 0)], cache);
        }
        let Some(pair) = &self.pair else {
            return Ok(None);
        };
        let [a, b] = pair.as_ref();
        let (left, right) = if self.bit == other.bit {
            let other = other.pair.as_ref().expect("same split");
            if Arc::ptr_eq(pair, other) {
                return Ok(None);
            }
            (a.without(&other[0], cache)?, b.without(&other[1], cache)?)
        } else if other.first & self.bit == 0 {
            (a.without(other, cache)?, Some(b.clone()))
        } else {
            (Some(a.clone()), b.without(other, cache)?)
        };
        Ok(match (left, right) {
            (Some(a), Some(b)) => Some(Self::join(a, b, self.bit)),
            (a, b) => a.or(b),
        })
    }

    pub(super) fn reverse(&self, visit: &mut impl FnMut(usize)) {
        if let Some(pair) = &self.pair {
            pair[1].reverse(visit);
            pair[0].reverse(visit);
        } else {
            visit(self.first);
        }
    }

    /// All operands precede their placement in rank order. A subtree's
    /// three sums are final on its first use in this recurrence.
    pub(super) fn totals(&self, values: [&[u64]; 3], sums: &mut Sums) -> Sum {
        let Some(pair) = &self.pair else {
            return values.map(|v| v[self.first]);
        };
        let key = Arc::as_ptr(pair);
        if let Some(sum) = sums.branches.get(&key) {
            return *sum;
        }
        let sum = add(pair[0].totals(values, sums), pair[1].totals(values, sums));
        sums.branches.insert(key, sum);
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_counts_a_shared_operand_once_and_reuses_its_totals() {
        let edges = Arc::new(Edges {
            base: 2,
            next: vec![vec![1, 2], vec![3], vec![3], vec![]],
        });
        let members = Members::Walk {
            edges,
            root: 0,
            len: 4,
        };
        let values = [0, 0, 1, 2, 4, 8];
        let mut sums = Sums::default();
        for _ in 0..32 {
            assert_eq!(members.totals([&values; 3], &mut sums), [15; 3]);
        }
        assert_eq!(sums.scratch.walks, 1);
        assert_eq!(sums.roots.len(), 1);
        assert_eq!(sums.scratch.slots.len(), 4);
        let mut got = Vec::new();
        members.reverse(&mut sums.scratch, &mut |slot| got.push(slot));
        assert_eq!(got, [5, 4, 3, 2]);
    }

    #[test]
    fn overlapping_operands_are_summed_and_queued_once() {
        let values: Vec<_> = (0..64).collect();
        for step in 1..16 {
            let set = |start| {
                let mut cache = Unions::default();
                (start..64)
                    .step_by(step)
                    .map(Slots::one)
                    .reduce(|a, b| a.union(&b, &mut cache).unwrap())
                    .unwrap()
            };
            let mut cache = Unions::default();
            let selected = set(0)
                .union(&set(3), &mut cache)
                .unwrap()
                .union(&set(0), &mut cache)
                .unwrap();
            let want: Vec<_> = (0..64)
                .rev()
                .filter(|&n| n % step == 0 || (n >= 3 && (n - 3) % step == 0))
                .collect();
            let mut got = Vec::new();
            selected.reverse(&mut |i| got.push(i));
            assert_eq!(got, want);
            assert_eq!(selected.len(), want.len());
            assert_eq!(
                selected.totals([&values; 3], &mut Sums::default()),
                [want.iter().map(|&i| values[i]).sum::<u64>(); 3]
            );
        }
    }
}
