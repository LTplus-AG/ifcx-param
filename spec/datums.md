# Datums

Normative for v1.1. A datum is a named plane that ops are placed between, such as the left face of a
door or the underside of its head ([ADR 0002](../docs/adr/0002-declarative-core-and-datums.md)). It is
sugar over the expression graph: nothing is solved. Codes are in the [registry](error-codes.md).

- [The four forms](#the-four-forms)
- [In an expression](#in-an-expression)
- [Axis slots](#axis-slots)
- [Errors and identity](#errors-and-identity)
- [Labelled dimensions](#labelled-dimensions)
- [Later releases](#later-releases)
- [Decisions](#decisions)

## The four forms

`datums` maps an id, a name of the [shared namespace](grammar-and-lowering.md#lowering), to a datum: a plane
normal to the axis x, y or z of the object frame. Its signed offset is where it meets that axis. A datum has exactly
one of four forms, with no member of another beside it:

| Members | Axis | Signed offset |
|---|---|---|
| `plane`, `at` | `plane`, which is `x`, `y` or `z` | `at` |
| `offset`, `by` | that of the datum `offset` names | `offset + by` |
| `midpoint` | that of the two datums it names | `(a + b) / 2`, for `midpoint: [a, b]` |
| `mirror`, `about` | that of the two datums they name | `2 * about - mirror`: `mirror` reflected about `about` |

`at` and `by` are expressions, each a length. `offset`, `mirror`, `about` and the two names in `midpoint` are
the ids of datums, in any order of declaration. Every form also takes `label` and `description`, as other declarations do.

**At load** these are load errors: no form or more than one, at the datum; a member of the form that
is missing, or one of another form, at that member; a name that is no datum, at the member or at its place in
`midpoint`; two datums that are not normal to the same axis, at `midpoint` or at `about`; and a
cycle. Datums and derived values are one graph, so a cycle may run through both
([The graph](evaluation.md#the-graph)): the walk takes them together in id order and goes from each to those it reads, in id
order too, and the error is at the last one on the way when it returns to one of the way, at the datum or at the
`expr` of the derived value.

The offsets are computed as the expressions in the table, in binary64 and in the order written there, by the rules of
[Operators](types-numerics.md#operators).

## In an expression

A datum's name is its signed offset, a length, wherever a name may stand: in `derived`, `checks`, ops, ports,
properties and other datums. It has no fields. What reads a datum reads what the datum reads, so a property that reads one
bound to an instance-scoped input is an occurrence's, and `ifc.type` cannot read it
([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 63).

```json
"datums": {
  "left":  { "plane": "x", "at": { "q": "0", "u": "m" } },
  "right": { "offset": "left", "by": "= width" },
  "mid":   { "midpoint": ["left", "right"] }
}
```

## Axis slots

A datum in a slot of another axis is a load error at the member that holds it, `x` of a `block` or `origin` of a frame. The
slots are:

- a bound of a `block`: of its `x`, `y` or `z`;
- a component of the `origin` of an op's `at` or of a port's `frame`, and of an anchor's `point`: x, y, z in order;
- the plane of a `mirror`: its axis.

The rule is for a slot that holds a bare reference to a datum and nothing more. An expression that computes
with a datum, as `left + gap` or `-left`, is a length like any other, and so is one in a [profile](ops.md),
whose axes are not those of the object. The rule holds where the axes are those of the object frame: not
within an op whose `at`, or that of an op around it, has `axis`. The `origin` of such an `at` is itself outside it. An
op is tested where it stands in the document, not where a `place` or `mirror` draws it.

## Errors and identity

A datum is evaluated like a [derived value](evaluation.md#evaluation-order): once, on demand, outside every `repeat`. An
error in one takes effect at the first vertex in the canonical order that reads it, and its field path is
`#/datums/<id>/at`, `/by`, `/midpoint` or `/mirror`, by form. One that nothing reads has no effect.

Datums are in the evaluation projection of their definition without `label` and `description`
([Hashes and records](hashes-records.md)). A record does not hold them, and a [body key](hashes-records.md) holds the
inputs they read.

## Labelled dimensions

An `offset` whose `by` is a bare reference to an input is a labelled dimension: an editor MAY draw it
between the two planes, with a grip that sets the input. This changes nothing that is evaluated.

## Later releases

A frame datum, `frame`, and a plane in one, `in`, are 1.3; each is a load error before it. A 1.1 datum is a plane: an axis, where two
planes meet, has no form of its own.

## Decisions

Provisional 2027-01-01, in [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 59 unless another is named:

* **D1.** A datum has exactly one form, and a member of another form is an error, not ignored.
* **D2.** The order of operations in the table, which fixes the last bit of an offset.
* **D3.** The axis rule is for a bare reference only, and not within a turned frame. It can be loosened later, not tightened.
* **D4.** An axis datum has no form in 1.1. An op takes the two planes it is where they meet.
