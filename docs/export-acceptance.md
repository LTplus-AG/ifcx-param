# IFC export acceptance

What an IFC4 or IFC4.3 export must pass, and with which versions of which checks. The decision is
[ADR 0012](adr/0012-ifc4-export.md#export-acceptance); the rules the export follows are in the
[export mapping](export-ifc4.md).

## Validation pin

| Part | Pinned version |
|---|---|
| Rules | [buildingSMART/ifc-gherkin-rules](https://github.com/buildingSMART/ifc-gherkin-rules/tree/981a20665ea362847b6e8c68d38038a32daef5ae) at `981a20665ea362847b6e8c68d38038a32daef5ae` (release 1.0.7, 2026-12-16), with its submodule |
| Service | [buildingSMART/validate](https://github.com/buildingSMART/validate/tree/1b70c4d315f62db8c1fad0ff24b9c9aa63197d8f) at `1b70c4d315f62db8c1fad0ff24b9c9aa63197d8f`, which uses that commit of the rules; its header policy is read from here |
| IfcOpenShell | build `v0.8.6-8b5b400`, the one the service installs. Under 0.9.0 many of the rules stop with an exception, and a rule that stopped has checked nothing |

An export passes when all four checks give no error:

1. the schema with its EXPRESS rules (`ifcopenshell.validate --rules`);
2. the header policy of the service;
3. every rule of `ifc-gherkin-rules` that is not tagged `disabled`, each run to its end;
4. our own: no attribute that the documentation of the schema deprecates has a value. Rule IFC102 does not know them all
   ([Deprecated constructs](export-ifc4.md#deprecated-constructs)). The list is [deprecated.json](examples/tools/deprecated.json).

**Errors count, warnings do not.** A rule with the tag `industry-practice` gives warnings, every
other rule gives errors. A warning still has to be in this list with its reason, and
[validate-ifc.py](examples/tools/validate-ifc.py) stops at one that is not:

| Rule | Warning | Why the export has it |
|---|---|---|
| GRF003 | a building without a projected coordinate system | an IFCX file of the suite has no georeference, and the exporter invents none |
| IFC106 | an `IfcLibraryReference` that no rooted entity refers to, when an `IfcExternalReferenceRelationship` ties it to a material. One tied to nothing stops the script | it holds the dictionary entry of the material, which is not rooted |
| IFC430 | in IFC4.3, an `IfcLibraryReference`, `IfcRelAssociatesLibrary`, `IfcExternalReferenceRelationship` or `IfcShapeAspect` | outside the Reference View, and kept ([Model view](export-ifc4.md#model-view)) |

**One gap in the pin.** Rule PSE001 checks standard property sets against a table, and its IFC4 table has 29
rows that the rule cannot read, `Pset_ElectricalDeviceCommon` among them. It stops at any file that has such a
set. The script then runs the rule again on a copy where these sets have another name, so that every other set is
checked, and says which were not.

A new pin is one change: the three versions here and in the script, the list above, and a run on every
expected file.

### Running the checks

Outside the repository, with Python 3.12. The IfcOpenShell build is not on PyPI; this is the one for a
Mac with Apple silicon, and the same address holds the other platforms.

```sh
EXT=${EXT:-$HOME/.cache/ifcx-param}
git clone https://github.com/buildingSMART/ifc-gherkin-rules "$EXT/rules"
git -C "$EXT/rules" checkout 981a20665ea362847b6e8c68d38038a32daef5ae
git -C "$EXT/rules" submodule update --init
git clone https://github.com/buildingSMART/validate "$EXT/service"
git -C "$EXT/service" checkout 1b70c4d315f62db8c1fad0ff24b9c9aa63197d8f
python3.12 -m venv "$EXT/venv"
"$EXT/venv/bin/pip" install -r "$EXT/rules/requirements.txt" python-dateutil isodate lark pyyaml==6.0.2 packaging==25.0
curl -fsSL -o "$EXT/ifcopenshell.zip" \
  https://s3.amazonaws.com/ifcopenshell-builds/ifcopenshell-python-312-v0.8.6-8b5b400-macosm164.zip
# Expected SHA-256: 996378bbe8dd9cd1fd776c50b8aa697e64e263f04e2a13ea630859b100c58eec
unzip -q "$EXT/ifcopenshell.zip" -d "$EXT/venv/lib/python3.12/site-packages"

"$EXT/venv/bin/python" docs/examples/tools/validate-ifc.py --rules "$EXT/rules" --service "$EXT/service" <file.ifc>...
```

The script refuses other versions than the pinned ones, and a checkout with local changes or another commit of its submodule. CI does not run it, since it needs the network. It is
not the validation service itself: a file is only known to pass there once it has been uploaded.

## The EN 17549-2 subset

EN 17549-2:2023 describes how to exchange configurable construction objects in IFC, and ISO 16757-5 builds
on it. The standard is not free and **we have not read it**. What follows is in our own words
and rests on public sources alone: its
[contents list](https://www.din.de/de/mitwirken/normenausschuesse/nabau/veroeffentlichungen/wdc-beuth:din21:367082966/toc-3431891/download)
and a [conference paper](https://itc.scix.net/pdfs/w78-2024-paper_42.pdf) on ISO 16757-5
([research 08](research/08-iso-16757-vdi-3805.md)). The paper cites the 2021 draft of EN 17549-2, not the edition of
2023 that the contents list describes, so what rests on it alone can have changed. Provisional ([Annex C](spec-sketch.md#annex-c-open-items) item 183).

**Our export is not an EN 17549-2 file, and we do not claim that it is.** The standard defines a model view
of its own, for data sheets and templates. The export is a Reference View file of placed products.
The subset is the ground both cover: how units, dictionary references, properties, sets and types are
written. An export must satisfy:

| Id | Requirement on the export |
|---|---|
| E1 | Every unit is an SI unit or derived from SI units. No conversion-based and no offset unit is used |
| E2 | Every measure type that a value has and that takes a unit is covered by exactly one unit of the file. Ratios and counts take none |
| E3 | Every dictionary or library reference that a type or material has gives an identification, and a location when the source has one: the `uri` of a classification entry is optional |
| E4 | Every property has a name and at least one value, and each value has a declared data type |
| E5 | Every property is in a property set. A name occurs once in a set |
| E6 | Every property set has a name, holds a property and belongs to an object or a type. A name occurs once on one object or type |
| E7 | Every object has at most one type, and every type that is written is declared by the project |
| E8 | Every rooted entity has an identity that occurs once in the file |

Where the export differs, as far as the contents list shows:

| Point | EN 17549-2 | The export |
|---|---|---|
| Units | with each property; units for the whole file are ruled out | for the whole file, as readers of the Reference View expect |
| Objects | proxies, the kind of product given by a dictionary | the specific class, such as `IfcSanitaryTerminal`, with a classification |
| Property kinds | single, table, reference and complex | single and table, and also list, bounded and enumerated |
| Variants | constraints, value dependencies and groups in the file | none: the variants are in the definition, which the library reference pins |
| Catalogue | types in a project library | types in a project, beside the occurrences |
| Geometry and ports | no concept in the list | written |

**Not checked:** the text of every requirement, the attributes it asks of each entity, its normative schema
(Annex A), and whether it allows IFC4.3. A reader who has the standard can settle these; until then no
document of ours may say that an export conforms to it.
