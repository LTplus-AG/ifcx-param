/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The four ways into the same evaluator, each a complete example. */

/** `notes` stand below the code and are not copied with it. */
export interface Snippet { id: string; name: string; title: string; text: string; code: string; notes?: string; more: readonly { text: string; href: string }[] }

const GUIDE = 'https://github.com/LTplus-AG/ifc-lite/blob/main/docs/guide';

export const SNIPPETS: readonly Snippet[] = [
  {
    id: 'browser', name: 'Browser', title: 'Evaluate in a page',
    text: 'Two WebAssembly modules: the evaluator for values, checks and properties, and the geometry kernel for meshes and digests. This page runs on them.',
    code: `import { init, load, digest } from 'ifcx-param';
import wasm, { IfcxParamFile } from '@ifc-lite/wasm/ifcx-param';

await Promise.all([init(), wasm()]);

const text = await (await fetch('/basin.source.json')).text();
const loaded = load(text);
if (!loaded.ok) throw new Error(loaded.diagnostics[0].message);

const { canonical } = loaded.document;
const digested = digest(canonical);
if (!digested.ok) throw new Error(digested.diagnostics[0].message);
const pin = digested.digest;
const file = new IfcxParamFile([canonical], []);

const node = { inherits: {}, attributes: {
  'ifcxparam::ref': { definition: 'example.org/basin@1.0.0', digest: pin },
  'ifcxparam::value::org.example::basin::width': 0.9, // metres
} };
const baked = file.evaluate(pin, 'basin', JSON.stringify({ basin: node }), ['Body']);
if (baked.status === 'ok') {
  for (const part of baked.children) console.log(part.name, part.outputDigest);
}`,
    more: [{ text: 'ifcx-param on npm', href: 'https://www.npmjs.com/package/ifcx-param' }],
  },
  {
    id: 'cli', name: 'Command line', title: 'Bake a catalogue, write IFC',
    text: 'One definition and one data package give a file with every article. The same file then becomes IFC4 or IFC4.3 for the tools of today.',
    code: `# every row of the catalogue, or only some
ifc-lite param batch duct-valve.json \\
  --package duct-valve-catalog.json \\
  --rows C160 --out valve.ifcx --report report.json

# the same product for today's tools
ifc-lite convert valve.ifcx --ifcx-mode products \\
  --schema IFC4X3 --ifcx-geometry solids \\
  --out valve.ifc --json

# does your own evaluator agree?
npx -y ifcx-param conformance`,
    more: [{ text: 'Parametric products guide', href: `${GUIDE}/parametric-products.md` }, { text: 'CLI reference', href: `${GUIDE}/cli.md` }],
  },
  {
    id: 'mcp', name: 'Agents, MCP', title: 'Let an agent author one',
    text: 'The evaluator is also a tool server. An agent drafts a definition, checks it, flexes it through its cases and reads the errors, all on your own machine.',
    code: `{
  "mcpServers": {
    "ifcx-param": {
      "command": "npx",
      "args": ["-y", "ifcx-param", "--bundle", "./definitions"]
    }
  }
}`,
    notes: `// param_examples   definitions to start from
// param_check      load a draft, get every error with its place
// param_edit       change a draft by a patch
// param_flex       evaluate it with values
// param_cases      run its flex cases
// param_preview    look at it
// param_explain    ask why a value is what it is`,
    more: [{ text: 'MCP guide', href: `${GUIDE}/mcp.md` }],
  },
  {
    id: 'sdk', name: 'SDK', title: 'Place it in a model',
    text: 'The packages of IFClite place a product on a storey of an IFCX model and export the model as IFC: swept solids where the definition allows, triangles where it cuts.',
    code: `import * as evaluator from 'ifcx-param';
import wasm, * as kernel from '@ifc-lite/wasm/ifcx-param';
import { applyParamDraftOps, ifcxParamEvaluator } from '@ifc-lite/ifcx';
import { createLocalParamHost } from '@ifc-lite/param-runtime/local';
import { exportParametricIfcx } from '@ifc-lite/create';

await Promise.all([evaluator.init(), wasm()]);
const host = createLocalParamHost(kernel, evaluator);

const { layer, schemas } = await applyParamDraftOps({ stack: [model] }, [{
  op: 'place', storey: 'level-1', definition, position: [2.4, 0, 0],
  name: 'Basin 01', inputs: { width: 0.9, ceramic: { ref: 'material-ceramic' } },
}], host);

const placed = { ...model, schemas, data: [...model.data, ...layer] };
const { content, issues } = await exportParametricIfcx([placed], {
  schema: 'IFC4X3', evaluator: ifcxParamEvaluator({ load: evaluator.load }),
});`,
    more: [{ text: 'Export rules and limits', href: `${GUIDE}/exporting.md` }],
  },
];
