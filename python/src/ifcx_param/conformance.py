# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""Runs the conformance suite: the vector files of the specification, against the evaluator of this package or
against another one. ``python -m ifcx_param.conformance --help`` says how."""

from __future__ import annotations

import io
import json
import subprocess
import sys
from collections import Counter
from collections.abc import Sequence
from pathlib import Path

from . import _native

VECTORS = Path(__file__).resolve().parent / "suite" / "vectors"
"""The directory of the vector files."""

USAGE = """\
Usage: python -m ifcx_param.conformance [--data] [<file> ...] [-- <command> ...]

Runs the vector files of the ifcx-param specification and prints the counts of each, then the cases
that did not run and those that failed.

  <file> ...      only these files, such as lowering.json
  --data          print the directory of the vector files and end
  -- <command>    test another implementation: run the command once for each file, with the path of
                  the file as its last argument, and read the outcome of each case from its standard
                  output, as JSON:
                  {"cases": [{"id": "...", "outcome": "pass" | "fail" | "notYet", "why": "..."}]}
                  The outcomes are the implementation's own claim: the runner does not check its
                  results, only that every case has an outcome. A case left out fails.

Some hash and record cases name definitions that are only in two example files of the repository. The
package leaves these files out, because the licence of the stock schemas in them is unclear. The cases do
not run.

Exit codes: 0 when every case that ran passed, 1 when a case failed, 2 for wrong arguments, 3 when there
are no vector files or no case ran.
"""

LEFT_OUT = """\
The definitions these cases need are in two example files that the package leaves out, because the
licence of the stock schemas in them is unclear: https://github.com/LTplus-AG/ifcx-param/tree/main/docs/examples"""

OUTCOMES = ("pass", "fail", "notYet")


def names() -> list[str]:
    """The vector files, in order."""
    return sorted(path.name for path in VECTORS.glob("*.json"))


def run(name: str) -> str:
    """The outcomes of the file ``name`` with the evaluator of this package, as a command gives them."""
    return _native.run_vectors(name, (VECTORS / name).read_text("utf-8"), [])


def _cases(text: str) -> list[tuple[str, str, str]]:
    """The id, the outcome and the reason of each case in ``text``."""
    try:
        cases = json.loads(text)["cases"]
        found = [(case["id"], case["outcome"], str(case.get("why", ""))) for case in cases]
    except (ValueError, KeyError, TypeError, AttributeError) as e:
        raise ValueError(f"the output does not hold the outcomes: {e!r}") from e
    for case, outcome, _ in found:
        if not isinstance(case, str) or outcome not in OUTCOMES:
            raise ValueError(f"case {case!r} has the outcome {outcome!r}")
    return found


def _ask(command: Sequence[str], name: str) -> list[tuple[str, str, str]]:
    """The outcomes that ``command`` gives for every case of the file ``name``."""
    done = subprocess.run([*command, str(VECTORS / name)], stdout=subprocess.PIPE, encoding="utf-8")
    if done.returncode:
        raise ValueError(f"the command ended with code {done.returncode}")
    given: dict[str, tuple[str, str]] = {}
    for case, outcome, why in _cases(done.stdout):
        if case in given:
            raise ValueError(f"case {case!r} has two outcomes")
        given[case] = (outcome, why)
    # The evaluator of this package names the cases.
    known = [case for case, _, _ in _cases(run(name))]
    if unknown := given.keys() - set(known):
        raise ValueError(f"the file has no case {min(unknown)!r}")
    return [(case, *given.get(case, ("fail", "the command gave no outcome"))) for case in known]


def main(args: Sequence[str]) -> int:
    options, command = list(args), None
    if "--" in options:
        at = options.index("--")
        options, command = options[:at], options[at + 1 :]
    if "--help" in options or "-h" in options:
        print(USAGE, end="")
        return 0
    if not names():
        print(f"there are no vector files in {VECTORS}", file=sys.stderr)
        return 3
    if "--data" in options:
        print(VECTORS)
        return 0
    unknown = [name for name in options if name not in names()]
    if unknown or command == []:
        problem = f"there is no vector file {unknown[0]}" if unknown else "-- needs a command"
        print(f"{problem}\n\n{USAGE}", end="", file=sys.stderr)
        return 2

    total: Counter[str] = Counter()
    waiting: list[str] = []
    failures: list[str] = []
    for name in options or names():
        try:
            cases = _cases(run(name)) if command is None else _ask(command, name)
        except (OSError, ValueError) as e:
            print(f"{name:<18} {e}")
            failures.append(f"{name}: {e}")
            continue
        counts = Counter(outcome for _, outcome, _ in cases)
        print(f"{name:<18} {_line(counts)}", flush=True)
        total += counts
        waiting += [f"{name} {case}: {why}" for case, outcome, why in cases if outcome == "notYet"]
        failures += [f"{name} {case}: {why}" for case, outcome, why in cases if outcome == "fail"]
    print(f"{'total':<18} {_line(total)}")
    if command is not None:
        print("These counts are what the command says of itself. The runner did not check its results.")
    if waiting:
        print("\nnot yet:", *waiting, sep="\n")
    if command is None and any(": needs a definition " in why for why in waiting):
        print(LEFT_OUT)
    if failures:
        print("\nfailed:", *failures, sep="\n")
        return 1
    if not total["pass"]:
        print("no case ran", file=sys.stderr)
        return 3
    return 0


def _line(counts: Counter[str]) -> str:
    ran = counts["pass"] + counts["fail"]
    return f"run {ran}, pass {counts['pass']}, fail {counts['fail']}, not yet {counts['notYet']}"


if __name__ == "__main__":
    # A reason may hold characters that the console of Windows cannot show.
    if isinstance(sys.stdout, io.TextIOWrapper):
        sys.stdout.reconfigure(errors="backslashreplace")
    sys.exit(main(sys.argv[1:]))
