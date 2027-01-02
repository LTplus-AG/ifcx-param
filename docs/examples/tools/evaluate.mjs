/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// A small evaluator over canonical ASTs for the scalar parts of the examples, flex cases and ports.
import { jcs, own } from './canon.mjs';
import { VALUE_TYPES, norm, rangeStepError, si, unitOf } from './units.mjs';
import { combineDims, ifcAttributes, ifcValueError, scaleDim, typeOf } from './types.mjs';
import { CMP, PORT_VALUES, checkAst, isName, isPlainObject, isWritten, propExpr } from './lower.mjs';
import { portValueError } from './ports.mjs';
import { datumOffset } from './datums.mjs';
import { normalAxis, orthogonal } from './frames.mjs';

// Unset rule: a missing value key leaves an input unset. Reading it gives its declared
// default; without a default every read is an error except inside isSet().
// packages maps a table name to the resolved data package of a lookup table pinned by
// {package, digest}; inline tables are read from the definition. context maps a declared context
// name to its bound fields in SI ({host: {thickness: 0.3}}); an unbound name is absent or null.
// An error the sketch's error model names. run() turns it into a failed check; anything else (a
// load error, a builtin or mode this evaluator lacks, a bug in it) propagates, or goes to run's
// optional handler with the check id. `code` is the error's code in spec/error-codes.md; `path`, when
// set, is the JSON Pointer of the derived value whose own expression raised it.
export class EvaluationError extends Error {
  constructor(message, code) { super(message); this.code = code; }
}
const fail = (message, code) => { throw new EvaluationError(message, code); };
const finite = (v) => { if (typeof v === 'number') { if (!Number.isFinite(v)) fail('non-finite result', 'nonFinite'); return norm(v); } return v; };
// Round half to even; a double of magnitude 2^52 or more is already an integer.
const roundHalfEven = (x) => { const f = Math.floor(x); const d = x - f; return d > 0.5 || (d === 0.5 && f % 2 !== 0) ? f + 1 : f; };
const DECLARED_DIM = { ...Object.fromEntries(Object.entries(VALUE_TYPES).filter(([, t]) => t.dim).map(([k, t]) => [k, t.dim])), integer: {} };
// The exact value of a finite double as numerator and power-of-two denominator.
function exactRational(x) {
  const v = new DataView(new ArrayBuffer(8)); v.setFloat64(0, Math.abs(x));
  const bits = v.getBigUint64(0); const e = Number((bits >> 52n) & 0x7ffn); let m = bits & ((1n << 52n) - 1n);
  if (e) m |= 1n << 52n;
  const shift = (e || 1) - 1075;
  return shift >= 0 ? [m << BigInt(shift), 1n] : [m, 1n << BigInt(-shift)];
}
// format(x, pattern): the exact decimal expansion rounded half to even at the last pattern digit.
function formatNumber(x, pattern) {
  const [ip, fp = ''] = pattern.split('.');
  const [n, d] = exactRational(x); const scaled = n * 10n ** BigInt(fp.length);
  let q = scaled / d; const r = scaled - q * d;
  if (2n * r > d || (2n * r === d && (q & 1n))) q += 1n;
  const digits = q.toString().padStart(ip.length + fp.length, '0');
  const text = fp.length ? `${digits.slice(0, -fp.length)}.${digits.slice(-fp.length)}` : digits;
  return (x < 0 && q !== 0n ? '-' : '') + text;
}
// Floor division of two safe integers, exact.
const floorDiv = (a, b) => { const q = BigInt(a) / BigInt(b); return Number(BigInt(a) % BigInt(b) !== 0n && (a < 0) !== (b < 0) ? q - 1n : q); };
// A value read from a node or a context, with every -0 in it read as +0 (open item types-numerics.md T3).
const normDeep = (v) => (Array.isArray(v) ? v.map(normDeep)
  : isPlainObject(v) ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, normDeep(x)])) : norm(v));
