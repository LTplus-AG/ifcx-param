# 10: ISO 16757 comparison (M0 deliverable 0)

**Partial: public previews only.** The ISO 16757 parts are paywalled. Nothing here comes from
their body text beyond what the free previews show.

Research date and source access: 2026-12-06. This note runs
[deliverable 0](../implementation.md#m0-specification-deliverables) as far as public material
allows. Background is in [research note 08](08-iso-16757-vdi-3805.md); this note does not repeat
it.

## Bottom line

- **The ISO 16757-5 silencer worked example was not attempted.** Annexes F and G, which hold it,
  are not publicly available (see below).
- **A real VDI 3805 silencer was checked; the committed example is synthetic.** TROX publishes a
  VDI 3805 Part 14 file without login. A transcription of its MSA rectangular splitter silencer was
  checked against the file on 2026-12-06: the size and gap checks and the splitter boxes agreed
  with the VDI records on every case run, and the weight matched a separate hand transcription of
  the VDI weight function. TROX's terms allow copying only with their notice and for non-commercial
  internal use, so neither the transcription nor the file is in this repository. [splitter-silencer.json](../examples/splitter-silencer.json)
  has the same structure with invented names and values.
- **3 of the MSA's 8 script functions fit the expression language and were run** (209 of 593
  script lines). 4 compute pressure and flow-noise data from an operating airflow, with a natural
  logarithm and octave-band arrays; ifcx-param v1.0 has no list-valued derived value, no logarithm,
  no decibel unit and no operating-point input. 1, insertion loss by table interpolation, was not
  tried.
- **The envelope mapping is confirmed for 3 space types, corrected for 1, and its gap confirmed for
  1** (placement and transportation). The overall space is
  one primitive that encloses the product shape and all other spaces, not the union of the other
  spaces. The basin example's envelopes do not match the ISO definitions of the kinds it uses.
