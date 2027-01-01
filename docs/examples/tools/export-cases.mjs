/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Edits of catalog-products.ifcx that make an exporter write what the example itself does not have. Each case is
// {name, edit, errors, losses, has, without}: `edit(tools)` changes the file, the next two are the messages an export
// reports, as text they contain, `has` is text or patterns that the export contains, and `without` those it does not.
// `same` says that the export is that of the example, `bakedOnly` that an evaluating exporter writes something else.
// A list holds for both schemas, `{IFC4: ..., IFC4X3_ADD2: ...}` for one each.
import { readFileSync } from 'node:fs';
import { definitionKey, digestOf, globalId, ID_NS, jcs, sha, uuidv5 } from './canon.mjs';
import { lower } from './lower.mjs';
import { portsPreimage } from './ports.mjs';
import { bakedNode, bakeProfileDigest, evaluationDigest, inputsHash, packageEvaluationProjection, PARAM, sourcePreimage } from './records.mjs';

const CLASS = 'bsi::ifc::class';
const at = (x, y, z) => ({ transform: [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [x, y, z, 1]] });

/** A copy of the parsed example with one case applied, its digests and stamps made right again. */
export function applyCase(original, { edit }) {
  const file = structuredClone(original);
  const node = (path) => file.data.find((n) => n.path === path);
  const project = file.data.find((n) => n.attributes?.[CLASS]?.code === 'IfcProject');
  const storey = node(project.children.Level_1);
  const occurrence = (name) => node(storey.children[name]);
  const typeOf = (o) => node(Object.entries(o.inherits).find(([edge]) => edge.endsWith('Type'))[1]);
  const record = (o) => o.attributes[`${PARAM}derived`];
  const stale = []; let loose = false;
  // The name of the edge from an occurrence to its type.
  const edgeOf = (code) => `${code[3].toLowerCase()}${code.slice(4)}Type`;
  const embed = (doc) => {
    const text = jcs(doc); const digest = sha(text); const path = uuidv5(ID_NS, `definition/${digest}`);
    file.data.push({ path, attributes: { [`${PARAM}definition`]: text } }); project.children[`definition:${digest.slice(7)}`] = path;
    return digest;
  };
  const tools = {
    file, node, project, storey, occurrence, typeOf, record, at,
    add(parent, name, path, attributes) { const n = { path, attributes }; file.data.push(n); (parent.children ??= {})[name] = path; return n; },
    move(name, parent, as = name) { (parent.children ??= {})[as] = storey.children[name]; delete storey.children[name]; },
    /** The edit leaves nodes that nothing refers to, and they stay. */
    keepLoose() { loose = true; },
    place: (code) => ({ [CLASS]: { code, uri: `https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/${code}` } }),
    /** Gives an occurrence, its type and the other occurrences of that type another class. */
    reclass(o, code, type) {
      const t = typeOf(o);
      for (const n of [t, ...file.data.filter((x) => Object.values(x.inherits ?? {}).includes(t.path))]) {
        n.attributes[CLASS].code = code; if (n !== t) n.inherits = { [edgeOf(code)]: t.path };
      }
      t.attributes[`${PARAM}ifc`] = { type };
    },
    /** Edits the definition that `o` is made from, or gives it another one, with every pin of it. */
    define(o, change) {
      const old = typeOf(o).attributes[`${PARAM}ref`].digest; const name = `definition:${old.slice(7)}`;
      const holder = node(project.children[name]); const edited = JSON.parse(holder.attributes[`${PARAM}definition`]); const doc = change(edited) ?? edited;
      file.data.splice(file.data.indexOf(holder), 1); delete project.children[name];
      const digest = embed(doc); const definition = `${doc.id}@${doc.version}`;
      for (const { attributes: a = {} } of file.data) {
        if (a[`${PARAM}ref`]?.digest === old) a[`${PARAM}ref`] = { definition, digest };
        const dependencies = a[`${PARAM}derived`]?.dependencies; if (dependencies?.definition === old) dependencies.definition = digest;
      }
    },
    /** Gives `o` other baked children: name to {mesh of an old child, material}. */
    bake(o, children) {
      const old = o.children ?? {}; o.children = {}; const digests = {};
      for (const [name, { from, of, material }] of Object.entries(children)) {
        const { [`${PARAM}baked`]: _, ...attributes } = structuredClone(node((of?.children ?? old)[from]).attributes);
        const baked = bakedNode(attributes, material && { material });
        if (!node(baked.path)) file.data.push(baked.node);
        o.children[name] = baked.path; digests[name] = baked.outputDigest;
      }
      if (record(o)) record(o).outputDigest = digests;
      return digests;
    },
    /** Leaves the stamp of `o` as it is, so that it no longer fits. */
    keepStamp: (o) => stale.push(o),
  };
  edit(tools);
  const documents = new Map(file.data.flatMap((n) => { const text = n.attributes?.[`${PARAM}definition`]; return text === undefined ? [] : [[sha(text), JSON.parse(text)]]; }));
  // The digest of what an evaluator reads, by which it knows that the record still fits.
  const sourceHash = (doc, read, { dependencies: { uses, packages }, context, cuts }) => {
    const pinned = (pins, digest) => Object.fromEntries(Object.entries(pins).map(([name, pin]) => [name, digest(documents.get(pin))]));
    const key = (kind, id) => read[`${PARAM}${kind}::${definitionKey(doc.id)}::${id}`]; const values = Object.fromEntries(Object.keys(doc.inputs).map((id) => [id, key('value', id) ?? key('slot', id)]));
    return digestOf(sourcePreimage(doc, { values, uses: pinned(uses, evaluationDigest), packages: pinned(packages, (d) => digestOf(packageEvaluationProjection(d))), profile: project.attributes[`${PARAM}bakeProfile`], context, cuts }));
  };
  for (const o of file.data) {
    const r = o.attributes?.[`${PARAM}derived`]; if (!r || stale.includes(o)) continue;
    // The values are those of the type at the edge named after the class, its own over those of its base; the pin comes through any edge.
    const compose = (n) => ({ ...Object.assign({}, ...Object.values(n?.inherits ?? {}).map((path) => compose(node(path)))), ...n?.attributes });
    const read = { ...compose(node(o.inherits?.[edgeOf(o.attributes[CLASS].code)])), ...o.attributes }; const pin = read[`${PARAM}ref`] = compose(o)[`${PARAM}ref`];
    const doc = documents.get(pin.digest); if (doc) Object.assign(r, { inputsHash: inputsHash(read, doc), sourceHash: sourceHash(doc, read, r), bakeProfileDigest: bakeProfileDigest(doc, project.attributes[`${PARAM}bakeProfile`]) });
    if (r.ports) r.portsDigest = digestOf(portsPreimage(r.ports));
  }
  // Leaves out the nodes that nothing refers to any more.
  const kept = new Set(); const keep = (path) => {
    if (kept.has(path)) return; kept.add(path); const n = node(path); if (!n) return;
    for (const next of [...Object.values(n.children ?? {}), ...Object.values(n.inherits ?? {}), ...Object.values(n.attributes ?? {}).map((v) => v?.ref).filter((v) => typeof v === 'string')]) keep(next);
  };
  keep(project.path); for (const n of file.data) if (n.attributes?.[`${PARAM}catalog`]) keep(n.path);
  if (!loose) file.data = file.data.filter((n) => kept.has(n.path));
  return file;
}