// The values of a switch: what follows each key, then the default if there is one.
const switchValues = (args) => args.filter((_, i) => i && (i % 2 === 0 || i === args.length - 1));
const STRING_CAP = 4096;
// A value whose string, if it is one, is within the cap, counted in code points: a result of concat or
// format, and what an expression reads from an input or a lookup (spec/limits.md, limitString).
const capped = (v) => { if (typeof v === 'string' && [...v].length > STRING_CAP) fail('string over its cap', 'limitString'); return v; };
export function evaluator(doc, given, packages = {}, context = {}) {
  // Each table resolved once: inline, or its pinned package, which typing reads before any lookup.
  const tables = Object.create(null);
  for (const [name, t] of Object.entries(doc.tables || {})) {
    if (!t?.package) { tables[name] = t; continue; }
    tables[name] = own(packages, name);
    if (!tables[name]) throw new Error(`lookup package for table ${name} is not resolved`);
  }
  // A context field holding -0 reads as +0, normalised once here (open item types-numerics.md T3). Of a
  // binding only the fields that are declared and of their type are left.
  context = boundContext(doc, normDeep(context));
  const values = {};
  for (const [id, inp] of Object.entries(doc.inputs)) {
    if (inp.type === 'material') continue;
    const v = own(given, id);
    // A stored -0 reads as +0 (open item types-numerics.md T3).
    values[id] = normDeep(v !== undefined && v !== null ? v : (inp.default !== undefined ? si(inp.default) : null));
  }
  const derived = {}; const datums = {};
  const has = Object.hasOwn;
  // Names bound by an enclosing op, such as a repeat index.
  let locals = new Map();
  // A derived value or datum is evaluated once, at definition scope: a repeat index read there is
  // an unbound name, never a value that would then be cached for every iteration.
  const outside = (fn) => {
    const saved = locals; locals = new Map();
    try { return fn(); } finally { locals = saved; }
  };
  const get = (name) => {
    if (locals.has(name)) return locals.get(name);
    if (has(values, name)) { if (values[name] === null) fail('unset input ' + name, 'unsetInput'); return capped(values[name]); }
    if (has(derived, name)) return derived[name];
    if (has(doc.derived || {}, name)) {
      try { derived[name] = outside(() => ev(doc.derived[name].expr)); } catch (e) {
        if (e instanceof EvaluationError) e.path ??= `/derived/${name.replaceAll('~', '~0').replaceAll('/', '~1')}/expr`;
        throw e;
      }
      return derived[name];
    }
    if (has(doc.datums || {}, name)) { if (!has(datums, name)) datums[name] = outside(() => datum(doc.datums[name], name)); return datums[name]; }
    // The reserved handedness context reads as a bare name, normal unless a mirroring use set it.
    if (name === 'handedness') return own(context, 'handedness') ?? 'normal';
    throw new Error('unbound name ' + name);
  };
  // In an expression a datum is its signed offset (spec/datums.md). A frame datum and a plane in one are 1.3.
  const datum = (d, name) => {
    if (d.frame !== undefined || d.in !== undefined) throw new Error('evaluator does not implement datum ' + name);
    const { path, offset } = datumOffset(name, d, get, ev, finite);
    try { return finite(offset()); } catch (e) {
      if (e instanceof EvaluationError) e.path ??= path;
      throw e;
    }
  };
  // A field path reads a bound context: host.thickness. A context bound to null is unbound.
  const field = ([name, f, ...rest]) => {
    if (!has(doc.context || {}, name) || !has(doc.context[name].provides || {}, f) || rest.length) throw new Error(`${[name, f, ...rest].join('.')} is not a declared field`);
    if (own(context, name) == null) fail('unbound context ' + name, 'contextUnbound');
    if (!has(context[name], f)) fail(`no field ${f} in ${name}`, 'contextField');
    return capped(context[name][f]);
  };
  // The declared type of an input, a derived value or a context field that a ref names.
  const declared = (n) => (n.args.length === 1 ? (own(doc.inputs, n.args[0]) || own(doc.derived, n.args[0])) : own(own(doc.context, n.args[0])?.provides, n.args[1]))?.type;
  // The static dimension where this tool can tell from literals and declared types; null otherwise.
  const dim = (n) => {
    const a = n.args;
    const combine = (sign) => { const x = dim(a[0]); const y = dim(a[1]); return x && y && combineDims(x, y, sign); };
    if (n.op === 'lit') return a.length === 2 ? a[1] : typeof a[0] === 'number' ? {} : null;
    if (n.op === 'ref') {
      if (a.length === 1 && has(doc.datums || {}, a[0])) return { m: 1 };
      return own(DECLARED_DIM, declared(n)) || null;
    }
    if (n.op === '*') return combine(1);
    if (n.op === '/') return combine(-1);
    if (n.op === 'div' || n.op === 'mod') return {};
    if (n.op === 'if') return dim(a[1]);
    if (n.op === 'switch') return dim(a[2]);
    if (n.op === 'len') return {};
    if (n.op === 'at' || n.op === 'sum') return dim(elements(a[0])[0]);
    if (n.op === 'atan2') return { rad: 1 };
    if (['sin', 'cos', 'tan'].includes(n.op)) return {};
    if (n.op === 'lookup') return own(DECLARED_DIM, own(own(own(tables, a[0].args[0]), 'columns'), a[2].args[0])?.type) || null;
    if (n.op === 'sqrt' || n.op === 'pow') {
      const x = dim(a[0]);
      return x && scaleDim(x, (e) => (n.op === 'sqrt' ? e / 2 : e * a[1].args[0]));
    }
    if (n.op === 'roundTo') return dim(a[0]);
    return ['+', '-', 'neg', 'min', 'max', 'abs', 'floor', 'ceil', 'round'].includes(n.op) ? dim(a[0]) : null;
  };
  // The elements of a list expression, and the values a switch can take: what its type unifies.
  const elements = (n) => {
    const a = n.args;
    if (n.op === 'list') return a;
    if (n.op === 'if') return [...elements(a[1]), ...elements(a[2])];
    if (n.op === 'switch') return switchValues(a).flatMap(elements);
    return n.op === 'at' || n.op === 'flatten' ? elements(a[0]).flatMap(elements) : [];
  };
  // Statically an integer (Typing): an integer literal, an integer-typed input or derived value,
  // a lookup of an integer column, div, mod; + - * unary minus, min, max, abs and roundTo of
  // integers; an if or switch whose values are all integers; at and sum of a list of them; floor, ceil and round of a dimensionless
  // value. Their results are range-checked.
  const isInt = (n) => {
    const a = n.args;
    if (n.op === 'lit') return a.length === 1 && typeof a[0] === 'number';
    if (n.op === 'ref') return declared(n) === 'integer';
    // A lookup of an integer column, inline or in the table's package.
    if (n.op === 'lookup') return own(own(own(tables, a[0].args[0]), 'columns'), a[2].args[0])?.type === 'integer';
    if (n.op === 'div' || n.op === 'mod') return true;
    if (n.op === 'if') return isInt(a[1]) && isInt(a[2]);
    if (n.op === 'switch') return switchValues(a).every(isInt);
    if (n.op === 'len') return true;
    if (n.op === 'at' || n.op === 'sum') return elements(a[0]).every(isInt);
    if (['floor', 'ceil', 'round'].includes(n.op)) { const d = dim(a[0]); return !!d && !Object.keys(d).length; }
    return ['+', '-', '*', 'neg', 'min', 'max', 'abs', 'roundTo'].includes(n.op) && a.every(isInt);
  };
  const int = (n, v) => { if (isInt(n) && !Number.isSafeInteger(v)) fail('integer overflow', 'integerOverflow'); return finite(v); };
  // Ordering takes numbers only: enum members, strings and booleans are unordered.
  const order = (f, x, y) => { if (typeof x !== 'number' || typeof y !== 'number') throw new Error('ordering takes numbers'); return f(x, y); };
  const list = (n, v) => { if (!Array.isArray(v)) throw new Error(`${n.op} takes a list`); return v; };
  const ev = (n) => {
    checkAst(n);
    const a = n.args;
    switch (n.op) {
      case 'lit': return typeof a[0] === 'object' && a[0] !== null && 'enum' in a[0] ? a[0].member : a[0];
      case 'ref': return a.length === 1 ? get(a[0]) : field(a);
      case '+': return int(n, ev(a[0]) + ev(a[1]));
      case '-': return int(n, ev(a[0]) - ev(a[1]));
      case '*': return int(n, ev(a[0]) * ev(a[1]));
      case '/': { const x = ev(a[0]); const d = ev(a[1]); if (d === 0) fail('division by zero', 'divisionByZero'); return finite(x / d); }
      case 'neg': return int(n, -ev(a[0]));
      case '<': case '<=': case '>': case '>=': return order(CMP[n.op], ev(a[0]), ev(a[1]));
      case '==': return ev(a[0]) === ev(a[1]);
      case '!=': return ev(a[0]) !== ev(a[1]);
      case '&&': return ev(a[0]) && ev(a[1]);
      case '||': return ev(a[0]) || ev(a[1]);
      case '!': return !ev(a[0]);
      case 'if': return int(n, ev(a[0]) ? ev(a[1]) : ev(a[2]));
      case 'switch': {
        const on = ev(a[0]);
        for (let i = 1; i + 1 < a.length; i += 2) if (on === ev(a[i])) return int(n, ev(a[i + 1]));
        if (a.length % 2) fail('a switch with no key equal to its value and no default', 'switchMiss');
        return int(n, ev(a.at(-1)));
      }
      case 'len': return list(n, ev(a[0])).length;
      case 'at': {
        const [items, i] = a.map(ev);
        if (!(i >= 0 && i < list(n, items).length)) fail(`index ${i} in a list of ${items.length}`, 'listIndex');
        return items[i];
      }
      case 'sum': return list(n, ev(a[0])).reduce((x, y) => int(n, x + y));
      case 'flatten': return list(n, ev(a[0])).flatMap((x) => list(n, x));
      case 'max': case 'min': {
        if (a.length < 2) throw new Error(`${n.op} takes at least two arguments`);
        return int(n, Math[n.op](...a.map(ev)));
      }
      case 'abs': return int(n, Math.abs(ev(a[0])));
      case 'floor': return int(n, Math.floor(ev(a[0])));
      case 'ceil': return int(n, Math.ceil(ev(a[0])));
      case 'round': return int(n, roundHalfEven(ev(a[0])));
      case 'sin': return finite(Math.sin(ev(a[0])));
      case 'cos': return finite(Math.cos(ev(a[0])));
      case 'tan': return finite(Math.tan(ev(a[0])));
      case 'isSet': {
        const name = a[0].op === 'ref' ? a[0].args[0] : null;
        // A material has no value an expression reads, so `values` leaves it out; only its presence counts.
        const inp = own(doc.inputs, name);
        if (inp?.type === 'material') return (own(given, name) ?? inp.default ?? null) !== null;
        if (!name || !has(values, name)) throw new Error('isSet takes an input name');
        return values[name] !== null;
      }
      case 'isBound': {
        const name = isName(a[0]) ? a[0].args[0] : null;
        if (!name || !has(doc.context || {}, name)) throw new Error('isBound takes a context name');
        return own(context, name) != null;
      }
      case 'list': return a.map(ev);
      case 'lookup': return lookup(a);
      case 'div': case 'mod': {
        const x = ev(a[0]); const y = ev(a[1]);
        if (!Number.isSafeInteger(x) || !Number.isSafeInteger(y)) throw new Error(`${n.op} takes two integers`);
        if (y === 0) fail(`${n.op} by zero`, 'divisionByZero');
        if (n.op === 'div') return int(n, floorDiv(x, y));
        // `%` is exact on doubles (`x - y * q` rounds once |y * q| passes 2^53); floor it to the divisor's sign, zero as +0.
        const r = x % y; return int(n, r === 0 ? 0 : (r < 0) !== (y < 0) ? r + y : r);
      }
      // The quotient rounds to an integral double and is not range-checked; the result is when both
      // arguments are integers (open item builtins.md B1).
      case 'roundTo': {
        // An illegal integer operand is a tool error.
        const [x, st] = a.map(ev); const intOp = isInt(n);
        if (intOp && !(Number.isSafeInteger(x) && Number.isSafeInteger(st))) throw new Error('roundTo takes two integers');
        if (!(st > 0)) fail('roundTo step must be positive', 'roundToStep');
        if (!intOp) return finite(roundHalfEven(x / st) * st);
        // Two integers: the exact quotient rounded half to even, times the step.
        const [bx, bs] = [BigInt(x), BigInt(st)]; let q = bx / bs; let r = bx - q * bs;
        if (r < 0n) { q -= 1n; r += bs; }
        if (2n * r > bs || (2n * r === bs && q % 2n !== 0n)) q += 1n;
        return int(n, Number(q * bs));
      }
      case 'approx': {
        // Arguments left to right, then abs(a - b) <= tol at the unified type: an integer
        // subtraction, range-checked, only when all three are integers.
        const [x, y, tol] = a.map(ev); const d = x - y;
        if (a.every(isInt) && !Number.isSafeInteger(d)) fail('integer overflow', 'integerOverflow');
        return Math.abs(finite(d)) <= tol;
      }
      case 'sqrt': { const x = ev(a[0]); if (x < 0) fail('sqrt of a negative', 'sqrtNegative'); return finite(Math.sqrt(x)); }
      case 'pow': { const x = ev(a[0]); let r = 1; for (let i = 0; i < a[1].args[0]; i++) r *= x; return finite(r); }
      case 'atan2': return finite(Math.atan2(ev(a[0]), ev(a[1])));
      case 'concat': {
        const parts = a.map(ev);
        if (!parts.every((x) => typeof x === 'string')) throw new Error('concat takes strings');
        return capped(parts.join('').normalize('NFC'));
      }
      case 'format': {
        const x = ev(a[0]); if (typeof x !== 'number') throw new Error('format takes a number');
        return capped(formatNumber(x, a[1].args[0]));
      }
      default: throw new Error('evaluator does not implement ' + n.op);
    }
  };
  const lookup = ([tableRef, keysNode, colNode, modeNode]) => {
    const name = tableRef.args[0];
    // A lookup on a catalog table is a load error.
    const t = own(tables, name);
    if (!t || t.catalog) throw new Error(`${name} is not a lookup table`);
    if (!Array.isArray(t.keys) || !t.keys.length) throw new Error(`table ${name} has no keys`);
    // Of a pinned package the load rules do not see the keys, so their number is checked here.
    if (keysNode.args.length !== t.keys.length) throw new Error('lookup takes one key value per key column');
    const col = colNode.args[0]; const mode = modeNode.args[0];
    for (const c of [col, ...t.keys]) if (own(t.columns, c)?.role !== 'lookup') throw new Error(`lookup reads column ${c} whose role is not lookup`);
    const keys = ev(keysNode);
    // Every position an expression's value reaches uses it, so an unset result is an error here.
    const cell = (row) => capped(norm(si(own(row, col)) ?? fail(`null cell in column ${col}`, 'unsetCell')));
    // A row with a null key cell is skipped by every mode.
    const rows = Object.values(t.rows).filter((row) => t.keys.every((k) => own(row, k) != null));
    if (mode === 'exact') {
      for (const row of rows) if (t.keys.every((k, i) => si(own(row, k)) === keys[i])) return cell(row);
      fail('exact lookup miss', 'lookupMiss');
    }
    // nearest and range take one numeric key column.
    if (t.keys.length !== 1) throw new Error(`${mode} lookup takes one key column`);
    const k = keys[0]; const keyOf = (row) => si(own(row, t.keys[0]));
    let best;
    for (const row of rows) {
      const v = keyOf(row);
      if (mode === 'nearest') {
        if (!best || Math.abs(v - k) < Math.abs(keyOf(best) - k) || (Math.abs(v - k) === Math.abs(keyOf(best) - k) && v < keyOf(best))) best = row;
      } else if (v <= k && (!best || v > keyOf(best))) best = row;
    }
    if (!best) fail(mode === 'range' ? 'range lookup below the first key' : 'nearest lookup with no set key', 'lookupMiss');
    return cell(best);
  };
  const checks = {}; const errors = {};
  // Derived values are evaluated on demand: one that nothing reads cannot fail the run. An error in
  // a check's expression fails that check with severity error; the other checks are still evaluated.
  // A required context that is unbound fails the run before the checks (spec/evaluation.md, Canonical order).
  const run = (onToolError) => {
    let geometry = true;
    const unbound = unboundContext(doc, context);
    if (unbound !== undefined) {
      for (const id of Object.keys(doc.derived || {})) try { get(id); } catch (e) { if (!(e instanceof EvaluationError)) throw e; }
      return { values, derived, checks, errors, geometry: false, read: get, error: { code: 'contextUnbound', path: `/context/${unbound}` } };
    }
    for (const [id, c] of Object.entries(doc.checks || {})) {
      let severity = c.severity;
      try { checks[id] = ev(c.expr) ? 'pass' : 'fail'; } catch (e) {
        if (!(e instanceof EvaluationError)) { if (!onToolError) throw e; onToolError(id, e); continue; }
        checks[id] = 'fail'; errors[id] = e.message; severity = 'error';
      }
      if (checks[id] === 'fail' && severity === 'error') geometry = false;
    }
    return { values, derived, checks, errors, geometry, read: get };
  };
  // Evaluate with names bound locally, such as a repeat index.
  const evWith = (bindings, n) => {
    const saved = new Map(locals);
    for (const [k, v] of Object.entries(bindings)) locals.set(k, v);
    try { return ev(n); } finally { locals.clear(); for (const [k, v] of saved) locals.set(k, v); }
  };
  // Bind once for the key and the whole body, including placed ops.
  const withIndex = (name, index, body) => {
    const had = locals.has(name); const previous = locals.get(name);
    locals.set(name, index);
    try { return body(); } finally {
      if (had) locals.set(name, previous);
      else locals.delete(name);
    }
  };
  return { ev, evWith, withIndex, run };
}
// What a run reads of `context`: each binding with the fields that are declared and hold a value of their type
// (spec/context.md, Binding).
export const boundContext = (doc, context) => Object.fromEntries(Object.entries(context).map(([name, v]) => {
  const provides = own(doc.context, name)?.provides ?? {};
  return [name, isPlainObject(v) ? Object.fromEntries(Object.entries(v).filter(([f, x]) => own(provides, f) && storedFits(doc, provides[f].type, x))) : v];
}));
const storedFits = (doc, t, v) => (isPlainObject(t) ? own(doc.enums, t.enum)?.some((m) => m.id === v)
  : own(VALUE_TYPES, t)?.dim ? Number.isFinite(v) : t === 'integer' ? Number.isSafeInteger(v) : typeof v === t);
