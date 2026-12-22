# Op cost bench

Measures what each op of a definition costs to evaluate and bake. The weights in
[`spec/limits.md`](../../spec/limits.md#op-weights) come from it;
[research note 13](../../docs/research/13-op-cost-weights.md) shows how.

```sh
bash rust/op-bench/run.sh
```

It builds the crate to wasm, runs it in wasmtime and counts the instructions executed, as fuel. The
same wasm gives the same count on every run and machine; `run.sh` runs twice and fails if the counts
differ. The two runs go side by side and take a few minutes with the build. A new compiler or a change
to the crate changes the counts, so say which commit and compiler a weight comes from. Bake calls no
kernel: no case holds a `difference` or `union`.

A row is the slope between two sizes of one document: 80 and 160 iterations of a `repeat` over the
op, or 20 and 40 of a `revolve`. It leaves out what the document costs once, and the smaller sizes show whether the cost grows
faster than the count. The examples run whole, and so do two
outlines that spend most of the kernel steps in the second search of
[ear clipping](../../spec/ops.md#cap-triangulation).

Two more tables cover what the weights leave out. One has what each placement of a definition reads
again, such as an input, over 100 placements. The other has the walks of load and step 4, among them an
instance with 32 slot keys whose charge fails.

The count misses:

- cache misses and branch misprediction, so ops that touch much memory cost more than counted;
- the real price of an instruction: a division counts as much as an addition;
- bulk copies: `memory.copy` and `memory.fill` count as one instruction, whatever they move;
- allocation outside the crate: the wasm allocator is counted, growing the memory is not;
- a kernel, which `difference` and `union` will need.

The second table has native times, as a rough check. They move with whatever else the machine does,
and no weight comes from them.

The bench is a workspace of its own, so the published crate and its lockfile do not know wasmtime.
CI does not run it.
