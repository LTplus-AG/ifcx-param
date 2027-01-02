/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The seeded errors of the repair task: for each registry code that a release 1.0 definition can
// raise in this evaluator, one small definition that raises it, the sentence that says what the
// product is, and the repaired target. `test/score.test.mjs` runs each through the tools.
import { jcs } from '../docs/examples/tools/canon.mjs';

const mm = (q) => ({ q: String(q), u: 'mm' });
const length = (q, members) => ({ type: 'length', default: mm(q), ...members });
const integer = (n, members) => ({ type: 'integer', default: n, ...members });
const derived = (type, expr) => ({ type, expr });
const block = (x, y, z, members) => ({ id: 'part', op: 'block', x, y, z, ...members });
const cube = (members) => block(['= 0 mm', '= 100 mm'], ['= 0 mm', '= 100 mm'], ['= 0 mm', '= 100 mm'], members);
const extrude = (profile, depth, members) => ({ id: 'part', op: 'extrude', profile, depth, ...members });
const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
const points = (...list) => list.map(([x, y]) => [`= ${x} mm`, `= ${y} mm`]);
const pass = (values) => ({ values, expect: {} });
const KEY = 'org.example::prop::Value';
/** A property, read in every evaluation: an error in a derived value nothing reads has no effect
 * (spec/evaluation.md). */
const value = (expr) => ({ properties: { [KEY]: expr } });
const AT_VALUE = `#/properties/${KEY}`;

const define = (name, members) => ({
  form: 'source', kind: 'definition', id: `example.org/eval/${name}`, version: '1.0.0', language: 'ifcx-param/1.0',
  class: 'IfcBuildingElementProxy', representations: [], ...members,
});

const CERAMIC = 'https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/CERAMIC';
const STEEL = 'https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/STEEL';
const material = (uri) => ({ type: 'material', default: { uri } });

/** The bundle the pins of the seeds name, as `{name, text}`, with the digest of each. */
function bundleOf(evaluator) {
  const canonical = (doc) => {
    const r = evaluator.load(doc);
    if (!r.ok) throw new Error(JSON.stringify(r));
    return r.document.canonical;
  };
  const entry = (name, text) => ({ name, text, digest: evaluator.digest(text).digest });
  return {
    bracket: entry('bracket.json', canonical(define('bracket', { inputs: { reach: length(80) }, ...body(block(['= 0 mm', '= 10 mm'], ['= 0 mm', '= reach'], ['= 0 mm', '= 10 mm'])) }))),
    // Version 1.1.0 of the same bracket, one millimetre wider.
    bracketNext: entry('bracket-1.1.json', canonical(define('bracket', { version: '1.1.0', inputs: { reach: length(80) }, ...body(block(['= 0 mm', '= 11 mm'], ['= 0 mm', '= reach'], ['= 0 mm', '= 10 mm'])) }))),
    tile: entry('tile.json', canonical(define('tile', { inputs: { material: material(CERAMIC) }, ...body(block(['= 0 mm', '= 100 mm'], ['= 0 mm', '= 100 mm'], ['= 0 mm', '= 10 mm'], { material: '= material' })) }))),
    mesh: entry('foot.json', JSON.stringify({
      faceVertexIndices: [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3], points: [[0, 0, 0], [0.1, 0, 0], [0, 0.1, 0], [0, 0, 0.1]],
    })),
    dims: entry('dims.json', jcs({
      form: 'canonical', kind: 'package', id: 'example.org/eval/pipe-dims', version: '1.0.0', language: 'ifcx-param/1.0',
      for: 'example.org/eval/product', licence: 'CC0-1.0', outputGrant: 'ifcx-param-output-1.0', ...pipes({ R15: 18, R20: 22 }),
    })),
  };
}

/**
 * `[code, path, intent, broken, repair, values]`: the members of the broken definition, those
 * that replace them in the target, and the input sets besides the defaults at which the two are
 * compared. The seeds of `b`, the bundle, pin its entries.
 */
