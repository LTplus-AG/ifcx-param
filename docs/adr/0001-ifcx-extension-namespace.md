---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# Optional IFCX extension "ifcx-param" under the neutral prefix `ifcxparam::`

**Release:** v1.0.


## Context and Problem Statement

Where does the standard live, who governs it, and what do its IFCX keys look like? IFCX is alpha and
its public repository holds preliminary examples; its procedural geometry, units and override
semantics are not settled; the related IFC5 drafts are listed in the
[proposal](../proposal.md#relation-to-existing-work). Our own position, not a buildingSMART one, is
that parametrics fits best as an optional domain extension ([research
05](../research/05-ifcx-ifc-parametrics.md)). By code reading at commit 1a63082, the reference
validator rejects keys without a schema, keeps the last schema per key when it federates, and does
not check integers, array bounds or references; the alpha reference viewer fetches import URLs
without integrity checks. A successful load does not test conflicting schemas. As an IFCX contributor, my position is that
"the last layer wins" for two schemas of one key, and that a property the stock schemas lack takes
a publisher key. Neither is a decision of the IFCX group, and the group has published no statement of either;
the validator behaviour above is observed in code, not documented as intended.

## Decision Drivers

* Do not block on, or block, IFCX core.
* Show an implementation outside ifc-lite before any formal submission.
* Readers that ignore the extension must still display the stored geometry.
* Files must pass the reference validator with nothing fetched at load.

## Considered Options

* Extension published from ifc-lite under the neutral prefix `ifcxparam::`, proposed to buildingSMART once the
  conditions [before a formal submission](../proposal.md#before-a-formal-submission) are met
* The `ifcx::param` prefix from day one
* Inside the buildingSMART IFC5 process from day one
* Independent foundation and spec, IFCX as one carrier

## Decision Outcome

Chosen option: "extension from ifc-lite under the neutral prefix `ifcxparam::`". The standard is
called "ifcx-param", and every key uses `ifcxparam::`. LTplus-AG controls that namespace and its migrations until the submission to
buildingSMART in M6 (amended below); registration and compatibility after that are to be decided
with buildingSMART. The extension is optional: a reader that ignores it can display
the stored meshes.

Open, to decide with buildingSMART: who is the authority for the core and generated schemas; how
two publishers' or two versions' claims on one key are resolved beyond "the last layer wins"; who
owns a key migration; and how a property the stock schemas lack, keyed under a publisher prefix
(the elbow's nominal diameter), would enter the stock schemas.

Amended 2026-12-07 (maintainer): until the buildingSMART submission (M6), LTplus-AG, through this
repository, controls the `ifcxparam::` prefix and its migrations; a key rename migration ships with
the M6 proposal ([Annex C](../spec-sketch.md#annex-c-open-items) item 11). The questions above stay
open for the submission.

Keys ([spec sketch](../spec-sketch.md#ifcx-carrier)):

* A definition id is `<dns-name>/<path>`. Its `definitionKey` is derived, never chosen:
  reversed DNS labels joined by `.`, then `::`, then the path segments joined by `.`
  (`example.org/windows/casement` gives `org.example::windows.casement`).
* Per-definition key families: `ifcxparam::value::<definitionKey>::<inputId>`,
  `ifcxparam::slot::<definitionKey>::<inputId>` and, from v1.1,
  `ifcxparam::bind::<definitionKey>::<contextName>`.
* Fixed keys: `ifcxparam::ref`, `row`, `catalog`, `classification`, `ifc`, `derived`, `baked`,
  `bakeProfile`, `definition`, `mesh`, `stale`. The **core schema**, published once by ifcx-param, covers
  them; one `derived` schema serves every role, with role-specific members optional and
  per-role requirements checked by the extension. The **generated schema** covers one definition's
  value, slot and bind keys. Enum values are member ids typed `String`; membership is checked
  against the pinned definition. Since an input's type is fixed for its id, every version of a
  definition generates the same schema for a key in one version of the projection, and appending enum members changes nothing in it.
* **Schemas in files.** A file inlines every schema it uses, the stock `bsi::` and `usd::` ones
  included, so a single-file load validates it with nothing fetched. A file's `imports` is empty;
  a non-empty `imports` is a validation error, and an offline or pinned loader never follows an
  import URL ([IFCX carrier](../spec-sketch.md#ifcx-carrier)). When two layers inline different
  schemas for one key, the last layer wins. A property the stock schemas lack takes a publisher
  key, never `bsi::`. A validator that knows ifcx-param regenerates the core
  and generated schemas from the pinned definitions and reports a validation error when an inline
  copy differs from every published version.
* **Core and generated schemas, version 1.** The core schema is published as
  [core-1.ifcx](../../spec/schemas/core-1.ifcx), the generated-schema projection as
  [generated-1.json](../../spec/schemas/generated-1.json)
  ([Wire schemas](../../spec/wire-schemas.md#core-schema)). An inline copy differs when it is a
  different JSON value; member order and whitespace do not count. Byte-for-byte comparison was
  rejected because a file's layout is the writer's choice and says nothing about the schema.
* **Later versions** ([Annex C](../spec-sketch.md#annex-c-open-items) item
  135). IFCX has no quantity kind for volume flow or voltage, so version 1 describes both as a plain
  `Real`, and a kind added later must not make old files invalid. A published version is never edited; a
  change is a new file. A descriptor equal to any published version is valid, and no version number is
  stored. For `volumetricFlow` and `voltage` only, version 1 plus a `quantityKind` is valid with a lint
  warning, since a v1.0 reader in use can learn no new rule. An empty kind, or one that version 1 gives
  another type, is an error, since it is certainly wrong and a general viewer would show the wrong unit.
  The core schema has no such rule: an unknown member of the derived record can carry meaning. A writer
  inlines the newest version it knows; in a file meant for v1.0 readers, version 1 of both schemas or an
  input's descriptor that the kind rule accepts. The pinned definition gives an input's type, never the
  descriptor ([Schema versions](../../spec/wire-schemas.md#schema-versions)). Rejected: leaving the two
  without a kind for good, since general IFCX viewers would never show their unit; a descriptor member
  that names the ifcx-param type, which IFCX does not define and a strict validator may refuse; and
  choosing the version by the definition's `language`, since two versions of one definition share a key
  and may declare different releases.
* **Extension validation** does its own shape checks (integers, array bounds, enum
  membership, reference resolution) and rejects duplicate JSON member names in definitions and
  packages, and anywhere in an IFCX file (Annex C item 161). A material `ref` that names no
  node is a warning only (Annex C item 191)
  ([trust and strings](../spec-sketch.md#trust-and-strings)).
* Values are plain SI numbers, booleans, strings, and alpha Object/Array encodings (a
  material is `{ref: <node path>}`), typed by the generated schema. Unit literals exist only
  in expression text and definition documents.

### Confirmation

Both example files load in the IFC5 reference validator at commit 1a63082 with no errors and
federate in either order. `spec/tools/check.mjs` compares every inline `ifcxparam::` descriptor in
them with the published versions of the core schema and the projection. ifc-lite's parser extracted their meshes but did not resolve the
basin and elbow type links. No other IFCX viewer has displayed them
([what was run](../examples/README.md#what-was-run)).

### Consequences

* Work can start now and adapt to IFCX changes behind one adapter.
* Keys are scoped by a DNS name, so two publishers that each use their own
  name get different `Width` keys. The name is not authenticated in v1.0.
* A later submission can arrive with a spec, a conformance suite and two
  evaluators.
* A different namespace decided by buildingSMART would mean a key migration
  across existing files. Every value key carries the prefix, so every pilot file migrates.
* Inlining stock schemas makes small files larger.
* A DNS name in a definition id is a claim in v1.0, not a proof
  ([0011](0011-versioning-distribution-and-resolution.md)).

## More Information

The keys, inline-schema rules and validator behaviour above are pinned to the alpha code and
will be redone for the post-alpha form
([PR #105](https://github.com/buildingSMART/IFC5-development/pull/105),
[proposal](../proposal.md#relation-to-existing-work)). Nothing about keys is asked of the IFCX
group; its one open question is procedural geometry ([0005](0005-geometry-ops-emit-procedural-tier.md)).
