---
status: draft
date: 2026-12-04
decision-makers: Louis Trümpler
---

# Resource profile

**Release:** v1.0. Expression and structure limits are written in
[spec/limits.md](../../spec/limits.md) (M0 deliverable 12); kernel weights and watchdog values follow
in M1a.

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
error code in the [registry](../../spec/error-codes.md#resource-limits). The numbers are provisional
and boundary vectors cover the limits whose cases fit in a vector file
([Vectors](../../spec/limits.md#vectors)).

* **Semantic counters** cover intake, load (with the `use` walks), evaluation and expansion. They are
  meant to be deterministic: every conforming evaluator would count them the same way.
  The table's Checked column gives each limit's kind of error; an evaluation error leaves
  the instance **failed**, and each error gets a specified error code. A load error never
  depends on a node's values, so a slot candidate is charged per instance
  ([step 4](../spec-sketch.md#steps)). A mesh whose placement or digest depends on values is an open
  exception ([E2](../../spec/evaluation.md#open-items)). A *per-file limit* that is exceeded leaves the remaining
  instances, the one being evaluated included, **pending**. The draft proposes a conformance
  case for each semantic counter. Which instances are pending after a per-file limit depends
  on evaluation order, which is not fixed, so those limits are tested at file level only ([Annex C](../spec-sketch.md#annex-c-open-items) item 64).
* **Watchdogs** cover peak memory, kernel work and wall time. They are implementation
  limits and are not conformance-tested: a per-instance watchdog that fires leaves the instance
  **pending**, never failed. The per-file wall time stops evaluation like a per-file limit.

All numbers are provisional. Expression and structure limits have counting rules and provisional
numbers from M0 and are calibrated on real content before they freeze; kernel weights and watchdog
values follow in M1a. M0 adds four load limits the first table lacked: digits of a numeral or a `q`,
names in one unit string, the magnitude of a dimension exponent, and a `repeat`'s `max`
([Annex C](../spec-sketch.md#annex-c-open-items) items 111 to 114).

Intake caps apply before parsing, canonical hashing, composition or upload. An over-limit
payload is not rendered, even as fallback. A load or evaluation error shows the stored baked
body with a diagnostic. Two mechanisms are distinct: **preflight ceilings** reject input from
its declared sizes before work starts (a semantic counter, with the outcome given above);
**watchdog cancellation** stops work already running (pending). Implementations would need
cancellable meshing and tested memory and time controls; none exists yet.
Nested definition walks use a chain check with a memo of finished nodes, the depth cap and
an expansion charge for every `use` occurrence
([recurrence](../../spec/limits.md#the-static-recurrence)); a bound on the use sites and step 4
nodes the walks expand is open ([L4](../../spec/limits.md#open-items)). When a per-file limit is
exceeded during federated re-evaluation ([0006](0006-always-baked-geometry.md)), the remaining
instances are pending as above, never silently current. Per-op weights are published with the
profile.

The other limits are in the [limit table](../../spec/limits.md#the-table);
mesh validity is not a limit and is stated under [Hashes](../spec-sketch.md#hashes).

A catalog larger than the table limits is split into several data
packages for the same definition, each under the limits. The splitting rule is in the
[spec sketch](../spec-sketch.md#tables-and-data-packages); its thresholds are provisional
like the rest of the profile.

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
limits](../../spec/limits.md) (open items L1 to L5, Annex C items 111 to 115).
