/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Adversarial engine, diagnostic, recovery and parser round-trip tests on the real
 * `ifcx-param@0.6.0` evaluator, `@ifc-lite/wasm/ifcx-param` kernel, `@ifc-lite/ifcx`
 * and `@ifc-lite/parser` packages.
 */

import { beforeAll, describe, expect, it, vi } from 'vitest';
import { parseIfcx } from '@ifc-lite/ifcx';
import {
  extractClassificationsOnDemand,
  extractPropertiesOnDemand,
  parseModel,
  type IfcDataStore,
} from '@ifc-lite/parser';
import { exceedsDefinitionLimit } from '../definition/check.js';
import type { ProductEngine } from './core.js';
import { productFile } from './file.js';
import { fileFacts } from './file-facts.js';
import { openText, publicText, testClient, testEngine, testGallery } from './test-engine.js';
import { createProduct } from '../state/product.js';
import type { FileFormat, Values } from './types.js';

let engine: ProductEngine;
const gallery = testGallery();
const coatRailSource = publicText('examples/coat-rail.json');
const coatRailValues: Values = { wood: { ref: 'material-wood' }, metal: { ref: 'material-metal' } };

beforeAll(() => {
  engine = testEngine();
});

const modelBySlug = (slug: string) => {
  const found = gallery.models.find((model) => model.slug === slug);
  if (!found) throw new Error(`Missing gallery model: ${slug}`);
  return found;
};

/** Verifies the engine is healthy after any adversarial input by opening and flexing coat-rail. */
async function assertRecovers(): Promise<void> {
  const opened = engine.open(coatRailSource);
  expect(opened.ok).toBe(true);
  if (!opened.ok) return;
  const flexed = await engine.flex(opened.product.digest, coatRailValues);
  expect(flexed.ok).toBe(true);
  if (flexed.ok) expect(flexed.parts.length).toBeGreaterThan(0);
}

describe('broken JSON spans and recovery (including non-BMP characters)', () => {
  it('pinpoints syntax errors at start, middle and end with exact UTF-16 spans after non-BMP characters', async () => {
    // 1. Start: non-BMP emoji right at offset 0 (2 UTF-16 code units).
    const atStart = '🧱 {"id": "example.org/a"}';
    const startRes = engine.open(atStart);
    expect(startRes.ok).toBe(false);
    if (!startRes.ok) {
      const [msg] = startRes.check.messages;
      expect(msg.from).toBe(0);
      expect(msg.line).toBe(1);
      expect(msg.column).toBe(1);
      expect(msg.problem).toBe('value');
    }
    await assertRecovers();

    // 2. Middle: non-BMP surrogate pairs (🧱🏗️ = 4 UTF-16 code units) before a missing comma / bad token.
    const atMiddle = '{\n  "label": "🧱🏗️ rail",\n  "bad": @\n}';
    const atOffset = atMiddle.indexOf('@');
    const middleRes = engine.open(atMiddle);
    expect(middleRes.ok).toBe(false);
    if (!middleRes.ok) {
      const [msg] = middleRes.check.messages;
      expect(msg.problem).toBe('value');
      expect(msg.from).toBe(atOffset);
      expect(msg.to).toBe(atOffset + 1);
      expect(msg.line).toBe(3);
      expect(msg.column).toBe(10);
      expect(atMiddle.slice(msg.from, msg.to)).toBe('@');
    }
    await assertRecovers();

    // 3. Same-line non-BMP prefix: surrogate pairs on the exact same line before the broken token.
    const sameLine = '{"emoji": "🧱🏗️📐", "x": ] }';
    const bracketOffset = sameLine.indexOf(']');
    const sameLineRes = engine.open(sameLine);
    expect(sameLineRes.ok).toBe(false);
    if (!sameLineRes.ok) {
      const [msg] = sameLineRes.check.messages;
      expect(msg.from).toBe(bracketOffset);
      expect(msg.line).toBe(1);
      expect(msg.column).toBe(bracketOffset + 1);
      expect(sameLine.slice(msg.from, msg.to)).toBe(']');
    }
    await assertRecovers();

    // 4. End: truncated document after non-BMP content.
    const atEnd = '{"label": "🧱🏗️", "id": "example.org/truncated"';
    const endRes = engine.open(atEnd);
    expect(endRes.ok).toBe(false);
    if (!endRes.ok) {
      const [msg] = endRes.check.messages;
      expect(msg.problem).toBe('end');
      expect(msg.from).toBe(atEnd.length);
      expect(msg.to).toBe(atEnd.length);
    }
    await assertRecovers();
  });

  it('maps expression diagnostics to exact UTF-16 spans after non-BMP characters and JSON escapes', async () => {
    // Insert non-BMP characters before the expression and an escape inside a preceding string, plus a typo inside the expression.
    const withNonBmp = coatRailSource
      .replace('"Coat rail"', '"🧱🏗️ \\"Coat\\" rail"')
      .replace('"= length / pegs"', '"= lenght / pegs"');
    const expectedFrom = withNonBmp.indexOf('lenght');
    const opened = engine.open(withNonBmp);
    expect(opened.ok).toBe(false);
    if (!opened.ok) {
      const [msg] = opened.check.messages;
      expect(msg.severity).toBe('error');
      expect(withNonBmp.slice(msg.from, msg.to)).toBe('lenght');
      expect(msg.from).toBe(expectedFrom);
      expect(msg.to).toBe(expectedFrom + 'lenght'.length);
      expect(msg.path).toContain('/derived/pitch/expr');
    }
    await assertRecovers();

    // Non-BMP characters *inside* the expression string itself before the unknown identifier.
    const nonBmpInExpr = coatRailSource.replace(
      '"= length / pegs"',
      '"= if(\\"🧱🏗️\\" == \\"🧱🏗️\\", lenght / pegs, 100 mm)"',
    );
    const exprExpectedFrom = nonBmpInExpr.indexOf('lenght');
    const exprOpened = engine.open(nonBmpInExpr);
    expect(exprOpened.ok).toBe(false);
    if (!exprOpened.ok) {
      const [msg] = exprOpened.check.messages;
      expect(nonBmpInExpr.slice(msg.from, msg.to)).toBe('lenght');
      expect(msg.from).toBe(exprExpectedFrom);
      expect(msg.to).toBe(exprExpectedFrom + 'lenght'.length);
    }
    await assertRecovers();
  });
});

