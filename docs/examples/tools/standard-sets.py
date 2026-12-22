# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
"""Builds standard-sets.json: the standard property sets that the definitions of this repository name, as the
tables of ifc-gherkin-rules at the pinned commit give them (../../export-acceptance.md). Usage, from docs/examples:

    python tools/standard-sets.py <ifc-gherkin-rules checkout> <settable-attributes.json> <definition.json>... > tools/standard-sets.json
"""
import ast
import csv
import json
import sys

import ifcopenshell.ifcopenshell_wrapper as wrapper

rules, settable, *definitions = sys.argv[1:]
csv.field_size_limit(10**8)
with open(settable, encoding='utf-8') as f:
    classes = json.load(f)['classes']


def named(value):
    """Every set that an `ifcProperty` below `value` names."""
    if isinstance(value, dict):
        own = value.get('ifcProperty')
        yield from ([own['set']] if isinstance(own, dict) and 'set' in own else [])
        value = list(value.values())
    if isinstance(value, list):
        for item in value:
            yield from named(item)


wanted = {'Pset_ManufacturerTypeInformation'}
for path in definitions:
    with open(path, encoding='utf-8') as f:
        wanted.update(named(json.load(f)))

out = {}
for schema, folder in (('IFC4', 'IFC4'), ('IFC4X3_ADD2', 'IFC4X3')):
    declarations = wrapper.schema_by_name(schema)

    def supertypes(name):
        entity = declarations.declaration_by_name(name)
        while entity:
            yield entity.name()
            entity = entity.supertype()

    out[schema] = {}
    with open(f'{rules}/features/resources/{folder}/pset_definitions.csv', encoding='utf-8') as f:
        rows = [row for row in csv.DictReader(f) if row['Name'] in wanted]
    for row in rows:
        applicable = ast.literal_eval(row['applicable_entities'])
        covered = sorted(c for c, x in classes.items() if schema in x['schemas'] and any(a in applicable or f'{a}Type' in applicable for a in supertypes(c)))
        properties = {}
        for p in ast.literal_eval(row['property_definitions']):
            kind, data = p['property_type'], p['data_type']
            detail = {'values': data['values']} if kind == 'IfcPropertyEnumeratedValue' else {'type': data.get('instance')} if isinstance(data, dict) else {}
            properties[p['property_name']] = {'kind': kind, **detail}
        out[schema][row['Name']] = {'template': row['template_type'], 'applicable': applicable, 'classes': covered, 'properties': dict(sorted(properties.items()))}


def dump(value, depth):
    if depth == 0 or not isinstance(value, dict):
        return json.dumps(value)
    pad = ' ' * (5 - depth)
    return '{\n' + ',\n'.join(f'{pad}{json.dumps(k)}: {dump(x, depth - 1)}' for k, x in value.items()) + '\n' + pad[1:] + '}'


print(dump(out, 4))
