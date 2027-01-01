# Authoring evals

How well an LLM agent writes, edits, repairs and explains definitions with the
[MCP tools](../npm/README.md#tools) and the [skill](../npm/skills/ifcx-param/SKILL.md)
([authoring plan](../docs/authoring-plan.md#corpus-skill-and-evals)). Run them on demand, when the
skill, the tool schemas or the error registry change. CI runs the tests of the scorer only; those
call no model.

| File | What |
|---|---|
| [`tasks.mjs`](tasks.mjs) | The tasks: author the lever handle from its [spec sheet](../docs/examples/sheets/lever-handle.md) (3 attempts), write a whole product from its data sheet (3 attempts for each of three), add an upstand to the basin, repair each seeded error, explain three failing cases (1 attempt each) |
| [`seeds.mjs`](seeds.mjs) | One broken definition per registry code a definition can raise in this evaluator, with its repaired target, and the codes without one by reason |
| [`products.mjs`](products.mjs), [`sheets/`](sheets/) | The tasks and the score of the three products, a wall basin, a pipe elbow and a duct silencer, and their data sheets, all invented |
| [`hidden/`](hidden/) | Hidden flex cases for the lever handle and hidden measurements for the products, with who wrote and who confirmed them |
| [`score.mjs`](score.mjs) | The verdict on a reply, from what the tools say about it |
| [`claude.mjs`](claude.mjs), [`run.mjs`](run.mjs) | One session of the Claude Code CLI, and the whole run |
| [`results/`](results/) | Dated results, with what they say |

## Run

```sh
(cd npm && npm run build)
node --test evals/test/*.test.mjs                        # the scorer, no model
node evals/run.mjs --out evals/results/<date>.json       # every task, at most 40 minutes
node evals/run.mjs --out /tmp/one.json --tasks repair-load,explain
node evals/run.mjs --out /tmp/one.json --tasks product- --attempts 1
```

To test a published release, use a checkout of its own and unpack the release over `npm/` in
place of the build. The result then names its version:

```sh
tar -xzf "$(npm pack ifcx-param@0.5.0 --silent)" -C npm --strip-components=1
```

A run needs Linux, [bubblewrap](https://github.com/containers/bubblewrap) and a Claude Code CLI that
is signed in. On any other system it stops at once, writes nothing and exits with 2. The tests of the
scorer run there too; the one that starts the sandbox is skipped. A run uses that sign-in and refuses a
session with an API key. `--raw <directory>` keeps the events of each session. A run that leaves an
attempt without a verdict saves what it has and exits with 1. The file names the kind of an error only.
Its text is on the console, since it may name local paths or the account.

## What the agent sees

Each attempt is a new session in a sandbox with its own file system. It holds the system's programs, the
CLI with its sign-in, an empty folder to work in, and a copy of the npm package without the examples the
task holds out. This repository is not in it. Every built-in tool is off, and the run stops if the
session lists any tool but those of the server. The skill is the system prompt. The CLI starts from an
empty configuration.

The sandbox has no network: a socket of the harness passes Messages requests on and nothing else, so
the CLI cannot fetch the account's profile and put its address into the context. This closed network is
the protection. A check runs after it: the run stops unless the CLI's log of the session holds at least
one `session_context` attachment and each has an empty context. The check reads nothing else, so it does
not see an account detail in the system prompt, a message or a tool result.

The basin and the silencer stay in `param_examples` for the other tasks, which start from them; the tasks of
the products hold them out. The window and the door pin the lever handle, so they show the ids of two of its
inputs, which the sheet gives too.

## Score

A task passes when every rule it has holds. No rule reads a message or a hint.

| Rule | Holds when | Tasks |
|---|---|---|
| `check` | `param_check` is clean | author, feature, repair |
| `identity` | id, version, class and manufacturer are the target's, and the authoring reply is in source form | author, feature, repair |
| `inputs` | the inputs are the target's and no others, each with its type, default, range, step, allowed values and `optional`, by SI value; a repair may leave an input as it was | author, feature, repair |
| `rest` | all that the given document holds is unchanged, its flex cases aside (`own`) | feature |
| `bounds` | `param_preview` gives the target's bounds, within 1e-6 mm, at the defaults and at hidden other inputs, or fails with the same code where the target does | author, feature, repair |
| `solids` | each solid has the op id, shape and bounds of one of the target's at the same inputs, in any order; a box may be a `block`, or a rectangle or polygon extruded, and a polygon may start at any corner and run either way | author, feature, repair |
| `cases` | the hidden flex cases pass in place of the document's own | author, feature, repair |
| `values` | checks, properties, IFC attributes, anchors, ports, material parts, the repeat keys a prompt states and the derived values the target declares are the target's at the same inputs; for the feature also at a width between two steps | author, feature, repair |
| `own` | the document still holds the flex cases it was given, and they pass; the feature needs at least one more | feature, repair |
| `finding` | the reply names the code and field path, for a refused flex value the one evaluation gives (`#/inputs/width`, `width`) or the one `param_check` gives (`#/flex/0/values/width`), or for a failed check the check's path as `check` | repair, explain |

An answer that adds what neither the prompt nor the sheet names, such as a property, an anchor or an
envelope, fails. Derived values of its own are allowed.

### Products

The sheets of the three products are written as a manufacturer would hand them out. They name no id and
no member of a definition, and their models and article numbers are not those of our own examples, which the
tasks hold out. The elbow has common pipe sizes, so our example shares some of them. No rule above can
compare such a reply with a target. The reply is `{"choices", "doc"}`: `choices` says which input, values or
table row each choice of the sheet is, such as the model 65. The score sets the choices of each hidden case
and measures the result:

| Rule | Holds when |
|---|---|
| `check` | `param_check` is clean and the document is in source form |
| `choices` | the reply covers every choice that the prompt names. Without this and `check` nothing is measured |
| `class` | the IFC class is that of the product |
| `own` | the document has at least two different flex cases, and all of its cases pass |
| `bounds` | the bounds of the Body are those of the sheet, within 0.01 mm |
| `points` | the solids of the Body hold the points of the case that are in the material and none of those outside, such as in the bore of a tube or in an air gap |
| `ports` | the ports are the connections of the sheet: place, direction, domain, flow and size, and for the basin the system; in any order and under any id |
| `articles` | the article or order number is a property, a derived value or a cell of the row that the values choose, named or not |
| `refused` | what the sheet does not offer gives no geometry |

The first case of each product makes no choice and expects what the sheet delivers as standard. Not
scored, though a reply may have them: materials, `PredefinedType`, labels, envelopes, nominal sizes, the system
of the elbow's ports and the article number of an accessory. Nor does the score see a further option of a
list, such as a fifth basin, since the reply names only those of the sheet. The bounds of a `difference` are
those of the solid it cuts from. [`test/products.test.mjs`](test/products.test.mjs) scores two right answers for
each product, by two agents, and at least eight broken ones, each by the rules that must see it.

`ownCases` in a result counts the document's own cases. For the authoring task it is reported and not
scored, but a flex value that its input refuses fails `check`.
