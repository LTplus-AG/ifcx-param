/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Drawing reader for the examples. Work from the authored tree, independently of the spec emitter.
import { everyTree, held, opsAt, placedIds, placements } from './booleans.mjs';
import { fits, IllTyped, typeOf } from './types.mjs';
import { sin, cos } from '../../../spec/tools/trig.mjs';
import { r6 } from './mesh.mjs';

const planar = (r) => ['FootPrint', 'Annotation'].includes(r.identifier);
const fields = { line: ['from', 'to'], arc: ['center', 'end', 'radius', 'start'], polyline: ['points'] };
const fail = (code, path) => { throw Object.assign(new Error(path + ': ' + code), { code, path }); };
const tolerance = 1e-12; // radians, spec/ops.md, Curves
const tau = Math.PI * 2;
const LENGTH = { m: 1 };
const ANGLE = { rad: 1 };
const POINT = [LENGTH, LENGTH];
const MAX_RECORDS = 100000;
const MAX_FRAMES = 64;
const MAX_INSTANCE_FRAMES = 250000;
const MAX_RECORD_TEXT = 33554432;
const LIMIT_VERTICES = 1000000;
const LIMIT_BYTES = 67108864;

const checkExpr = (expr, path, doc, ok) => {
  let t;
  try { t = typeOf(expr, doc); } catch (e) {
    if (e instanceof IllTyped) fail(e.code, path);
    throw e;
  }
  if (t !== null && !ok(t)) fail('load', path);
  return t;
};

export function checkCurves(doc) {
  for (const tree of everyTree(doc)) {
    const { entry, path } = tree;
    const plan = planar(entry);
    if (plan && !['PLAN_VIEW', 'SECTION_VIEW', 'ELEVATION_VIEW'].includes(entry.targetView)) fail('load', path + '/targetView');
    if (plan && entry.when !== undefined) checkExpr(entry.when, path + '/when', doc, (t) => fits(t, 'boolean'));
    function visit([op, at], indices) {
      if (!op) return;
      const scoped = indices.size ? { ...doc, indices } : doc;
      const leaf = Object.hasOwn(fields, op.op);
      if (plan && !leaf && !['group', 'repeat', 'switch', 'place', 'mirror'].includes(op.op)) fail('load', at + '/op');
      if (!plan && leaf) fail('load', at + '/op');
      if (plan) {
        if (op.when !== undefined) checkExpr(op.when, at + '/when', scoped, (t) => fits(t, 'boolean'));
        if (op.at !== undefined) {
          if (!op.at || typeof op.at !== 'object' || Array.isArray(op.at) || Object.keys(op.at).some((k) => k !== 'origin')) fail('load', at + '/at');
          if (op.at.origin !== undefined) checkExpr(op.at.origin, at + '/at/origin', scoped, (t) => fits(t, POINT));
        }
        if (op.op === 'mirror') {
          if (!op.plane || typeof op.plane !== 'object' || Array.isArray(op.plane) || op.plane.op !== undefined || op.plane.z !== undefined) fail('load', at + '/plane');
          for (const [axis, expr] of Object.entries(op.plane)) checkExpr(expr, at + '/plane/' + axis, scoped, (t) => fits(t, LENGTH));
        }
        if (op.material !== undefined || op.part !== undefined) fail('load', at);
        if (leaf) {
          if (!['cut', 'projection'].includes(op.class)) fail('load', at + '/class');
          if (typeof op.style !== 'string' || !/^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(op.style)) fail('load', at + '/style');
          for (const k of fields[op.op]) if (op[k] === undefined) fail('load', at + '/' + k);
          if (op.closed !== undefined && (op.op !== 'polyline' || typeof op.closed !== 'boolean')) fail('load', at + '/closed');
          if (op.op === 'line') {
            checkExpr(op.from, at + '/from', scoped, (t) => fits(t, POINT));
            checkExpr(op.to, at + '/to', scoped, (t) => fits(t, POINT));
          } else if (op.op === 'arc') {
            checkExpr(op.center, at + '/center', scoped, (t) => fits(t, POINT));
            checkExpr(op.radius, at + '/radius', scoped, (t) => fits(t, LENGTH));
            checkExpr(op.start, at + '/start', scoped, (t) => fits(t, ANGLE));
            checkExpr(op.end, at + '/end', scoped, (t) => fits(t, ANGLE));
          } else {
            const t = checkExpr(op.points, at + '/points', scoped, (x) => Array.isArray(x) && x.every((p) => fits(p, POINT)));
            const count = t ? t.length : (op.points.op === 'list' ? op.points.args.length : 0);
            if (count > 10000) fail('limitPoints', at + '/points');
          }
        }
      }
      const nextIndices = op.op === 'repeat' && typeof op.index === 'string' ? new Set([...indices, op.index]) : indices;
      for (const h of held(op, at)) h.ops.forEach((pair) => visit(pair, nextIndices));
    }
    opsAt(tree).forEach((pair) => visit(pair, new Set()));
  }
}

export const curveBudget = (limit = LIMIT_VERTICES, bytes = LIMIT_BYTES) => ({
  records: 0, frames: 0, text: 0, points: 0, bytes: 0, limit, maxBytes: bytes,
});

