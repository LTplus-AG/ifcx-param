/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Loads the wire schemas and derives the canonical definition schema from the source one.
// Run directly, it rewrites definition-canonical-1.schema.json: node tools/schemas.mjs
import { readFileSync, writeFileSync, realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import Ajv2020 from 'ajv/dist/2020.js';

export const DIR = fileURLToPath(new URL('../schemas/', import.meta.url));
const COMMON = 'urn:ifcx-param:schema:common:1#/$defs/';
const read = (f) => JSON.parse(readFileSync(DIR + f, 'utf8'));
export const format = (j) => JSON.stringify(j, null, 2) + '\n';

// The canonical schema is the source schema with four changes: its $id and title, `form`, and the
// two $defs that differ between the forms. An expression position holds an AST node, and an enum
// member is an object.
export function canonicalSchema(source) {
  const s = structuredClone(source);
  s.$id = 'urn:ifcx-param:schema:definition-canonical:1';
  s.title = 'ifcx-param wire schema 1: definition document, canonical form';
  s.description = 'GENERATED from definition-source-1.schema.json by spec/tools/schemas.mjs; do not edit. A definition with form canonical. See spec/wire-schemas.md.';
  s.properties.form = { const: 'canonical' };
  s.$defs.expr = { description: 'An expression position.', $ref: COMMON + 'astNode' };
  s.$defs.enumMember = { description: 'Canonical form writes every member as an object.', $ref: COMMON + 'enumMemberObject' };
  return s;
}

export const compiler = (allErrors) => new Ajv2020({ strict: true, strictTypes: false, strictRequired: false, allErrors });

// The validator for any document, the record validators, the validator of the draft host exchange
// contract, and the parsed versions of the core schema and of the generated-schema projection.
export function load() {
  const source = read('definition-source-1.schema.json');
  const canonical = read('definition-canonical-1.schema.json');
  const schemas = [read('common-1.schema.json'), source, canonical, read('package-1.schema.json'), read('record-1.schema.json'),
    read('document-1.schema.json')];
  const ajv = compiler(true).addSchema(schemas);
  const record = (def) => ajv.getSchema(`urn:ifcx-param:schema:record:1#/$defs/${def}`);
  return {
    validate: ajv.getSchema('urn:ifcx-param:schema:document:1'),
    validateDerived: record('derived'),
    validateRecordSet: record('recordSet'),
    // This one stops at the first error: a message within its limits can hold millions of them.
    validateHostExchange: compiler(false).addSchema(schemas).compile(read('host-exchange-0.schema.json')),
    canonicalCurrent: format(canonical) === format(canonicalSchema(source)),
    // Every published version, in order (wire-schemas.md, Schema versions).
    core: [read('core-1.ifcx').schemas],
    generated: [read('generated-1.json')],
    common: read('common-1.schema.json').$defs,
  };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  writeFileSync(DIR + 'definition-canonical-1.schema.json', format(canonicalSchema(read('definition-source-1.schema.json'))));
}
