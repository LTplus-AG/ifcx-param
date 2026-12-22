# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
"""Runs buildingSMART's pinned checks on IFC files: the schema with its EXPRESS rules, the header policy
and the rules of ifc-gherkin-rules, and ours for deprecated attributes (../../export-acceptance.md, Validation pin). Usage:

    python validate-ifc.py --rules <ifc-gherkin-rules checkout> --service <validate checkout> <file.ifc>...

Exits 1 on an error, on a rule that did not run to its end, and on a warning that EXPECTED does not list. Two rules
stop by a fault of their own, PSE001 at some property sets and GEM113 at arcs: what it does then is on that page too.
"""
import argparse
import base64
import csv
import json
import math
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

RULES = '981a20665ea362847b6e8c68d38038a32daef5ae'
SERVICE = '1b70c4d315f62db8c1fad0ff24b9c9aa63197d8f'
# The build the service installs. Under IfcOpenShell 0.9 many of the pinned rules stop with an exception.
IFCOPENSHELL = '0.8.6-8b5b400'
# The warnings an export may have, by rule: the entities they may name, or None for any.
EXPECTED = {
    'GRF003': None,
    'IFC106': {'IfcLibraryReference'},
    'IFC430': {'IfcExternalReferenceRelationship', 'IfcLibraryReference', 'IfcRelAssociatesLibrary', 'IfcShapeAspect'},
}


def tied_to_material(reference):
    """Whether an IfcLibraryReference holds the dictionary entry of a material, the one use rule IFC106 warns of for no reason."""
    return any(related.is_a('IfcMaterial') for relation in reference.file.get_inverse(reference)
               if relation.is_a('IfcExternalReferenceRelationship') for related in relation.RelatedResourceObjects)


def python(*args, cwd=None):
    return subprocess.run([sys.executable, '-W', 'ignore', *args], cwd=cwd, capture_output=True, text=True)


def check_schema(path, _):
    run = python('-m', 'ifcopenshell.validate', '--json', '--rules', '--fields', path)
    lines = [line for line in (run.stdout + run.stderr).splitlines() if line.strip() and not line.startswith('Validating ')]
    if run.returncode == 0 and lines == ['No validation issues found.']:
        return []
    return [f'schema: {line[:400]}' for line in lines] or ['schema: no result']


def check_header(path, args):
    run = python('validate_header.py', path, cwd=os.path.join(args.service, 'backend/apps/ifc_validation/checks/header_policy'))
    try:
        found = json.loads(run.stdout)['validation_errors']
    except (ValueError, KeyError):
        return [f'header: the check did not run: {run.stderr[-400:]}']
    return [f'header: {name}' for name in found]


def check_deprecated(path, _):
    """The attributes that the documentation deprecates; rule IFC102 lists only some."""
    import ifcopenshell
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'deprecated.json'), encoding='utf-8') as f:
        attributes = json.load(f)['attributes']
    model = ifcopenshell.open(path)
    return [f'deprecated: #{x.id()} {entity}.{name} has a value' for entity, names in attributes.items() for name, schemas in names.items()
            if model.schema_identifier in schemas for x in model.by_type(entity) if getattr(x, name) is not None]


def unreadable(rules, schema):
    """The sets whose row in the table of rule PSE001 the rule cannot read, so that it stops at a file that has one."""
    csv.field_size_limit(10**8)
    with open(os.path.join(rules, 'features/resources', schema, 'pset_definitions.csv'), encoding='utf-8') as f:
        for row in csv.DictReader(f):
            try:
                json.loads(row['property_definitions'].replace("'", '"'))
            except ValueError:
                yield row['Name']


def stopped(step):
    """Whether a step of a rule broke. One that fails without an outcome did, and did not find a fault."""
    result = step.get('result') or {}
    return result.get('status') == 'undefined' or (result.get('status') == 'failed' and 'ValidationOutcome(' not in ''.join(result.get('error_message') or []))


def stopped_at_arc(rule, step):
    """Whether this is the fault of rule GEM113 at the pinned commit: it stops at the first IfcArcIndex of any file. No other stop is one."""
    return rule == 'GEM113' and step['result']['status'] == 'failed' and (step['result'].get('error_message') or [''])[-1] == 'TypeError: Line() takes no arguments'


def check_arcs(model):
    """What GEM113 is there for, by our own code: (number of arcs, those whose middle point lies on the line through their ends)."""
    precision = max((c.Precision for c in model.by_type('IfcGeometricRepresentationContext', False) if c.Precision), default=1e-5)
    count, problems = 0, []
    for curve in model.by_type('IfcIndexedPolyCurve'):
        points = curve.Points.CoordList
        for segment in curve.Segments or ():
            if not segment.is_a('IfcArcIndex'):
                continue
            count += 1
            indices = segment.wrappedValue
            arc = f'GEM113, by this script: arc {tuple(indices)} of #{curve.id()}'
            if len(indices) != 3 or not all(1 <= i <= len(points) for i in indices):
                problems.append(f'{arc} does not name three points')
                continue
            start, middle, end = (points[i - 1] for i in indices)
            chord = math.dist(start, end)
            if chord < precision:
                problems.append(f'{arc} ends where it starts')
                continue
            along = sum((m - s) * (e - s) for s, m, e in zip(start, middle, end)) / chord
            rise = math.hypot(*((m - s) - along * (e - s) / chord for s, m, e in zip(start, middle, end)))
            if rise < precision:
                problems.append(f'{arc} is straight: its middle point is {rise:.3g} from the line through its ends, and the precision is {precision:g}')
    return count, problems