const BASIN = `${PARAM}value::org.example::sanitary.wall-basin::`;
const ELBOW = `${PARAM}value::org.example::pipe.copper-elbow::`;
const LATER = 'its derived record is of ifcx-param/2.0, which this exporter does not know';
const LONG = 'Grüße '.repeat(60).trim();
// The storey of this name, as STEP writes it, and that it contains one element.
const CONTAINS = (name) => new RegExp(`#(\\d+)=IFCBUILDINGSTOREY\\('[^']*',\\$,'${name.replaceAll('\\', '\\\\')}',[^]*=IFCRELCONTAINEDINSPATIALSTRUCTURE\\([^;]*,\\(#\\d+\\),#\\1\\);`);
const material = (file, code) => file.data.find((n) => n.attributes?.['bsi::ifc::material']?.code === code);

export const CASES = [
  // The first corner of the basin's body, (-0.3, -0.45, -0.16), and its waste port, (0, -0.225, -0.46), with z negated,
  // and its first triangles, (0, 2, 1) and (0, 3, 2) from 0, turned over.
  { name: 'mirrored occurrence', has: ['IFCCARTESIANPOINTLIST3D(((-0.3,-0.45,0.16),', '=IFCCARTESIANPOINT((0.,-0.225,0.45999999999999996));', '((1,2,3),(1,3,4),'], edit({ occurrence }) { occurrence('Basin_1').attributes['usd::xformop'].transform[0] = [-1, 0, 0, 0]; } },
  // The elbow's own transform is read in the mirrored parent: its place (4.5, 0.2, 0.3), its second point (0.013731, -0.042, 0.002731)
  // and the reference direction (0, 0, 1) of its port p1 have z negated. The definition of the basin has no `use` that makes an
  // elbow, so an evaluation of it does not give this record.
  { name: 'mirrored parent of a generated child', bakedOnly: true, has: ['=IFCCARTESIANPOINT((4.5,0.2,-0.3));', ',(0.013731,-0.042,-0.002731),', /=IFCCARTESIANPOINT\(\(0\.,-0\.041999999999999996,0\.\)\);\n#\d+=IFCDIRECTION\(\(0\.,-1\.,0\.\)\);\n#\d+=IFCDIRECTION\(\(0\.,0\.,-1\.\)\);/], edit({ occurrence, move, record }) {
    const parent = occurrence('Basin_1'); parent.attributes['usd::xformop'].transform[2] = [0, 0, -1, 0];
    move('Elbow_1', parent, 'outlet'); record(parent).dependencies.uses = { outlet: record(parent).dependencies.definition };
  } },
  { name: 'no storey above some occurrences', losses: ['is in no storey of the file: it is written in a storey that the export makes'], edit({ project, move, add, place, at }) {
    const site = add(project, 'Site_1', '0f0f0f0f-0000-5000-8000-000000000001', { ...place('IfcSite'), 'usd::xformop': at(10, 20, 0) });
    const building = add(site, 'Building_1', '0f0f0f0f-0000-5000-8000-000000000002', place('IfcBuilding'));
    move('Basin_2', project); move('Basin_3', site); move('Elbow_1', building);
  } },
  // Level_0 is named after Level_1 and stands last in `data`.
  { name: 'first storey by name', losses: ['is written in the storey Level_0, '], has: [CONTAINS('Level_0')], edit({ project, move, add, place }) {
    add(project, 'Level_0', '0f0f0f0f-0000-5000-8000-000000000001', place('IfcBuildingStorey')); move('Basin_2', project);
  } },
  // `10` before `2`, in the building that is named last.
  { name: 'first building by name', losses: ['is written in the storey 10, '], has: [CONTAINS('10')], edit({ project, move, add, place }) {
    const site = add(project, 'Site_1', '0f0f0f0f-0000-5000-8000-000000000001', place('IfcSite'));
    const second = add(site, 'Building_2', '0f0f0f0f-0000-5000-8000-000000000002', place('IfcBuilding')); add(second, '1', '0f0f0f0f-0000-5000-8000-000000000003', place('IfcBuildingStorey'));
    const first = add(site, 'Building_1', '0f0f0f0f-0000-5000-8000-000000000004', place('IfcBuilding'));
    for (const [i, name] of ['2', '10'].entries()) add(first, name, `0f0f0f0f-0000-5000-8000-00000000000${i + 5}`, place('IfcBuildingStorey'));
    move('Basin_2', project);
  } },
  // By code points U+FF21 is before U+1F3E0, whose first unit in UTF-16 is D83C.
  { name: 'first storey by code points', losses: ['is written in the storey \uff21, '], has: [CONTAINS('\\X2\\FF21\\X0\\')], edit({ project, move, add, place }) {
    const building = add(project, 'Building_1', '0f0f0f0f-0000-5000-8000-000000000001', place('IfcBuilding'));
    for (const [i, name] of ['\u{1f3e0}', '\uff21'].entries()) add(building, name, `0f0f0f0f-0000-5000-8000-00000000000${i + 2}`, place('IfcBuildingStorey'));
    move('Basin_2', building);
  } },
  // The storey Z in the group A, which is not written, before the storey B.
  { name: 'first storey below a node that is not written', losses: ['a node with no class is not written', 'is written in the storey Z, '], has: [CONTAINS('Z')], edit({ project, move, add, place }) {
    const building = add(project, 'Building_1', '0f0f0f0f-0000-5000-8000-000000000001', place('IfcBuilding')); add(building, 'B', '0f0f0f0f-0000-5000-8000-000000000002', place('IfcBuildingStorey'));
    add(add(building, 'A', '0f0f0f0f-0000-5000-8000-000000000003', {}), 'Z', '0f0f0f0f-0000-5000-8000-000000000004', place('IfcBuildingStorey')); move('Basin_2', building);
  } },
  // Basin_1 is also in the group A, which is named last: its first place is there, with that name and the place of the group.
  { name: 'first place by name', losses: ['a node with no class is not written', 'its child Basin_1, ', 'is written once, at its first place'], has: ["'Twin'"], without: ["'Basin_1'"], edit({ storey, add, at }) {
    add(storey, 'A', '0f0f0f0f-0000-5000-8000-000000000001', { 'usd::xformop': at(2, 0, 0) }).children = { Twin: storey.children.Basin_1 };
  } },
  // A storey that names the project as its child: the project stays where it is.
  { name: 'project as a child', same: true, losses: ['its child Home, ', 'is written once, at its first place'], edit({ project, storey }) { storey.children.Home = project.path; } },
  { name: 'every level with a placement', edit({ project, storey, add, place, at }) {
    delete project.children.Level_1; storey.attributes['usd::xformop'] = at(0, 0, 3.2);
    const site = add(project, 'Site_1', '0f0f0f0f-0000-5000-8000-000000000001', place('IfcSite'));
    const building = add(site, 'Building_1', '0f0f0f0f-0000-5000-8000-000000000002', { ...place('IfcBuilding'), 'usd::xformop': at(5, 0, 0) });
    building.children = { Level_1: storey.path };
  } },
  { name: 'accessories', edit({ occurrence, typeOf }) {
    typeOf(occurrence('Basin_1')).attributes[`${PARAM}catalog`].accessories = {
      bottleTrap: { articleNumber: 'WB-T-32', gtin: '9520000007003', text: { de: 'Flaschensiphon', en: 'Bottle trap' } }, screws: { articleNumber: 'WB-S-2' } };
  } },
  { name: 'body in parts of two materials', has: [/IFCMATERIALCONSTITUENTSET\(\$,\$,\(#\d+,#\d+\)\)/], edit({ occurrence, bake, file }) {
    const [ceramic, copper] = ['CERAMIC', 'COPPER'].map((code) => material(file, code).path);
    for (const name of ['Basin_1', 'Basin_2']) bake(occurrence(name), { 'Body.bowl': { from: 'Body', material: ceramic }, 'Body.tail': { from: 'Clearance.installation', material: copper }, 'Clearance.functional': { from: 'Clearance.functional' } });
  } },
  // Only the bowl has a material edge, so the tail stays without one.
  { name: 'part without a material', losses: ['Body.tail gets no material: the file does not say which it has'], has: [/IFCMATERIALCONSTITUENTSET\(\$,\$,\(#\d+\)\)/], edit({ occurrence, bake, file }) {
    for (const name of ['Basin_1', 'Basin_2']) bake(occurrence(name), { 'Body.bowl': { from: 'Body', material: material(file, 'CERAMIC').path }, 'Body.tail': { from: 'Clearance.installation' } });
  } },
  // One basin of the type is copper, so the material goes on each basin, and the type's own edge has no place.
  { name: 'occurrences of different materials', losses: ['its material edge is not written', 'the material STEEL is not written'], edit({ occurrence, typeOf, bake, file }) {
    const type = typeOf(occurrence('Basin_1'));
    file.data.push({ path: '0f0f0f0f-0000-5000-8000-000000000003', attributes: { 'bsi::ifc::material': { code: 'STEEL', uri: 'https://example.org/materials/STEEL' } } });
    type.inherits = { material: '0f0f0f0f-0000-5000-8000-000000000003' };
    bake(occurrence('Basin_2'), { Body: { from: 'Body', material: material(file, 'COPPER').path } });
  } },
  // The type is ceramic, and so is one of its two basins; the other is copper.
  { name: 'type material that one occurrence has', losses: ['its material edge is not written: its occurrences have other materials'], edit({ occurrence, typeOf, bake, file }) {
    typeOf(occurrence('Basin_1')).inherits = { material: material(file, 'CERAMIC').path }; bake(occurrence('Basin_2'), { Body: { from: 'Body', material: material(file, 'COPPER').path } });
  } },
  // The part has no edge, as a writer leaves it when the material is that of the default, and the value names a node with
  // the URI of the default: the export is that of the example.
  { name: 'part at the default material of its definition', same: true, edit({ occurrence, bake }) { bake(occurrence('Elbow_1'), { Body: { from: 'Body' } }); } },
  // The one solid that is drawn, a difference of two of copper, names no material, so the body has that of the element.
  { name: 'boolean without a material of copper operands', losses: ['the material COPPER is not written'], without: ["=IFCMATERIAL('COPPER'"], edit({ occurrence, define, bake, file }) {
    const elbow = occurrence('Elbow_1'); elbow.inherits.material = material(file, 'CERAMIC').path; bake(elbow, { Body: { from: 'Body' } });
    define(elbow, (doc) => {
      const mm = (...list) => ({ op: 'list', args: list.map((v) => ({ op: 'lit', args: [v / 1000, { m: 1 }] })) }); const copper = { op: 'ref', args: ['material'] };
      doc.representations = [{ identifier: 'Body', ops: [{ id: 'outside', op: 'block', x: mm(0, 50), y: mm(0, 50), z: mm(0, 50), material: copper }, { id: 'inside', op: 'block', x: mm(10, 40), y: mm(10, 40), z: mm(-10, 60), material: copper },
        { id: 'pipe', op: 'difference', of: ['outside', 'inside'] }] }];
    });
  } },
  // The other basins still have the material node, so only the report of the body says that this one has lost it. That of
  // the element is another one.
  { name: 'part at a default that no node has', losses: ['Body gets no material: the file has no node', 'its material edge is not written: its parts have materials of their own'], edit({ occurrence, define, bake, file }) {
    occurrence('Basin_1').inherits.material = material(file, 'COPPER').path;
    const kept = Object.fromEntries(['Clearance.functional', 'Clearance.installation'].map((name) => [name, { from: name }])); bake(occurrence('Basin_1'), { Body: { from: 'Body' }, ...kept });
    define(occurrence('Basin_1'), (doc) => { doc.inputs.material.default = { uri: 'https://example.org/materials/STONEWARE' }; });
  } },
  // One of the two blocks is not there, which only an evaluation can tell, and both materials have a node.
  { name: 'body whose solids name two materials', bakedOnly: true, losses: ['Body gets no material: its solids name several materials, and the file does not say which', 'the material COPPER is not written'], without: ["=IFCMATERIAL('COPPER'"], edit({ occurrence, typeOf, define, bake, file }) {
    const elbow = occurrence('Elbow_1'); bake(elbow, { Body: { from: 'Body' } });
    typeOf(elbow).attributes[`${ELBOW}other`] = { ref: material(file, 'CERAMIC').path };
    define(elbow, (doc) => {
      doc.inputs.other = { type: 'material', default: { uri: material(file, 'CERAMIC').attributes['bsi::ifc::material'].uri } };
      const mm = (...list) => ({ op: 'list', args: list.map((v) => ({ op: 'lit', args: [v / 1000, { m: 1 }] })) }); const block = (id, input, rest) => ({ id, op: 'block', x: mm(0, 50), y: mm(0, 50), z: mm(0, 50), material: { op: 'ref', args: [input] }, ...rest });
      doc.representations = [{ identifier: 'Body', ops: [block('pipe', 'material'), block('foot', 'other', { when: { op: 'lit', args: [false] } })] }];
    });
  } },
  // A part has a name only if its solids have a material, so without the definition too it does not take that of the element.
  { name: 'parts with names and no definition', losses: ['Body.a gets no material: the file does not say which it has', 'Body.b gets no material', 'its material edge is not written: its parts have materials of their own', 'the definition is not in the file', 'pipe.copper-elbow::material: its value has no IFC type', 'the material COPPER is not written'], edit({ occurrence, typeOf, project, bake, file }) {
    const elbow = occurrence('Elbow_1'); elbow.inherits.material = material(file, 'CERAMIC').path; bake(elbow, { 'Body.a': { from: 'Body' }, 'Body.b': { from: 'Body' } });
    delete project.children[`definition:${typeOf(elbow).attributes[`${PARAM}ref`].digest.slice(7)}`];
  } },
  // The body has no material and the value of the input names one that is not the default, but has the same code.
  { name: 'material that nothing is associated with', losses: ['Body gets no material: the file has no node', 'the material COPPER is not written', 'by its code COPPER can also mean', 'its child other, '], edit({ occurrence, bake, file, typeOf }) {
    bake(occurrence('Elbow_1'), { Body: { from: 'Body' } }); const type = typeOf(occurrence('Elbow_1')); type.children = { other: material(file, 'COPPER').path };
    file.data.push({ path: '0f0f0f0f-0000-5000-8000-000000000004', attributes: { 'bsi::ifc::material': { code: 'COPPER', uri: 'https://example.org/materials/COPPER' } } });
    type.attributes[`${ELBOW}material`] = { ref: '0f0f0f0f-0000-5000-8000-000000000004' };
  } },
  { name: 'cable port', edit({ occurrence, record }) {
    const { ports } = record(occurrence('Elbow_1')); const [frame] = Object.values(ports).map((p) => p.frame);
    record(occurrence('Elbow_1')).ports = { supply: { domain: 'CABLE', flow: 'SINK', system: 'ELECTRICAL', frame, code: '1', voltage: 400, voltageType: 'AC', phases: 3, crossSection: 0.000016 } };
  } },
  { name: 'port system of IFC4.3', errors: { IFC4: ['MOBILENETWORK is not in IFC4'] }, edit({ occurrence, record }) {
    Object.values(record(occurrence('Basin_1')).ports)[0].system = 'MOBILENETWORK';
  } },
  { name: 'standard properties of a tank', losses: { IFC4: ['TankNominalCapacity not written'], IFC4X3_ADD2: ['Pset_TankTypeCommon.NominalCapacity not written'] }, edit({ occurrence, reclass, define, typeOf }) {
    for (const name of ['Basin_1', 'Basin_3']) reclass(occurrence(name), 'IfcTank', { PredefinedType: 'EXPANSION' });
    define(occurrence('Basin_1'), (doc) => {
      const set = 'Pset_TankTypeCommon';
      doc.inputs.width.ifcProperty = { set, name: 'NominalLengthOrDiameter' };
      doc.inputs.volume = { type: 'volume', ifcProperty: { set, name: 'NominalCapacity' } };
      doc.properties['org.example::prop::Capacity'] = { expr: { op: 'ref', args: ['volume'] }, ifcProperty: { set, name: 'TankNominalCapacity' } };
    });
    Object.assign(typeOf(occurrence('Basin_1')).attributes, { [`${BASIN}volume`]: 0.05, 'org.example::prop::Capacity': 0.05 });
  } },
  { name: 'bounded standard properties and a user-defined type', edit({ occurrence, reclass, define, typeOf }) {
    for (const name of ['Basin_1', 'Basin_3']) reclass(occurrence(name), 'IfcElectricFlowStorageDevice', { PredefinedType: 'USERDEFINED', ElementType: 'VEHICLECHARGER' });
    define(occurrence('Basin_1'), (doc) => {
      const set = 'Pset_ElectricalDeviceCommon';
      doc.inputs.ratedCurrent = { type: 'current', ifcProperty: { set, name: 'RatedCurrent' } };
      doc.inputs.voltage = { type: 'voltage', scope: 'instance', ifcProperty: { set, name: 'RatedVoltage' } };
      doc.inputs.power = { type: 'power' }; doc.inputs.flow = { type: 'volumetricFlow' };
    });
    Object.assign(typeOf(occurrence('Basin_1')).attributes, { [`${BASIN}ratedCurrent`]: 32, [`${BASIN}power`]: 22000, [`${BASIN}flow`]: 0.001 });
    occurrence('Basin_1').attributes[`${BASIN}voltage`] = 400;
  } },
  // `standard-sets.json` holds the sets our definitions name; another set must not stop an export.
  { name: 'standard set that the exporter does not know', losses: ['standard-sets.json does not hold the set'], has: ["'width'"], edit({ occurrence, define, typeOf }) {
    define(occurrence('Basin_1'), (doc) => { doc.inputs.width.ifcProperty = { set: 'Pset_Unknown', name: 'Width' }; delete doc.properties['bsi::ifc::prop::Width']; });
    for (const name of ['Basin_1', 'Basin_3']) delete typeOf(occurrence(name)).attributes['bsi::ifc::prop::Width'];
  } },
  { name: 'strings', edit({ occurrence, typeOf }) {
    const { attributes } = typeOf(occurrence('Basin_1'));
    attributes['bsi::ifc::prop::TypeName'] = "B'600\\X2\\ Å 😀\n"; attributes['bsi::ifc::prop::Description'] = LONG;
  } },
  { name: 'occurrence attributes', losses: ['PredefinedType SINK not written'], edit({ occurrence }) {
    occurrence('Basin_1').attributes[`${PARAM}ifc`] = { occurrence: { PredefinedType: 'WASHHANDBASIN', Description: LONG } };
    occurrence('Basin_2').attributes[`${PARAM}ifc`] = { occurrence: { PredefinedType: 'SINK' } };
  } },
  { name: 'type without an occurrence', edit({ storey }) { delete storey.children.Basin_3; } },
  { name: 'definition not in the file', losses: ['the definition is not in the file', 'copper-elbow::material: its value has no IFC type'], edit({ project, occurrence, typeOf }) {
    delete project.children[`definition:${typeOf(occurrence('Elbow_1')).attributes[`${PARAM}ref`].digest.slice(7)}`];
  } },
  { name: 'occurrences that cannot be trusted', errors: ['the instance is stale', 'the values do not match', 'the placement is not rigid', 'fails its digest', 'Clearance.functional is in the derived record'],
    losses: ['the material CERAMIC is not written', 'the material COPPER is not written'], edit({ occurrence, node, keepStamp, record }) {
      occurrence('Basin_1').attributes[`${PARAM}stale`] = { status: 'stale' };
      keepStamp(occurrence('Basin_2')); record(occurrence('Basin_2')).inputsHash = `sha256-${'0'.repeat(64)}`;
      occurrence('Basin_3').attributes['usd::xformop'].transform[0] = [2, 0, 0, 0];
      node(occurrence('Elbow_1').children.Body).attributes['usd::usdgeom::mesh'].points[0][0] += 0.001;
      record(occurrence('Elbow_1')).outputDigest['Clearance.functional'] = `sha256-${'0'.repeat(64)}`;
    } },
  // The elbow has no envelopes, so its effective profile is the same with and without `Clearance`.
  { name: 'profile changed after baking', errors: ['the instance was baked under another bake profile'], has: ["'Basin_2'", "'Elbow_1'"], without: ["'Basin_1'"], edit({ project, occurrence, keepStamp }) {
    project.attributes[`${PARAM}bakeProfile`] = { representations: ['Body'] };
    keepStamp(occurrence('Basin_1')); keepStamp(occurrence('Elbow_1'));
  } },
  { name: 'profile with a representation that no definition has', same: true, edit({ file, project, keepStamp }) {
    project.attributes[`${PARAM}bakeProfile`].representations = ['Body', 'Clearance', 'FootPrint'];
    for (const n of file.data) if (n.attributes?.[`${PARAM}derived`]) keepStamp(n);
  } },
  { name: 'records without the digest of a bake profile', errors: ['its derived record has no bakeProfileDigest (recordShape)'], losses: ['the material COPPER is not written'], has: ["'Basin_2'"], without: ["'Basin_1'", "'Elbow_1'"], edit({ occurrence, record, keepStamp }) {
    for (const o of [occurrence('Basin_1'), occurrence('Elbow_1')]) { delete record(o).bakeProfileDigest; keepStamp(o); }
  } },
  // A plain host of 1.1 has no definition, so its record has no such digest.
  { name: 'record of a plain host', has: ["'Wall_1'"], edit({ storey, add, place, keepStamp }) {
    keepStamp(add(storey, 'Wall_1', '0f0f0f0f-0000-5000-8000-000000000009', { ...place('IfcWall'), [`${PARAM}derived`]: { cuts: [], baseKnown: true, evaluator: 'example 1', outputDigest: {} } }));
  } },
  // The digest is that of `Body` alone, which an instance of such a definition has under every profile.
  { name: 'definition without representations', has: ["'Elbow_1'"], edit({ occurrence, define }) {
    define(occurrence('Elbow_1'), (doc) => { delete doc.representations; });
  } },
  // Read as `Body` alone: the elbow has no other representation, and the basins were baked with `Clearance`.
  { name: 'bake profile without a list of representations', losses: ['its bake profile has no list of representations', 'the material CERAMIC is not written'], errors: ['the instance was baked under another bake profile'], has: ["'Elbow_1'"], without: ["'Basin_1'", "'Basin_2'"], edit({ file, project, keepStamp }) {
    project.attributes[`${PARAM}bakeProfile`] = { cutHeight: 1 };
    for (const n of file.data) if (n.attributes?.[`${PARAM}derived`]) keepStamp(n);
  } },
  { name: 'type that cannot be written', errors: ['an attribute string is over 255', 'its type is not written'], edit({ occurrence, typeOf }) {
    typeOf(occurrence('Basin_1')).attributes[`${PARAM}classification`][0].code = LONG;
  } },
  // The first type fails after it has written a classification that the third one has too; the third one writes it.
  { name: 'type that fails late', errors: ['an attribute string is over 255', 'its type is not written'], has: ["'SHARED'", '=IFCPIPEFITTINGTYPE('], without: [`'${globalId('f0a59a2d-77de-54d5-8145-ee357aaf21d8')}'`], edit({ occurrence, typeOf }) {
    const entry = { system: 'S', version: '1', code: 'SHARED' };
    typeOf(occurrence('Basin_1')).attributes[`${PARAM}classification`] = [entry, { ...entry, code: LONG }]; typeOf(occurrence('Elbow_1')).attributes[`${PARAM}classification`] = [entry];
  } },
  // The port is written after the occurrence itself. Its type then has the ports of the one occurrence that is written.
  { name: 'occurrence that fails late', errors: ['an attribute string is over 255'], has: ["'Basin_2'", `'${globalId(uuidv5(ID_NS, 'f0a59a2d-77de-54d5-8145-ee357aaf21d8/#port/waste'))}'`], without: ["'Basin_1'"], edit({ occurrence, record }) {
    const { ports } = record(occurrence('Basin_1')); ports['p'.repeat(300)] = ports.waste; delete ports.waste;
  } },
  { name: 'material code that is too long', errors: ['an attribute string is over 255', 'it is not written, because of the error at', 'its type is not written'], losses: ['is not written: nothing is associated with it'], without: ['=IFCMATERIAL(', 'IFCPIPEFITTINGTYPE('], edit({ file }) { for (const code of ['CERAMIC', 'COPPER']) material(file, code).attributes['bsi::ifc::material'].code = `${code} ${LONG}`; } },
  { name: 'class that is not that of the type', errors: ['its class IfcWall is not the class IfcPipeFitting of its type'], losses: ['the material COPPER is not written'], has: ['=IFCPIPEFITTINGTYPE('], without: ["'Elbow_1'"], edit({ occurrence }) { occurrence('Elbow_1').attributes[CLASS].code = 'IfcWall'; } },
  // The class of a type node can be the `*Type` itself. The edge is named after the class of the occurrence as it is stated.
  // Basin_1 has no type, but the pin comes through any edge: an occurrence with a definition and values of its own.
  { name: 'types of walls', losses: ['its edge wallType to f0a59a2d-77de-54d5-8145-ee357aaf21d8 leads to no type that is written', 'material: a material with no node in the file'], has: [/=IFCWALLTYPE\('[^']+',\$,'DN25-90',/, /=IFCRELDEFINESBYTYPE\('[^']+',\$,\$,\$,\(#\d+\),#\d+\);\n(.*\n)*.*=IFCRELDEFINESBYTYPE\('[^']+',\$,\$,\$,\(#\d+\),#\d+\);\n(.*\n)*.*=IFCRELDEFINESBYTYPE\(/], edit({ occurrence, reclass, typeOf }) {
    reclass(occurrence('Elbow_1'), 'IfcWall', { PredefinedType: 'SOLIDWALL' }); typeOf(occurrence('Elbow_1')).attributes[CLASS].code = 'IfcWallType';
    for (const name of ['Basin_1', 'Basin_3']) reclass(occurrence(name), 'IfcWallStandardCase', { PredefinedType: 'SOLIDWALL' });
    occurrence('Basin_1').inherits = { wallType: 'f0a59a2d-77de-54d5-8145-ee357aaf21d8' };
  } },
  { name: 'another edge before that to the type', same: true, losses: ['its edge like to '], edit({ occurrence, storey }) { const elbow = occurrence('Elbow_1'); elbow.inherits = { like: storey.path, ...elbow.inherits }; } },
  { name: 'two edges that supply a pin', errors: ['two edges supply ifcxparam::ref, of the occurrence'], losses: ['its edge like to ', 'the material COPPER is not written'], has: ['=IFCPIPEFITTINGTYPE('], without: ["'Elbow_1'"], edit({ occurrence, storey }) { occurrence('Elbow_1').inherits.like = storey.children.Basin_1; } },
  { name: 'catalog entry with no uri', has: ["=IFCLIBRARYREFERENCE($,'example.org/pipe/copper-elbow@1.0.0',"], edit({ occurrence, typeOf }) { delete typeOf(occurrence('Elbow_1')).attributes[`${PARAM}catalog`].uri; } },
  { name: 'one classification code with two locations and one with none', has: ['etim-mc/2024/class/MC000287', "$,'MC000099',$,"], edit({ occurrence, typeOf }) {
    const type = typeOf(occurrence('Basin_1')).attributes; const [entry] = type[`${PARAM}classification`]; const { uri, ...bare } = { ...entry, system: 'S', code: 'MC000099' };
    type[`${PARAM}classification`] = [entry, { ...entry, version: '2', uri: entry.uri.replace('2025', '2024') }, { ...bare, uri }, { ...bare, version: '2' }];
  } },
  // Where a value comes from: the occurrence, its type node, a node that the type node inherits from, or the default (1 m).
  { name: 'instance input with a value on the type', has: ["'offset',$,IFCLENGTHMEASURE(0.25)", "'offset',$,IFCLENGTHMEASURE(0.5)", "'offset',$,IFCLENGTHMEASURE(1.)"], edit({ occurrence, define, typeOf }) {
    define(occurrence('Basin_1'), (doc) => { doc.inputs.offset = { type: 'length', scope: 'instance', default: { q: '1', u: 'm' } }; });
    typeOf(occurrence('Basin_1')).attributes[`${BASIN}offset`] = 0.25; occurrence('Basin_2').attributes[`${BASIN}offset`] = 0.5;
  } },
  { name: 'type with a value from a base node', losses: ['its edge base to ', 'the node is not written: it is not in the tree of the project'], has: ["'Width',$,IFCLENGTHMEASURE(0.7)"], edit({ occurrence, typeOf, file }) {
    const type = typeOf(occurrence('Basin_1')); const path = '0f0f0f0f-0000-5000-8000-000000000031'; file.data.push({ path, attributes: { [`${BASIN}width`]: 0.7 } });
    delete type.attributes[`${BASIN}width`]; type.attributes['bsi::ifc::prop::Width'] = 0.7; type.inherits = { base: path };
  } },
  { name: 'type with the pin of a base node', same: true, losses: ['its edge base to ', 'the node is not written: it is not in the tree of the project'], edit({ occurrence, typeOf, file }) {
    const type = typeOf(occurrence('Elbow_1')); const path = '0f0f0f0f-0000-5000-8000-000000000032'; file.data.push({ path, attributes: { [`${PARAM}ref`]: type.attributes[`${PARAM}ref`] } });
    delete type.attributes[`${PARAM}ref`]; type.inherits = { base: path };
  } },
  { name: 'type with a pin from two base nodes', errors: ['two edges supply ifcxparam::ref, of the occurrence'], losses: ['the type is not written: it pins no definition', 'the node is not written: it is not in the tree of the project', 'its edge pipeFittingType to ', 'the material COPPER is not written'], without: ["'Elbow_1'"], edit({ occurrence, typeOf, file }) {
    const type = typeOf(occurrence('Elbow_1')); const [a, b] = [33, 34].map((n) => `0f0f0f0f-0000-5000-8000-0000000000${n}`); for (const path of [a, b]) file.data.push({ path, attributes: { [`${PARAM}ref`]: type.attributes[`${PARAM}ref`] } });
    delete type.attributes[`${PARAM}ref`]; type.inherits = { a, b };
  } },
  { name: 'value of the type on an occurrence', errors: ['::width is a value of the type and stands on the occurrence (typeOverride)'], without: ["'Basin_1'"], edit({ occurrence }) { occurrence('Basin_1').attributes[`${BASIN}width`] = 0.8; } },
  { name: 'occurrence with another pin than its type', errors: ['its ifcxparam::ref is not that of its type (typeOverride)'], without: ["'Basin_1'"], edit({ occurrence, typeOf }) { occurrence('Basin_1').attributes[`${PARAM}ref`] = typeOf(occurrence('Elbow_1')).attributes[`${PARAM}ref`]; } },
  { name: 'ids with a slash', losses: ['the port drain/waste is not written: its id has a /', 'the accessory trap/a is not written: its id has a /'], has: ["'trap'"], without: ['drain/waste', 'trap/a'], edit({ occurrence, record, typeOf }) {
    for (const name of ['Basin_1', 'Basin_2']) { const { ports } = record(occurrence(name)); ports['drain/waste'] = ports.waste; delete ports.waste; }
    typeOf(occurrence('Basin_1')).attributes[`${PARAM}catalog`].accessories = { trap: { articleNumber: 'WB-T-32' }, 'trap/a': { articleNumber: 'WB-T-33' } };
  } },
  { name: 'ports whose record has no digest', errors: ['the ports are withheld: portDigest'], has: ["'Basin_1'"], edit({ occurrence, record, keepStamp }) { keepStamp(occurrence('Basin_1')); delete record(occurrence('Basin_1')).portsDigest; } },
  // With a definition that loads, with one of the same release, which does not, and with none.
  { name: 'record of a later release', losses: [LATER], has: ["'Basin_1'"], edit({ occurrence, record }) { record(occurrence('Basin_1')).language = 'ifcx-param/2.0'; } },
  { name: 'record and definition of a later release', losses: [LATER, 'copper-elbow::material: its value has no IFC type', 'the definition is of ifcx-param/2.0', 'the material COPPER is not written'], has: ["'Elbow_1'", '=IFCPIPEFITTINGTYPE('], without: ["'p1'"], edit({ occurrence, record, define }) {
    define(occurrence('Elbow_1'), (doc) => { doc.language = 'ifcx-param/2.0'; }); record(occurrence('Elbow_1')).language = 'ifcx-param/2.0';
  } },
  { name: 'record of a later release with no definition', losses: [LATER, 'copper-elbow::material: its value has no IFC type', 'the definition is not in the file', 'the material COPPER is not written'], has: ["'Elbow_1'", '=IFCPIPEFITTINGTYPE('], without: ["'p1'"], edit({ project, occurrence, record, typeOf }) {
    delete project.children[`definition:${typeOf(occurrence('Elbow_1')).attributes[`${PARAM}ref`].digest.slice(7)}`]; record(occurrence('Elbow_1')).language = 'ifcx-param/2.0';
  } },
  { name: 'header with no id and no author', losses: ['the header has no id'], has: ["FILE_NAME('model.ifc','2026-12-04T00:00:00Z',(''),", /=IFCPROJECT\('[^']+',\$,'model',/], edit({ file }) { delete file.header.id; delete file.header.author; } },
  { name: 'baked mesh with an index outside its points', errors: ['the indices of Body are not triangles of its points'], losses: ['the material COPPER is not written'], without: ['100000'], edit({ occurrence, node, bake, file }) {
    const elbow = occurrence('Elbow_1'); node(elbow.children.Body).attributes['usd::usdgeom::mesh'].faceVertexIndices[0] = 99999; bake(elbow, { Body: { from: 'Body', material: material(file, 'COPPER').path } });
  } },
  // Edges that no row of the mapping reads.
  { name: 'edges that are not written', same: true, losses: ['its material edge is not written: its parts have materials of their own', 'its child Document, ', 'its edge storeyType to 0f0f0f0f-0000-5000-8000-000000000011 is not written', 'its edge base to 0f0f0f0f-0000-5000-8000-000000000012 is not written',
    'its edge layer to 0f0f0f0f-0000-5000-8000-000000000013 is not written', 'its child Part, 0f0f0f0f-0000-5000-8000-000000000014, is not written', 'its child Shape, ', 'its edge other to 0f0f0f0f-0000-5000-8000-000000000015 is not written'], edit({ occurrence, typeOf, node, storey, project, file }) {
    const basin = occurrence('Basin_1'); const lost = (n) => `0f0f0f0f-0000-5000-8000-0000000000${n}`;
    basin.inherits.material = material(file, 'COPPER').path; storey.inherits = { storeyType: lost(11) }; project.inherits = { base: lost(12) };
    typeOf(basin).inherits = { ...typeOf(basin).inherits, layer: lost(13) }; typeOf(basin).children = { Part: lost(14) }; storey.children.Shape = basin.children.Body;
    material(file, 'COPPER').inherits = { other: lost(15) }; occurrence('Basin_2').children.Document = Object.entries(project.children).find(([name]) => name.startsWith('definition:'))[1];
  } },
  { name: 'deprecated enumeration value', errors: ['PredefinedType STANDARD is deprecated in', 'its type is not written'], losses: ['the material COPPER is not written'], edit({ occurrence, reclass }) { reclass(occurrence('Elbow_1'), 'IfcWall', { PredefinedType: 'STANDARD' }); } },
  { name: 'enumeration value of IFC4.3', errors: { IFC4: ['PredefinedType RECHARGER is not in', 'its type is not written'] }, losses: { IFC4: ['the material COPPER is not written'] }, edit({ occurrence, reclass }) {
    reclass(occurrence('Elbow_1'), 'IfcElectricFlowStorageDevice', { PredefinedType: 'RECHARGER' });
  } },
  { name: 'deprecated constructs with a replacement', losses: { IFC4X3_ADD2: ['IfcElectricDistributionBoard is deprecated and written as IfcDistributionBoard', 'PredefinedType TEE is deprecated and written as JUNCTION'] },
    has: { IFC4: ['=IFCELECTRICDISTRIBUTIONBOARD(', '.TEE.'], IFC4X3_ADD2: ['=IFCDISTRIBUTIONBOARD(', '=IFCDISTRIBUTIONBOARDTYPE(', '.JUNCTION.'] }, edit({ occurrence, reclass }) {
      reclass(occurrence('Basin_1'), 'IfcElectricDistributionBoard', { PredefinedType: 'SWITCHBOARD' }); reclass(occurrence('Elbow_1'), 'IfcCableCarrierFitting', { PredefinedType: 'TEE' });
    } },
  { name: 'constructs that only the documentation deprecates', losses: ['PredefinedType WCSEAT is deprecated', 'IfcReinforcingBar.NominalDiameter is deprecated and not written', 'IfcReinforcingBar.BarLength is deprecated and not written'], has: ['.WCSEAT.'], edit({ occurrence, reclass }) {
    reclass(occurrence('Basin_3'), 'IfcSanitaryTerminal', { PredefinedType: 'WCSEAT' }); reclass(occurrence('Elbow_1'), 'IfcReinforcingBar', { NominalDiameter: 0.012, BarLength: 3 });
    occurrence('Elbow_1').attributes[`${PARAM}ifc`] = { occurrence: { NominalDiameter: 0.012, BarLength: 3 } };
  } },
  { name: 'generic flow class', errors: ['IfcFlowTerminal is deprecated in'], edit({ occurrence, reclass }) { reclass(occurrence('Basin_3'), 'IfcFlowTerminal', {}); } },
  // The elbow is below a space and a node with no class, each with a transform: 1 + 2 + 10 along x.
  { name: 'nodes that are not written', losses: ['IfcSpace is not written', 'a node with no class is not written', 'the file does not hold its child Lost', 'is written once, at its first place', 'it is not in the tree of the project',
    'org.example::prop::Zone is not written', 'org.example::room is not written', 'the type is not written: it pins no definition', 'its edge wallType to '], has: ['=IFCPIPEFITTING(', '=IFCWALL('], edit({ storey, occurrence, add, move, place, at, keepLoose, file }) {
    keepLoose(); occurrence('Elbow_1').attributes['usd::xformop'] = at(1, 0, 0);
    const space = add(storey, 'Room', '0f0f0f0f-0000-5000-8000-000000000005', { ...place('IfcSpace'), 'usd::xformop': at(2, 0, 0) });
    const group = add(space, 'Group', '0f0f0f0f-0000-5000-8000-000000000006', { 'usd::xformop': at(10, 0, 0) });
    move('Elbow_1', group); space.children.Lost = '0f0f0f0f-0000-5000-8000-000000000007'; space.children.Basin_1 = storey.children.Basin_1;
    file.data.push({ path: '0f0f0f0f-0000-5000-8000-000000000008', attributes: { ...place('IfcWall') } });
    storey.attributes['org.example::prop::Zone'] = 'A'; occurrence('Basin_2').attributes['org.example::room'] = '12';
    const wall = add(storey, 'Wall_1', '0f0f0f0f-0000-5000-8000-000000000009', place('IfcWall')); wall.inherits = { wallType: '0f0f0f0f-0000-5000-8000-00000000000a' };
    file.data.push({ path: '0f0f0f0f-0000-5000-8000-00000000000a', attributes: { ...place('IfcWall'), 'bsi::ifc::prop::TypeName': 'W1' } });
  } },
  // Two meshes of the wall become parts of its body; the third is no mesh of triangles.
  { name: 'plain element with a mesh', losses: ['the mesh third is not written: its indices'], has: [/=IFCSHAPEREPRESENTATION\(#\d+,'Body','Tessellation',\(#\d+,#\d+\)\)/], edit({ storey, occurrence, node, add, place }) {
    const mesh = () => structuredClone(node(occurrence('Elbow_1').children.Body).attributes['usd::usdgeom::mesh']);
    const wall = add(storey, 'Wall_1', '0f0f0f0f-0000-5000-8000-000000000009', { ...place('IfcWall'), 'usd::usdgeom::mesh': mesh() });
    add(wall, 'second', '0f0f0f0f-0000-5000-8000-00000000000b', { 'usd::usdgeom::mesh': mesh() });
    add(wall, 'third', '0f0f0f0f-0000-5000-8000-00000000000c', { 'usd::usdgeom::mesh': { ...mesh(), faceVertexIndices: [0, 1] } });
  } },
  // A tetrahedron turned about z, one mirrored along x, and that one again in a wall mirrored along z. The mirrored one is
  // wound the other way round, and twice mirrored as at first.
  { name: 'plain mesh with a transform of its own', losses: ['the mesh flat is not written: its transform makes it flat'], has: [
    /\(\(10\.,0\.,0\.\),\(10\.,1\.,0\.\),\(8\.,0\.,0\.\),\(10\.,0\.,3\.\)\).*\);\n.*\(\(1,3,2\),\(1,2,4\),\(1,4,3\),\(2,3,4\)\)/,
    /\(\(5\.,0\.,0\.\),\(4\.,0\.,0\.\),\(5\.,2\.,0\.\),\(5\.,0\.,3\.\)\).*\);\n.*\(\(1,2,3\),\(1,4,2\),\(1,3,4\),\(2,4,3\)\)/,
    /\(\(5\.,0\.,0\.\),\(4\.,0\.,0\.\),\(5\.,2\.,0\.\),\(5\.,0\.,-3\.\)\).*\);\n.*\(\(1,3,2\),\(1,2,4\),\(1,4,3\),\(2,3,4\)\)/], edit({ storey, add, place }) {
    const mesh = { points: [[0, 0, 0], [1, 0, 0], [0, 2, 0], [0, 0, 3]], faceVertexIndices: [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3] };
    const put = (parent, name, uuid, rows) => add(parent, name, `0f0f0f0f-0000-5000-8000-0000000000${uuid}`, { 'usd::usdgeom::mesh': mesh, 'usd::xformop': { transform: rows.map((r, i) => [...r, i === 3 ? 1 : 0]) } });
    const mirror = [[-1, 0, 0], [0, 1, 0], [0, 0, 1], [5, 0, 0]];
    const wall = add(storey, 'Wall_1', '0f0f0f0f-0000-5000-8000-000000000009', place('IfcWall'));
    put(wall, 'turned', '0b', [[0, 1, 0], [-1, 0, 0], [0, 0, 1], [10, 0, 0]]); put(wall, 'mirrored', '0c', mirror); put(wall, 'flat', '0d', [[1, 0, 0], [0, 1, 0], [0, 0, 0], [0, 0, 0]]);
    const other = add(storey, 'Wall_2', '0f0f0f0f-0000-5000-8000-000000000010', { ...place('IfcWall'), 'usd::xformop': { transform: [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, -1, 0], [0, 4, 0, 1]] } });
    put(other, 'mirrored', '11', mirror);
  } },
  // The names of the baked children stand for the same here: an opening is not a part of the body.
  { name: 'plain meshes with the names of representations', losses: ['Void is not written: openings are v1.1', 'BodyBase is not written: openings are v1.1'], has: ["'Clearance','Tessellation'", "'lining',$,.T.,", "'use',$,.F.,"], without: ["'Void'", "'BodyBase'", "'Clearance.use'"], edit({ storey, occurrence, node, add, place }) {
    const wall = add(storey, 'Wall_1', '0f0f0f0f-0000-5000-8000-000000000009', { ...place('IfcWall'), 'usd::usdgeom::mesh': structuredClone(node(occurrence('Elbow_1').children.Body).attributes['usd::usdgeom::mesh']) });
    ['Void', 'BodyBase', 'Clearance.use', 'Body.lining'].forEach((name, i) => add(wall, name, `0f0f0f0f-0000-5000-8000-00000000001${i}`, { 'usd::usdgeom::mesh': wall.attributes['usd::usdgeom::mesh'] }));
  } },
  // The names `Body.` and `Body@` stand for no representation: a plain mesh is a part of the body, a baked one is left out.
  { name: 'child names with nothing after the sign', losses: ['Body. is not written: it is not the name of a representation'], has: ["'Body@',$,.T.,"], edit({ storey, occurrence, node, add, place, bake, file }) {
    const wall = add(storey, 'Wall_1', '0f0f0f0f-0000-5000-8000-000000000009', place('IfcWall')); const mesh = node(occurrence('Elbow_1').children.Body).attributes['usd::usdgeom::mesh'];
    ['Body.', 'Body@'].forEach((name, i) => add(wall, name, `0f0f0f0f-0000-5000-8000-00000000001${i}`, { 'usd::usdgeom::mesh': mesh }));
    const copper = material(file, 'COPPER').path; bake(occurrence('Elbow_1'), { Body: { from: 'Body', material: copper }, 'Body.': { from: 'Body' } });
  } },
  // The wall is copper, and so is one of its two parts; the clearance of a basin names a material.
  { name: 'material edges that say more than is written', losses: ['its material edge is not written: its parts have materials of their own', 'its edge material to ', 'b names no material, so it gets none'], has: ['=IFCMATERIALCONSTITUENTSET('], edit({ storey, occurrence, node, add, place, bake, file }) {
    const [ceramic, copper] = ['CERAMIC', 'COPPER'].map((code) => material(file, code).path); const mesh = node(occurrence('Elbow_1').children.Body).attributes['usd::usdgeom::mesh'];
    const wall = add(storey, 'Wall_1', '0f0f0f0f-0000-5000-8000-000000000009', place('IfcWall')); wall.inherits = { material: copper };
    add(wall, 'a', '0f0f0f0f-0000-5000-8000-000000000010', { 'usd::usdgeom::mesh': mesh }).inherits = { material: copper }; add(wall, 'b', '0f0f0f0f-0000-5000-8000-000000000011', { 'usd::usdgeom::mesh': mesh });
    bake(occurrence('Basin_3'), { Body: { from: 'Body', material: ceramic }, 'Clearance.functional': { from: 'Clearance.functional', material: ceramic }, 'Clearance.installation': { from: 'Clearance.installation' } });
  } },
  // Paths that are no lower-case UUID: a word, a GlobalId, and a UUID in capitals, which is another path than the one in small letters.
  { name: 'node paths that are no UUIDs', has: ["=IFCWALL('1hqIFTRjfV6AWq_bMtnZwI',", `=IFCWALL('${globalId(uuidv5(ID_NS, 'walls/one/#node'))}',`, `=IFCWALL('${globalId(uuidv5(ID_NS, '0F0F0F0F-0000-5000-8000-000000000009/#node'))}',`, `=IFCWALL('${globalId('0f0f0f0f-0000-5000-8000-000000000009')}',`], edit({ storey, add, place }) {
    ['walls/one', '1hqIFTRjfV6AWq_bMtnZwI', '0F0F0F0F-0000-5000-8000-000000000009', '0f0f0f0f-0000-5000-8000-000000000009'].forEach((path, i) => add(storey, `Wall_${i}`, path, place('IfcWall')));
  } },
  { name: 'two views of one identifier', losses: ['Body@PLAN_VIEW is not written: Body is written for MODEL_VIEW', 'Body@SKETCH_VIEW is not written: Body is written for PLAN_VIEW'], edit({ occurrence, bake, file }) {
    const [ceramic, copper] = ['CERAMIC', 'COPPER'].map((code) => material(file, code).path); const of = { children: { ...occurrence('Basin_1').children } };
    bake(occurrence('Basin_3'), { Body: { from: 'Body', material: ceramic }, 'Body@PLAN_VIEW': { of, from: 'Body', material: ceramic } });
    bake(occurrence('Elbow_1'), { 'Body@PLAN_VIEW': { from: 'Body', material: copper }, 'Body@SKETCH_VIEW': { of, from: 'Body', material: copper } });
  } },
  { name: 'time stamp that is no date', losses: ['the time stamp 22 December 2026 is not'], has: ["'1970-01-01T00:00:00Z'"], edit({ file }) { file.header.timestamp = '22 December 2026'; } },
  { name: 'time stamp with a month 13', losses: ['the time stamp 2026-13-01T00:00:00Z is not'], has: ["'1970-01-01T00:00:00Z'"], edit({ file }) { file.header.timestamp = '2026-13-01T00:00:00Z'; } },
  { name: 'time stamp that is not in the calendar', losses: ['the time stamp 2026-02-30T00:00:00Z is not'], has: ["'1970-01-01T00:00:00Z'"], edit({ file }) { file.header.timestamp = '2026-02-30T00:00:00Z'; } },
  // A post and a baluster that railing.json makes with `element` ops in repeats: aggregated by the railing, not contained in the storey.
  { name: 'elements that a definition makes', losses: ['steel: a material with no node', 'path: a path has no IFC type'], has: [/=IFCRELAGGREGATES\('[^']+',\$,\$,\$,#\d+,\(#\d+,#\d+\)\)/, /=IFCRELCONTAINEDINSPATIALSTRUCTURE\('[^']+',\$,\$,\$,\(#\d+,#\d+,#\d+,#\d+\),#\d+\)/], edit({ occurrence, reclass, define, typeOf, record, bake, add, place, at }) {
    const railing = occurrence('Elbow_1'); const { attributes } = typeOf(railing); reclass(railing, 'IfcRailing', { PredefinedType: 'GUARDRAIL' });
    const doc = lower(JSON.parse(readFileSync(new URL('../railing.json', import.meta.url), 'utf8'))).doc;
    define(railing, () => doc);
    record(railing).language = doc.language;
    for (const key of Object.keys(attributes)) if (/copper-elbow|NominalDiameter|row$|catalog$/.test(key)) delete attributes[key];
    const elbow = { children: { ...railing.children } }; delete record(railing).ports; delete record(railing).portsDigest; bake(railing, {});
    for (const [name, uuid, PredefinedType] of [['post:P1', 'd', 'POST'], ['baluster:B1:1', 'e', 'MEMBER']]) {
      const child = add(railing, name, `0f0f0f0f-0000-5000-8000-00000000000${uuid}`, { ...place('IfcMember'), 'usd::xformop': at(0, 0, 1), [`${PARAM}ifc`]: { occurrence: { PredefinedType } } });
      const baked = bake(child, { Body: { of: elbow, from: 'Body' } });
      record(railing).outputDigest[`${name}/Body`] = baked.Body;
    }
  } },
];
/** The messages a case expects in one schema. */
export const messages = (expected, schema) => (Array.isArray(expected) ? expected : expected?.[schema] ?? []);