- **Six language findings** go to [Annex C](../spec-sketch.md#annex-c-open-items) as items 78 to
  83, without changing the spec text: rectangular ports, operating-point properties, computed
  article numbers, envelope kind definitions, the overall and placement spaces, and input tables
  enforced only through `mustMatchRow`.

## Sources

| Source | What it shows | What could not be seen |
|---|---|---|
| [ISO 16757-5:2025 preview](https://cdn.standards.iteh.ai/samples/iso/iso-16757-5-2025/b433235064b944158f4dfcdb816e438b/iso-16757-5-2025.pdf) (iTeh, 7 pages) | Contents with page numbers, foreword, introduction, scope, normative references | Everything from clause 3 on: terms, clause 6.7 parametric geometry, 6.10 part numbers, clause 8 JavaScript, Annexes A to G |
| [ISO 16757-2:2016 preview](https://cdn.standards.iteh.ai/samples/62080/b0a642c4da6d44a6b634ee6ccc422d4c/ISO-16757-2-2016.pdf) (iTeh, 15 pages) | Clauses 1 to 5 in full, including 5.3 space types and 5.5 ports; 6.1; most of 6.2 | 6.2 level 3 onward, 6.3 to 6.5, clause 7 primitives, Annex A |
| ISO OBP (`iso.org/obp`) | Nothing: HTTP 403 to an automated client | Both parts |
| [VDI 3805 Part 14 contents](https://www.din.de/de/wdc-beuth:din21:88304847/toc-9711990/download) (silencers, 2006-08) | Clause list: record types 100 to 450, 600, 700 onward, 800, 970 onward; an annex "Generation method" | Body text from page 3; a revision is planned for 2027-05 ([vdi.de](https://vdi.de/en/home/vdi-standards/details/vdi-3805-blatt-14-product-data-exchange-in-the-building-services-hvac-silencer-passive)) |
| [VDI 3805 Part 1:2022 preview](https://www.normsplash.com/Samples/DIN/346981511/VDI-3805-Blatt-1-2022-en-de.pdf) | Record type list; disturbance space; 820 and `BS_810` article functions | Figure 2 (records 900 onward), the script grammar |
| [TROX VDI 3805 page](https://www.trox.de/bim/daten-nach-vdi-3805-c84ad7a7428039d9), file [vdi-3805-blatt-14-schalldaempfer.ZIP](https://www.trox.de/downloads/73bafc3fa57715d5/vdi-3805-blatt-14-schalldaempfer.ZIP) | `PART14_TROX_200608_20100921_DIN.VDI`: 9,378 records, Part 14 edition 2006-08, file date 2010-09-21. Read on 2026-12-06; not reproduced here | Nothing withheld, but field meanings come from Part 14, which was not seen |
| [Kremer, Beetz, Hjelseth, CIB W78 2024](https://itc.scix.net/pdfs/w78-2024-paper_42.pdf); [EC3 2025](https://ec-3.org/publication/EC32025_343/) | ISO 16757-5 constraint kinds; JavaScript dependencies | Both use a heat pump, not the silencer |

## ISO 16757-5 silencer: not attempted

The public preview ends on page 1, at clause 2; the contents list Annex F (silencer
referencing an external document, p. 67) and Annex G (silencer with properties and various types
of constraints, pp. 70 to 88). No paper or slide found describes them.

Of the ISO 16757-5 constraint kinds that W78 2024 names ([note 08](08-iso-16757-vdi-3805.md#2-iso-16757-52025-exchange-via-ifc)),
value lists, logic, arithmetic and dependent properties map to `range` and `step` (or `allowed`),
`checks` and `derived`. A table of valid combinations maps to an inline table but is enforced only
through `mustMatchRow` on a type node that names a row (finding L6).

## VDI 3805 silencer

The check used a transcription of the TROX MSA series into an ifcx-param definition, run with the
example tools on 2026-12-06 and not committed. It covered these record types:

| VDI record | Content | ifcx-param construct |
|---|---|---|
| 300, 400, 450 | Connection, splitter thickness and lining options | enums and inputs |
| 700, 710.01 to 710.04 | Size lists for width, height, length and splitter count, and per-series limits | `range` and `step` plus checks |
| 700 | Two further fields per series; my reading: gap bounds, since the insertion-loss function uses the same bounds | a warning check |
| 610, geometry function | Frame size and wall thickness by connection | `derived` |
| 970.02 | Casing, two frames, first splitter, splitter repeat at pitch B/n | `extrude`, `repeat` of a `block` |
| 970.01 | Two rectangular ports, B by H | ports |
| 610, `TGA_810` | Article number from the selected values | derived `articleNumber` |
| 610, weight function | Weight from casing, flanges and splitter parts | derived `mass` |
| 970.102 | One disturbance space | not stored: no envelope kind fits (see envelopes) |

The results cannot be reproduced from this repository: repeating them means transcribing the
public file and writing the sweep again. The synthetic
[splitter-silencer.json](../examples/splitter-silencer.json) has the same kinds of construct (a
width list check, gap bounds, frames, splitter repeat, ports, article number, weight); its flex
cases run in `selftest.mjs`.

## Measurements

The [proposal](../proposal.md#iso-16757-and-vdi-3805) lists variant coverage, geometry, port and
space agreement, how many functions need code, and authoring time; note 08 adds authored size,
two-evaluator agreement and an ISO 16757-5 shaped IFC4 export. "Ran" means a script computed it on
2026-12-06 with the example tools' `lower` and `evaluator`, on the uncommitted transcription and the
public TROX file. The script embeds TROX data, so it is not committed either.

| Measurement | How | Result | Gap |
|---|---|---|---|
| Variant coverage, VDI | Ran the size checks on every value the inputs' range and step allow, against the 710.0x lists; the gap check on every (B, n, S) against the record 700 gap fields | 0 disagreements (467 widths, 70 heights, 51 lengths; 2,964 combinations) | The MSA has 16,171,584 (B, H, L, S, n, connection, lining) combinations, 2,444,288 with the gap in range. No table holds them; ranges and checks do. The lists fit the spec's `steps` segments, but the example tools do not load `steps` or `allowed` yet, so checks were used; the `steps` form is unproven |
| Article numbers, VDI | Flex cases in the transcription against `TGA_810` read by hand | Article numbers computed for two sizes and matched the hand reading | The MSA has no 800/810 rows to compare with: every article number is computed. Unverified readings: how `VDISTRING` formats a non-integer gap (289 of the 448 gap-valid (B, n, S) combinations have one; the transcription rounded half to even, a truncating rule would differ by one), and the one-digit field the function uses for the splitter count, which reaches two digits |
| Geometry, VDI | Ran: splitter y-intervals from the definition against the 970.02 formulas, every gap-valid (B, n, S) and every splitter | 6,792 boxes, all within 1e-9 mm | Casing and frames match by form, not run. As read from 970.02, the outlet frame of the thicker connection ends past L. The rounded splitter profile in 970.03 is not modelled: v1.0 `polygon` has no arcs. No mesh was compared |
| Port agreement, VDI | Pointed at 970.01 | Position and axis match | The sign of the inlet port's reference direction is my reading, unverified. `size` is one length, so the port stores B and drops H (finding L1) |
| Space agreement, VDI | Compared 970.102 with the body | The VDI file has one disturbance space only, with one margin round the duct for both connections | The frame of one connection is wider than that margin, so it sticks out of the disturbance space. No ifcx-param kind holds an overall space (finding L5) |
| Functions needing code, VDI | Read all 8 MSA functions (593 script lines) and authored those that fit | 3 fit and were run: geometry (21 lines), `TGA_810` (136), weight (52). The weight matched a separate hand transcription bit-for-bit on 240 cases; the weight function reads no connection record, so connection was not varied. 4 need an operating airflow, `LOG` and 8-band arrays: pressure drop (175 lines), flow noise sound power (31) and two octave-band functions (40, 43). 1 not tried: insertion loss per octave band (95), by bilinear interpolation in two integer tables of 336 and 384 values | The VDI script's number precision (REAL as binary32 or binary64) and integer division rules were not seen. `TGA_810` mostly parses a position-coded BS number; ifcx-param does not need that part, since inputs are typed |
| Authoring time | Not measured meaningfully | The transcription was written by one agent in one session, from the VDI file | A person authoring from a datasheet is the measurement that counts |
| Authored size | Counted | VDI: 943 records (29,313 bytes) for the MSA product and script, plus 37 geometry records (970.102, 2,751 bytes), 32,064 bytes in all. Transcription: 156 lines, 12,037 bytes, 70 expressions, without the 4 functions it cannot express and the 1 not tried. | Not comparable until the same scope is covered |
| Two evaluators | Not possible | Only the example evaluator exists | The Rust evaluator is not built yet |
| ISO 16757-5 shaped IFC4 export loading in an ISO 16757 or VDI 3805 tool | Not done | No tool with ISO 16757-5 import is known (note 08) | Open |

## Envelope mapping to ISO 16757-2 space types

ISO 16757-2:2016 clause 5.3 defines five space types; the preview shows the full text. The overall
space is "described by one single CSG primitive that represents an amalgamation of the product
shape and all other spaces noted", and the other spaces "can be assembled using one or more
geometric primitives" in the same way as the shape.

| ISO 16757-2 space (5.3.x) | ISO meaning (paraphrased) | Proposed mapping ([Envelopes](../spec-sketch.md#envelopes)) | Verdict |
|---|---|---|---|
| Installation (5.3.5) | Room for on-site assembly, installation and removal | `installation` | Confirmed |
| Minimum operation (5.3.2) | Room the product needs to function, including opening doors and hatches | `functional` | Confirmed |
| Access (5.3.3) | Room operators need to operate and maintain the product | `operation`, `maintenance` | Confirmed, many to one: an ISO access space read into ifcx-param has to pick one kind |
| Placement and transportation (5.3.4) | Room for moving the largest single subassembly in or out of the building | none | Confirmed gap. Its size is that of a subassembly, not a zone placed round the installed product |
| Overall (5.3.1) | One primitive enclosing the shape and every other space, for first clash checks | "the union of the others" | **Corrected**: it includes the product shape and is one primitive. The nearest ifcx-param equivalent is the box round `Body` and every envelope, which a writer could compute |

Two more points from the same clause:

- ISO spaces are CSG trees of one or more primitives. An ifcx-param envelope is one `block` (or a
  `cutOut` extrude). Several envelopes of one kind give a union of boxes, but no subtraction and no
  other shape, such as a door swing.
- The kinds have no definitions in the spec. Under the ISO definitions, the
  [basin](../examples/wall-basin.json)'s `installation` envelope (the bowl and waste tail) reads as
  the product's own extent, and its `functional` envelope (550 mm in front, for the user) reads as
  access space. Either the example or the mapping has to change.

## Findings for the language

These come before any language detail is frozen.

1. **L1, rectangular ports.** A port's `size` is "the evaluated diameter". VDI 3805 970.01 stores
   width and height; ISO 16757-2 ports must let software decide "whether pairs of ports fit". A
   rectangular duct port cannot say its height except in the `nominalSize` text. Both the
   transcription and the synthetic example put B in `size` (Annex C item 78).
   **Corrected 2026-12-18**: a port may now state a `height`, and `size` is then its width. A
   `height` without a `size` is a load error ([Ports](../spec-sketch.md#ports)).
2. **L2, operating-point properties.** Pressure drop, flow noise and octave-band levels depend on
   the airflow at the duty point, which is neither a product input nor context. There is no
   logarithm, no list-valued derived value in v1.0, and `lookup` interpolates nothing (Annex C
   item 79). ISO 16757-4 calls these "dynamic properties" (ISO 16757-5 preview, introduction).
   **Corrected 2026-12-22**: volume flow and pressure are now value types, `volumetricFlow` and
   `pressure` (Annex C item 65).
3. **L3, computed article numbers.** VDI `TGA_810` and ISO 16757-5 clause 6.10 ("part numbers in IFC
   tables or created by scripts") compute the article number from the selected values.
   `concat` and `format` can build the string, as the example does, but an `article` is a catalog
   column only, so a computed number never reaches `ifcxparam::catalog` `articleNumber`, and enum
   codes cannot be read in an expression (Annex C item 80).
4. **L4 and L5, envelopes.** Kind definitions, and the overall, placement and non-box spaces:
   see the envelope mapping above (Annex C items 81 and 82).
5. **L6, input tables.** ISO 16757-5 restricts variants with a multi-column table of valid
   combinations. A table with `input` columns is enforced only by `mustMatchRow`: an instance off the
   table, or a type node with no row, passes unless a check repeats the table. `lookup` cannot read
   `input` columns; an exact `lookup` on a second, `lookup`-role copy fails off-table where its
   result is read, with limits for type nodes and unset inputs (Annex C item 83).

## What would complete this

The ISO 16757-5 silencer is no longer wanted: the maintainer dropped that half of the comparison
([M0 exit record](../milestones/m0-exit.md)). What is left:

- VDI 3805 Part 14 text, to confirm the field readings marked above.
- An attempt at the insertion-loss function with lookup tables, to settle whether insertion loss fits without code.
- A person authoring a silencer from a manufacturer datasheet, timed.
- Contact with ISO/TC 59/SC 13/WG 11 ([proposal](../proposal.md#iso-16757-and-vdi-3805)).
