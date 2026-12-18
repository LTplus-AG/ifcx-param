# Authoring evals

How well an LLM agent writes, edits, repairs and explains definitions with the
[MCP tools](../npm/README.md#tools) and the [skill](../npm/skills/ifcx-param/SKILL.md)
([authoring plan](../docs/authoring-plan.md#corpus-skill-and-evals)). Run them on demand, when the
skill, the tool schemas or the error registry change. CI runs the tests of the scorer only; those
call no model.

| File | What |
|---|---|
| [`tasks.mjs`](tasks.mjs) | The tasks: author the lever handle from its [spec sheet](../docs/examples/sheets/lever-handle.md) (3 attempts), add an upstand to the basin, repair each seeded error, explain three failing cases (1 attempt each) |
| [`seeds.mjs`](seeds.mjs) | One broken definition per registry code a definition can raise in this evaluator, with its repaired target, and the codes without one by reason |
| [`hidden/`](hidden/) | Hidden flex cases for the authoring task, with who wrote and who confirmed them |
| [`score.mjs`](score.mjs) | The verdict on a reply, from what the tools say about it |
| [`claude.mjs`](claude.mjs), [`run.mjs`](run.mjs) | One session of the Claude Code CLI, and the whole run |
| [`results/`](results/) | Dated results, with what they say |

## Run

```sh
(cd npm && npm run build)
node --test evals/test/*.test.mjs                        # the scorer, no model
node evals/run.mjs --out evals/results/<date>.json       # every task, at most 40 minutes
node evals/run.mjs --out /tmp/one.json --tasks repair-load,explain
```

A run needs Linux, [bubblewrap](https://github.com/containers/bubblewrap) and a Claude Code CLI that
is signed in. It uses that sign-in and refuses a session with an API key. `--raw <directory>` keeps
the events of each session.

## What the agent sees

Each attempt is a new session in a sandbox with its own file system. It holds the system's programs, the
CLI with its sign-in, an empty folder to work in, and a copy of the npm package without the examples the
task holds out. This repository is not in it. Every built-in tool is off, and the run stops if the
session lists any tool but those of the server. The skill is the system prompt. The CLI starts from an
empty configuration. The sandbox has no network: a socket of the harness passes Messages requests on and
nothing else, so the CLI cannot fetch the account's profile and put its address into the context. The
run stops if the session's record shows any account detail there.

The basin and the silencer stay in `param_examples`, since the other tasks start from them. The window
and the door pin the lever handle, so they show the ids of two of its inputs, which the sheet gives too.

## Score

A task passes when every rule it has holds. No rule reads a message or a hint.

| Rule | Holds when | Tasks |
|---|---|---|
| `check` | `param_check` is clean | author, feature, repair |
| `identity` | id, version and class are the target's, and the authoring reply is in source form | author, feature, repair |
| `bounds` | `param_preview` gives the target's bounds, within 1e-6 mm, at the defaults and at hidden other inputs, or fails with the same code where the target does | author, feature, repair |
| `solids` | each solid has the op id, shape and bounds of one of the target's at the same inputs; a box is a box, as a `block` or as a rectangle extruded | author, feature, repair |
| `cases` | the hidden flex cases pass in place of the document's own | author, feature, repair |
| `values` | checks, properties, IFC attributes, anchors, ports, material parts and the derived values the target declares are the target's at the same inputs | author, feature, repair |
| `own` | the document still holds the flex cases it was given, and they pass; the feature needs at least one more | feature, repair |
| `finding` | the reply names the code and field path, or for a failed check the check's path as `check` | repair, explain |

`ownCases` in a result counts the document's own cases. For the authoring task it is reported and not
scored.
