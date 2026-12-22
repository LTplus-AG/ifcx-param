# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
"""Checks IFC files against an IDS file, with ifctester at a pinned version.

Usage: python check-ids.py [--broken] <file.ids> <file.ifc>...

The IDS is first checked against the IDS 1.0 schema. The specifications for the other IFC version are left out, and a
file that none applies to fails. Prints each failure; exits 1 when there is one. With --broken every file must fail,
and one that passes is the problem.
"""

import argparse
import sys
from importlib.metadata import version

import ifcopenshell
from ifctester import ids

PIN = {"ifctester": "0.9.0", "ifcopenshell": "0.9.0.post1"}


def failures(rules: ids.Ids, path: str) -> list[str]:
    model = ifcopenshell.open(path)
    rules.validate(model, should_filter_version=True)
    applied = [spec for spec in rules.specifications if spec.is_ifc_version]
    if not applied:
        return [f"no specification is for {model.schema_identifier}"]
    out = []
    for spec in applied:
        if spec.status:
            continue
        if not spec.applicable_entities:
            out.append(f"{spec.name}: no entity it applies to")
        for facet in spec.requirements:
            out += [f"{spec.name}: {facet.to_string('requirement')} {failure['reason']}" for failure in facet.failures]
    return out


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--broken", action="store_true")
    parser.add_argument("ids")
    parser.add_argument("files", nargs="+")
    args = parser.parse_args()
    for package, pinned in PIN.items():
        if version(package) != pinned:
            sys.exit(f"{package} is {version(package)}, not {pinned}")
    rules = ids.open(args.ids, validate=True)
    bad = 0
    for path in args.files:
        found = failures(rules, path)
        bad += bool(found) != args.broken
        print(f"{path}: {len(found)} failures{', first: ' + found[0] if args.broken and found else ''}")
        if not args.broken:
            print("".join(f"  {line}\n" for line in found), end="")
    print(f"{len(args.files)} files, {bad} {'pass and must not' if args.broken else 'fail'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