describe('very large text (> 4 MiB)', () => {
  it('refuses a definition over the limit with one message, and recovers', async () => {
    expect(exceedsDefinitionLimit(coatRailSource)).toBe(false);

    const parsed = JSON.parse(coatRailSource) as Record<string, unknown>;
    const padding = 'a'.repeat(4 * 1024 * 1024 + 16_384);
    const hugeValid = JSON.stringify({ ...parsed, description: { en: padding } });
    expect(exceedsDefinitionLimit(hugeValid)).toBe(true);

    // The evaluator has no limit of its own, so the engine refuses the text before it, whether or not it is JSON.
    for (const huge of [hugeValid, `{"description":"${padding}"`]) {
      const opened = engine.open(huge);
      expect(opened.ok).toBe(false);
      if (!opened.ok) expect(opened.check.messages).toEqual([expect.objectContaining({ severity: 'error', message: expect.stringContaining('4 MiB') })]);
    }

    await assertRecovers();
  });
});

describe('unknown ops and recovery', () => {
  it('rejects an unknown op with a diagnostic pointing at that op and recovers afterwards', async () => {
    const withUnknownOp = coatRailSource.replace('"op": "block"', '"op": "hyperLoft9000"');
    const opened = engine.open(withUnknownOp);
    expect(opened.ok).toBe(false);
    if (!opened.ok) {
      expect(opened.check.messages.length).toBeGreaterThan(0);
      const [msg] = opened.check.messages;
      expect(msg.severity).toBe('error');
      expect(msg.path).toContain('/representations/0/ops');
      expect(msg.to).toBeGreaterThan(msg.from);
      expect(withUnknownOp.slice(msg.from, msg.to)).toContain('hyperLoft9000');
    }
    await assertRecovers();
  });
});