const seeds = (b) => [
  ['range', '#/inputs/depth', 'A shelf made 200 mm to 500 mm deep. One of its flex cases fails.',
    { inputs: { depth: length(300, { range: [mm(200), mm(400)] }) }, ...body(block(['= 0 mm', '= 600 mm'], ['= 0 mm', '= depth'], ['= 0 mm', '= 20 mm'])), flex: [pass({ depth: mm(450) })] },
    { inputs: { depth: length(300, { range: [mm(200), mm(500)] }) } }, [{ depth: mm(500) }, { depth: mm(510) }, { depth: mm(190) }]],
  ['step', '#/inputs/width', 'A panel made 400 mm to 900 mm wide in steps of 50 mm. One of its flex cases fails.',
    { inputs: { width: length(600, { range: [mm(400), mm(900)], step: mm(100) }) }, ...body(block(['= 0 mm', '= width'], ['= 0 mm', '= 20 mm'], ['= 0 mm', '= 600 mm'])), flex: [pass({ width: mm(450) })] },
    { inputs: { width: length(600, { range: [mm(400), mm(900)], step: mm(50) }) } }, [{ width: mm(850) }, { width: mm(420) }]],
  ['allowed', '#/inputs/width', 'A cabinet made 600 mm, 750 mm or 900 mm wide. One of its flex cases fails.',
    { inputs: { width: length(600, { allowed: [mm(600), mm(900)] }) }, ...body(block(['= 0 mm', '= width'], ['= 0 mm', '= 350 mm'], ['= 0 mm', '= 700 mm'])), flex: [pass({ width: mm(750) })] },
    { inputs: { width: length(600, { allowed: [mm(600), mm(750), mm(900)] }) } }, [{ width: mm(900) }, { width: mm(700) }]],
  ['nonFinite', AT_VALUE, 'The property is the span in millimetres to the power of 4, without a unit.',
    { inputs: { span: length(1000000) }, ...value('= pow(pow(span / 1 mm, 16), 4)') },
    value('= pow(span / 1 mm, 4)'), [{ span: mm(2000) }]],
  ['divisionByZero', '#/derived/pitch/expr', 'A coat rail with hooks spread evenly from end to end. pitch is the distance between two hooks, and 0 mm when there is one hook.',
    { inputs: { width: length(600), hooks: integer(1, { range: [1, 10] }) }, derived: { pitch: derived('length', '= width / (hooks - 1)') }, ...value('= pitch') },
    { derived: { pitch: derived('length', '= if(hooks == 1, 0 mm, width / (hooks - 1))') } }, [{ hooks: 4 }]],
  ['sqrtNegative', '#/derived/rise/expr', 'A brace of length brace over a base of length base. rise is the height it reaches, and 0 mm when the brace is shorter than the base.',
    { inputs: { brace: length(300), base: length(400) }, derived: { rise: derived('length', '= sqrt(brace * brace - base * base)') }, ...value('= rise') },
    { derived: { rise: derived('length', '= sqrt(max(0 m2, brace * brace - base * base))') } }, [{ brace: mm(500) }]],
  ['integerOverflow', AT_VALUE, 'The property is a score without a unit: lots times 3000000000.',
    { inputs: { lots: integer(4000000) }, ...value('= lots * 3000000000') },
    value('= lots * 3000000000.0'), [{ lots: 7 }]],
  ['roundToStep', '#/derived/cut/expr', 'cut is the width rounded to 5 mm.',
    { inputs: { width: length(603) }, derived: { cut: derived('length', '= roundTo(width, 0 mm)') }, ...value('= cut') },
    { derived: { cut: derived('length', '= roundTo(width, 5 mm)') } }, [{ width: mm(598) }]],
  ['unsetInput', '#/derived/top/expr', 'A sill at height. An optional drop lowers it; top is the height less the drop, or the height alone when no drop is given.',
    { inputs: { height: length(900), drop: { type: 'length', optional: true } }, derived: { top: derived('length', '= height - drop') }, ...value('= top') },
    { derived: { top: derived('length', '= if(isSet(drop), height - drop, height)') } }, [{ drop: mm(30) }]],
  ['unsetCell', '#/derived/od/expr', 'A pipe clip for DN 15 (outside diameter 18 mm) and DN 20 (outside diameter 22 mm).',
    { inputs: { dn: integer(20) }, tables: { sizes: pipes({ R15: 18, R20: null }) }, derived: { od: derived('length', '= lookup(sizes, [dn], "od", "exact")') }, ...value('= od') },
    { tables: { sizes: pipes({ R15: 18, R20: 22 }) } }, [{ dn: 15 }]],
  ['lookupMiss', '#/derived/od/expr', 'A pipe clip for DN 15 (outside diameter 18 mm), DN 20 (22 mm) and DN 32 (35 mm).',
    { inputs: { dn: integer(32) }, tables: { sizes: pipes({ R15: 18, R20: 22 }) }, derived: { od: derived('length', '= lookup(sizes, [dn], "od", "exact")') }, ...value('= od') },
    { tables: { sizes: pipes({ R15: 18, R20: 22, R32: 35 }) } }, [{ dn: 15 }, { dn: 40 }]],
  ['ifcBound', '#/ifc/occurrence/NominalLength', 'A screw with a head of 10 mm. Its IFC nominal length is the length under the head: length less head.',
    { class: 'IfcMechanicalFastener', inputs: { length: length(40), head: length(10) }, ifc: { occurrence: { NominalLength: '= head - length' } } },
    { ifc: { occurrence: { NominalLength: '= length - head' } } }, [{ length: mm(60) }]],
  ['ifcEnumeration', '#/ifc/occurrence/PredefinedType', 'A concrete slab that is a floor, or a base slab when onGround is set.',
    { class: 'IfcSlab', inputs: { onGround: { type: 'boolean', default: true } }, ifc: { occurrence: { PredefinedType: '= if(onGround, "BASE", "FLOOR")' } } },
    { ifc: { occurrence: { PredefinedType: '= if(onGround, "BASESLAB", "FLOOR")' } } }, [{ onGround: false }]],
  ['meshDigest', '#/representations/0/ops/0/digest', 'A foot whose body is the one supplied mesh of the bundle.',
    body({ id: 'part', op: 'mesh', digest: 'sha256-TODO' }), body({ id: 'part', op: 'mesh', digest: b.mesh.digest })],
  ['portPhases', '#/interface/ports/mains/phases', 'A motor with a three-phase mains connection.',
    { inputs: { phases: integer(4) }, interface: { ports: { mains: { frame: {}, domain: 'CABLE', flow: 'SINK', size: '= 10 mm', phases: '= phases' } } } },
    { inputs: { phases: integer(3) } }],
  ['portVoltageType', '#/interface/ports/mains/voltageType', 'A power supply unit that takes alternating and direct current, or alternating current alone when acOnly is set.',
    { inputs: { acOnly: { type: 'boolean', default: false } }, interface: { ports: { mains: { frame: {}, domain: 'CABLE', flow: 'SINK', voltageType: '= if(acOnly, "AC", "AC/DC")' } } } },
    { interface: { ports: { mains: { frame: {}, domain: 'CABLE', flow: 'SINK', voltageType: '= if(acOnly, "AC", "ACDC")' } } } }, [{ acOnly: true }]],
  ['portSize', '#/interface/ports/outlet/size', 'A pipe stub of 22 mm outside diameter. The size of its outlet is the inside diameter: the outside diameter less two walls.',
    { inputs: { outside: length(22), wall: length(1) }, interface: { ports: { outlet: { frame: {}, domain: 'PIPE', flow: 'SOURCE', size: '= 2 * wall - outside' } } } },
    { interface: { ports: { outlet: { frame: {}, domain: 'PIPE', flow: 'SOURCE', size: '= outside - 2 * wall' } } } }, [{ wall: mm(2) }]],
  ['repeatCount', '#/representations/0/ops/0/count', 'A hook rail with 1 to 8 hooks, 100 mm apart, each 10 mm wide.',
    { inputs: { hooks: integer(6, { range: [1, 8] }) }, ...hooks({ max: 4 }) }, hooks({ max: 8 }), [{ hooks: 8 }, { hooks: 1 }]],
  ['duplicateKey', '#/representations/0/ops/0/key', 'A hook rail with 1 to 8 hooks, 100 mm apart. Their keys are hook0, hook1 and so on.',
    { inputs: { hooks: integer(3, { range: [1, 8] }) }, ...hooks({ key: '= "hook"' }) }, hooks({ key: '= concat("hook", format(i, "0"))' }), [{ hooks: 8 }]],
  ['malformedKey', '#/representations/0/ops/0/key', 'A hook rail with 1 to 8 hooks, 100 mm apart. Their keys are hook-0, hook-1 and so on.',
    { inputs: { hooks: integer(3, { range: [1, 8] }) }, ...hooks({ key: '= concat("hook ", format(i, "0"))' }) }, hooks({ key: '= concat("hook-", format(i, "0"))' }), [{ hooks: 8 }]],
  ['interval', '#/representations/0/ops/0/y', 'A shelf against the wall at y = 0 that reaches depth into the room, towards negative y.',
    { inputs: { depth: length(300) }, ...body(block(['= 0 mm', '= 600 mm'], ['= 0 mm', '= -depth'], ['= 0 mm', '= 20 mm'])) },
    body(block(['= 0 mm', '= 600 mm'], ['= -depth', '= 0 mm'], ['= 0 mm', '= 20 mm'])), [{ depth: mm(250) }]],
  ['nonPositiveSize', '#/representations/0/ops/1/depth', 'A cabinet of 700 mm on a plinth that fills the rest of the height. At a height of 700 mm it stands without the plinth.',
    { inputs: { height: length(700, { range: [mm(700), mm(900)] }) }, ...plinth({}) }, plinth({ when: '= height > 700 mm' }), [{ height: mm(820) }, { height: mm(701) }]],
  ['hollowWall', '#/representations/0/ops/0/profile/wall', 'A tube of 20 mm outside diameter with a wall of 1.5 mm.',
    { inputs: { wall: length(15) }, ...body(extrude({ op: 'circleHollow', radius: '= 10 mm', wall: '= wall' }, '= 500 mm')) }, { inputs: { wall: length('1.5') } }, [{ wall: mm(2) }]],
  ['frameAxis', '#/representations/0/ops/0/at/refDirection', 'A bar of 20 mm by 40 mm, 500 mm long, laid along x: its 20 mm side runs along y and its 40 mm side along z.',
    body(extrude({ op: 'rectangle', x: '= 20 mm', y: '= 40 mm' }, '= 500 mm', { at: { axis: [1, 0, 0], refDirection: [1, 0, 0] } })),
    body(extrude({ op: 'rectangle', x: '= 20 mm', y: '= 40 mm' }, '= 500 mm', { at: { axis: [1, 0, 0], refDirection: [0, 1, 0] } }))],
  ['profileFrame', '#/representations/0/ops/0/profile/at/origin', 'A plate of 100 mm by 50 mm, 10 mm thick, with its lower corner 200 mm above the origin.',
    body(extrude({ op: 'rectangle', x: '= 100 mm', y: '= 50 mm', at: { origin: ['= 0 mm', '= 0 mm', '= 200 mm'] } }, '= 10 mm')),
    body(extrude({ op: 'rectangle', x: '= 100 mm', y: '= 50 mm' }, '= 10 mm', { at: { origin: ['= 0 mm', '= 0 mm', '= 200 mm'] } }))],
  ['revolveAngle', '#/representations/0/ops/0/angle', 'A ring, closed all the way round.',
    { inputs: { turns: integer(2) }, ...body({ id: 'part', op: 'revolve', profile: { op: 'circle', radius: '= 10 mm', origin: ['= 40 mm', '= 0 mm'] }, angle: '= turns * 360 deg' }) }, { inputs: { turns: integer(1) } }],
  ['revolveProfile', '#/representations/0/ops/0/profile', 'A ring of round bar, 10 mm in radius, whose centreline has a radius of 50 mm.',
    body({ id: 'part', op: 'revolve', profile: { op: 'circle', radius: '= 10 mm', origin: ['= -50 mm', '= 0 mm'] }, angle: '= 360 deg' }),
    body({ id: 'part', op: 'revolve', profile: { op: 'circle', radius: '= 10 mm', origin: ['= 50 mm', '= 0 mm'] }, angle: '= 360 deg' })],
  ['polygon', '#/representations/0/ops/0/profile/points', 'An L-shaped bracket, 10 mm thick and 40 mm deep, with legs of 100 mm along x and y.',
    body(extrude({ op: 'polygon', points: points([0, 0], [100, 10], [100, 0], [10, 10], [10, 100], [0, 100]) }, '= 40 mm')),
    body(extrude({ op: 'polygon', points: points([0, 0], [100, 0], [100, 10], [10, 10], [10, 100], [0, 100]) }, '= 40 mm'))],
  ['capTriangulation', '#/representations/0/ops/0/profile', 'A plate of 100 mm by 100 mm, 10 mm thick, whose lower corner is 10 m along x.',
    body(extrude({ op: 'rectangle', x: '= 100 mm', y: '= 100 mm', origin: ['= 10000000000000000 m', '= 0 mm'] }, '= 10 mm')),
    body(extrude({ op: 'rectangle', x: '= 100 mm', y: '= 100 mm', origin: ['= 10 m', '= 0 mm'] }, '= 10 mm'))],
  ['mixedPartition', '#/representations/0/ops', 'A 100 mm cube and the bracket of the bundle. No solid names a part or a material.',
    { inputs: { steel: material(STEEL) }, ...body(cube({ part: 'cube', material: '= steel' }), { id: 'bracket', op: 'use', ref: b.bracketRef }) }, body(cube(), { id: 'bracket', op: 'use', ref: b.bracketRef })],
  ['partMaterial', 'tile#/representations/0/ops/0', 'A steel cube of 100 mm with the tile of the bundle on top. The tile is made of the same material as the cube.',
    { inputs: { material: material(STEEL) }, ...body(cube({ material: '= material' }), b.tileOp) },
    body(cube({ material: '= material' }), { ...b.tileOp, values: { material: '= material' } })],
  ['limitPow', AT_VALUE, 'The property is 1.5 to the power of 12.',
    value('= pow(1.5, 120)'), value('= pow(1.5, 12)')],
  ['limitDigits', '#/derived/pitch/expr', 'pitch is one metre divided by three.',
    { derived: { pitch: derived('length', `= 0.${'3'.repeat(420)} m`) }, ...value('= pitch') }, { derived: { pitch: derived('length', '= 1 m / 3') } }],
  ['limitName', `#/derived/${'h'.repeat(300)}`, 'half is half the width.',
    { inputs: { width: length(600) }, derived: { ['h'.repeat(300)]: derived('length', '= width / 2') } }, { derived: { half: derived('length', '= width / 2') } }, [{ width: mm(450) }]],
  ['limitUnitNames', '#/derived/area/expr', 'area is 2 square metres.',
    { derived: { area: derived('area', `= 2 ${Array(66).fill('m').join('.')}`) } }, { derived: { area: derived('area', '= 2 m2') } }],
  ['limitExponent', AT_VALUE, 'The property is the width divided by itself.',
    { inputs: { width: length(1000) }, ...value(`= ${'pow('.repeat(8)}width${', 16)'.repeat(8)} / width`) }, value('= width / width'), [{ width: mm(50) }]],
  ['limitAstDepth', '#/derived/total/expr', 'total is 300 mm.',
    { derived: { total: derived('length', `= ${Array(300).fill('1 mm').join(' + ')}`) } }, { derived: { total: derived('length', '= 300 mm') } }],
  ['limitRepeat', '#/representations/0/ops/0/max', 'A hook rail with 1 to 8 hooks, 100 mm apart, each 10 mm wide.',
    { inputs: { hooks: integer(3, { range: [1, 8] }) }, ...hooks({ max: 100000 }) }, hooks({ max: 8 }), [{ hooks: 8 }]],
  ['limitCost', '#', 'A grid of 10 by 10 pegs, 20 mm apart, each a 10 mm cube.',
    grid(10000), grid(10)],
  ['limitString', '#/derived/d/expr', 'code is the letters AB repeated 8 times.',
    { derived: { a: derived('string', '= "ABABABABABABABAB"'), ...Object.fromEntries('bcd'.split('').map((id, i) => [id, derived('string', `= concat(${Array(8).fill('abc'[i]).join(', ')})`)])), code: derived('string', '= d') }, ...value('= code') },
    { derived: { code: derived('string', '= "ABABABABABABABAB"') } }],
  ['limitRecords', undefined, 'A grid of 10 by 10 pegs, 20 mm apart, each a 10 mm cube.',
    { inputs: { n: integer(320) }, ...counted }, { inputs: { n: integer(10) } }, [{ n: 3 }]],
  ['limitOutput', undefined, 'A grid of 10 by 10 upright rings, 20 mm apart, each bent from 2 mm round bar and 10 mm across.',
    { inputs: { n: integer(50) }, ...grid(50, '= n', ring) }, { inputs: { n: integer(10) } }, [{ n: 3 }]],
  ['undeclaredKey', 'widht', 'A panel 400 mm to 900 mm wide. Its flex case tests a width of 700 mm.',
    { inputs: { width: length(600, { range: [mm(400), mm(900)] }) }, flex: [pass({ widht: mm(700) })] }, { flex: [pass({ width: mm(700) })] }],
  ['valueType', 'width', 'A panel 400 mm to 900 mm wide. Its flex case tests a width of 700 mm.',
    { inputs: { width: length(600, { range: [mm(400), mm(900)] }) }, flex: [pass({ width: { q: '700', u: 'kg' } })] }, { flex: [pass({ width: mm(700) })] }],
  ['enumMember', 'hand', 'A door leaf with the hands left and right. Its flex case tests the right hand.',
    { enums: { Hand: ['left', 'right'] }, inputs: { hand: { type: { enum: 'Hand' }, default: { enum: 'Hand', member: 'left' } } }, flex: [pass({ hand: { enum: 'Hand', member: 'rihgt' } })] },
    { flex: [pass({ hand: { enum: 'Hand', member: 'right' } })] }],
  ['unresolved', '#/tables/dims', 'An elbow collar: od is the outside diameter of DN 20 in the dimension package of the bundle.',
    collar({ digest: `sha256-${'0'.repeat(64)}` }), collar({ digest: b.dims.digest })],
  ['pinMismatch', '#/representations/0/ops/0/ref', 'A bracket, version 1.0.0 of the one in the bundle.',
    body({ id: 'bracket', op: 'use', ref: { definition: 'example.org/eval/bracket@1.0.0', digest: b.bracketNext.digest } }),
    body({ id: 'bracket', op: 'use', ref: { definition: 'example.org/eval/bracket@1.0.0', digest: b.bracket.digest } })],
  ['notPinned', '#/representations/0/ops/0/digest', 'A foot whose body is the one supplied mesh of the bundle.',
    body({ id: 'part', op: 'mesh', digest: `sha256-${'0'.repeat(64)}` }), body({ id: 'part', op: 'mesh', digest: b.mesh.digest })],
  ['meshUnresolved', '#/representations/0/ops/0/digest', 'A foot whose body is the one supplied mesh of the bundle, chosen by the input model.',
    { inputs: { model: { type: 'string', default: `sha256-${'0'.repeat(64)}` } }, ...body({ id: 'part', op: 'mesh', digest: '= model' }) }, { inputs: { model: { type: 'string', default: b.mesh.digest } } }, [{ model: `sha256-${'0'.repeat(64)}` }]],
  ['load', '#/derived/half/expr', 'half is half the width.',
    { inputs: { width: length(600) }, derived: { half: derived('length', '= width / 2mm') } }, { derived: { half: derived('length', '= width / 2') } }, [{ width: mm(450) }]],
];