def read_report(features, model):
    """The report of the rules: (problems, listed warnings by rule, number of arcs checked here or None)."""
    problems, warnings, ran, arcs = [], {}, 0, None
    for feature in features:
        rule = feature['name'][:6]
        for scenario in feature.get('elements', []):
            for data in scenario.get('validation_outcomes', []):
                for outcome in json.loads(base64.b64decode(data['data'])):
                    if outcome['severity'] not in ('WARNING', 'ERROR'):
                        continue
                    instance = model.by_id(outcome['inst']) if outcome['inst'] else None
                    entity = (outcome['observed'] or {}).get('entity') or (instance and instance.is_a())
                    allowed = EXPECTED.get(rule, set())
                    listed = allowed is None or (entity in allowed and (rule != 'IFC106' or tied_to_material(instance)))
                    if outcome['severity'] == 'WARNING' and listed:
                        warnings[rule] = warnings.get(rule, 0) + 1
                    else:
                        problems.append(f"{rule}: {outcome['severity'].lower()} on #{outcome['inst']} {entity}: {outcome['expected']}, observed {outcome['observed']}")
            for step in scenario.get('steps', []):
                ran += (step.get('result') or {}).get('status') == 'passed'
                if stopped(step) and stopped_at_arc(rule, step):
                    arcs, straight = check_arcs(model)
                    problems += straight
                elif stopped(step):
                    problems.append(f"{rule}: did not run to its end: {scenario['name']}: {step['name']}")
    if not ran:
        problems.append('rules: none ran')
    return problems, warnings, arcs


def check_rules(path, args, only=()):
    import ifcopenshell
    with tempfile.TemporaryDirectory() as folder:
        report = os.path.join(folder, 'report.json')
        run = python('-m', 'behave', '--tags=-disabled', *only, '--define', f'input={path}', '-f', 'outcome_embedding_json', '-o', report, cwd=args.rules)
        try:
            with open(report, encoding='utf-8') as f:
                features = json.load(f)
        except (OSError, ValueError):
            return [f'rules: they did not run: {run.stderr[-400:]}']
    model = ifcopenshell.open(path)
    problems, warnings, arcs = read_report(features, model)
    if only:
        return problems
    if arcs is not None:
        print(f"{os.path.basename(path)}: GEM113 stopped at an arc, a fault of the rule; this script checked the {arcs} arcs of the file instead")
    used = {s.Name for s in model.by_type('IfcPropertySet')}
    hidden = [name for name in unreadable(args.rules, model.schema) if name in used]
    if hidden:
        # Once more on a copy in which such a set has another name, so that the rule checks every other set.
        problems = [p for p in problems if not p.startswith('PSE001: did not run to its end')]
        with tempfile.TemporaryDirectory() as folder:
            copy = os.path.join(folder, os.path.basename(path))
            with open(path, encoding='ascii') as f, open(copy, 'w', encoding='ascii') as g:
                text = f.read()
                for name in hidden:
                    text = text.replace(f"'{name}'", f"'Hidden{name}'")
                g.write(text)
            problems += check_rules(copy, args, ['-i', 'PSE001'])
        print(f"{os.path.basename(path)}: PSE001 did not check {', '.join(hidden)}")
    print(f"{os.path.basename(path)}: {len(features)} rules, expected warnings {warnings or 'none'}")
    return problems


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--rules', required=True)
    parser.add_argument('--service', required=True)
    parser.add_argument('files', nargs='+')
    args = parser.parse_args()
    for folder, pin in ((args.rules, RULES), (args.service, SERVICE)):
        head = subprocess.run(['git', '-C', folder, 'rev-parse', 'HEAD'], capture_output=True, text=True).stdout.strip()
        if head != pin:
            sys.exit(f'{folder} is at {head or "no commit"}, not at the pinned {pin}')
        changed = subprocess.run(['git', '-C', folder, 'status', '--porcelain'], capture_output=True, text=True).stdout.strip()
        if changed:
            sys.exit(f'{folder} differs from the pinned commit:\n{changed}')
    from ifcopenshell import ifcopenshell_wrapper
    if ifcopenshell_wrapper.version() != IFCOPENSHELL:
        sys.exit(f'IfcOpenShell is {ifcopenshell_wrapper.version()}, not the pinned {IFCOPENSHELL}')
    with ThreadPoolExecutor() as pool:
        jobs = [(path, pool.submit(check, os.path.abspath(path), args)) for path in args.files for check in (check_schema, check_header, check_deprecated, check_rules)]
        problems = list(dict.fromkeys(f'{os.path.basename(path)}: {problem}' for path, job in jobs for problem in job.result()))
    print('\n'.join(problems) if problems else f'{len(args.files)} files, no problems')
    sys.exit(1 if problems else 0)


if __name__ == '__main__':
    main()