describe('definition that no longer fits its values', () => {
  it('refuses out-of-range, removed-enum, wrong-type and stricter-check values cleanly and recovers', async () => {
    const baseline = openText(engine, coatRailSource);
    const baselineSeal = engine.seal(baseline.digest, baseline.canonical, coatRailValues);
    if (!baselineSeal.ok) throw new Error(baselineSeal.message);

    // 1. Tightened range: held value pegs=10 no longer fits range [2, 6].
    const tighterRange = openText(engine, coatRailSource.replace('"range": [2, 12]', '"range": [2, 6]'));
    const outOfRange = await engine.flex(tighterRange.digest, { ...coatRailValues, pegs: 10 });
    expect(outOfRange.ok).toBe(false);
    const inRange = await engine.flex(tighterRange.digest, { ...coatRailValues, pegs: 5 });
    expect(inRange.ok).toBe(true);

    // 2. Changed input type: pegs changed from integer to boolean while old integer value is supplied.
    const docObj = JSON.parse(coatRailSource) as { inputs: Record<string, unknown>; derived: Record<string, unknown>; representations: unknown[] };
    const typeChangedDef = JSON.stringify({
      ...docObj,
      inputs: {
        ...docObj.inputs,
        pegs: { type: 'boolean', default: true, label: { en: 'Pegs' } },
      },
      derived: { pitch: { type: 'length', expr: '= length / 5' }, radius: { type: 'length', expr: '= 9 mm' } },
      representations: [{
        identifier: 'Body',
        ops: [{
          id: 'blank',
          op: 'block',
          material: '= wood',
          x: ['= -length / 2', '= length / 2'],
          y: ['= -24 mm', '= 0 mm'],
          z: ['= 0 mm', '= 96 mm'],
        }],
      }],
    });
    const typeChanged = openText(engine, typeChangedDef);
    const wrongType = await engine.flex(typeChanged.digest, { ...coatRailValues, pegs: 5 });
    expect(wrongType.ok).toBe(false);
    const fixedType = await engine.flex(typeChanged.digest, { ...coatRailValues, pegs: true });
    expect(fixedType.ok).toBe(true);

    // 3. Removed enum member: a previously valid enum choice is no longer declared on the edited definition.
    const withEnumDef = (members: readonly string[]) => JSON.stringify({
      ...docObj,
      enums: { Profile: members.map((id) => ({ id, label: { en: id } })) },
      inputs: {
        ...docObj.inputs,
        profileKind: { type: { enum: 'Profile' }, default: { enum: 'Profile', member: members[0] } },
      },
    });
    const twoMembers = openText(engine, withEnumDef(['flat', 'beveled']));
    expect((await engine.flex(twoMembers.digest, { ...coatRailValues, profileKind: 'beveled' })).ok).toBe(true);
    const oneMember = openText(engine, withEnumDef(['flat']));
    const badEnum = await engine.flex(oneMember.digest, { ...coatRailValues, profileKind: 'beveled' });
    expect(badEnum.ok).toBe(false);
    const goodEnum = await engine.flex(oneMember.digest, { ...coatRailValues, profileKind: 'flat' });
    expect(goodEnum.ok).toBe(true);

    // 4. Stricter check: tighten roomForCoats so default pegs=5 fails, then recover with fewer pegs.
    const stricter = openText(engine, coatRailSource.replace('pitch >= 60 mm', 'pitch >= 200 mm'));
    const failedCheck = await engine.flex(stricter.digest, coatRailValues);
    expect(failedCheck).toMatchObject({ ok: false, failedCheck: 'roomForCoats' });
    const recoveredCheck = await engine.flex(stricter.digest, { ...coatRailValues, pegs: 3 });
    expect(recoveredCheck.ok).toBe(true);

    // 5. Full recovery back to the original definition matches baseline digests bit-for-bit.
    const restored = openText(engine, coatRailSource);
    const restoredSeal = engine.seal(restored.digest, restored.canonical, coatRailValues);
    expect(restoredSeal.ok).toBe(true);
    if (restoredSeal.ok) {
      expect(restoredSeal.parts.map(({ name, outputDigest }) => [name, outputDigest]))
        .toEqual(baselineSeal.parts.map(({ name, outputDigest }) => [name, outputDigest]));
    }
  });

  it('keeps ProductStore stable when an edited definition removes an input or tightens a range', async () => {
    vi.stubGlobal('requestAnimationFrame', (run: () => void) => setTimeout(run, 0));
    const client = testClient(engine);
    const store = createProduct({ live: client, seal: client });
    const materials = { finishes: {} };

    await store.open(coatRailSource, materials);
    store.set('pegs', 10);
    await vi.waitFor(() => { expect(store.getState().flexed?.ok).toBe(true); });
    const beforeFlex = store.getState().flexed;

    // Reopen same product ID with tighter range so held pegs=10 is now refused.
    const tighter = coatRailSource.replace('"range": [2, 12]', '"range": [2, 6]');
    await store.open(tighter, materials);
    expect(store.getState().refused?.ok).toBe(false);
    // Prior valid geometry remains visible while refused.
    expect(store.getState().flexed).toBe(beforeFlex);

    // Adjusting pegs into the new valid range recovers cleanly.
    store.set('pegs', 4);
    await vi.waitFor(() => {
      expect(store.getState().refused).toBeUndefined();
      expect(store.getState().flexed?.ok).toBe(true);
    });
  });
});