function pipes(ods) {
  return {
    keys: ['dn'], columns: { dn: { role: 'lookup', type: 'integer' }, od: { role: 'lookup', type: 'length' } },
    rows: Object.fromEntries(Object.entries(ods).map(([row, od]) => [row, { dn: Number(row.slice(1)), od: od === null ? null : mm(od) }])),
  };
}
function hooks(members) {
  return body({ id: 'rail', op: 'repeat', count: '= hooks', max: 8, index: 'i', body: block(['= i * 100 mm', '= i * 100 mm + 10 mm'], ['= 0 mm', '= 10 mm'], ['= 0 mm', '= 40 mm'], { id: 'hook' }), ...members });
}
function plinth(members) {
  return body(
    block(['= 0 mm', '= 600 mm'], ['= 0 mm', '= 560 mm'], ['= height - 700 mm', '= height'], { id: 'cabinet' }),
    extrude({ op: 'rectangle', x: '= 600 mm', y: '= 500 mm' }, '= height - 700 mm', { id: 'plinth', ...members }),
  );
}
const peg = block(['= i * 20 mm', '= i * 20 mm + 10 mm'], ['= j * 20 mm', '= j * 20 mm + 10 mm'], ['= 0 mm', '= 10 mm'], { id: 'peg' });
const ring = { op: 'revolve', id: 'ring', angle: '= 360 deg', profile: { op: 'circle', radius: '= 1 mm', origin: ['= 4 mm', '= 0 mm'] }, at: { origin: ['= i * 20 mm', '= j * 20 mm', '= 0 mm'] } };
function grid(max, count = '= 10', solid = peg) {
  return body({ id: 'rows', op: 'repeat', count, max, index: 'i', body: { id: 'row', op: 'repeat', count, max, index: 'j', body: solid } });
}
// Within limitCost whatever n is: 320 × 320 pegs weigh about 7.2 million units.
const counted = grid(320, '= n');
function collar(pin) {
  return {
    inputs: { dn: integer(20) }, tables: { dims: { package: 'example.org/eval/pipe-dims@1.0.0', ...pin } },
    derived: { od: derived('length', '= lookup(dims, [dn], "od", "exact")') },
    ...value('= od'),
  };
}

