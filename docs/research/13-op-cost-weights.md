# 13: Op cost weights

Date: 2026-12-22. Where the [op weights](../../spec/limits.md#op-weights) of `limitCost` come from
(Annex C items 16, 22 and 114). The bench is
[rust/op-bench](../../rust/op-bench/README.md).

## Bottom line

- **The weights** run from 1 for a `group` to 1339 for the profile `circleHollow`. Before, every op
  weighed 1.
- **`limitCost` stays 10,000,000.** With these weights it stops round solids at 0.95 to 1.0 million
  vertices, about where `limitOutput` stops them. Every example loads.
- **`difference` and `union` weigh 1.** That is the evaluator's part. The bench calls no kernel.
- **A placed `use` pays for what it reads again**: inputs, data packages and members of a slot value.
  `limitValueBytes` bounds how long they are.
- **Step 4 can take about 6 seconds** at `limitNodeOps`. Naming the slot key of a failed charge adds about 2
  seconds at most, since it stops where the slot values times the ops pass 1,000,000.

**A second run**, on the same day, measured the four weights that were open: a circle got 32 points in place of
16 (Annex C item 14), and the bench got cases for the booleans. [Below](#the-second-run) it has its own section.
The other sections are as first measured, with 16 points.

## Method

The bench builds the crate to wasm and counts the instructions it executes in wasmtime. A second run
gave exactly the same counts. Native times are only a rough check, since other work shared the machine.

An op is measured inside a `repeat`, as the slope between two sizes, so what a document costs once
drops out. The slopes between other sizes differ from it by at most 3 % for the ops of the first run and
3.4 % for those of the second: that is how well a weight is known, about 3 %.

One unit is 4,000 instructions, about one expression node that reads a length: adding two lengths
took 3,507 a node, reading an input 4,179. Other nodes took from 897 (a literal) up, so Cost charges
a cheap node too much.

The weight of an op is its count, less 1,023 for the iteration, in units, less one unit for each of its
expression nodes, rounded and at least 1. For `use` the 10,683 of an iteration with a key, whose three
nodes are the key's, come off instead.

Measured: commit `cc6f951ba3`, rustc 1.93.0-nightly (b6d7ff3aa 2025-11-14).

## Results

| Case | Nodes | Instructions | Units less nodes | Weight |
|---|---|---|---|---|
| `group` | 0 | 1,313 | 0.1 | 1 |
| `switch` | 1 | 6,123 | 0.3 | 1 |
| `repeat` of one iteration | 1 | 4,395 | below 0 | 1 |
| `use` of an empty definition | 3 | 61,469 | 12.7 | 13 |
| `block` | 9 | 233,673 | 49.2 | 49 |
| `mesh` of 8 points | 1 | 281,014 | 69.0 | 69 |
| `extrude` of a `rectangle` | 6 | 302,373 | 69.3 | 1 + 68 |
| `extrude` of a `rectangleHollow` | 7 | 596,336 | 141.8 | 1 + 141 |
| `extrude` of a `circle` | 5 | 1,359,243 | 334.6 | 1 + 334 |
| `extrude` of a `circleHollow` | 6 | 2,610,166 | 646.3 | 1 + 645 |
| `extrude` of a `polygon` of 4 points | 14 | 279,087 | 55.5 | 1 + 55 |
| `revolve` of a `rectangle` by 90 deg | 6 | 1,533,402 | 377.1 | 309 + 68 |

## The second run

Measured: commit `286ec759a9`, the same compiler. The iteration took 1,047 instructions.

| Case | Nodes | Instructions | Units less nodes | Weight |
|---|---|---|---|---|
| `extrude` of a `circle` | 5 | 2,699,485 | 669.6 | 1 + 669 |
| `extrude` of a `circleHollow` | 6 | 5,384,273 | 1339.8 | 1 + 1339 |

A boolean consumes its operands, and Cost charges each of them by itself. So its weight is what the case
takes more than its blocks alone:

| Case | Instructions | The blocks alone | Difference, units | Weight |
|---|---|---|---|---|
| `union` of 1 block | 251,123 | 235,023 | 4.0 | |
| `union` of 2 blocks | 303,626 | 474,460 | below 0 | 1 |
| `difference` of 2 blocks | 303,933 | 474,460 | below 0 | 1 |
| `union` of 3 blocks | 355,057 | 711,576 | below 0 | |
| `difference` of 3 blocks | 355,362 | 711,576 | below 0 | |
| `union` of a block and a `union` of 2 | 365,139 | 711,576 | below 0 | |

- **Why below 0:** most of what a `block` costs is writing its mesh, about 195,000 of 235,000 instructions. An
  operand is not written, only the result, here one box.
- **A `union` of one block** needs no kernel and saves nothing. It takes 4 units and pays 2, its weight and one for the name
  in its `of`, beside 58 for its block and the block's nodes.
- **A larger result** costs more to write than the box of the stub. `limitOutput` bounds it.

With these weights 14,880 extruded circles or 7,446 extruded `circleHollow` fit in `limitCost`, 982,080 and
953,088 vertices. The railing weighs about 2,860,000 units.

The ops whose weights were not open came out as before, but for `revolve`: 378.4 units with its `rectangle`,
where the first run gave 377.1. That is 310 in place of 309. The weight stays, as the difference is far less than the 3 %
to which a weight is known.

## What the weights miss

- **Points.** Baking costs 24,000 to 49,000 instructions a point. A weight is that of the cheapest form
  measured. A full turn of a rectangle costs 3.7 times a turn of 90 deg, a `polygon` of 64 points 26
  times one of 4, a mesh of 200 points 25 times one of 8. `limitOutput` bounds these.
- **The profile of a `revolve`.** The weights of `revolve` and its profile add, but the work multiplies:
  a circle turned by 90 deg took 6,602,039 instructions, 1,651 units, and weighs 643. `limitOutput`
  bounds this too.
- **A shared `use`.** It took 61 units and weighs 13, as any other `use`.
- **Text that a binding passes to a shared `use`.** The body key hashes it, about 220 instructions a
  character by the default measured below. Cost charges the binding's nodes only, and
  `limitValueBytes` bounds the text.
- **Memory.** Cache misses are not counted, and a bulk copy counts as one instruction.

## The limit

10,000,000 units are 4 × 10^10 instructions. By the native times that is about 2 seconds of baking
solids, and about 10 seconds of adding lengths.

| Solid, with the fewest expression nodes | Solids within `limitCost` | Vertices |
|---|---|---|
| `extrude` of a `circle` | 29,673 | 1,008,882 |
| `extrude` of a `circleHollow` | 15,408 | 986,112 |
| `revolve` of a `rectangle` by 90 deg | 26,315 | 947,340 |
| `extrude` of a `rectangle` | 138,888 | 1,111,104 |
| `block` | 192,307 | 1,538,456 |

So round solids reach `limitCost` about where they reach the 1,000,000 vertices of `limitOutput`, and flat
ones reach `limitOutput` first. The two differ in one way: `limitCost` counts the `max` of a `repeat` at
load, `limitOutput` what an instance bakes. A definition with a `max` far above what its instances use
can therefore fail to load.

The dearest v1.0 example weighs 2,248 units (`splitter-silencer`). The four v1.0 examples took 2,300 to
12,300 instructions a unit. The dearest preview is the railing with 1,523,647, 15 % of the limit, because
of the `max` of its nested repeats.

## What a placement reads again

The price of an entry is what one more takes for each placement of its definition, over 100 placements,
rounded to a whole unit as a weight is.

| Entry | Instructions, shared | Not shared | Price |
|---|---|---|---|
| input | 3,695 | 0 | 1 |
| input with an id of 250 characters | 70,785 | | 1 |
| input with a default of 1,000 characters | 223,680 | 0 | 1 |
| `use` op that no iteration reaches | 7 | 3 | 0 |
| `group` that no iteration reaches | 0 | | 0 |
| the same one definition further down | 3 | | 0 |
| inline table and an op that looks it up | 16,180 | | 0 |
| data package and an op that looks it up | 61,964 | | 11, the 45,784 more than inline |
| input and the slot value member that sets it | 15,256 | 7,878 | 1 + 3 |
| the same with a value of 1,000 characters | 239,611 | 15,092 | 1 + 3 |
| inline table that compares one input, 1 row | | 971 | 1 + 1 |
| the same with 100 rows | | 2,573 | 1 + 1 |
| the same with 8 inputs and 100 rows | | 10,805 | 1 + 8 |
| input that the `use` sets | | 5,926 | 1, and its nodes |
| the same, compared by a table of 1 row | | 10,444 | 1 more |
| the same, compared by a table of 1,000 rows | | 10,846 | 1 more |

- **A placement that is not shared** costs far less, and nothing for an input. It pays the same, as the
  rule covers every placed `use` ([Annex C](../spec-sketch.md#annex-c-open-items) item 142).
- **A table that checks the values of a `use`** takes 1,000 to 2,600 instructions, and each input it compares
  1,200, where many tables compare the same input, to 4,900, where one table compares 400 inputs. The rows hardly
  count, since the crate finds the row through an index. An input is 1 unit. A table is less than half a unit with one row. It
  counts 1 all the same, because a definition can hold many tables and a price of 0 would let them pass any limit.
  These rows were measured later than the others, on 2026-12-22 (Annex C item 153).
- **Text has no price.** A shared placement writes and hashes it, about 220 instructions a byte.
  `limitValueBytes` allows 16 MiB of that for an instance, 3.7 × 10^9 instructions, about a second, wherever the
  text comes from. A price in Cost would miss what a binding passes, whose length load does not know.
- **A slot value is read once** for all uses of its slot. The numbers for a member are from before that,
  when each use read its members again.
- **Ops that no iteration reaches** cost nothing. The crate finds once, at load, what a body key reads.

## The walks of step 4

The walks of load and step 4 visit use sites that Uses does not count, such as those in a `repeat` of
`max` 0.

| Work | Instructions |
|---|---|
| Load, for each use site | 263,000 |
| Step 4, for each use site of the root | 0 |
| Step 4, for each slot value in effect | 103,000 |
| Step 4, for each use site of each slot value's definition | 3,000 |

The last row multiplies the slot values by the sites of their definitions. `limitUseCount` on the nodes,
`limitNodeOps` and `limitSlotBytes` bound it (Annex C item 141).

On 64 nodes, one more entry of a kind in each took:

| Entry | Instructions for each node and entry | 1,000,000 of them |
|---|---|---|
| `group` | 970 | 1.0 × 10^9 |
| `use` | 5,100 | 5.1 × 10^9 |
| slot input with a default | 13,800 | 1.4 × 10^10 |
| the same with ids of 250 characters | 21,600 | 2.2 × 10^10 |

So step 4 takes up to about 6 seconds natively, at the speed of adding lengths, for an instance at
`limitNodeOps`.

**A failed charge costs more.** To name the slot key at fault, step 4 measures the nodes again without each
key, only the quantity whose limit failed. With 64 keys on 64 nodes that took:

| Entry | Instructions for each node, entry and key |
|---|---|
| `use` that no iteration reaches | 1,700 |
| use of a slot | 2,200 |
| use of a slot with an id of 250 characters | 8,000 |

The last two are estimates from what the smallest case took in all. The work grows with the keys
times the ops. So a charge names a key only where the slot values given times the ops are at most
1,000,000, which takes at most 8 × 10^9 instructions, about 2 seconds. An instance with 100 slot values and 10,000 ops still gets its key.

## Questions to the maintainer

Decided 2026-12-22: both as recommended.

1. **The least an iteration counts**: at least 1 in all, as now (Annex C item 114), or 1 beside its key
   and body, so `max` × (1 + N(`key`) + Cost(`body`))? Recommended: as now. The other changes the Cost of every `repeat`.
2. **Points in the weights**: charge a `polygon` by its points and a `revolve` by its profile?
   Recommended: no, as long as `limitOutput` bounds them.