// The profile has already selected these entries. Each run starts a fresh line strip.
export function drawCurves(entries, { evWith, mirrorX = false, budget, allow, basePath = '#/representations' }, limit = LIMIT_VERTICES, bytes = LIMIT_BYTES) {
  budget ??= curveBudget(limit, bytes);
  const children = {};
  for (const [i, entry] of entries.entries()) {
    if (!planar(entry) || (allow && !allow.includes(entry.identifier)) || (entry.when !== undefined && !evWith({}, entry.when))) continue;
    const ops = opsAt({ entry, path: basePath + '/' + i });
    const refs = placements(ops); const only = placedIds(entry);
    function draw([o, path], locals, frames, placed = false, hidden = false) {
      if (!placed && only.has(o.id)) return;
      hidden ||= !placed && o.emit === false;
      const read = (x) => evWith(locals, x);
      if (o.when !== undefined && !read(o.when)) return;
      const point = (p) => {
        if (!Array.isArray(p) || p.length !== 2 || !p.every(Number.isFinite)) fail('type', path);
        return p;
      };
      if (o.at) {
        const origin = point(o.at.origin === undefined ? [0, 0] : read(o.at.origin));
        if (frames.length >= MAX_FRAMES) fail('limitFrames', path);
        frames = [origin, ...frames];
      }
      if (refs.has(o)) {
        if (o.plane) {
          const axis = Object.hasOwn(o.plane, 'x') ? 'x' : 'y';
          const at = read(o.plane[axis]);
          if (frames.length >= MAX_FRAMES) fail('limitFrames', path);
          frames = [{ axis, at }, ...frames];
        }
        for (const ref of refs.get(o)) for (const pair of ref.with) draw(pair, locals, frames, true, hidden);
        return;
      }
      const inner = (body, suffix, vars = locals) => [body].flat().forEach((op, j) =>
        draw([op, path + suffix + (Array.isArray(body) ? '/' + j : '')], vars, frames, false, hidden));
      if (o.op === 'group') return inner(o.ops, '/ops');
      if (o.op === 'switch') {
        const key = read(o.on);
        if (Object.hasOwn(o.cases, key)) inner(o.cases[key], '/cases/' + key);
        return;
      }
      if (o.op === 'repeat') {
        const n = read(o.count);
        if (!Number.isInteger(n) || n < 0 || n > o.max) fail('repeatCount', path);
        for (let k = 0; k < n; ++k) inner(o.body, '/body', { ...locals, [o.index]: k });
        return;
      }
      const take = (count) => {
        if (hidden) return false;
        if (++budget.records > MAX_RECORDS) fail('limitRecords', path);
        if ((budget.frames += frames.length) > MAX_INSTANCE_FRAMES) fail('limitFrames', path);
        budget.text += [path, o.style, o.class].reduce((n, s) => n + Buffer.byteLength(JSON.stringify(s)), 0);
        if (budget.text > MAX_RECORD_TEXT) fail('limitRecordText', path);
        if ((budget.points += count) > budget.limit) fail('limitOutput', path);
        return true;
      };
      const place = ([x, y]) => {
        for (const f of frames) {
          if (f.axis === 'x') x = 2 * f.at - x;
          else if (f.axis === 'y') y = 2 * f.at - y;
          else { x += f[0]; y += f[1]; }
        }
        if (![x, y].every((v) => Number.isFinite(v * 1e6))) fail('nonFinite', path);
        return [r6(x), r6(y), 0];
      };
      let run;
      if (o.op === 'arc') {
        const [cx, cy] = point(read(o.center)); const end = read(o.end); const radius = read(o.radius); const start = read(o.start);
        if (!(radius > 0)) fail('nonPositiveSize', path + '/radius');
        const sweep = end - start;
        if (!(sweep > 0 && sweep <= tau + tolerance)) fail('arcSweep', path + '/end');
        const n = 8 * Math.max(1, Math.ceil((sweep - tolerance) / (Math.PI / 2)));
        if (!take(n + 1)) return;
        run = Array.from({ length: n + 1 }, (_, j) => {
          const a = (j === n ? (Math.abs(sweep - tau) <= tolerance ? start : end) : start + sweep * j / n) % tau;
          const t = a < 0 ? a + tau : a;
          return [cx + radius * cos(t), cy + radius * sin(t)];
        });
        if (frames.filter((f) => f.axis).length % 2) run.reverse();
      } else {
        run = o.op === 'line' ? [read(o.from), read(o.to)] : read(o.points);
        if (run.length > 10000) fail('limitPoints', path + '/points');
        const minLen = o.closed ? 3 : 2;
        if (run.length < minLen) fail('curvePoints', path + (o.op === 'line' ? '/to' : '/points'));
        const seen = new Set();
        for (const p of run) {
          const k = place(point(p)).join(',');
          if (seen.has(k)) fail('curvePoints', path + (o.op === 'line' ? '/to' : '/points'));
          seen.add(k);
        }
        if (!take(run.length + Number(!!o.closed))) return;
        if (o.closed) run = [...run, run[0]];
      }
      const name = entry.identifier + '@' + entry.targetView + '.' + o.style + '.' + o.class;
      const curves = children[name] ??= { curveVertexCounts: [], points: [], type: 'linear', wrap: 'nonperiodic' };
      budget.bytes += (curves.points.length ? 1 : JSON.stringify(curves).length) + String(run.length).length;
      if (budget.bytes > budget.maxBytes) fail('limitOutput', path);
      curves.curveVertexCounts.push(run.length);
      for (const p of run) {
        const xyz = place(p);
        budget.bytes += JSON.stringify(xyz).length + Number(curves.points.length > 0);
        if (budget.bytes > budget.maxBytes) fail('limitOutput', path);
        curves.points.push(xyz);
      }
    }
    for (const op of ops) draw(op, {}, mirrorX ? [{ axis: 'x', at: 0 }] : []);
  }
  return children;
}