describe('IFC4, IFC4.3 and IFCX exports read back with the repo parsers', () => {
  const exportModel = (slug: string, format: FileFormat, values: Values = {}) => {
    const model = modelBySlug(slug);
    const opened = openText(engine, publicText(`gallery/${model.source}`));
    return productFile(engine, {
      digest: opened.digest,
      format,
      values,
      name: model.title,
      timestamp: '2026-12-31T00:00:00Z',
      materials: model.materials.map(({ input, ref, color, opacity }) => ({
        input, path: ref, code: input, uri: `https://example.org/${input}`, color, opacity,
      })),
    }, opened.canonical);
  };

  function entityIdsOfType(store: IfcDataStore, typeName: string): number[] {
    const ids: number[] = [];
    for (let i = 0; i < store.entities.count; i += 1) {
      if (store.entities.getTypeName(store.entities.expressId[i]).toUpperCase() === typeName.toUpperCase()) {
        ids.push(store.entities.expressId[i]);
      }
    }
    return ids;
  }

  it.each(['IFC4', 'IFC4X3'] as const)('parses exported %s STEP for expansion-vessel back with @ifc-lite/parser', async (format) => {
    const written = await exportModel('expansion-vessel', format);
    const facts = await fileFacts(written.text, format);
    const bytes = new TextEncoder().encode(written.text);

    const { store, report } = await parseModel(bytes, { label: `expansion-vessel.${format}.ifc` });
    expect(report.completeness).toBe('complete');
    expect(store.schemaVersion).toBe(format);
    expect(store.entityCount).toBe(facts.entities);

    const tanks = entityIdsOfType(store, 'IfcTank');
    const tankTypes = entityIdsOfType(store, 'IfcTankType');
    const ports = entityIdsOfType(store, 'IfcDistributionPort');
    expect(tanks.length).toBe(1);
    expect(tankTypes.length).toBe(1);
    expect(ports.length).toBe(facts.ports.length);

    // Property sets on occurrence + type match what `fileFacts` extracted from STEP text.
    const parsedPsetNames = new Set<string>();
    for (const id of [...tanks, ...tankTypes, ...ports]) {
      for (const pset of extractPropertiesOnDemand(store, id)) parsedPsetNames.add(pset.name);
    }
    expect(parsedPsetNames.has('IfcxParam_Values')).toBe(true);
    expect(parsedPsetNames.has('Pset_TankTypeCommon')).toBe(true);

    // ETIM + ETIM MC classifications round-trip through @ifc-lite/parser.
    const classifications = [...tanks, ...tankTypes].flatMap((id) => extractClassificationsOnDemand(store, id));
    expect(classifications).toEqual(expect.arrayContaining([
      expect.objectContaining({ system: 'ETIM', identification: 'EC010958' }),
      expect.objectContaining({ system: 'ETIM MC', identification: 'MC000037' }),
    ]));
  });

  it.each(['IFC4', 'IFC4X3'] as const)('parses pure swept-solid %s STEP for facade-bay (seat=false) back with @ifc-lite/parser', async (format) => {
    const written = await exportModel('facade-bay', format, { seat: false });
    const facts = await fileFacts(written.text, format);
    expect(facts.sweptSolids).toBeGreaterThan(0);
    expect(facts.triangulatedFaceSets).toBe(0);

    const { store, report } = await parseModel(new TextEncoder().encode(written.text), { label: `facade-bay.${format}.ifc` });
    expect(report.completeness).toBe('complete');
    expect(store.schemaVersion).toBe(format);
    expect(store.entityCount).toBe(facts.entities);
    expect(entityIdsOfType(store, 'IfcCurtainWall').length).toBe(1);
  });

  it('parses exported IFCX for expansion-vessel back with @ifc-lite/ifcx', async () => {
    const written = await exportModel('expansion-vessel', 'IFCX');
    const facts = await fileFacts(written.text, 'IFCX');
    const bytes = new TextEncoder().encode(written.text);
    const buffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);

    const parsed = await parseIfcx(buffer);
    expect(parsed.schemaVersion).toBe('IFC5');
    expect(parsed.entityCount).toBeGreaterThan(0);
    expect(parsed.meshes.length).toBe(facts.triangulatedFaceSets);
    expect(parsed.spatialHierarchy).toBeDefined();

    // `IfcxParam_Values` is extracted by @ifc-lite/ifcx's own property extractor.
    let foundParamValues = false;
    for (let i = 0; i < parsed.entities.count; i += 1) {
      const psets = parsed.properties.getForEntity(parsed.entities.expressId[i]);
      if (psets.some((pset) => pset.name === 'IfcxParam_Values')) {
        foundParamValues = true;
        break;
      }
    }
    expect(foundParamValues).toBe(true);
  });
});
