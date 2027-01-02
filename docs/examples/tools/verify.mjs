/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Recomputes every digest, path and hash in an example IFCX file from the file alone, using the
// preimages in ../../spec-sketch.md, and re-evaluates the scalar parts it can (flex cases, ports,
// properties, envelopes) with the small evaluator in evaluate.mjs. Scope: one layer, composition over
// one `*Type` edge. Usage: node verify.mjs <file.ifcx>; exits 1 on any failure.
import { generatedSites } from './booleans.mjs';
import { curveBudget, drawCurves } from './curves.mjs';
import { isUtf8 } from 'node:buffer';
import { readFileSync, realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import {
  jcs, sha, digestOf, uuidv5, ID_NS, evaluationDigest, packageEvaluationProjection, inputsHash, si, definitionKey,
  baseOf, globalId, bakeProfileDigest, effectiveProfile, evaluator, checkValues, runFlex, slotDefaultErrors, storedSlotErrors, isStoredSlot, evalPorts, recordError, evalIfc, envelopeMeshes, lookupPins, outputPreimage, ROLE_FIELD, sourcePreimage, readContext, stored, own,
  lower, consumedIds, placedIds, placements, isWritten, propExpr, instanceRead, releaseAllows, catalogErrors, comparedInputs, leavesOpen, matchingRows, otherRowInputs, selectedAccessories, PARAM, CORE_KEYS, INPUT_KEY_PREFIXES, CATALOG_MEMBERS, parseInputKey, missingMaterials, EvaluationError,
} from './lib.mjs';

// Duplicate member names in a JSON text: the first duplicate's member name, or null. Different
// parsers keep different copies, so a file with one is rejected before anything is read. Text that
// is not JSON throws the parse error first, so the scan below only sees terminated strings.
export function duplicateKey(text) {
  JSON.parse(text);
  const stack = []; let i = 0; let expectKey = false;
  while (i < text.length) {
    const c = text[i];
    if (c === '"') {
      let j = i + 1; while (j < text.length && text[j] !== '"') j += text[j] === '\\' ? 2 : 1;
      if (expectKey) {
        const k = JSON.parse(text.slice(i, j + 1)); const keys = stack[stack.length - 1];
        if (keys.has(k)) return k; keys.add(k); expectKey = false;
      }
      i = j + 1; continue;
    }
    if (c === '{') { stack.push(new Set()); expectKey = true; } else if (c === '[') stack.push(null);
    else if (c === '}' || c === ']') stack.pop();
    else if (c === ',') expectKey = stack[stack.length - 1] instanceof Set;
    i++;
  }
  return null;
}
const KEY = /^[A-Za-z0-9_.-]{1,64}$/;
const isInputKey = (k) => INPUT_KEY_PREFIXES.some((p) => k.startsWith(p));
// A value, slot or bind key split into its kind and id; `named` says whether it names a declared
// input of `doc`. A bind key names none: what it binds is 1.2 (`spec/context.md`, Later releases).
function inputKey(k, doc) {
  const p = parseInputKey(k);
  if (!p) return { named: false };
  const { kind, key, id } = p;
  const declared = kind !== 'bind' && Object.hasOwn(doc.inputs, id);
  return { kind, id, named: key === definitionKey(doc.id) && declared };
}
// Input values as written on a node (`values`) and the scalar ones the evaluator gets (`given`):
// material and slot values do not reach it.
const nodeValues = (doc, A) => {
  const key = definitionKey(doc.id); const values = {}; const given = {};
  for (const [id, inp] of Object.entries(doc.inputs)) {
    const v = A[`ifcxparam::value::${key}::${id}`] ?? A[`ifcxparam::slot::${key}::${id}`];
    if (v === undefined) continue;
    values[id] = v;
    if (inp.type !== 'material' && !inp.type.slot) given[id] = v;
  }
  return { values, given };
};
// Those of the values an instance resolves to that the evaluator gets.
const scalars = (doc, values) => Object.fromEntries(Object.entries(values).filter(([id]) => own(doc.inputs, id) && doc.inputs[id].type !== 'material' && !doc.inputs[id].type.slot));
const INSTANCE_REQUIRED = ['inputsHash', 'sourceHash', 'bakeProfileDigest', 'dependencies', 'outputDigest', 'evaluator', 'language'];
const INSTANCE_OPTIONAL = ['context', 'outputs', 'ports', 'portsDigest'];
// Record members of a release after 1.0 (the role table in spec/hashes-records.md).
const RECORD_SINCE = { outputs: '1.1', cuts: '1.1', baseKnown: '1.1' };

export function verify(file) {
  const lines = []; let checks = 0; let fails = 0;
  const expected = new Map(); // recomputed inputsHash and sourceHash per record, for the selftest
  const ok = (cond, what) => { checks++; if (!cond) { fails++; lines.push('FAIL ' + what); } return cond; };
  // Absence is not null: a stored null never stands for a member the definition does not produce.
  const same = (a, b) => (a === undefined) === (b === undefined) && (a === undefined || jcs(a) === jcs(b));
  // An evaluation error or a malformed node is a failed check, never a crash of the verifier.
  const attempt = (what, fn) => { try { fn(); } catch (e) { ok(false, `${what}: ${e.message}`); } };
  // Every property the definition computes, as stored on a node: on a type node `A` its attributes, which hold none
  // that reads an instance-scoped input or a context, and on an instance the composed ones, where `held` are its own.
  const checkProps = (doc, A, ev, where, held) => {
    for (const [k, node] of Object.entries(doc.properties || {})) {
      const read = instanceRead(doc, node);
      if (read !== undefined && !held) { ok(!Object.hasOwn(A, k), `property ${k} ${where} reads ${read}, so it belongs on the occurrence`); continue; }
      ok(Object.is(own(read === undefined ? A : held, k), isWritten(node, ev) ? ev(propExpr(node)) : undefined), `property ${k} ${where}`);
    }
  };
  ok(Array.isArray(file?.data) && file.data.every((n) => n && typeof n === 'object'), 'data is a list of nodes');
  const data = Array.isArray(file?.data) ? file.data.filter((n) => n && typeof n === 'object') : [];
  const nodes = new Map(data.map((n) => [n.path, n]));
  // One entry per path: the verifier reads one layer and checks each path once, so a second entry would go unchecked.
  ok(nodes.size === data.length, 'each node path appears once');
  const project = data.find((n) => n.attributes?.['bsi::ifc::class']?.code === 'IfcProject');
  const profile = project?.attributes?.['ifcxparam::bakeProfile'];
  ok(project && Array.isArray(profile?.representations), 'project node with a bake profile');

  // Embedded documents: path from digest, digest over the string's UTF-8 bytes, canonical form, identity
  // fields, and listed under the project as definition:<hex digest>, in both directions.
  const docs = new Map();
  const unloaded = new Set(); // documents a load rule refused, whose ops may form a cycle
  const listed = Object.entries(project?.children || {}).filter(([k]) => k.startsWith('definition:'));
  for (const n of data) {
    const s = n.attributes?.['ifcxparam::definition'];
    if (s === undefined) continue;
    if (!ok(typeof s === 'string', `embedded document ${n.path} is a string`)) continue;
    let doc;
    try { doc = JSON.parse(s); } catch (e) { ok(false, `embedded document ${n.path} parses: ${e.message}`); continue; }
    const d = sha(s);
    ok(n.path === uuidv5(ID_NS, 'definition/' + d), `embedded document path ${n.path}`);
    attempt(`canonical form of embedded document ${n.path}`, () => ok(jcs(doc) === s, `embedded document ${n.path} is in canonical (RFC 8785) form`));
    if (!ok(doc && ['definition', 'package'].includes(doc.kind) && doc.id && doc.version && doc.form === 'canonical', `identity fields of ${doc?.id ?? n.path}`)) continue;
    // Load rules the lowering applies (id, version and URI grammar, closed members, the IFC attribute
    // allowlist); a canonical document is a fixed point of the lowering.
    unloaded.add(doc);
    attempt(`load rules of ${doc.id}`, () => { const { doc: lowered } = lower(doc); unloaded.delete(doc); ok(jcs(lowered) === s, `${doc.id} is unchanged by lowering`); });
    docs.set(d, doc);
    ok(project?.children?.[`definition:${d.slice(7)}`] === n.path, `embedded document ${doc.id} listed under the project by its digest`);
  }
  for (const [name, p] of listed) ok(docs.get('sha256-' + name.slice(11)) && nodes.get(p)?.attributes?.['ifcxparam::definition'], `project child ${name} names an embedded document with that digest`);

  // Lookup packages a definition pins, resolved from the embedded documents.
  const packageSource = new Map(); // package document -> evaluation digest, hashed once
  const sourceOf = (pkg) => { if (!packageSource.has(pkg)) packageSource.set(pkg, digestOf(packageEvaluationProjection(pkg))); return packageSource.get(pkg); };
  const lookupTables = (doc) => Object.fromEntries(Object.entries(lookupPins(doc)).map(([name, pin]) => [name, docs.get(pin.digest)]).filter(([, pkg]) => pkg));
  const resolvePackages = (doc, where) => {
    const packages = {}; const deps = {}; const source = {};
    for (const [name, pin] of Object.entries(lookupPins(doc))) {
      const pkg = docs.get(pin.digest);
      if (!ok(pkg?.kind === 'package' && `${pkg.id}@${pkg.version}` === pin.package && pkg.for === doc.id, `lookup package ${name} of ${doc.id} embedded and matching its pin${where}`)) continue;
      packages[name] = pkg; deps[name] = pin.digest; source[name] = sourceOf(pkg);
    }
    return { packages, deps, source };
  };
  for (const doc of docs.values()) {
    if (doc.kind !== 'definition') continue;
    attempt(`flex ${doc.id}`, () => {
      for (const r of runFlex(doc, resolvePackages(doc, '').packages)) ok(!r.problems.length, `flex ${doc.id} #${r.index} ${r.problems.join('; ')}`);
    });
    // A slot default passes the carrier checks against its candidate, where that is embedded.
    for (const [id, { type, default: value }] of Object.entries(doc.inputs || {})) {
      const candidate = type?.slot && docs.get(value?.digest);
      if (candidate?.kind !== 'definition') continue;
      attempt(`slot default ${id} of ${doc.id}`, () => {
        const wrong = slotDefaultErrors(doc, id, candidate, value).map(({ code, pointer }) => (pointer ? `${pointer} ${code}` : code));
        ok(!wrong.length, `slot default ${id} of ${doc.id} fits its slot and ${candidate.id}: ${wrong.join(', ')}`);
      });
    }
  }
  // Value and slot keys name declared inputs of the pinned definition, a slot key a slot input.
  function checkInputKeys(doc, attrs, where) {
    for (const k of Object.keys(attrs || {}).filter(isInputKey)) {
      const { kind, id, named } = inputKey(k, doc);
      ok(named && (kind === 'slot') === !!doc.inputs[id].type?.slot, `${k} names a declared input of ${doc.id} on ${where}`);
    }
  }
  // Carrier checks on every stored slot key of a node (type node or occurrence, overridden or not).
  function checkSlotKeys(doc, attrs, where) {
    for (const [k, v] of Object.entries(attrs || {})) {
      if (!isInputKey(k)) continue;
      const { kind, id, named } = inputKey(k, doc);
      if (!named || kind !== 'slot' || !doc.inputs[id].type?.slot) continue;
      if (!ok(isStoredSlot(v), `slot key ${k} on ${where} holds a stored slot value`)) continue;
      const candidate = docs.get(v.digest);
      if (!ok(candidate?.kind === 'definition' && `${candidate.id}@${candidate.version}` === v.definition, `slot key ${k} on ${where} pins an embedded definition matching its pin`)) continue;
      attempt(`slot key ${k} on ${where}`, () => {
        const wrong = storedSlotErrors(doc, id, candidate, v, (d) => docs.get(d)).map(({ code, pointer }) => (pointer ? `${pointer} ${code}` : code));
        ok(!wrong.length, `slot key ${k} on ${where} fits its slot and ${candidate.id}: ${wrong.join(', ')}`);
      });
    }
  }

  // ifcx-param keys: only the core keys and the input prefixes; catalog fields a closed list.
  for (const n of data) {
    for (const k of Object.keys(n.attributes || {})) if (k.startsWith('ifcxparam::')) ok(CORE_KEYS.includes(k) || isInputKey(k), `known ifcx-param key ${k} on ${n.path}`);
    const cat = n.attributes?.['ifcxparam::catalog'];
    if (cat) ok(Object.keys(cat).every((k) => CATALOG_MEMBERS.includes(k)), `catalog fields are the listed ones ${n.path}`);
  }

  // Baked nodes: outputDigest over own attributes without the marker and own inherits ({} when absent).
  const baked = new Map();
  for (const n of data) {
    const m = n.attributes?.['ifcxparam::baked'];
    if (!m) continue;
    const { 'ifcxparam::baked': _, ...attributes } = n.attributes;
    // A valid mesh: finite 3D points, triangle indices that are integers within the points.
    const mesh = attributes['usd::usdgeom::mesh']; const P = mesh?.points; const F = mesh?.faceVertexIndices;
    const curves = attributes['usd::usdgeom::basiscurves'];
    if (curves) {
      const fields = file.schemas?.['usd::usdgeom::basiscurves']?.value?.objectRestrictions?.values;
      ok(fields?.points?.arrayRestrictions?.value?.arrayRestrictions?.value?.dataType === 'Real'
        && fields.curveVertexCounts?.arrayRestrictions?.value?.dataType === 'Integer'
        && fields.type?.dataType === 'String' && fields.wrap?.dataType === 'String', 'inline curve descriptor');
      const { points, curveVertexCounts: counts } = curves;
      ok(!mesh && !Object.keys(n.inherits ?? {}).length && curves.type === 'linear' && curves.wrap === 'nonperiodic'
        && Array.isArray(points) && points.length <= 1000000 && points.every((p) => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite))
        && Array.isArray(counts) && counts.length && counts.every((k) => Number.isSafeInteger(k) && k >= 2)
        && counts.reduce((a, b) => a + b, 0) === points.length, `linear curves ${n.path}`);
    } else ok(Array.isArray(P) && P.length > 0 && Array.isArray(F) && F.length > 0, `non-empty mesh ${n.path}`);
    if (Array.isArray(P) && Array.isArray(F)) {
      ok(P.every((p) => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite)), `mesh points are finite 3D points ${n.path}`);
      ok(F.length % 3 === 0 && F.every((i) => Number.isInteger(i) && i >= 0 && i < P.length), `mesh indices are triangles within the points ${n.path}`);
    }
    // What a baked node inherits adds no geometry, visibility or transform outside its digest.
    for (const [edge, p] of Object.entries(n.inherits || {})) {
      ok(!Object.keys(nodes.get(p)?.attributes || {}).some((k) => k.startsWith('usd::')), `${edge} inherited by baked node ${n.path} carries no usd attributes`);
    }
    // Hashed after the mesh is checked: a value with no canonical form, such as 1e999, has no digest.
    let d;
    attempt(`digest of baked node ${n.path}`, () => { d = digestOf(outputPreimage(attributes, n.inherits)); });
    ok(m.outputDigest === d, `baked marker digest ${n.path}`);
    ok(n.path === uuidv5(ID_NS, 'baked/' + d), `baked path ${n.path}`);
    baked.set(n.path, d);
  }

  const isVoid = (name) => name === 'Void' || name.startsWith('Void.');
  // Composition used here: own attributes over those inherited through one "...Type" edge.
  const typeEdge = (n) => Object.entries(n.inherits || {}).find(([k]) => k.endsWith('Type'));
  const composed = (n) => { const e = typeEdge(n); return { ...(e ? nodes.get(e[1])?.attributes : {}), ...n.attributes }; };
  // A host lookup needs only one field. Share the type's attributes
  // across parents and preserve an own null that masks an inherited value.
  const hostTypes = new Map();
  function hostField(parent, key) {
    if (!parent) return undefined;
    if (Object.hasOwn(parent.attributes ?? {}, key)) return parent.attributes[key];
    if (!hostTypes.has(parent)) {
      const edge = typeEdge(parent);
      hostTypes.set(parent, edge && nodes.get(edge[1])?.attributes);
    }
    return own(hostTypes.get(parent), key);
  }
  const hostDocument = (parent) => docs.get(hostField(parent, 'ifcxparam::ref')?.digest);
  const pinned = (attrs) => docs.get(attrs?.['ifcxparam::ref']?.digest);
  const catalogPairs = new Set();
  // Type nodes: targets of a `*Type` edge, and nodes marked as one by a `*Type` class, a row or
  // catalog fields and having no type edge of its own, so a type no occurrence inherits from is
  // still checked as a type and an occurrence carrying a row is not exempt from the record rule.
  const ownTypeMark = (a) => /Type$/.test(a?.['bsi::ifc::class']?.code || '') || Object.hasOwn(a || {}, 'ifcxparam::row') || Object.hasOwn(a || {}, 'ifcxparam::catalog');
  const typeNodes = new Set([...data.map(typeEdge).filter(Boolean).map(([, p]) => p), ...data.filter((n) => !typeEdge(n) && ownTypeMark(n.attributes)).map((n) => n.path)]);
  // Each element starts another child list in the same instance. A shared use starts
  // a new instance, with its own definition, bindings, stamp and relative use sites.
  function generatedOps(holder, basePath = '#/representations') {
    const ops = new Map(); const nested = []; const deep = [];
    if (unloaded.has(holder)) return { ops, nested, deep };
    for (const [i, entry] of (holder?.representations ?? []).entries()) {
      const only = placedIds(entry);
      const top = (entry.ops ?? []).map((o, j) => [o, `${basePath}/${i}/ops/${j}`]);
      const draws = placements(top);
      // `repeats` holds the keyed repeats around `x`, the outermost first; a `place` draws under those of its target.
      const walk = (x, path, repeats, guards, placed = false) => {
        if (Array.isArray(x)) { x.forEach((o, j) => walk(o, `${path}/${j}`, repeats, guards)); return; }
        if (!x || typeof x !== 'object' || (!placed && only.has(x.id))) return;
        if (x.op === 'element' || (x.op === 'use' && x.shared)) {
          if (repeats.length > 1) deep.push(x.id);
          else { const list = ops.get(x.id) ?? []; list.push({ op: x, path, repeat: repeats[0], guards }); ops.set(x.id, list); }
          return;
        }
        const next = x.when === undefined ? guards : [...guards, (ev) => ev(x.when)];
        if (x.op === 'use') nested.push({ op: x, guards: next });
        if (x.op === 'group') walk(x.ops, `${path}/ops`, repeats, next);
        if (x.op === 'repeat') walk(x.body, `${path}/body`, x.key === undefined ? repeats : [...repeats, x], next);
        if (x.op === 'switch') for (const [key, choice] of Object.entries(x.cases ?? {})) {
          walk(choice, `${path}/cases/${key}`, repeats, [...next, (ev) => String(ev(x.on)) === key]);
        }
        if (x.op === 'place' || x.op === 'mirror') {
          for (const d of draws.get(x) ?? []) for (const [o, p] of d.with ?? []) {
            walk(o, p, repeats.slice(0, d.keys), next, o === d.op);
          }
        }
      };
      const entryGuards = entry.when === undefined ? [] : [(ev) => ev(entry.when)];
      for (const [o, p] of top) walk(o, p, [], entryGuards);
    }
    return { ops, nested, deep };
  }
  // `:` and `~` follow the id of an op in a derived name. After any other word they are the writer's own.
  const opIds = (doc) => { const ids = new Set(); JSON.stringify(doc.representations, (k, x) => { if (typeof x?.op === 'string' && typeof x.id === 'string') ids.add(x.id); return x; }); return ids; };
  const namesOp = (ids, name) => /[:~]/.test(name) && ids.has(name.split(/[:~]/)[0]);
  const generated = []; const generatedPaths = new Set();
  const scopes = new Map(); const generatedUses = new Map(); const elements = new Set();
  for (const root of data) {
    const doc = pinned(composed(root)); if (!doc) continue;
    const ids = opIds(doc); const list = [];
    scopes.set(root, list);
    function collect(n, holder, prefix, basePath = '#/representations') {
      const group = generatedOps(holder, basePath);
      const have = []; const outputs = new Map();
      list.push({ ...group, n, holder, prefix, basePath, have, outputs });
      for (const [name, p] of Object.entries(n.children ?? {})) {
        const id = name.split(':')[0]; const sites = group.ops.get(id); const site = sites?.[0];
        if (baked.has(p)) outputs.set(name, p);
        if ((name.includes('~') && namesOp(ids, name)) || group.nested.some(({ op }) => op.id === id)) {
          ok(false, `cannot resolve nested child name ${name} of ${n.path}`);
        } else if (group.deep.includes(id) || (sites?.some((s) => s.guards.length) && typeNodes.has(n.path))) {
          ok(false, `cannot check generated child ${name} of ${n.path} under a nested repeat or a conditional ancestor`);
        } else if (site && !root.attributes?.['ifcxparam::derived']) {
          // Only the owning instance's record can account for a generated edge.
          // Never register a subtree whose owner will skip checkInstance.
          ok(false, `generated child ${name} of ${n.path} without a derived record on ${root.path}`);
        } else if (site) {
          const edge = [n, name, p]; generated.push(edge); have.push(edge);
          if (generatedPaths.has(p)) continue;
          generatedPaths.add(p);
          if (site.op.op === 'use') generatedUses.set(p, { root, parent: n, name, ...site });
          else {
            elements.add(p);
            const child = nodes.get(p);
            if (child) collect(child, site.op, prefix + name + '/', `${site.path}/representations`);
          }
        }
      }
    }
    collect(root, doc, '');
  }
  function bakedOutputs(root) {
    const list = scopes.get(root);
    if (!list) return new Map(Object.entries(root.children ?? {}).filter(([, path]) => baked.has(path)));
    const edges = new Map();
    for (const { prefix, outputs } of list) for (const [name, path] of outputs) edges.set(prefix + name, path);
    return edges;
  }
  // The pin of what a `use` of `doc` places, whose instance has `values`: its `ref`, or its slot value's.
  const slotValue = (doc, values, id) => own(values, id) ?? (doc.inputs[id]?.default && stored(doc.inputs[id].default));
  const usePin = (doc, values, op) => { const { definition, digest } = op.ref ?? slotValue(doc, values, op.slot) ?? {}; return digest && { definition, digest }; };
  // The values an instance resolves to, by input id in stored form, without those at their default. A generated
  // child's are those its use site gives, never its own keys (value-resolution.md, Generated children): what the
  // `use` binds, then the `values` of the slot value. A material neither sets is its default `{uri}` (V5).
  const parentValues = new Map();
  function instanceValues(n, doc) {
    const site = generatedUses.get(n.path);
    if (!site) return nodeValues(doc, composed(n)).values;
    const { root: parent, name, op, repeat } = site;
    const outer = hostDocument(parent); const key = name.split(':').slice(1);
    if (!parentValues.has(parent)) parentValues.set(parent, instanceValues(parent, outer));
    const values = parentValues.get(parent);
    const { ev, evWith } = evaluator(outer, scalars(outer, values), lookupTables(outer), parent.attributes?.['ifcxparam::derived']?.context || {});
    let bound = {};
    if (repeat) {
      const count = ev(repeat.count); let i = 0;
      while (i < count && String(evWith({ [repeat.index]: i }, repeat.key)) !== key.join(':')) i++;
      bound = { [repeat.index]: i };
    }
    const out = { ...(op.slot && slotValue(outer, values, op.slot)?.values) };
    for (const [input, node] of Object.entries(op.values || {})) {
      const type = own(doc.inputs, input)?.type;
      // A material or slot binding is a bare reference: it passes the value in effect in the form it has.
      if (type !== 'material' && !type?.slot) { out[input] = evWith(bound, node); continue; }
      const passed = own(values, node.args[0]) ?? stored(outer.inputs[node.args[0]]?.default);
      if (passed !== null) out[input] = passed;
    }
    for (const [input, { type, default: uri }] of Object.entries(doc.inputs)) if (type === 'material' && uri !== undefined) out[input] ??= uri;
    return out;
  }
  const materialUri = (v) => v?.uri ?? nodes.get(v?.ref)?.attributes?.['bsi::ifc::material']?.uri;
  // The keys of the generated child `n` hold the values its use site gives (`childValue`): a material at its
  // default URI is a node with that URI.
  function checkChildValues(n, doc, values) {
    const held = nodeValues(doc, n.attributes).values;
    for (const [id, input] of Object.entries(doc.inputs)) {
      const v = own(values, id) ?? (input.default === undefined ? undefined : stored(input.default)); const k = own(held, id);
      ok(input.type === 'material' && v?.uri !== undefined ? k?.ref !== undefined && materialUri(k) === v.uri : same(k, v), `childValue: ${id} of ${n.path} is the value its use site gives`);
    }
  }
  // The `inherits` of each baked child of a representation: the material node of its part, and none for a part at
  // a material's default URI (hashes-records.md, H7), over the entries that are drawn: two may have one key.
  // What a non-shared use merges in is not followed.
  function checkBakedMaterials(n, outputs, holder, values, consumed, ev) {
    for (const r of holder.representations ?? []) {
      if (r.when !== undefined && !ev(r.when)) continue;
      const parts = []; let merged = false;
      const walk = (op) => {
        if (op.op === 'element' || consumed.has(op.id) || op.emit === false) return;
        if (op.op === 'use') { merged ||= !op.shared; return; }
        const inner = op.op === 'group' ? op.ops : op.op === 'repeat' ? [op.body] : op.op === 'switch' ? Object.values(op.cases) : op.op === 'place' || op.op === 'mirror' ? undefined : [];
        if (!inner) { merged = true; return; }
        inner.forEach(walk);
        const input = op.material?.args?.[0];
        if (!inner.length) parts.push([op.part ?? input, input && own(values, input)?.ref]);
      };
      r.ops.forEach(walk);
      if (merged) continue;
      const key = r.targetView === undefined ? r.identifier : `${r.identifier}@${r.targetView}`;
      for (const child of [...outputs.keys()].filter((c) => c === key || c.startsWith(`${key}.`))) {
        const refs = parts.filter(([part]) => child === key || child === `${key}.${part}`).map(([, ref]) => ref);
        ok(!refs.length || refs.includes(nodes.get(n.children[child])?.inherits?.material), `${child} of ${n.path} inherits the material node of its part, or none at a default URI`);
      }
    }
  }

  // Derived record roles: members [required, optional] and the checks particular to the role. An
  // instance is an occurrence or a generated child; a parametric host is an instance whose record
  // has cuts or baseKnown, and then needs both; a plain host is an unpinned node with a record.
  const ROLES = {
    instance: { label: 'instance', members: [INSTANCE_REQUIRED, INSTANCE_OPTIONAL], check: checkInstance },
    parametricHost: { label: 'parametric host', members: [[...INSTANCE_REQUIRED, 'cuts', 'baseKnown'], INSTANCE_OPTIONAL], check: (n, rec, A) => checkInstance(n, rec, A, true) },
    plainHost: { label: 'plain host', members: [['sourceHash', 'outputDigest', 'cuts', 'baseKnown', 'evaluator'], []], check: checkPlainHost },
  };

  // Element attributes are checked with the owning instance.
  for (const n of data) {
    if (n.attributes?.['ifcxparam::ifc'] === undefined || typeNodes.has(n.path) || elements.has(n.path)) continue;
    ok(composed(n)['ifcxparam::ref'] && n.attributes['ifcxparam::derived'], `ifc attributes on ${n.path}, which is neither a type node nor an evaluated instance`);
  }

  // A record is a snapshot. Resolve host fields from the composed parent before comparing it.
  const parents = new Map();
  for (const parent of data) for (const path of Object.values(parent.children ?? {})) {
    if (!parents.has(path)) parents.set(path, new Set());
    parents.get(path).add(parent);
  }
  // Visit each ancestor once for all openings, since several routes can reach the same storey.
  // A node whose parents give different heights keeps that, so every opening under it says so.
  const AMBIGUOUS = Symbol('ambiguous');
  const heights = new Map();
  function openingHeight(n) {
    const stack = [[n]];
    while (stack.length) {
      const [at, rise] = stack.pop();
      if (rise !== undefined) {
        const values = new Set();
        for (const p of parents.get(at.path) ?? []) {
          const h = heights.get(p);
          values.add(typeof h === 'number' ? h + rise : h);
        }
        heights.set(at, values.size > 1 || values.has(AMBIGUOUS) ? AMBIGUOUS : values.values().next().value);
        continue;
      }
      if (heights.has(at)) continue;
      heights.set(at, undefined);
      if (hostField(at, 'bsi::ifc::class')?.code === 'IfcBuildingStorey') {
        heights.set(at, 0);
        continue;
      }
      const place = hostField(at, 'usd::xformop');
      if (place !== undefined) {
        const m = place?.transform;
        if (!Array.isArray(m) || m.length !== 4 || !m.every((r) => Array.isArray(r) && r.length === 4 && r.every(Number.isFinite))) continue;
        const [[c, s, x, u], [a, b, y, v], [i, j, z, w], [,,, k]] = m;
        if (x || y || i || j || u || v || w || z !== 1 || k !== 1 ||
            Math.abs(c * c + s * s - 1) > 1e-12 || Math.abs(a + s) > 1e-12 || Math.abs(b - c) > 1e-12) continue;
      }
      stack.push([at, place?.transform[3][2] ?? 0]);
      for (const p of parents.get(at.path) ?? []) stack.push([p]);
    }
    const z = heights.get(n);
    ok(z !== AMBIGUOUS, `ambiguous view cut of ${n.path}`);
    return z === AMBIGUOUS ? undefined : z;
  }
  const memberships = new Map();
  const includes = (list, value) => {
    if (!Array.isArray(list)) return list.includes(value);
    if (!memberships.has(list)) memberships.set(list, new Set(list));
    return memberships.get(list).has(value);
  };
  // The definition of a host occurrence without a record. Such a host has no record whose check reports that the file lacks it, so that is
  // reported here, once.
  const hostDefinitions = new Map();
  function hostDefinition(host) {
    if (!hostDefinitions.has(host)) {
      const ref = hostField(host, 'ifcxparam::ref'); const doc = docs.get(ref?.digest);
      const named = typeof ref?.definition === 'string' && typeof ref.digest === 'string';
      const found = ok(named, `host ${host.path} has no result and its ifcxparam::ref is malformed`)
        && ok(doc?.kind === 'definition' && `${doc.id}@${doc.version}` === ref.definition, `host ${host.path} has no result and its definition ${ref.definition} is not in the file`);
      hostDefinitions.set(host, found ? doc : undefined);
    }
    return hostDefinitions.get(host);
  }
  // What a host occurrence without a record gave those that read it. It was evaluated before them, and only its cut did not succeed, so
  // its outputs and computed properties follow from its values. Worked out once, when a context is bound to it. `unread` is why
  // this tool cannot; a host whose evaluation `failed` gave nothing, not even an attribute that is stored on it.
  const workedOut = new Map();
  function workOut(host) {
    if (!workedOut.has(host)) {
      // What a host that reads itself, through others, finds.
      let result = { failed: true }; workedOut.set(host, result);
      const doc = hostDefinition(host);
      if (!doc) result = { unread: `the definition of ${host.path} is not in the file` };
      else try {
        const given = scalars(doc, instanceValues(host, doc));
        const { ev, run } = evaluator(doc, given, lookupTables(doc), currentContext(host, doc, { context: { handedness: 'normal' } }, true));
        if (!checkValues(doc, given) && run().geometry) {
          const outputs = Object.fromEntries(Object.entries(doc.interface?.outputs ?? {}).map(([id, o]) => [id, ev(o.expr)]));
          const properties = Object.fromEntries(Object.entries(doc.properties ?? {}).filter(([, p]) => isWritten(p, ev)).map(([k, p]) => [k, ev(propExpr(p))]));
          result = { outputs, properties };
        }
      } catch (e) {
        if (!(e instanceof EvaluationError)) {
          result = { unread: e.message };
          lines.push(`warning: what is read of ${host.path} is not checked: it has no result and cannot be worked out here: ${e.message}`);
        }
      }
      workedOut.set(host, result);
    }
    return workedOut.get(host);
  }
  function currentContext(n, doc, rec, unrecorded = false) {
    const site = generatedUses.get(n.path);
    const hosts = [...(parents.get(n.path) ?? [])];
    const opening = Object.keys(doc.interface?.voids ?? {}).length > 0;
    const bound = { ...rec.context };
    // A generated child is an opening when it has a stored void (cuts.md), which a declared one need not draw.
    if (site && Object.entries(n.children ?? {}).some(([name, path]) => isVoid(name) && baked.has(path))) {
      const outside = hosts.filter((p) => p !== site.parent).map((p) => p.path).sort()[0];
      ok(outside === undefined, `outside host ${outside} of generated opening ${n.path}`);
    }
    if ((opening || unrecorded) && !site) {
      for (const [name, decl] of Object.entries(doc.context ?? {})) {
        if (decl.kind !== 'viewCut') continue;
        const z = profile?.cutHeight === undefined ? undefined : openingHeight(n);
        delete bound[name];
        if (z !== undefined && profile?.cutHeight !== undefined) bound[name] = { height: profile.cutHeight - z };
      }
    }
    const current = fromHost(doc, { ...bound }, site, site?.root ?? hosts[0], unrecorded);
    if (!site && hosts.length > 1 && Object.values(doc.context ?? {}).some((c) => c.from === 'parent')) {
      ok(opening && hosts.slice(1).every((p) => same(current, fromHost(doc, { ...bound }, site, p, unrecorded))), `ambiguous host of ${n.path}`);
    }
    return current;
  }
  function fromHost(doc, bound, site, parent, unrecorded) {
    const outer = hostDocument(parent);
    const stamp = hostField(parent, 'ifcxparam::derived');
    const use = site?.op;
    const without = parent && !site && !stamp && hostField(parent, 'ifcxparam::ref') && !typeNodes.has(parent.path);
    for (const [name, decl] of Object.entries(doc.context ?? {})) {
      if (decl.from !== 'parent') continue;
      const recorded = own(bound, name);
      delete bound[name];
      if (!parent) continue;
      if (site) {
        if (use?.context == null || !includes(use.context, name) || !own(stamp?.context, name)) continue;
      } else if (decl.class && !includes(decl.class, hostField(parent, 'bsi::ifc::class')?.code)) continue;
      const result = without ? workOut(parent) : undefined;
      if (unrecorded && result?.unread) throw new Error(result.unread);
      if (result?.failed) {
        if (unrecorded) throw new EvaluationError(`its host ${parent.path} does not evaluate`);
        // A context that is recorded differs from none, which the caller reports.
        ok(recorded !== undefined, `stale context: an occurrence has a result and its host ${parent.path} does not evaluate`);
        continue;
      }
      const fields = {};
      for (const [field, spec] of Object.entries(decl.provides ?? {})) {
        if (site) {
          const source = own(outer?.context, name);
          if (source?.from === 'parent' && typeof spec.type === 'string' && own(source.provides, field)?.type === spec.type) {
            fields[field] = own(stamp.context[name], field);
          }
          continue;
        }
        const { output, attribute } = spec.from ?? { output: field };
        // A value that the definition does not compute is compared all the same.
        const computed = !outer || (output && own(outer.interface?.outputs, output)) || (attribute && own(outer.properties, attribute));
        if (result?.unread && computed) {
          // The type of an output is declared, so it is compared without an evaluation.
          const declared = output && own(outer?.interface?.outputs, output);
          if (own(recorded, field) !== undefined && (!declared || same(declared.type, spec.type))) fields[field] = own(recorded, field);
          continue;
        }
        const outputs = stamp?.outputs ?? result?.outputs ?? {};
        if (output && Object.hasOwn(outputs, output)) {
          if (same(own(outer?.interface?.outputs, output)?.type, spec.type)) fields[field] = outputs[output];
        } else if (attribute) {
          const value = own(result?.properties, attribute) ?? hostField(parent, attribute);
          if (value !== undefined) fields[field] = value;
        }
      }
      bound[name] = fields;
    }
    return readContext(doc, bound);
  }

  // One per-instance budget shared across a top-level instance and all its generated descendants,
  // independent of the order nodes appear in `file.data`.
  const topInstance = (path) => {
    let cur = path; const seen = new Set();
    while (generatedUses.has(cur) && !seen.has(cur)) {
      seen.add(cur);
      cur = generatedUses.get(cur).root.path;
    }
    return cur;
  };
  const instanceBudgets = new Map();
  const instanceBudget = (path) => {
    const root = topInstance(path);
    let b = instanceBudgets.get(root);
    if (!b) { b = curveBudget(); instanceBudgets.set(root, b); }
    return b;
  };

  // Derived records on occurrences, generated children and cut hosts.
  const listedBaked = new Set();
  // Whether the occurrence at a path can be an opening that is not finished, worked out once however many hosts it has. Its own `failed` counts
  // and not one of its type node.
  const unfinished = new Map();
  const lacksResult = (path) => {
    if (!unfinished.has(path)) {
      const occ = nodes.get(path); const A = occ?.attributes ?? {};
      unfinished.set(path, !!occ && !typeNodes.has(path) && !A['ifcxparam::derived'] && A['ifcxparam::stale']?.status !== 'failed'
        && Object.keys(docs.get(hostField(occ, 'ifcxparam::ref')?.digest)?.interface?.voids ?? {}).length > 0);
    }
    return unfinished.get(path);
  };
  for (const n of data) {
    const rec = n.attributes?.['ifcxparam::derived'];
    const uncut = Array.isArray(rec?.cuts) ? 0 : new Set(openings(n).map((c) => c.child)).size;
    // An occurrence without a record has no result that could look finished.
    if (uncut && !rec && !typeNodes.has(n.path) && hostField(n, 'ifcxparam::ref')) {
      hostDefinition(n);
      lines.push(`warning: ${n.path} has no result, ${uncut} ${uncut === 1 ? 'opening is' : 'openings are'} not cut from it`);
    } else if (uncut) ok(false, `cut pending: ${n.path} has openings but no stamp`);
    // No entry of `cuts` shows an opening that is pending, so the host can look finished without it. An occurrence without a result
    // does not, and a plain host never has one.
    if (rec || !hostField(n, 'ifcxparam::ref')) for (const child of new Set(Object.values(n.children ?? {}))) {
      if (lacksResult(child)) lines.push(`warning: ${n.path} may lack an opening: ${child} has neither a result nor a failed marker`);
    }
    if (rec) {
      const edges = bakedOutputs(n);
      for (const c of Object.keys(rec.outputDigest || {})) listedBaked.add(edges.get(c));
      attempt(`derived record ${n.path}`, () => checkRecord(n, rec, edges));
      continue;
    }
    // A failed first evaluation stores neither generated edges (checked above)
    // nor baked children. A type node itself needs no occurrence record.
    if (typeNodes.has(n.path) || !composed(n)['ifcxparam::ref']) continue;
    // Its own slot keys are checked as any occurrence's: a record does not decide that.
    const doc = pinned(composed(n));
    if (doc?.kind === 'definition') { checkInputKeys(doc, composed(n), n.path); checkSlotKeys(doc, n.attributes, n.path); }
    const bakedChildren = Object.values(n.children || {}).filter((p) => baked.has(p));
    if (ok(!bakedChildren.length, `pinned node ${n.path} has baked children but no derived record`)) {
      lines.push(`  ${n.path}: pinned, no record and no baked children (a failed first evaluation)`);
    }
  }
  // A baked node no record lists is not a failure: it may await compaction.
  for (const p of baked.keys()) if (!listedBaked.has(p)) lines.push(`note: baked node ${p} is listed by no derived record`);

  function checkRecord(n, rec, edges) {
    const A = composed(n);
    const role = ROLES[!A['ifcxparam::ref'] ? 'plainHost'
      : Object.hasOwn(rec, 'cuts') || Object.hasOwn(rec, 'baseKnown') ? 'parametricHost' : 'instance'];
    // A member of a later release than the pinned definition's (RECORD_SINCE) is not allowed.
    const [required, optional] = role.members;
    const language = pinned(A)?.language;
    ok(required.every((k) => Object.hasOwn(rec, k))
      && Object.keys(rec).every((k) => (required.includes(k) || optional.includes(k)) && releaseAllows(language, RECORD_SINCE[k] ?? '1.0')),
    `${role.label} record members ${n.path}`);
    // Every baked child edge has an outputDigest entry and every entry names a baked child edge.
    const bakedEdges = [...edges.keys()].sort();
    ok(same(bakedEdges, Object.keys(rec.outputDigest || {}).sort()), `${n.path} outputDigest lists exactly its baked children`);
    for (const [child, d] of Object.entries(rec.outputDigest || {})) ok(baked.get(edges.get(child)) === d, `${n.path} outputDigest.${child}`);
    // The record as a reader without the definition checks it; checkInstance compares it with one.
    const fault = recordError(rec);
    ok(!fault, `the record of ${n.path}: ${fault?.code} at ${fault?.pointer || 'the record'}`);
    role.check(n, rec, A);
  }
  // Find the openings from the child edges, independently of what the stamp lists.
  function openings(host) {
    const identity = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]];
    const cuts = [];
    for (const child of new Set(Object.values(host.children ?? {}))) {
      const occ = nodes.get(child);
      for (const [name, path] of Object.entries(occ?.children ?? {})) {
        if (!isVoid(name) || !baked.has(path)) continue;
        const placement = occ.attributes?.['usd::xformop'];
        const transform = placement === undefined ? identity : placement?.transform;
        cuts.push({ child, void: name, digest: baked.get(path), transform });
      }
    }
    const order = (a, b) => a < b ? -1 : a > b ? 1 : 0;
    return cuts.sort((a, b) => order(a.child, b.child) || order(a.void, b.void));
  }
  function checkCuts(n, rec) {
    ok(Array.isArray(rec.cuts) && typeof rec.baseKnown === 'boolean' && (!rec.baseKnown || Object.keys(baseOf(rec)).length > 0), `host cuts, baseKnown and BodyBase ${n.path}`);
    const expected = openings(n);
    const stamp = Array.isArray(rec.cuts) ? rec.cuts : [];
    ok(stamp.length === expected.length, `cut pending: ${n.path} must list every opening exactly once`);
    for (const [i, c] of stamp.entries()) {
      const current = expected[i];
      ok(current?.transform !== undefined && same(current, c), `cut ${c.child} of ${n.path} resolves to an opening with a baked ${c.void} and a transform that match it`);
    }
  }
  // Plain host: {v, base, cuts}.
  function checkPlainHost(n, rec) {
    checkCuts(n, rec);
    ok(rec.sourceHash === digestOf({ v: 'ifcx-param-source/1', ...(rec.baseKnown && { base: baseOf(rec) }), cuts: rec.cuts }), `plain host sourceHash ${n.path}`);
  }
  function checkInstance(n, rec, A, cutHost = false) {
    const pin = A['ifcxparam::ref'];
    const doc = docs.get(pin.digest);
    if (!ok(doc?.kind === 'definition', `pinned definition embedded for ${n.path}`)) return;
    const inputs = inputsHash(A, doc);
    ok(rec.inputsHash === inputs, `inputsHash ${n.path}`);
    ok(`${doc.id}@${doc.version}` === pin.definition, `pinned id and version match the document ${n.path}`);
    ok(rec.dependencies?.definition === pin.digest, `dependencies.definition ${n.path}`);
    if (cutHost) checkCuts(n, rec);
    ok(rec.language === doc.language, `record language is the definition's ${n.path}`);
    ok(Object.hasOwn(rec, 'ports') === Object.hasOwn(doc.interface || {}, 'ports'), `record ports present exactly when the definition declares ports ${n.path}`);
    const key = definitionKey(doc.id);
    // Value and slot keys name the pinned definition's declared inputs only, a slot key a slot input and a
    // value key any other, and there is no bind key.
    checkInputKeys(doc, A, n.path);
    checkSlotKeys(doc, n.attributes, n.path);
    const values = instanceValues(n, doc); const given = scalars(doc, values);
    if (generatedUses.has(n.path)) checkChildValues(n, doc, values);
    // Use sites: generated children that carry their own pin.
    const uses = {}; const usePins = {};
    const groups = scopes.get(n);
    for (const { have, prefix } of groups) for (const [, name, p] of have) {
      if (!generatedUses.has(p)) continue;
      const site = prefix + name;
      const cref = nodes.get(p)?.attributes?.['ifcxparam::ref'];
      const cdoc = docs.get(cref?.digest);
      if (ok(cdoc, `use site ${site} of ${n.path} pins an embedded definition`)) { uses[site] = evaluationDigest(cdoc); usePins[site] = cref.digest; }
    }
    ok(same(rec.dependencies?.uses, usePins), `dependencies.uses ${n.path}`);
    checkTables(doc, A, n.path, nodes.get(typeEdge(n)?.[1])?.attributes ?? {});
    const pk = resolvePackages(doc, ` for ${n.path}`);
    ok(same(rec.dependencies?.packages, pk.deps), `dependencies.packages ${n.path}`);
    const eff = effectiveProfile(doc, profile);
    const context = currentContext(n, doc, rec);
    ok(same(context, rec.context ?? {}), `stale context of ${n.path}`);
    const pre = sourcePreimage(doc, { values, uses, packages: pk.source, profile, context, cuts: rec.cuts || [], ...(cutHost && { base: baseOf(rec) }) });
    expected.set(n.path, { inputsHash: inputs, sourceHash: digestOf(pre), bakeProfileDigest: bakeProfileDigest(doc, profile) });
    ok(rec.sourceHash === digestOf(pre), `sourceHash ${n.path}`);
    ok(rec.bakeProfileDigest === bakeProfileDigest(doc, profile), `bakeProfileDigest ${n.path}: baked under the project's bake profile`);
    // A child is baked, generated or the writer's own (an occurrence of its own). One that takes the
    // name of a representation, or the id of an op before a `:` or `~`, and is no such node is neither.
    const ids = opIds(doc);
    for (const { n, holder, have, outputs } of groups) {
      const names = new Set(have.map(([, name]) => name));
      const reserved = new Set(['Body', 'BodyBase', 'Clearance', 'Void', ...(holder.representations ?? []).map((r) => r.identifier)]);
      for (const name of Object.keys(n.children ?? {})) {
        if (outputs.has(name) || names.has(name)) continue;
        const named = reserved.has(name.split(/[.@]/)[0]);
        if (ok(!named && !namesOp(ids, name), `child ${name} of ${n.path} has the name of a derived child and is none`)) lines.push(`note: child ${name} of ${n.path} is not a derived one`);
      }
    }
    // Children named after the effective bake profile's identifiers only, but for the voids and the uncut body of a cut host (1.1).
    ok(Object.keys(rec.outputDigest || {}).every((c) => eff.representations.includes(c.split('/').at(-1).split(/[.@]/)[0]) || /^Void(?:\.|$)/.test(c) || (cutHost && /^BodyBase(?:[.@]|$)/.test(c) && eff.representations.includes('Body'))), `representations within the bake profile ${n.path}`);
    // Re-evaluate the scalar outputs with the context the record states, after the range and step
    // checks of step 4: a rejected value has no outputs to compare.
    const rejected = checkValues(doc, given);
    if (!ok(!rejected, `values of ${n.path} pass the ${rejected} check`)) return;
    attempt(`re-evaluation of ${n.path}`, () => {
      const { ev, evWith, run } = evaluator(doc, given, pk.packages, context);
      const outputs = doc.interface?.outputs;
      const published = outputs && Object.fromEntries(Object.entries(outputs).map(([id, o]) => [id, ev(o.expr)]));
      ok(same(rec.outputs, published), `outputs of ${n.path}`);
      // A failed `error` check ends evaluation: such an occurrence has no geometry to bake. A warning does not.
      ok(run((id, err) => ok(false, `check ${id} of ${n.path}: ${err.message}`)).geometry, `error checks of ${n.path} allow geometry`);
      checkProps(doc, A, ev, n.path, n.attributes);
      // The node's own key, not the composed one: a type node's `type` member never stands for the occurrence.
      ok(same(n.attributes['ifcxparam::ifc'], evalIfc(doc, 'occurrence', ev)), `ifc attributes ${n.path} are the evaluated ifc.occurrence`);
      // Each entry of the profile that draws a solid has a baked child: one of its own solid ops, or of
      // a group's, is drawn. What a repeat, a switch, a boolean or a use draws is not followed here.
      const consumed = consumedIds(doc.representations);
      const draws = (op) => op.emit !== false && !consumed.has(op.id) && (op.when === undefined || ev(op.when))
        && ((!op.profile || op.profile.when === undefined || ev(op.profile.when)) && ['block', 'extrude', 'revolve', 'mesh'].includes(op.op) || (op.op === 'group' && op.ops.some(draws)));
      const rootMirrored = rec.context?.$mirrorX === true;
      const parentHandedness = rec.context?.handedness ?? 'normal';
      const mirrorParity = new Map([[n.path, rootMirrored]]);
      const budget = instanceBudget(n.path);
      for (const { n, holder, basePath, outputs, ops, nested, deep, have } of groups) {
        const mirrored = mirrorParity.get(n.path) ?? false;
        for (const r of holder.representations ?? []) {
          if (!eff.representations.includes(r.identifier) || (r.when !== undefined && !ev(r.when)) || !r.ops.some(draws)) continue;
          const key = r.targetView === undefined ? r.identifier : `${r.identifier}@${r.targetView}`;
          ok([...outputs.keys()].some((c) => c === key || c.startsWith(`${key}.`)), `representation ${key} of ${n.path} is baked`);
        }
        checkBakedMaterials(n, outputs, holder, values, consumed, ev);
        for (const [k, p] of outputs) {
          // The cut of a host has its own budget; the meshes of its elements do not.
          if (cutHost && holder === doc && /^Body(?:[.@]|$)/.test(k)) continue;
          const mesh = nodes.get(p)?.attributes?.['usd::usdgeom::mesh'];
          if (!mesh) continue;
          if ((budget.points += mesh.points.length) > budget.limit) ok(false, `limitOutput vertices on ${p}`);
          if ((budget.bytes += Buffer.byteLength(jcs(mesh))) > budget.maxBytes) ok(false, `limitOutput bytes on ${p}`);
        }
        const curves = drawCurves(holder.representations ?? [], { evWith, mirrorX: mirrored, budget, allow: eff.representations, basePath });
        const storedCurves = Object.fromEntries([...outputs].filter(([k]) => /^(FootPrint|Annotation)@/.test(k))
          .map(([k, p]) => [k, nodes.get(p)?.attributes?.['usd::usdgeom::basiscurves']]));
        ok(same(storedCurves, curves), `authored curves of ${n.path}`);
        // Generated children: exactly the names the definition's use and element ops produce, each
        // pinning the use's ref or the slot value.
        // A non-shared use whose definition generates children, or is not embedded, is not expanded here.
        for (const { op: u, guards } of nested) {
          if (!guards.every((test) => test(ev))) continue;
          const inner = docs.get(usePin(doc, values, u)?.digest); const g = inner && generatedOps(inner);
          ok(g && !g.ops.size && !g.nested.length && !g.deep.length, `cannot check generated children under the non-shared use ${u.id} of ${doc.id}`);
        }
        for (const id of deep) ok(false, `cannot check generated children of ${id} under a nested repeat or a conditional ancestor in ${doc.id}`);
        const entries = (holder.representations ?? []).filter((r) => eff.representations.includes(r.identifier));
        const want = new Map();
        if (ops.size) for (const [name, site] of generatedSites(entries, evWith, { mirrorX: mirrored })) {
          want.set(name, { ...site, pin: usePin(doc, values, site.op) });
        }
        const isUse = (name) => ops.get(name.split(':')[0])[0].op.op === 'use';
        ok(same(have.map(([, name]) => name).sort(), [...want.keys()].sort()), `generated children of ${n.path} are the ones the definition produces`);
        for (const [, name, p] of have) {
          ok(nodes.has(p), `generated child ${name} of ${n.path} resolves to a node`);
          const site = want.get(name);
          if (site && (site.frames > 64 || (budget.frames += site.frames) > 250000)) ok(false, `limitFrames on ${p}`);
        }
        for (const [, name, p] of have.filter(([, name]) => !isUse(name))) {
          const site = want.get(name);
          if (site) mirrorParity.set(p, site.mirrored);
          const { op } = ops.get(name.split(':')[0])[0];
          const child = nodes.get(p);
          if (!child) continue;
          const attrs = child.attributes ?? {};
          ok(!attrs['ifcxparam::ref'] && !attrs['ifcxparam::derived'] && attrs['bsi::ifc::class']?.code === op.class, `element ${name} of ${n.path} has its class and no pin or record`);
          checkProps({ ...doc, properties: op.properties }, attrs, ev, child.path, attrs);
          const spec = { class: op.class, ifc: op.ifc && { occurrence: op.ifc } };
          ok(same(nodes.get(p)?.attributes?.['ifcxparam::ifc'], evalIfc(spec, 'occurrence', ev)), `ifc attributes of element ${name} of ${n.path}`);
          if (site) ok(same(attrs['usd::xformop'], { transform: site.transform }), `element ${name} of ${n.path} placement matches its op`);
        }
        for (const [, name, p] of have.filter(([, name]) => isUse(name))) {
          const child = nodes.get(p);
          const cref = child?.attributes?.['ifcxparam::ref'];
          const site = want.get(name); const pin = site?.pin;
          ok(pin && cref?.digest === pin.digest && cref?.definition === pin.definition, `generated child ${name} pins its use's definition`);
          if (site && child) {
            ok(same(child.attributes?.['usd::xformop'], { transform: site.transform }), `generated child ${name} placement matches its use site`);
            const childCtx = child.attributes?.['ifcxparam::derived']?.context;
            const flipped = site.mirrored !== rootMirrored;
            const wantHanded = flipped ? (parentHandedness === 'normal' ? 'mirrored' : 'normal') : parentHandedness;
            ok(childCtx?.handedness === wantHanded, `generated child ${name} handedness matches its use site`);
            ok(Boolean(childCtx?.$mirrorX) === site.mirrored, `generated child ${name} reflection matches its use site`);
          }
        }
      }
      // Presence is checked above; a stored null is never the empty map.
      if (Object.hasOwn(rec, 'ports')) ok(same(rec.ports, evalPorts(doc, ev)), `ports ${n.path}`);
      // A definition without envelopes may have a representation of that name, whose children are parts (item 56).
      if (eff.representations.includes('Clearance') && !doc.representations.some((r) => r.identifier === 'Clearance')) {
        const want = envelopeMeshes(doc, ev);
        const stored = Object.keys(n.children || {}).filter((k) => k.startsWith('Clearance.')).map((k) => k.slice(10));
        for (const id of new Set([...Object.keys(want), ...stored])) {
          ok(same(nodes.get(n.children?.[`Clearance.${id}`])?.attributes?.['usd::usdgeom::mesh'], own(want, id)), `envelope Clearance.${id} ${n.path}`);
        }
      }
    });
  }

  // Type nodes: catalog fields, classification and rows. `manufacturer` and `uri` are required; the other fields
  // are present exactly when their source is.
  for (const p of typeNodes) attempt(`type node ${p}`, () => checkTypeNode(p));
  // Each inline table with `input` columns, and the pinned package of a catalog table, holds a row of
  // the node's values, and not of another row than the node names, but for an input that `onType`, the keys
  // of the type node, leaves open. A type node that leaves one of them open to its occurrences is not
  // checked. A generated child pins no package.
  function checkTables(doc, A, at, onType, isType) {
    const { given } = nodeValues(doc, A);
    for (const [name, t] of Object.entries(doc.tables || {})) {
      const rows = t.catalog ? docs.get(A['ifcxparam::catalog']?.digest) : t;
      if (!rows?.rows || !comparedInputs(doc, rows).length || (isType && leavesOpen(doc, rows, given))) continue;
      if (!ok(matchingRows(doc, rows, given).length, `the values of ${at} are a row of table ${name}`)) continue;
      const row = own(rows.rows, A['ifcxparam::row']) && A['ifcxparam::row'];
      const differ = row ? otherRowInputs(doc, rows, row, given, nodeValues(doc, onType).given) : [];
      ok(!differ.length, `the values of ${at} are not those of another row than ${row}: ${differ.join(', ')}`);
    }
  }
  function checkTypeNode(p) {
    const A = nodes.get(p)?.attributes || {};
    const doc = pinned(A);
    if (!ok(doc?.kind === 'definition', `type node ${p} pins an embedded definition`)) return;
    ok(`${doc.id}@${doc.version}` === A['ifcxparam::ref'].definition, `pinned id and version match the document of type node ${p}`);
    const key = definitionKey(doc.id);
    if (A['ifcxparam::row'] !== undefined) ok(A['bsi::ifc::prop::TypeName'] === A['ifcxparam::row'], `TypeName is the row id ${p}`);
    checkInputKeys(doc, A, p);
    checkSlotKeys(doc, A, p);
    attempt(`ifc attributes of type node ${p}`, () => {
      const { ev } = evaluator(doc, nodeValues(doc, A).given, resolvePackages(doc, ` for ${p}`).packages);
      ok(same(A['ifcxparam::ifc'], evalIfc(doc, 'type', ev)), `ifc attributes ${p} are the evaluated ifc.type`);
      checkProps(doc, A, ev, `of type node ${p}`);
    });
    const cat = A['ifcxparam::catalog'] || {};
    ok(typeof doc.manufacturer === 'string' && typeof doc.uri === 'string' && cat.manufacturer === doc.manufacturer && cat.uri === doc.uri, `catalog manufacturer and uri ${p}`);
    ok(same(cat.disclaimer, doc.disclaimer), `catalog disclaimer present exactly when the definition has one ${p}`);
    ok(same(A['ifcxparam::classification'], doc.classification), `classification present exactly when the definition has one ${p}`);
    // The row table: a catalog package, or an inline table with input columns.
    const [, table] = Object.entries(doc.tables || {}).find(([, t]) => t.catalog || Object.values(t.columns || {}).some((c) => c.role === 'input')) || [];
    let columns = {}; let row;
    if (table?.catalog) {
      const pkg = docs.get(cat.digest);
      if (!ok(pkg?.kind === 'package' && `${pkg.id}@${pkg.version}` === cat.package && pkg.for === doc.id, `catalog package identity ${p}`)) return;
      // Its family, input columns, cells and accessories, checked once per package and definition pair.
      const pair = `${cat.digest} ${A['ifcxparam::ref'].digest}`;
      if (!catalogPairs.has(pair)) {
        catalogPairs.add(pair);
        const errors = catalogErrors(pkg, doc);
        ok(!errors.length, `${cat.package} is a catalog package of ${doc.id}@${doc.version}: ${errors.map((e) => `${e.code} ${e.path}`).join(', ')}`);
      }
      columns = pkg.columns; row = own(pkg.rows, A['ifcxparam::row']);
    } else {
      ok(cat.package === undefined && cat.digest === undefined, `no catalog package pin without a catalog table ${p}`);
      if (table) { columns = table.columns; row = own(table.rows, A['ifcxparam::row']); }
    }
    checkTables(doc, A, `type node ${p}`, A, true);
    if (A['ifcxparam::row'] === undefined) row = {};
    if (!ok(row, `row ${A['ifcxparam::row']} exists ${p}`)) return;
    const present = (v) => (v === null || v === undefined ? undefined : v);
    for (const f of Object.values(ROLE_FIELD)) {
      const col = Object.entries(columns).find(([, s]) => ROLE_FIELD[s.role] === f && s.accessory === undefined)?.[0];
      ok(same(present(col && row[col]), cat[f]), `catalog ${f} ${p}`);
    }
    if (table?.catalog && A['ifcxparam::row'] !== undefined) {
      const { accessories, missing } = selectedAccessories(doc, docs.get(cat.digest), row, nodeValues(doc, A).given, ROLE_FIELD);
      ok(!missing.length, `the row offers each accessory selected ${p}: ${missing.join(', ')}`);
      ok(same(Object.keys(accessories).length ? accessories : undefined, cat.accessories), `catalog accessories ${p}`);
    } else ok(cat.accessories === undefined, `no catalog accessories without a row of a catalog package ${p}`);
    for (const [col, spec] of Object.entries(columns)) {
      if (spec.role === 'property') ok(same(present(si(row[col])), own(A, spec.property)), `row property ${spec.property} ${p}`);
      // Input cells bind the type node's values only when the table asks for it, and never those of
      // a material or a slot.
      const type = own(doc.inputs, col)?.type;
      if (spec.role === 'input' && table.mustMatchRow && type !== 'material' && type?.slot === undefined) ok(same(present(si(row[col])), A[`ifcxparam::value::${key}::${col}`]), `row value ${col} ${p}`);
    }
  }

  // Generated children: path = UUIDv5(<parent>/<op id>/<key>...), GlobalId shown.
  for (const [n, name, p] of generated) {
    const [op, ...keys] = name.split(':');
    ok(keys.every((k) => KEY.test(k)), `generated child keys of ${name} match the key grammar`);
    if (!ok(p === uuidv5(ID_NS, [n.path, op, ...keys].join('/')), `generated child path ${name}`)) continue;
    lines.push(`  generated child ${name} -> ${p}, GlobalId ${globalId(p)}`);
  }
  ok(generatedPaths.size === generated.length, 'each generated child path is used once');
  // The node may be in another layer, which this tool does not read.
  for (const { node, attribute, pointer = '', material } of missingMaterials(Object.fromEntries(nodes))) lines.push(`warning: no node ${material} for the material ${attribute}${pointer} of ${node}`);
  return { checks, fails, lines, expected };
}

// Compared as resolved paths, so the guard also holds under a symlinked or spaced path. An
// argv[1] that is not a file (`node -`, an import from elsewhere) means this is not the entry.
const isMain = () => { try { return realpathSync(fileURLToPath(import.meta.url)) === realpathSync(process.argv[1]); } catch { return false; } };
if (isMain()) {
  const input = process.argv[2];
  if (!input) { console.error('usage: node verify.mjs <file.ifcx>'); process.exit(2); }
  let file;
  try {
    const bytes = readFileSync(input);
    if (!isUtf8(bytes) || bytes.subarray(0, 3).equals(Buffer.from('\ufeff'))) throw new Error('it is not UTF-8 without a byte order mark (fileEncoding)');
    const text = bytes.toString('utf8');
    file = JSON.parse(text);
    const dup = duplicateKey(text);
    if (dup !== null) throw new Error(`duplicate member name ${JSON.stringify(dup)}`);
  } catch (e) {
    console.error(`FAIL cannot read ${input}: ${e.message}`);
    process.exit(1);
  }
  const r = verify(file);
  for (const l of r.lines) console.log(l);
  console.log(`${r.checks} checks, ${r.fails} failures`);
  process.exitCode = r.fails ? 1 : 0;
}