/** The registry codes without a seed, by the reason. */
export const UNSEEDED = {
  'release 1.1 or later': ['arcSweep', 'curvePoints', 'switchMiss', 'listIndex', 'contextField', 'contextUnbound', 'limitListLength', 'duplicateCut', 'baseUnknown', 'voidOvershoot', 'openingContext', 'generatedOpening', 'voidPlacement', 'limitCutBytes', 'limitCutPairs', 'limitCutWork'],
  'raised by a file, a node, a data package or a value given to an instance, not by a definition': [
    'limitFileBytes', 'limitEmbedded', 'limitMesh', 'limitStructure', 'inheritsConflict', 'nullValue', 'typeOverride', 'missingMaterial',
    'catalogFamily', 'rowUnknown', 'rowAmbiguous', 'rowMismatch', 'catalogMissing', 'catalogField', 'accessoryNotOffered', 'slotCycle', 'sharedOperand', 'sharedHidden', 'notNfc', 'meshDifference', 'slotClass', 'slotRequires', 'slotBound', 'childValue', 'inheritsMissing', 'typeAmbiguous', 'limitInherits', 'recordShape', 'portShape', 'portDigest', 'fileEncoding', 'schemaDiffers', 'duplicateMember',
  ],
  'raised by a definition only through a `use` of another one that has a table with input columns': ['rowNoMatch'],
  'needs a kernel, which this evaluator does not hold': ['kernelBoolean'],
  'takes a document or a bundle too large to hand to an agent': ['limitJsonDepth', 'limitAstNodes', 'limitTable', 'limitPoints', 'limitLookup', 'limitListBytes', 'limitFrames', 'limitRecordText', 'limitValueBytes', 'limitUseDepth', 'limitUseCount', 'limitNodeOps', 'limitSlotBytes', 'limitBooleanDepth', 'limitDrawn'],
  'no failure of the document': ['unsupported', 'stale', 'checkFailed'],
};

/** The path `param_check` gives for a refused value of the first flex case of `doc`, which has one. */
export const flexPath = ({ flex: [{ values }] }) => `#/flex/0/values/${Object.keys(values)[0]}`;

/** The seeds as `{code, path, flexPath?, intent, doc, target, inputs}` and the bundle they pin. */
export function buildSeeds(evaluator) {
  const entries = bundleOf(evaluator);
  const b = {
    ...entries,
    bracketRef: { definition: 'example.org/eval/bracket@1.0.0', digest: entries.bracket.digest },
    tileOp: { id: 'tile', op: 'use', ref: { definition: 'example.org/eval/tile@1.0.0', digest: entries.tile.digest }, at: { origin: ['= 0 mm', '= 0 mm', '= 100 mm'] } },
  };
  return {
    bundle: Object.values(entries).map(({ name, text }) => ({ name, text })),
    seeds: seeds(b).map(([code, path, intent, broken, repair, inputs = []]) => ({
      code, path, ...(broken.flex && { flexPath: flexPath(broken) }), intent, inputs, doc: define('product', broken), target: define('product', { ...broken, ...repair }),
    })),
  };
}
