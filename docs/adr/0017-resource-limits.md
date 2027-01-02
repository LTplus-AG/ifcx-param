---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# Resource profile

**Release:** v1.0. Expression and structure limits are written in
[spec/limits.md](../../spec/limits.md) (M0 deliverable 12), with the measured
[op weights](../../spec/limits.md#op-weights) and the [watchdog
values](../../spec/limits.md#watchdogs-and-per-file-limits).

## Context and Problem Statement

Definitions come from manufacturers and arrive inside project files, so evaluators run
untrusted input in browsers, servers and CI. A cost bound over nested `repeat` `max`
values leaves many paths unbounded: string growth, author-chosen list `max`, large tables,
deep ASTs, booleans whose intermediate work dwarfs their result, nested definitions that
fan out, large strings and meshes read from files, and federated edits that stale many
bodies at once. References inside a file can form cycles or fan out exponentially, so any
walk over them needs a depth cap, a visited set and a work budget to terminate on hostile
input.

## Considered Options

* A normative profile of fixed ceilings, each with a conformance case
* Implementation-defined limits
* Only the static `repeat` cost bound

## Decision Outcome

Chosen option: "normative profile", in two kinds. The table, with each limit's counting rule, is
in [Expression and structure limits](../../spec/limits.md#the-table). Each deterministic limit has an
error code in the [registry](../../spec/error-codes.md#resource-limits). v1.0 is released with these numbers,
and boundary vectors cover the limits whose cases fit in a vector file
([Vectors](../../spec/limits.md#vectors)).

* **Semantic counters** cover intake, load (with the `use` walks), evaluation and expansion. They are
  meant to be deterministic: every conforming evaluator would count them the same way.
  The table's Checked column gives each limit's kind of error; an evaluation error leaves
  the instance **failed**, and each error gets a specified error code. A load error never
  depends on a node's values, so a slot candidate is charged per instance
  ([step 4](../spec-sketch.md#steps)). A supplied mesh whose digest, computed from values, is unresolved
  is the one exception: `meshUnresolved`, of kind `load` ([E2](../../spec/evaluation.md#decisions)).
  Amended 2026-12-07 (maintainer): a digest chosen by value that is not on the pin list is
  `meshUnresolved` too, checked at step 6, and only the instance that places the mesh is not
  evaluable; a literal digest not on the list, even in an untaken branch, is `notPinned` at load (item 51). A *per-file limit* that is exceeded leaves the remaining
  instances, the one being evaluated included, **pending**. Each semantic counter gets a
  conformance case. Which instances are pending after a per-file limit depends
  on evaluation order, so those limits are tested at file level only ([Annex C](../spec-sketch.md#annex-c-open-items) item 64).
  Amended 2026-12-07 (maintainer): top-level instances evaluate in node path order, so the pending
  set is reproducible; generated children keep their evaluation order, index order for a `repeat`, and count towards the per-file instance limit; a shared child's
  generated children are evaluated in index order at its first use site in definition order within each top-level
  instance, and a later site there reuses them only when everything the child reads (values, slot
  values, context bindings such as `handedness`) is identical to the first site's; every site
  that places them counts towards the per-file instance and vertices-baked limits, reused or not; a flex case a per-file
  limit interrupts gives no result (item 64).
  Amended 2026-12-18 (maintainer): a reused placement also charges the per-instance limits
  (`limitLookup`, `limitRecords`, `limitOutput`) at every use site, so reuse is never visible in a
  result (item 64). Decided 2026-12-22 (maintainer): so do `limitFrames`, `limitRecordText` and
  `limitValueBytes`, added since (items 144 and 158 to 160).
* Clarified 2026-12-11 (maintainer). Per-instance limits sum over the top-level instance
  and all expanded uses, including shared children. File-wide accounting belongs to whole-file
  evaluation.
* **Watchdogs** cover peak memory, kernel work and wall time. They are implementation
  limits and are not conformance-tested: a per-instance watchdog that fires leaves the instance
  **pending**, never failed. The per-file wall time stops evaluation like a per-file limit.

Amended 2026-12-22 (maintainer): v1.0 is released with the numbers as they are. A later release can raise a
limit, a per-file one included, or lower a price in Cost, and never does the reverse. The numbers are chosen
and not calibrated on real content; the op weights are measured. `difference` and `union` weigh 1, for the
evaluator's own part; no weight counts the kernel's work, which the kernel-steps watchdog and `limitOutput`
bound. The values of the [watchdogs](../../spec/limits.md#watchdogs-and-per-file-limits) for kernel steps and wall
time are placeholders and can change at any time. Decided 2027-01-01 (maintainer): the format prescribes no number
for memory, and each program sets its own.
M0 adds four load limits the first table lacked: digits of a numeral or a `q`,
names in one unit string, the magnitude of a dimension exponent, and a `repeat`'s `max`
([Annex C](../spec-sketch.md#annex-c-open-items) items 111 to 114). Amended 2026-12-07
(maintainer): those four limits and the M0 table rows are decided as
[Limits](../../spec/limits.md#decisions) states (`limitDigits` stays 400; items 111 to 115);
per-op cost weights are calibrated in M1a (item 22). Decided 2026-12-22 (maintainer): the
[op weights](../../spec/limits.md#op-weights) are counted in wasm instructions, which a second run
repeats exactly, and not timed, so a shared machine can measure them
([research note 13](../research/13-op-cost-weights.md)).

Ruled 2026-12-18 (maintainer): field paths, use sites and messages are built from names, so names
are bounded where they enter. A name in a definition or data package has at most 256 characters,
else the document has the load error `limitName`, and a load report holds at most 1,000 errors, with
the total, each path at most 4,096 characters
([L6 and L7](../../spec/limits.md#decisions), items 122 and 123). Charging path text at each place
that copies a name was tried and dropped: every new copy needed its own charge. The memory
[watchdog](../../spec/limits.md#watchdogs-and-per-file-limits) covers what the limits leave open.

In 1.1 [`limitDrawn`](../../spec/limits.md#counting-placed-ops) allows 1,000,000 units per definition
to resolve what each distinct placement target draws with it (Annex C item 4). Loading checks even
a body with zero iterations. Its placements add nothing to Cost, yet every boolean reference there
must be resolved. Each walk counts the ops it visits and all their boolean operand names.
The entries share one count. The load report lists this code after the five step 4 charges at
the same path. Step 4 uses the lists already found and does not charge this limit again.

Decided 2026-12-22 (maintainer): booleans nest at most 256 deep
(`limitBooleanDepth`, item 127), `limitRecords` counts every record a boolean holds, each copy
before it is made (item 125), and `limitOutput` counts the operands' meshes and every result the
kernel returns (item 133). The reference evaluator can hold about three times what `limitOutput` counts
at once: a result, the baked mesh it is copied to and the old buffer while that grows. That is up to
about 400 MB of triangles and 72 MB of points, without the kernel's own memory, which the memory
watchdog has to cover.

Decided 2026-12-22 (maintainer, item 141): the work an instance causes is bounded
before it is done. Three bounds do that.

* `limitSlotBytes` bounds the slots by path in the body keys of an instance. It counts bytes and not
  paths, since a path grows with its names, up to eight ids of 256 characters, and with slot values
  nested in the instance's, about 30 deep in a file within `limitStructure`. At 16 MiB the `Body` and
  `Clearance` keys take about 63 MB at worst, with short paths, and hashing one takes 17 MB more. Real
  content stays far below: 1,000 uses of a definition with ten slots take about 1 MB.
* `limitUseCount` bounds the nodes of step 4 too. Every other count comes after the nodes exist, so this
  one is checked before each is added.
* `limitNodeOps` bounds what those nodes hold. The walks go over every op of every node, so it counts all
  that a walk goes over, not the uses alone. At the limit step 4 takes up to about 6 seconds on the
  test machine ([research note 13](../research/13-op-cost-weights.md)).

A failed charge of step 4 names its slot key only where the slot values given times those ops are at most
1,000,000. Finding the key goes over the ops again for each slot key, so the product bounds the time, to
about 2 seconds on the test machine. An instance with many slot values and few ops still gets its key.

Provisional 2027-01-01 (item 212): `limitCutWork` bounds the work a kernel is given to cut a host in 1.1, before the first call.
Neither the kernel-steps watchdog nor `limitOutput` does: a watchdog leaves a host pending on one machine and not on another, and a few hundred
triangles of openings over each other can take minutes. It is a count and promises no time. The count is made of what every evaluator has, the triangles and boxes of the operands, and not of
what a kernel reports, so it is the same with every kernel. Its number comes from times of one kernel.
A sum per file bounds the hosts together, like the other numbers per file: the hosts beyond it are pending.

These bounds do not cover what each placement of a `use` reads again: the inputs and the data
packages of its definition, and the members of its slot value. `limitCost` counts them, for a shared
placement and for any other (item 142). It does not count how long they are: `limitValueBytes` does, where
a shared placement writes them.

Decided 2026-12-22 (maintainer, item 144): `limitValueBytes` bounds the values of
shared children. Each placement writes and hashes them, so their length is work and storage.
`limitCost` cannot charge for it, since it is counted before a string has a length. So the bytes are
added up while the instance evaluates, each placement before its values are written. 1,000 placements
with 1 KB of values each take 1 MB. A file may count 100 times the instance limit over all its instances
and flex cases, 1,677,721,600 bytes, as it may 100 times `limitCost` and `limitLookup`.

Decided 2026-12-22 (maintainer, item 145): `limitString` bounds the node path or URI
of a material as it bounds any string an expression reads, since each procedural record holds a copy.
A record's other strings are bounded already: `part` and the names in `path` by `limitName`, a mesh
`digest` by its form. How deep a `path` goes, and the copies together, are what `limitRecordText` bounds.

Decided 2026-12-22 (maintainer, item 158): `limitFrames` bounds the frames that place
records and shared children, so that the work an instance causes is bounded before it is done.

* 64 frames on one record or placed shared child bound what step 7 does for each vertex. The definitions in
  this repository, but those that test the limit, have at most 3.
* 250,000 frames per instance bound the record form, which lists the frames of each record on it. That is
  three on each of 83,000 records. The number can be raised after v1.0.

A file needs no number of its own, as it does for the values of shared children. A frame is made where an
`at` evaluates, and Cost counts the op and its expressions. A vertex passes at most 64 frames, and the
vertices baked are bounded. A run over a file need not write the record form.

Decided 2026-12-22 (maintainer, item 159): `limitRecordText` bounds the text on the
records of an instance, the values of `path`, `material` and `part`, to 32 MiB, so that the work an instance
causes is bounded before it is done. `limitRecords` counts records, not how long their strings are. The
records in the vectors of `records.json` have about 50 bytes of it each. At 100,000 records the
number leaves 335 bytes for each.

A record is counted in one place, whichever op or copy makes it, so its text has one charge as well.
A file needs no number of its own. Cost bounds the ops that make records, per instance and per file, and
copying the text of an instance at the limit is work of the order that the Cost of such an instance stands
for. Records can be dropped after each instance, and a run over a file need not write the record form.

Decided 2026-12-22 (maintainer, item 160): `limitValueBytes` also counts the keys of
`uses` and `packages`. The preimage holds each as text, and a key is as long as the use sites and repeat keys
above it. The values of shared children are charged for the same reason and at the same point, so the
keys draw on the same number, per instance and per file. A real use site has some tens of bytes, so the 4,096
uses that `limitUseCount` allows take less than 1 MB. No digest changes.

Intake caps apply before parsing, canonical hashing, composition or upload. An over-limit
payload is not rendered, even as fallback. A load or evaluation error shows the stored baked
body with a diagnostic. Two mechanisms are distinct: **preflight ceilings** reject input from
its declared sizes before work starts (a semantic counter, with the outcome given above);
**watchdog cancellation** stops work already running (pending). Implementations would need
cancellable meshing and tested memory and time controls; none exists yet.
Nested definition walks use a chain check with a memo of finished nodes, the depth cap and
an expansion charge for every `use` occurrence
([recurrence](../../spec/limits.md#the-static-recurrence)); `limitUseCount` and `limitNodeOps` bound
the walks' work in step 4 ([L4](../../spec/limits.md#decisions)). When a per-file limit is
exceeded during federated re-evaluation ([0006](0006-always-baked-geometry.md)), the remaining
instances are pending as above, never silently current. Per-op weights are published with the
profile.

The other limits are in the [limit table](../../spec/limits.md#the-table);
mesh validity is not a limit and is stated under [Hashes](../../spec/hashes-records.md).

A catalog larger than the table limits is split into several data
packages for the same definition, each under the limits. The splitting rule is in the
[spec sketch](../spec-sketch.md#tables-and-data-packages); its thresholds are those of the table.

### Consequences

* A definition that exceeds a semantic counter would fail with the same error code in
  every conforming evaluator, once the counters and cases are specified.
* A watchdog result depends on the machine, so it never decides conformance.
* Some legitimate large content, such as a long curtain wall or a large
  fitting class, may hit a limit and need splitting until the profile is revised.

### More Information

Related: [0003](0003-expression-language-units-and-geometric-types.md),
[0010](0010-composition-iteration-and-generated-identity.md),
[0011](0011-versioning-distribution-and-resolution.md),
[spec sketch](../spec-sketch.md#evaluation-and-errors), [Expression and structure
limits](../../spec/limits.md) (decisions L1 to L7, Annex C items 111 to 115, 122, 123, 125, 127 and 141).