// The first required context, by name, that `context` leaves unbound.
export const unboundContext = (doc, context) => Object.entries(doc.context ?? {}).sort(([a], [b]) => (a < b ? -1 : 1))
  .find(([name, c]) => c.required === true && own(context, name) == null)?.[0];
// The members of a flex case's `context` that bind nothing, each as its path.
export const contextErrors = (doc, ctx = {}) => Object.entries(ctx).flatMap(([name, b]) => {
  if (name === 'handedness') return ['normal', 'mirrored'].includes(b) ? [] : [name];
  const provides = own(doc.context, name)?.provides ?? {};
  if (!own(doc.context, name) || (b !== null && !isPlainObject(b))) return [name];
  return Object.entries(b ?? {}).filter(([f, v]) => !own(provides, f) || literalError(doc, provides[f].type, v)).map(([f]) => `${name}/${f}`);
});
// A flex case's context in SI: each binding's fields through si().
export const flexContext = (ctx = {}) => Object.fromEntries(Object.entries(ctx).map(([k, b]) => [k,
  b && typeof b === 'object' && !Array.isArray(b) ? Object.fromEntries(Object.entries(b).map(([f, v]) => [f, si(v)])) : b]));
// Range and step of the given values (step 4 of Evaluation and errors): the error code, or null.
// A step is measured from the range's lower bound, or from 0 without a range (rangeStepError in units.mjs).
export function checkValues(doc, given) {
  for (const [id, inp] of Object.entries(doc.inputs || {})) {
    const v = own(given, id);
    if (typeof v !== 'number') continue;
    const why = rangeStepError(inp, v);
    if (why) return why;
  }
  return null;
}
// Why a flex case's value `lit` is no typed literal of input type `t` (spec-sketch.md, Flex cases):
// `valueType`, `enumMember` or null. A material is `{uri}` or the bare URI. A slot value's own
// `values` are its candidate's to judge (`slotValueErrors`). The later types have no literal yet
// (Annex C item 37).
export function literalError(doc, t, lit) {
  const has = (...keys) => isPlainObject(lit) && Object.keys(lit).sort().join() === keys.join();
  const enumerated = () => (doc.enums[t.enum].some((m) => m.id === lit.member) ? null : 'enumMember');
  if (isPlainObject(t) && 'enum' in t) return has('enum', 'member') && lit.enum === t.enum && typeof lit.member === 'string' ? enumerated() : 'valueType';
  const dim = own(VALUE_TYPES, t)?.dim;
  const fits = dim ? has('q', 'u') && own(VALUE_TYPES, t).units.includes(lit.u) && converts(lit)
    : t === 'integer' ? Number.isSafeInteger(lit)
      : t === 'boolean' || t === 'string' ? typeof lit === t
        : t === 'material' ? typeof (has('uri') ? lit.uri : lit) === 'string'
          : isPlainObject(t) && 'slot' in t ? isPlainObject(lit) && 'definition' in lit && 'digest' in lit : true;
  return fits ? null : 'valueType';
}
// Whether the quantity literal `lit` converts to a finite double.
const converts = (lit) => { try { si(lit); return true; } catch { return false; } };
// The members of a slot value's `values`, as a slot `default` or a flex case writes them, that are no
// scalar literal of the input of `candidate` they name (value-resolution.md, Slots and nested
// values): a list of {code, pointer}.
export const slotValueErrors = (candidate, values) => Object.entries(values || {}).flatMap(([k, v]) => {
  const t = own(candidate.inputs, k)?.type;
  const code = t === undefined ? 'undeclaredKey' : t === 'material' || t.slot ? 'valueType' : literalError(candidate, t, v);
  return code ? [{ code, pointer: `/values/${k}` }] : [];
});
// Why the binding `node`, in the scope of `doc`, passes no member of the enum `name` of `nested`
// (value-resolution.md, Slots and nested values; Annex C item 150): `type` when it has no enum of `doc`
// as its type, `member` when that enum has an id that the nested one lacks, or null. Labels and codes
// do not count.
export function enumBindingError(doc, node, nested, name) {
  let type;
  try { type = typeOf(node, doc); } catch { return 'type'; }
  if (type === null) throw new Error("not judged, the tools cannot work out the binding's type");
  if (type.enum === undefined) return 'type';
  const ids = new Set((own(nested.enums, name) ?? []).map((m) => m.id));
  return doc.enums[type.enum].every((m) => ids.has(m.id)) ? null : 'member';
}
// The bindings of the `use` ops of `doc` that name the slot input `id`, whatever branch holds them, as
// [nested input id, node].
export function slotBindings(doc, id) {
  const out = [];
  const visit = (x) => {
    if (x === null || typeof x !== 'object') return;
    if (x.op === 'use' && x.slot === id) out.push(...Object.entries(x.values ?? {}));
    Object.values(x).forEach(visit);
  };
  visit(doc.representations);
  return out;
}
// `slotClass` or `slotRequires` where `candidate` does not fit the slot input `id` of `doc`, or null.
export function slotCandidateError(doc, id, candidate) {
  const { class: cls, requires: { inputs = {}, ports = [] } = {} } = doc.inputs[id].type.slot;
  if (candidate.class !== cls) return 'slotClass';
  return Object.entries(inputs).some(([k, t]) => jcs(own(candidate.inputs, k)?.type ?? null) !== jcs(t))
    || ports.some((k) => own(candidate.interface?.ports, k) === undefined)
    || slotBindings(doc, id).some(([k, node]) => own(inputs, k)?.enum && enumBindingError(doc, node, candidate, inputs[k].enum) === 'member') ? 'slotRequires' : null;
}
// The carrier checks of the default `value` of the slot input `id` of `doc` against its `candidate`
// (value-resolution.md, Slots and nested values): at most one of `slotClass` and `slotRequires`, then
// at most one code for each member of `values`, in name order, `slotBound` alone where it applies. A
// list of {code, pointer?}.
export function slotDefaultErrors(doc, id, candidate, value) {
  const code = slotCandidateError(doc, id, candidate);
  const whole = code ? [{ code }] : [];
  const bound = new Set(slotBindings(doc, id).map(([k]) => k));
  const members = Object.entries(value.values ?? {}).sort(([a], [b]) => (a < b ? -1 : 1));
  return [...whole, ...members.flatMap(([k, v]) => (bound.has(k) ? [{ code: 'slotBound', pointer: `/values/${k}` }] : slotValueErrors(candidate, { [k]: v })))];
}
const token = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');
// The forms of a pin and a digest (common-1.schema.json).
const PIN = /^[a-z0-9-]+(?:\.[a-z0-9-]+)*(?:\/[a-z0-9][a-z0-9-]*)+@(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*))*)?(?:\+[0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*)?$/;
const DIGEST = /^sha256-[0-9a-f]{64}$/;
// Whether `v` has the stored form of a slot value.
export const isStoredSlot = (v) => isPlainObject(v) && typeof v.definition === 'string' && PIN.test(v.definition)
  && typeof v.digest === 'string' && DIGEST.test(v.digest)
  && Object.keys(v).every((k) => ['definition', 'digest', 'values'].includes(k))
  && (v.values === undefined || isPlainObject(v.values));
// Why a stored slot value's member `v` is no stored value of input type `t` on `candidate`
// (value-resolution.md, Slots and nested values): `valueType`, `enumMember`, `notNfc` or null.
const storedValueError = (candidate, t, v) => {
  if (isPlainObject(t) && 'enum' in t) {
    if (typeof v !== 'string') return 'valueType';
    return candidate.enums[t.enum].some((m) => m.id === v) ? null : 'enumMember';
  }
  if (own(VALUE_TYPES, t)?.dim) return typeof v === 'number' && Number.isFinite(v) ? null : 'valueType';
  if (t === 'integer') return Number.isSafeInteger(v) ? null : 'valueType';
  if (t === 'boolean') return typeof v === 'boolean' ? null : 'valueType';
  if (t === 'string') return typeof v !== 'string' ? 'valueType' : v.normalize('NFC') === v ? null : 'notNfc';
  if (t === 'material') return isPlainObject(v) && Object.keys(v).length === 1 && typeof v.ref === 'string' ? null : 'valueType';
  if (isPlainObject(t) && 'slot' in t) return isStoredSlot(v) ? null : 'valueType';
  return 'valueType';
};
// The carrier checks of a stored slot key `value` on a node against its embedded `candidate`
// (value-resolution.md, Slots and nested values): at most one of `slotClass` and `slotRequires`,
// then at most one code per member of `values` in name order (`slotBound` before value checks). A
// nested slot value is checked the same way against its own candidate, which `documents` gives by digest.
export function storedSlotErrors(doc, id, candidate, value, documents) {
  const code = slotCandidateError(doc, id, candidate);
  const whole = code ? [{ code }] : [];
  const bound = new Set(slotBindings(doc, id).map(([k]) => k));
  const members = Object.entries(value.values ?? {}).sort(([a], [b]) => (a < b ? -1 : 1));
  return [...whole, ...members.flatMap(([k, v]) => {
    const pointer = `/values/${token(k)}`;
    if (bound.has(k)) return [{ code: 'slotBound', pointer }];
    const t = own(candidate.inputs, k)?.type;
    const err = t === undefined ? 'undeclaredKey' : storedValueError(candidate, t, v);
    if (err) return [{ code: err, pointer }];
    if (!t.slot) return [];
    const inner = documents(v.digest);
    if (inner?.kind !== 'definition' || `${inner.id}@${inner.version}` !== v.definition) return [{ code: 'is not embedded', pointer }];
    return storedSlotErrors(candidate, k, inner, v, documents).map((e) => ({ ...e, pointer: pointer + (e.pointer ?? '') }));
  })];
}
// The type a literal has by its form, as `typeOf` writes it: a JSON number is an integer, never a
// quantity, and a quantity may have a compound unit. Undefined for what is no literal.
const literalType = (lit) => {
  if (typeof lit === 'number') return 'integer';
  if (!isPlainObject(lit)) return typeof lit;
  const keys = Object.keys(lit).sort().join();
  return keys === 'q,u' ? unitOf(lit.u)?.[2] : keys === 'enum,member' ? { enum: lit.enum } : undefined;
};
// What is wrong with `lit` as the expected literal of a value of type `t` (spec-sketch.md, Flex
// cases), or null. A type that is pending (types.mjs) throws, a tool error, so the case never passes.
const expectedError = (lit, t) => {
  if (t === null) throw new Error("not judged, the tools cannot work out the value's type");
  return jcs(literalType(lit) ?? null) === jcs(t) ? null
    : `${jcs(lit)} is not a literal of the value's type${typeof lit === 'number' ? '; a quantity has a unit, as {"q": "0.35", "u": "1"} for a dimensionless one' : ''}`;
};
// Flex cases compared bit-exact: an expected quantity is a decimal that round-trips the evaluated double.
// "geometry": "none" holds exactly when evaluation ends in an error: a rejected value, a failed `error`
// check, or an error reaching a port, a property or an `ifc.occurrence` attribute. `error` names the
// error the case must raise: `range` or `step` for a rejected value, `evaluation` for an error
// reaching one of those outputs.
export function runFlex(doc, packages = {}) {
  return (doc.flex || []).map((c, i) => {
    // A tool error is anything thrown that is not an EvaluationError. A case with one reports only
    // its tool errors, each with where it happened, and nothing else of the case is compared.
    const tool = []; const problems = []; let r = { derived: {}, checks: {} };
    // [value] on success; on an EvaluationError, onEvaluationError runs if given.
    const attempt = (where, fn, onEvaluationError) => {
      try { return [fn()]; } catch (err) {
        if (err instanceof EvaluationError && onEvaluationError) onEvaluationError(err); else tool.push(`${where}: ${err.message}`);
      }
    };
    attempt('case', () => {
      // `values` keys are input ids; a key that names no input fails the case.
      for (const k of Object.keys(c.values)) if (!Object.hasOwn(doc.inputs || {}, k)) problems.push(`value ${k}: not an input`);
      // A value that is no typed literal of its input fails the case, which is then not evaluated.
      const refused = Object.entries(c.values).flatMap(([k, v]) => {
        const code = Object.hasOwn(doc.inputs || {}, k) && literalError(doc, doc.inputs[k].type, v);
        return code ? [`value ${k}: ${code}`] : [];
      });
      refused.push(...contextErrors(doc, c.context).map((at) => `context ${at}: binds nothing`));
      if (refused.length) { problems.push(...refused); return; }
      const given = Object.fromEntries(Object.entries(c.values).map(([k, v]) => [k, si(v)]));
      let raised = checkValues(doc, given); let geometry = !raised; let ports = {}; let properties = {}; let evaluated = false;
      // An expected `derived`, `checks` or `properties` that is not a map is reported once and its keys are not read.
      const map = (k) => { const m = c.expect[k]; if (m === undefined || isPlainObject(m)) return m || {}; problems.push(`${k}: expected a map`); return {}; };
      const wantDerived = map('derived'); const wantChecks = map('checks');
      if (!raised && c.expect.error !== 'range' && c.expect.error !== 'step') {
        const e = evaluator(doc, given, packages, flexContext(c.context)); evaluated = true;
        r = e.run((id, err) => tool.push(`check ${id}: ${err.message}`));
        for (const [id, want] of Object.entries(wantDerived)) {
          if (!Object.hasOwn(doc.derived || {}, id)) continue;
          const w = attempt(`derived ${id}`, () => si(want));
          const got = attempt(`derived ${id}`, () => r.read(id), (err) => problems.push(`${id}: ${err.message}`));
          if (!w || !got) continue;
          const wrong = Object.is(w[0], got[0]) ? attempt(`derived ${id}`, () => expectedError(want, typeOf({ op: 'ref', args: [id] }, doc)))?.[0] : `expected ${w[0]}, computed ${got[0]}`;
          if (wrong) problems.push(`${id}: ${wrong}`);
        }
        // A check whose expression raised an evaluation error compares as failed, with severity error.
        for (const [id, want] of Object.entries(wantChecks)) if (own(r.checks, id) !== want) {
          problems.push(`check ${id}: expected ${want}, computed ${own(r.checks, id)}${Object.hasOwn(r.errors, id) ? ` (${r.errors[id]})` : ''}`);
        }
        // After a failed `error` check evaluation has ended. Otherwise each port, property and
        // occurrence attribute is evaluated on its own; an evaluation error there is what
        // `error: "evaluation"` expects. `ifc.type` is evaluated for a type node only.
        geometry = r.geometry;
        if (r.error) raised = 'evaluation';
        if (geometry) {
          const evaluation = () => { raised = 'evaluation'; };
          ports = evalPorts(doc, e.ev, (id, fn) => attempt(`port ${id}`, fn, evaluation)?.[0]);
          properties = Object.fromEntries(Object.entries(doc.properties || {}).flatMap(([k, p]) => {
            const got = attempt(`property ${k}`, () => (isWritten(p, e.ev) ? [e.ev(propExpr(p))] : []), evaluation);
            return (got?.[0] ?? []).map((v) => [k, v]);
          }));
          evalIfc(doc, 'occurrence', e.ev, (path, fn) => attempt(path, fn, evaluation)?.[0]);
        }
      }
      // A rejected value ends evaluation before checks and derived values: only an absent or empty map may be expected.
      const empty = (m) => m === undefined || (isPlainObject(m) && !Object.keys(m).length);
      if (!evaluated && raised && (!empty(wantDerived) || !empty(wantChecks))) problems.push(`value rejected (${raised}), so no derived values or checks are computed, but the case expects some`);
      for (const id of Object.keys(wantDerived)) if (!Object.hasOwn(doc.derived || {}, id)) problems.push(`derived ${id}: not declared`);
      const expected = map('properties');
      for (const k of Object.keys(expected)) if (!Object.hasOwn(doc.properties || {}, k)) problems.push(`property ${k}: not declared`);
      geometry &&= !raised;
      // After an evaluation error no port or property is written: only an absent or empty map may be expected.
      if (!geometry) {
        if (!empty(c.expect.ports) || !empty(expected)) problems.push('evaluation ended in an error, so no ports or properties are written, but the case expects some');
      } else if (evaluated) {
        if (c.expect.ports !== undefined && jcs(ports) !== jcs(c.expect.ports)) problems.push(`ports: expected ${jcs(c.expect.ports)}, computed ${jcs(ports)}`);
        // Typing reads the columns of a table from its package.
        const typed = { ...doc, tables: { ...doc.tables, ...packages } };
        for (const [k, want] of Object.entries(expected)) {
          const w = attempt(`property ${k}`, () => si(want));
          if (w && Object.hasOwn(doc.properties || {}, k) && !Object.hasOwn(properties, k) && !tool.length) problems.push(`property ${k}: not written`);
          if (!w || !Object.hasOwn(properties, k)) continue;
          const wrong = Object.is(w[0], own(properties, k)) ? attempt(`property ${k}`, () => expectedError(want, typeOf(propExpr(doc.properties[k]), typed)))?.[0] : `expected ${w[0]}, computed ${own(properties, k)}`;
          if (wrong) problems.push(`property ${k}: ${wrong}`);
        }
      }
      if ((c.expect.error ?? null) !== (raised ?? null)) problems.push(`expected error ${c.expect.error ?? 'none'}, got ${raised ?? 'none'}`);
      if (c.expect.geometry !== undefined && c.expect.geometry !== 'none') problems.push(`geometry: expected "none" or absent, got ${JSON.stringify(c.expect.geometry)}`);
      else if ((c.expect.geometry === 'none') === geometry) {
        // Name the checks whose expressions raised, with their messages.
        const raisedChecks = Object.entries(r.errors || {}).map(([id, m]) => `check ${id}: ${m}`).join('; ');
        problems.push(geometry ? 'expected no geometry' : `evaluation ended in an error, but geometry is expected${raisedChecks ? ` (${raisedChecks})` : ''}`);
      }
    });
    return { index: i + 1, problems: tool.length ? tool : problems, derived: r.derived, checks: r.checks };
  });
}
// The members of a port's frame it leaves out, as the crate writes them.
const OBJECT_FRAME = { axis: [0, 0, 1], origin: [0, 0, 0], refDirection: [1, 0, 0] };
// Evaluated port record: `system` and the PORT_VALUES are written only when the definition
// declares them; the PORT_VALUES are expressions. Members, and a frame's members, evaluate in name
// order as in the crate, so the first failure is the same; ports.mjs has the values a member refuses.
// The record keeps `frame` first, the key order the committed .ifcx files were written in.
export function evalPort(p, ev) {
  const r = { frame: undefined, domain: p.domain, flow: p.flow };
  if (p.system !== undefined) r.system = p.system;
  for (const k of ['frame', ...PORT_VALUES].sort()) {
    if (p[k] === undefined) continue;
    if (k === 'frame') {
      // A `rotate`, or a frame that is an expression, is no frame of these members.
      const other = Object.keys(p.frame).find((m) => !Object.hasOwn(OBJECT_FRAME, m));
      if (other !== undefined) throw new Error(`evaluator does not implement a port frame with ${other}`);
      const [axis, origin, refDirection] = Object.entries(OBJECT_FRAME).map(([m, d]) => {
        const v = p.frame[m] === undefined ? [...d] : ev(p.frame[m]);
        if (m !== 'origin' && !normalAxis(v)) fail(`the ${m} of a port frame has no length`, 'frameAxis');
        return v;
      });
      if (!orthogonal(axis, refDirection)) fail('the axis and refDirection of a port frame are not at right angles', 'frameAxis');
      r.frame = { origin, axis, refDirection };
    } else if (isWritten(p[k], ev)) r[k] = ev(propExpr(p[k]));
    else continue;
    const code = portValueError(k, r[k]);
    if (code) fail(`${k} ${r[k]} is not a value of a port`, code);
  }
  return r;
}
// A port whose `when` is false is absent. `each` runs each port's evaluation; a port it returns
// nothing for is left out.
export const evalPorts = (doc, ev, each = (id, fn) => fn()) => Object.fromEntries(Object.entries(doc.interface?.ports || {})
  .map(([id, p]) => [id, each(id, () => (p.when === undefined || ev(p.when) ? evalPort(p, ev) : undefined))]).filter(([, r]) => r !== undefined));
// The value of ifcxparam::ifc for `member` (`type` on a type node, `occurrence` on an
// instance): the evaluated attributes without the `label` and `description` metadata. Undefined
// when the definition declares no such member. A value its IFC type does not allow is an
// evaluation error (types.mjs, `ifcValueError`). `each` runs each attribute's evaluation.
export const evalIfc = (doc, member, ev, each = (path, fn) => fn()) => (doc.ifc?.[member] === undefined ? undefined
  : { [member]: Object.fromEntries(ifcAttributes(doc.ifc[member]).map(([k, x]) => [k, each(`ifc.${member}.${k}`, () => {
    const v = ev(x);
    const code = ifcValueError(doc.class, member, k, v);
    return code ? fail(`ifc.${member}.${k} ${v} is not a value of its IFC type`, code) : v;
  })])) });
