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
pub(super) struct Sums(BTreeMap<*const [Slots; 2], Sum>);

pub(super) fn add(a: Sum, b: Sum) -> Sum {
    std::array::from_fn(|i| a[i].saturating_add(b[i]))
}

type Pair = Arc<[Slots; 2]>;

/// At each split remember the last two subtrees merged there. The
/// interval, independent of its contents, bounds this table to one entry
/// per possible split of the graph slots. Keep both allocations alive so
/// their addresses cannot be reused while the entry is present.
#[derive(Default)]
pub(super) struct Unions(BTreeMap<(usize, usize), ([Pair; 2], Slots)>);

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

    pub(super) fn union(&self, other: &Self, cache: &mut Unions) -> Self {
        let diff = self.first ^ other.first;
        if diff > 0 {
            let split = 1 << (usize::BITS - 1 - diff.leading_zeros());
            if split > self.bit.max(other.bit) {
                return if self.first < other.first {
                    Self::join(self.clone(), other.clone(), split)
                } else {
                    Self::join(other.clone(), self.clone(), split)
                };
            }
        }
        if self.bit < other.bit {
            return other.union(self, cache);
        }
        let Some(pair) = &self.pair else {
            return self.clone();
        };
        let [a, b] = pair.as_ref();
        if self.bit == other.bit {
            let right = other.pair.as_ref().expect("same split");
            if Arc::ptr_eq(pair, right) {
                return self.clone();
            }
            // Interleaved sets meet at every split, even when only one
            // path changed since the last union. Reuse all other paths.
            let key = (self.first & !(self.bit | (self.bit - 1)), self.bit);
            if let Some(([x, y], merged)) = cache.0.get(&key) {
                if (Arc::ptr_eq(x, pair) && Arc::ptr_eq(y, right))
                    || (Arc::ptr_eq(y, pair) && Arc::ptr_eq(x, right))
                {
                    return merged.clone();
                }
            }
            let merged = Self::join(
                a.union(&right[0], cache),
                b.union(&right[1], cache),
                self.bit,
            );
            cache
                .0
                .insert(key, ([Arc::clone(pair), Arc::clone(right)], merged.clone()));
            merged
        } else if other.first & self.bit == 0 {
            Self::join(a.union(other, cache), b.clone(), self.bit)
        } else {
            Self::join(a.clone(), b.union(other, cache), self.bit)
        }
    }

    /// Keep only the requirements another root still needs to meet.
    pub(super) fn without(&self, other: &Self) -> Option<Self> {
        let diff = self.first ^ other.first;
        if diff >> 1 >= self.bit.max(other.bit) && diff != 0 {
            return Some(self.clone());
        }
        if self.bit < other.bit {
            let pair = other.pair.as_ref().expect("split");
            return self.without(&pair[usize::from(self.first & other.bit != 0)]);
        }
        let pair = self.pair.as_ref()?;
        let [a, b] = pair.as_ref();
        let (left, right) = if self.bit == other.bit {
            let other = other.pair.as_ref().expect("same split");
            if Arc::ptr_eq(pair, other) {
                return None;
            }
            (a.without(&other[0]), b.without(&other[1]))
        } else if other.first & self.bit == 0 {
            (a.without(other), Some(b.clone()))
        } else {
            (Some(a.clone()), b.without(other))
        };
        match (left, right) {
            (Some(a), Some(b)) => Some(Self::join(a, b, self.bit)),
            (a, b) => a.or(b),
        }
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
        if let Some(sum) = sums.0.get(&key) {
            return *sum;
        }
        let sum = add(pair[0].totals(values, sums), pair[1].totals(values, sums));
        sums.0.insert(key, sum);
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_operands_are_summed_and_queued_once() {
        let values: Vec<_> = (0..64).collect();
        for step in 1..16 {
            let set = |start| {
                let mut cache = Unions::default();
                (start..64)
                    .step_by(step)
                    .map(Slots::one)
                    .reduce(|a, b| a.union(&b, &mut cache))
                    .unwrap()
            };
            let mut cache = Unions::default();
            let selected = set(0).union(&set(3), &mut cache).union(&set(0), &mut cache);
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
