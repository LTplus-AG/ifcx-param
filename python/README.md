# ifcx-param for Python

Load, evaluate and bake [ifcx-param](https://github.com/LTplus-AG/ifcx-param) definitions, and write IFCX
layers. The package holds the Rust reference evaluator
([`rust/param`](https://github.com/LTplus-AG/ifcx-param/tree/main/rust/param)) through the bindings in
[`rust/param-py`](https://github.com/LTplus-AG/ifcx-param/tree/main/rust/param-py)
([ADR 0022](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/adr/implementation/0022-python-exposure.md)).
It needs CPython 3.11 or later and has no other dependency. It is not on PyPI yet
([Releasing](#releasing)).

**No cuts or unions yet.** The first release has no boolean kernel. A product whose shape needs a `difference` or a
`union` still loads and evaluates, with its checks, values and ports, but `bake` and `write_layer` give it no
mesh and report it as pending ([Bake](#bake)).

## Use

```python
from pathlib import Path
import ifcx_param

r = ifcx_param.load(Path("wall-basin.json").read_text("utf-8"), [Path("wall-basin-catalog.json").read_text("utf-8")])
if not r["ok"]:
    raise SystemExit(r["diagnostics"])
doc = r["document"]
doc.describe()["inputs"]["width"]  # {'type': 'length', 'default': {'q': '600', 'u': 'mm'}, ...}
doc.flex({"width": {"q": "550", "u": "mm"}}, representations=["Body"])["derived"]
doc.bake({"width": {"q": "550", "u": "mm"}})["children"]["Body"]["attributes"]["usd::usdgeom::mesh"]
```

The functions, their arguments and their results are those of the
[npm package](https://github.com/LTplus-AG/ifcx-param/tree/main/npm#use), whose README describes them. Names are in
Python spelling (`type_node`, `max_bytes`), options are keyword arguments, and results are plain
dictionaries with the same keys (`sourceHash`). The package has type hints for all of them.

| Python | npm |
|---|---|
| `load(doc, documents, meshes=, max_bytes=)` | `load` |
| `digest(doc)` | `digest` |
| `Document.form`, `canonical`, `describe()`, `source()` | the same |
| `Document.flex(values, representations=, handedness=, part=, max_bytes=)` | `flex` |
| `Document.case_count`, `run_case(index, max_bytes=)` | `caseCount`, `runCase` |
| `Document.type_node(row, values, catalog=, part=, max_bytes=)` | `typeNode` |
| `Document.check_package(package, max_bytes=)` | `checkPackage` |
| `Document.bake(values, representations=, handedness=)` | none |
| `write_layer(layer, documents, meshes=)` | none |

A number that is whole comes back as an `int`, since the canonical JSON of the evaluator writes `1.0` as `1`. A
warning of a definition, a check of severity `warning` that is false, is `"fail"` in `checks` and no diagnostic.
Of the other failed checks, at most the first in id order has a diagnostic. It has `check`, and beside it a
`code` when the check could not be computed, such as `divisionByZero`; such a check counts as severity `error`,
also when the definition says `warning`.

## Bake

`Document.bake` evaluates and meshes the records. With `ok: True` the result has `children`, the baked children by
name (`Body`, or `Body.frame` for a part), each with its `attributes` as an IFCX layer stores them, its
`outputDigest` and its `path`. `inherits` is there only for a part whose material was given as `{"ref": <path of a
node>}`, and holds that path. A part whose material is a URI has none, and its digest is the one without it.
`sharedChildren` holds the generated instances by use site with their `placement`. `checks` and `sourceHash` are
those of `flex`.

There is no boolean kernel in this package. A definition whose instance needs a `difference` or a `union` gives
`ok: False` and `pending`, and no mesh.

## Write a layer

`write_layer` evaluates and bakes occurrences and gives an IFCX file. It embeds each definition, package and supplied
mesh the evaluation read.

```python
from pathlib import Path
import ifcx_param

handle = Path("lever-handle.json").read_text("utf-8")
steel = "https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/STEEL"
project = "https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/IfcProject"
result = ifcx_param.write_layer(
    {
        "header": {"id": "example", "dataVersion": "1.0.0", "author": "me", "timestamp": "2026-12-22T00:00:00Z"},
        "project": "project",
        "nodes": [
            {
                "path": "project",
                "attributes": {"bsi::ifc::class": {"code": "IfcProject", "uri": project}},
                "children": {"Handle": "handle"},
            },
            {"path": "steel", "attributes": {"bsi::ifc::material": {"code": "STEEL", "uri": steel}}},
        ],
        "occurrences": [
            {
                "path": "handle",
                "ref": {
                    "definition": "example.org/hardware/lever-handle@1.0.0",
                    "digest": ifcx_param.digest(handle)["digest"],
                },
                "values": {"material": {"uri": steel}},
            }
        ],
        "schemas": {
            "bsi::ifc::material": {
                "value": {
                    "dataType": "Object",
                    "objectRestrictions": {"values": {"code": {"dataType": "String"}, "uri": {"dataType": "String"}}},
                }
            }
        },
    },
    [handle],
)
if not result["ok"]:
    raise SystemExit(result["issues"])
Path("handle.ifcx").write_text(result["layer"], "utf-8")
```

| Member | Value |
|---|---|
| `header` | `id`, `dataVersion`, `author` and `timestamp`, each a string |
| `project` | the path of the project node, one of `nodes` |
| `nodes` | your own nodes, `path` with `attributes`, `inherits` and `children`, written as they are |
| `types` | type nodes: `path`, `ref` and either `row`, with `package` for a row of a data package, or `name`; `values` and `attributes` |
| `occurrences` | `path` and either `type`, the path of one of `types`, or `ref`; `values`, `attributes`, `inherits`, `children` |
| `bakeProfile` | `{"representations": [...]}` of `Body` and `Clearance`; `Body` alone when left out |
| `schemas` | the descriptor of each `bsi::`, `usd::` or publisher key the file uses. The writer knows those of the keys it writes itself |

`schemas` also holds the descriptor of every property of a definition that a type node or an occurrence pins, whether
or not a node has a value of it.

`values` go by input id, as `flex` takes them. A material is `{"ref": <path of a node>}`, one of `nodes` that has a
`bsi::ifc::material`, or `{"uri": ...}` for the first of `nodes` with that URI in it.

With `ok: False` nothing is written, and `issues` say what is wrong with the input, a document or a node. Nothing is
written either when the memory runs out before the first occurrence is evaluated. With `ok: True` the file is in
`layer`, and `issues` name the occurrences that have no result in it: one that failed has the `ifcxparam::stale`
marker, one that is pending has none. `issues` also name each part that is left at its default material, whose baked
node has no edge to a material.

The shape of this input is provisional and may change in any release before 1.0.

The writer puts the stock schemas of ifcx.dev that a file uses into the file, so the wheel holds them.
[THIRD-PARTY.md](https://github.com/LTplus-AG/ifcx-param/blob/main/python/THIRD-PARTY.md#stock-schemas) says what
is open about their licence.

## Limits

- `timeout` is the most seconds a call may take, `None` for any. Past it the call raises `TimeoutError` and gives
  nothing. Ctrl-C and other signal handlers stop a call too. The limit is looked at during a load and an evaluation, not
  while one instance is meshed or JSON is parsed or written, so a call can end a little later.
- `max_memory` is about how many bytes a load or an evaluation may add, 384 MiB, or four times that for
  `write_layer` and `source`. Past it the result is `pending`, as in the npm package. Calls that run at the same time count
  their memory together. Parsing is not covered: bound the size of a text you do not trust before you load it.
- Calls release the GIL, and threads may share a `Document`. `type_node` calls on one document take turns, and the
  wait counts towards `timeout`. A signal handler that calls `type_node` can interrupt a call on the same document,
  which it then waits for in vain: give it a `timeout`.
- A bug in the evaluator can end a call with `pyo3_runtime.PanicException`. That is a `BaseException`, so
  `except Exception` does not catch it.

## Conformance suite

The package holds the vector files of the specification and a runner for them.

```sh
python -m ifcx_param.conformance                                # this evaluator, counts for each file
python -m ifcx_param.conformance --data                         # where the vector files are
python -m ifcx_param.conformance lowering.json -- ./my-runner   # another implementation, one file
```

A command after `--` runs once for each file, with the path of the file as its last argument. It compares its
implementation with the expected results in the file, whose
[format](https://github.com/LTplus-AG/ifcx-param/tree/main/rust/param#conformance-runner) depends on its kind, and writes
one JSON object to its standard output:

```json
{"cases": [{"id": "grammar-1", "outcome": "fail", "why": "another AST"}]}
```

`outcome` is `pass`, `fail` or `notYet`, for a case it does not support yet. The outcomes are the implementation's own
claim: the runner does not check its results, only that every case has an outcome. A case left out fails.

Some hash and record cases name definitions that are only in two example files of the repository. The package leaves these
files out, because the [licence](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/README.md#licence) of the stock
schemas in them is open. The runner lists these cases and counts them as `not yet`, that is, not run.

The exit code is 0 when every case that ran passed, 1 when a case failed, 2 for wrong arguments, and 3 when there are no
vector files or no case ran.

The npm package has the same runner, `ifcx-param conformance`.

## Build and test

Needs the Rust toolchain of `rust-toolchain.toml` and `maturin`.

```sh
pip install maturin==1.16.0 pytest==9.2.0
python python/build.py            # the wheel, to python/dist/
pip install python/dist/*.whl
python -m pytest python/tests
```

One wheel for each platform serves every Python from 3.11 on (the stable ABI). Free-threaded builds of CPython cannot
load it.

## Releasing

Nothing is released yet. The first wheel comes with version 0.6.0. No wheel is released before the licence of the stock
schemas is settled
([THIRD-PARTY.md](https://github.com/LTplus-AG/ifcx-param/blob/main/python/THIRD-PARTY.md#stock-schemas)): until then
the first step of the workflow below refuses every tag. Remove it when that is done.

`.github/workflows/release-pypi.yml` publishes through PyPI trusted publishing: no token, with attestations. A tag
`ifcx-param-py-v<version>` on a commit of `main` runs it. It checks the tag against the version of the workspace in
`Cargo.toml`, builds and tests the wheels as CI does and uploads them:

| System | Wheel for |
|---|---|
| Linux with glibc 2.28 or later | x86_64, aarch64 |
| macOS | arm64, x86_64 |
| Windows | x86_64 |

There is no source distribution, so `pip` finds nothing for another system. Started by hand on a branch, the workflow
builds and tests all five wheels and publishes nothing.

To release, tag the commit on `main` that set the version, and push the tag:

```sh
git tag ifcx-param-py-v0.6.0 && git push origin ifcx-param-py-v0.6.0
```

PyPI takes each file of a version once, also after it is deleted there. To retry a release that failed, choose Re-run
failed jobs in the tag's run: it uploads the wheels that run built. All files of a version come from one build. When PyPI
has a file of the version with other content, the workflow uploads nothing: release a new version.

### First release

PyPI can trust a workflow for a project that does not exist yet, so no placeholder is needed. Until a maintainer has done
these steps, nothing can be published:

1. On GitHub, in the repository, Settings > Environments > New environment: name `pypi-publish`, then Configure
   environment.
   - Tick Required reviewers, add at least one maintainer, and Save protection rules.
   - Under Deployment branches and tags choose Selected branches and tags, then Add deployment branch or tag rule, type
     Tag, name pattern `ifcx-param-py-v*`.

   PyPI trusts any run of the workflow in that environment, so these rules are what stop a writer from publishing alone.
2. Log in to PyPI with an account that has two-factor authentication and a verified primary email address. Open Your
   account > Publishing (<https://pypi.org/manage/account/publishing/>), and under Add a new pending publisher, tab
   GitHub, fill in:

   | Field | Value |
   |---|---|
   | PyPI Project Name | `ifcx-param` |
   | Owner | `LTplus-AG` |
   | Repository name | `ifcx-param` |
   | Workflow name | `release-pypi.yml` |
   | Environment name | `pypi-publish` |

   Then Add. This does not reserve the name: until the first release someone else can still take it.
3. On GitHub, Actions > Release PyPI > Run workflow on `main`, to see that all five wheels build.
4. Push the tag as above, and approve the deployment of the run to `pypi-publish`.
5. The first upload creates the project, owned by the account of step 2. In the project on PyPI, under Collaborators, add
   a second owner.
