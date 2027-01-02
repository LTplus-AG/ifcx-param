/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Expression text to canonical AST, lowering by position, and the load rules on a lowered document.
import { jcs, own } from './canon.mjs';
import { checkCurves } from './curves.mjs';
import { everyEntry, hiddenSharedUses, misplacedElements, ofErrors, voidErrors } from './booleans.mjs';
import { datumErrors } from './datums.mjs';
import { inlineTableErrors, packageErrors } from './packages.mjs';
import { portErrors } from './ports.mjs';
import { ifcPropertyErrors } from './ifc-property.mjs';
import { displayUnitErrors } from './display-unit.mjs';
import { ifcAttributes, ifcError } from './types.mjs';
import { BASE_UNITS, MAX_EXPONENT, UNITS, VALUE_TYPES, checkDigits, decimalToDouble, norm, quantity, rangeStepError, si } from './units.mjs';

export const PRIO = {}; ['=>', '||', '&&', '== !=', '< > <= >=', '+ -', '* /'].forEach((ops, i) => ops.split(' ').forEach((o) => { PRIO[o] = i + 1; }));
const ast = (op, ...args) => ({ op, args });
const litQuantity = (lit) => { const { value, dim } = quantity(lit); return ast('lit', value, dim); };
const memberIds = (members) => members.map((m) => (typeof m === 'string' ? m : m.id));
// Name -> release for a list of names: one block of rows of a Release column.
const rows = (release, names) => Object.fromEntries(names.map((n) => [n, release]));
// Every AST op name the sketch defines (operators, leaves, builtins), with the release that first
// allows it (the Builtins table; `lit`, `ref`, `list` and `neg` are 1.0, since "anything else Part 1 lists is 1.0");
// any other name is a load error.
const BUILTIN_SINCE = {
  ...rows('1.0', ['lit', 'ref', 'list', 'neg', '!', ...Object.keys(PRIO).filter((o) => o !== '=>'),
    'if', 'min', 'max', 'abs', 'floor', 'ceil', 'round', 'roundTo', 'sqrt', 'pow', 'div', 'mod', 'sin', 'cos', 'tan', 'atan2',
    'approx', 'concat', 'format', 'isSet', 'lookup']),
  ...rows('1.1', ['isBound', 'switch', 'len', 'at', 'sum', 'flatten']),
  ...rows('1.2', ['get', 'lambda', 'range', 'map', 'length', 'pointAt', 'tangentAt', 'frameAt', 'offsetPath']),
};
const KNOWN_OPS = new Set(Object.keys(BUILTIN_SINCE));
const known = (name) => { if (!KNOWN_OPS.has(name)) throw new Error('unknown function ' + name); return name; };
// Names callable in expression text: the builtins. Operators and the AST-only nodes are not.
const BUILTINS = new Set([...KNOWN_OPS].filter((o) => /^[a-z]/i.test(o) && !['lit', 'ref', 'list', 'neg', 'get', 'lambda'].includes(o)));
const builtin = (name) => { if (!BUILTINS.has(name)) throw new Error('not a builtin: ' + name); return name; };
// Arity [min, max] of every operator and of the builtins whose signature spec/builtins.md gives;
// the rest (signature pending, all of release 1.2) are not checked.
const ARITY = {};
for (const [range, names] of [
  [[1, 1], ['neg', '!', 'abs', 'floor', 'ceil', 'round', 'sqrt', 'sin', 'cos', 'tan', 'isSet', 'isBound', 'len', 'sum', 'flatten']],
  [[2, 2], ['roundTo', 'pow', 'div', 'mod', 'atan2', 'format', 'at', 'get', 'lambda', ...Object.keys(PRIO).filter((o) => o !== '=>')]],
  [[3, 3], ['if', 'approx']],
  [[4, 4], ['lookup']],
  [[2, Infinity], ['min', 'max', 'concat']],
  [[3, Infinity], ['switch']],
]) for (const name of names) ARITY[name] = range;
export const CMP = { '<': (x, y) => x < y, '<=': (x, y) => x <= y, '>': (x, y) => x > y, '>=': (x, y) => x >= y };
const ORDERING = new Set(Object.keys(CMP));
export const isLitOf = (n, test) => n && n.op === 'lit' && n.args.length === 1 && test(n.args[0]);
export const isName = (n) => n && n.op === 'ref' && n.args.length === 1;
// Resource limit placeholders the lowering enforces: the pow exponent and the JSON nesting depth of a document.
const POW_MAX = 16;
const DOCUMENT_DEPTH = 600;
// limitAstDepth: the nodes on the longest root-to-leaf path, a lit's arguments adding none. The parser
// checks it for text, visitAst for every expression.
const AST_DEPTH = 256;
const coded = (code, message) => Object.assign(new Error(message), { code });
const tooDeep = () => coded('limitAstDepth', `an expression deeper than ${AST_DEPTH} nodes`);
// The keys of a `switch` over its arguments: each one that a value follows, after `on`.
export const switchKeys = (args) => args.filter((_, i) => i % 2 === 1 && i + 1 < args.length);
// Builtins whose arguments must be literals or names: [test over the arguments, error].
const ARG_RULES = {
  pow: [(a) => isLitOf(a[1], (v) => Number.isSafeInteger(v) && v >= 0 && v <= POW_MAX), `pow takes an integer literal exponent from 0 to ${POW_MAX}`],
  lookup: [(a) => isName(a[0]) && a[1].op === 'list' && isLitOf(a[2], (v) => typeof v === 'string')
    && isLitOf(a[3], (v) => ['exact', 'nearest', 'range'].includes(v)), 'lookup takes a table name, a list, a column literal and a mode literal'],
  format: [(a) => isLitOf(a[1], (v) => typeof v === 'string' && /^0+(\.0+)?$/.test(v)), 'format takes a pattern literal'],
  switch: [(a) => switchKeys(a).every((k) => k.op === 'lit'), 'switch takes literal keys'],
  isSet: [(a) => isName(a[0]), 'isSet takes a name'],
  isBound: [(a) => isName(a[0]), 'isBound takes a name'],
  get: [(a) => typeof a[1] === 'string', 'get takes a value and a field name'],
};
// Load-time call rules: arity, literal-only arguments, no ordering of enum members. Checked on
// every node, so untaken branches too.
function checkCall(n) {
  const [lo, hi] = ARITY[n.op] || [0, Infinity];
  if (n.args.length < lo || n.args.length > hi) throw new Error(`${n.op} takes ${lo === hi ? lo : `${lo} or more`} arguments, got ${n.args.length}`);
  const a = n.args;
  const rule = ARG_RULES[n.op];
  if (rule && !rule[0](a)) throw new Error(rule[1]);
  if (ORDERING.has(n.op) && a.some((x) => isLitOf(x, (v) => v !== null && typeof v === 'object' && 'enum' in v))) throw new Error('enum members are unordered');
  return n;
}
// A name, field or lambda variable is an identifier. Unit names are not reserved; true and false are.
const BOOL_LITERALS = new Set(['true', 'false']);
const isIdentifier = (t) => typeof t === 'string' && /^[A-Za-z_]\w*$/.test(t) && !BOOL_LITERALS.has(t);
const identifier = (t, what) => {
  if (!isIdentifier(t)) throw new Error(`expected ${what}, got ${t}`);
  return t;
};
// Writers normalise strings to NFC; a lone surrogate is an error.
const nfc = (s) => { if (!s.isWellFormed()) throw new Error('lone surrogate in a string'); return s.normalize('NFC'); };
// Every string at any depth of a JSON value in NFC; object keys are left as written.
const nfcDeep = (x) => {
  if (typeof x === 'string') return nfc(x);
  if (Array.isArray(x)) return x.map(nfcDeep);
  if (x && typeof x === 'object') return Object.fromEntries(Object.entries(x).map(([k, v]) => [k, nfcDeep(v)]));
  return x;
};
// One token after optional whitespace (space, tab, LF, CR); any other character is an error.
const TOKEN = /([ \t\n\r]*)(?:("(?:[^"\\]|\\.)*"|[0-9]+(?:\.[0-9]+)?|[A-Za-z_]\w*|=>|&&|\|\||[!=<>]=|[-+*\/<>!()[\],.])|$)/y;
// The tokens, and for each whether whitespace stands before it.
function tokenize(text) {
  const out = []; const spaced = [];
  for (TOKEN.lastIndex = 0; TOKEN.lastIndex < text.length;) {
    const at = TOKEN.lastIndex; const m = TOKEN.exec(text);
    if (!m) throw new Error('unexpected character ' + JSON.stringify(text.slice(at).replace(/^[ \t\n\r]*/, '')[0]));
    if (m[2] === undefined) break;
    out.push(m[2]); spaced.push(m[1] !== '');
  }
  return [out, spaced];
}
class Parser {
  constructor(text, enums) {
    [this.t, this.spaced] = tokenize(text.slice(1));
    this.i = 0; this.enums = enums; this.bound = []; this.depth = new Map();
  }
  // A lambda variable shadows an enum name in the lambda's body.
  enumOf(n) { return isName(n) && !this.bound.includes(n.args[0]) && Object.hasOwn(this.enums, n.args[0]) ? this.enums[n.args[0]] : undefined; }
  peek() { return this.t[this.i]; }
  pop() { if (this.i >= this.t.length) throw new Error('unexpected end'); return this.t[this.i++]; }
  expect(x) { const g = this.pop(); if (g !== x) throw new Error(`expected ${x}, got ${g}`); }
  *items(end) { const a = []; if (this.peek() !== end) { for (;;) { a.push(yield 1); if (this.peek() !== ',') break; this.pop(); } } this.expect(end); return a; }
  // A node of the text, with its depth: limitAstDepth stops the parse at the first node too deep.
  node(op, args) {
    const n = { op, args };
    const depth = 1 + (op === 'lit' ? 0 : args.reduce((d, a) => Math.max(d, this.depth.get(a) ?? 0), 0));
    if (depth > AST_DEPTH) throw tooDeep();
    this.depth.set(n, depth);
    return n;
  }
  number(t, sign) {
    // A numeric literal, with an optional unit; unary minus folds into it. Without a unit, the
    // lexeme decides: a decimal point gives a dimensionless quantity, none an integer.
    if (/^0[0-9]/.test(t)) throw new Error('leading zero in numeral ' + t);
    const q = (sign < 0 ? '-' : '') + t;
    // A unit name directly after a numeral is a unit; anywhere else it is a name. quantity()
    // checks a q's digits, so only a numeral without a unit is checked here.
    if (this.unitName(this.i)) return litQuantity({ q, u: this.unit() });
    checkDigits(t);
    if (t.includes('.')) return ast('lit', norm(decimalToDouble(q)), {});
    const v = Number(q);
    if (!Number.isSafeInteger(v)) throw new Error('integer literal out of range: ' + q);
    return ast('lit', norm(v));
  }
  // A unit after a numeral (rule 6): a unit name and every unit part glued to it, as one unit
  // string; quantity() rejects one that is not a unit.
  unit() {
    const start = this.i++;
    for (let n; (n = this.unitPart(this.i));) this.i += n;
    return this.t.slice(start, this.i).join('');
  }
  // Whether token k is a unit name: a named unit not followed by `(`, which makes it a call (grammar rule 4).
  unitName(k) { return UNITS.has(this.t[k]) && this.t[k + 1] !== '('; }
  // The token count of the unit part at token k, each token glued to the one before it: `.` or
  // `/` and a unit name, or `/(`, unit names joined by `.`, and `)`. 0 when no whole part starts there.
  unitPart(k) {
    const glued = (j, tok) => j < this.t.length && !this.spaced[j] && (tok === undefined || this.t[j] === tok);
    const unit = (j) => glued(j) && this.unitName(j);
    if ((glued(k, '.') || glued(k, '/')) && unit(k + 1)) return 2;
    if (!glued(k, '/') || !glued(k + 1, '(')) return 0;
    for (let j = k + 2; unit(j); j += 2) {
      if (glued(j + 1, ')')) return j + 2 - k;
      if (!glued(j + 1, '.')) return 0;
    }
    return 0;
  }
  // An expression whose operators bind at least as tightly as `min`. It yields the `min` of each
  // expression inside it and is sent its node, so nesting takes no call stack (`parse` drives it).
  *expr(min) {
    let n; const t = this.pop(); let paren = false;
    // Unary minus whose next token is a numeral folds into it, whitespace or not.
    if (t === '-' && /^[0-9]/.test(this.peek() || '')) n = this.number(this.pop(), -1);
    else if (t === '-' || t === '!') n = this.node(t === '-' ? 'neg' : '!', [yield 8]);
    else if (t === '(') { n = yield 1; this.expect(')'); paren = true; }
    else if (t === '[') n = this.node('list', yield* this.items(']'));
    else if (t.startsWith('"')) n = ast('lit', nfc(JSON.parse(t)));
    else if (BOOL_LITERALS.has(t)) n = ast('lit', t === 'true');
    else if (/^[0-9]/.test(t)) n = this.number(t, 1);
    else if (this.peek() === '(') { this.pop(); n = this.node(builtin(t), yield* this.items(')')); }
    else n = ast('ref', identifier(t, 'a name'));
    // A field after a name extends the ref path; after any other expression, a parenthesised one
    // included, it is get(value, "field").
    while (this.peek() === '.') {
      this.pop(); const f = identifier(this.pop(), 'a field');
      if (!paren && this.enumOf(n)) {
        if (!memberIds(this.enumOf(n)).includes(f)) throw new Error('enum member ' + f);
        n = ast('lit', { enum: n.args[0], member: f });
      } else if (!paren && n.op === 'ref') n = ast('ref', ...n.args, f);
      else n = this.node('get', [n, f]);
      paren = false;
    }
    if (this.enumOf(n) && this.peek() !== '=>') throw new Error('a bare enum name is not a value: ' + n.args[0]);
    for (;;) {
      const p = Object.hasOwn(PRIO, this.peek() ?? '') ? PRIO[this.peek()] : 0; if (p < min) break;
      // `=>` is right-associative and its left side is one variable.
      const op = this.pop();
      if (op === '=>' && !isName(n)) throw new Error('a lambda variable must be a name');
      if (op === '=>' && paren) throw new Error('a lambda variable is one name, not a parenthesised one');
      if (op === '=>') this.bound.push(n.args[0]);
      const rhs = yield (op === '=>' ? p : p + 1);
      if (op === '=>') this.bound.pop();
      n = op === '=>' ? this.node('lambda', [n.args[0], rhs]) : this.node(op, [n, rhs]);
    }
    return n;
  }
  parse() {
    const open = [this.expr(1)]; let n;
    while (open.length) {
      const { value, done } = open.at(-1).next(n);
      if (done) { open.pop(); n = value; } else { open.push(this.expr(value)); n = undefined; }
    }
    if (this.i !== this.t.length) throw new Error('trailing ' + this.t.slice(this.i));
    checkTree(n); return n;
  }
}
// One expression text, with its leading `=`, to its AST, given the document's enums. Names are
// not resolved here; the load checks reject a name that is not declared or bound.
export const parseExpression = (text, enums = {}) => new Parser(text, enums).parse();

// Lowering by position, after the Member kinds table in the sketch. Each member of a known shape
// is an expression (E), structural (S: kept as written; expression text or an AST node at any
// depth is an error) or literal only (L: kept as written, an AST node is an error). In every
// shape that is not an id map `label` and `description` are literal only, and other unlisted members
// are expressions; the release check and loadChecks below close the member lists. A plain
// object is accepted only where a shape says so: a frame, a mirror plane, an id map, or an op.
// Anywhere else in an expression position it is an error. User-chosen ids (derived values, checks,
// datums, ports, switch cases, `use` value bindings) are map keys, so they never decide how their
// value lowers: in an id map
// (`values`, `properties`) a key named `op` does not make the map an op. `ifc.type`,
// `ifc.occurrence` and an op's `ifc` are shapes with no listed members. A JSON array in
// an expression position is a `list` node. A body or switch case is one op or a list; a profile
// and an envelope are one op.
const TEXT = { label: 'L', description: 'L' };
const TEXT_MEMBERS = Object.keys(TEXT);
const ENTRY = { type: 'S' }; // a derived value or an interface output
const CHECK = { severity: 'S', message: 'L' };
// A frame (`at`, port `frame`, frame datum) or a mirror plane: an object of that shape, or an expression.
const objectOr = (shape) => ({ object: shape });
const FRAME = objectOr({ origin: 'E', axis: 'E', refDirection: 'E', rotate: objectOr({ axis: 'E', angle: 'E' }) });
const MIRROR_PLANE = objectOr({ x: 'E', y: 'E', z: 'E' });
const DATUM = { plane: 'S', offset: 'S', midpoint: 'S', mirror: 'S', about: 'S', in: 'S', frame: FRAME };
// A port's members that are expressions, written to the evaluated port record when declared. Each may
// be {expr, when} and is left out where `when` is false (Annex C item 165).
export const PORT_VALUES = ['code', 'connectionTypes', 'nominalSize', 'size', 'height', 'voltage', 'voltageType', 'phases', 'crossSection'];
const PORT = { frame: FRAME, domain: 'S', flow: 'S', system: 'S', ...Object.fromEntries(PORT_VALUES.map((k) => [k, 'guarded'])) };
const OP = { id: 'S', op: 'S', class: 'S', style: 'S', emit: 'S', of: 'S', kind: 'S', shared: 'S', slot: 'S', ref: 'S',
  index: 'S', closed: 'S', keyKind: 'S', context: 'S', part: 'S', identifier: 'S', targetView: 'S', max: 'L',
  at: FRAME, plane: MIRROR_PLANE, values: 'ids', properties: 'props', ifc: {},
  body: 'op', cases: 'opMap', ops: 'ops', representations: 'reps' };
OP.profile = OP;
const REPRESENTATION = { identifier: 'S', targetView: 'S', ops: 'ops' };
const mapOf = (kind) => ({ map: kind });
const ROOT = {
  representations: 'reps', derived: mapOf(ENTRY), checks: mapOf(CHECK), datums: mapOf(DATUM), properties: 'props',
  ifc: { type: {}, occurrence: {} },
  interface: { envelopes: mapOf(OP), voids: 'opMap', anchors: mapOf({}), ports: mapOf(PORT), outputs: mapOf(ENTRY) },
};
const INPUT_STRUCTURAL = ['type', 'optional', 'scope', 'schedulable', 'uri', 'portCode', 'part', 'displayUnit', 'ifcProperty'];
const INPUT_LITERAL = ['default', 'range', 'step', ...TEXT_MEMBERS];
const TABLE_STRUCTURAL = ['catalog', 'package', 'digest', 'mustMatchRow', 'keys', 'columns'];
const TABLE_LITERAL = TEXT_MEMBERS;
const TABLE_MEMBERS = [...TABLE_STRUCTURAL, ...TABLE_LITERAL, 'rows'];
// Document members that are literal-only: test data, rows and free text, where a string beginning
// with `=` is a string. Every other document member with no rule of its own is structural.
const ROOT_LITERAL = ['flex', 'migrations', 'rows', 'accessories', ...TEXT_MEMBERS, 'disclaimer', 'manufacturer', 'classification'];
// Document members that can hold an expression: the expression walks visit these only.
export const WALKED = [...Object.keys(ROOT), 'inputs'];
export const isAstNode = (x) => x && typeof x === 'object' && !Array.isArray(x) && Object.keys(x).sort().join() === 'args,op';
const isTypedLiteral = (x) => x && typeof x === 'object' && !Array.isArray(x)
  && (Object.keys(x).sort().join() === 'q,u' || Object.keys(x).sort().join() === 'enum,member');
export const isPlainObject = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);
// Whether the quantity literal `b` converts to a finite double. One past a limit throws, since that
// load error has a code of its own.
const converts = (b) => { try { quantity(b); return true; } catch (e) { if (e.code) throw e; return false; } };
// Whether `b` is a literal of input type `t`, in a unit the type lists (types-numerics.md, Units of an
// input's literals). A material, slot or later-release type is not judged.
function inputLiteral(t, b, enums) {
  if (typeof t === 'string' && VALUE_TYPES[t]?.dim) return isTypedLiteral(b) && 'q' in b && VALUE_TYPES[t].units.includes(b.u) && converts(b);
  if (t === 'integer') return Number.isSafeInteger(b);
  if (t === 'boolean' || t === 'string') return typeof b === t;
  return !t?.enum || (isTypedLiteral(b) && b.enum === t.enum && memberIds(enums[t.enum]).includes(b.member));
}
export const isMap = (x) => isPlainObject(x) && !isAstNode(x) && !isTypedLiteral(x);
// The expression of a property or of an optional port member: the value itself, or the expr of an object.
export const propExpr = (p) => (isMap(p) ? p.expr : p);
// Whether it is written: the value of its `when`, by `ev`, or true for one that has none.
export const isWritten = (p, ev) => !isMap(p) || !Object.hasOwn(p, 'when') || ev(p.when);
export const isExpressionText = (x) => typeof x === 'string' && x.startsWith('=');

// The arguments of a node that are nodes: none of a lit or a ref, the body of a lambda, the value of a get.
const childNodes = (n) => (n.op === 'lit' || n.op === 'ref' ? [] : n.op === 'lambda' ? n.args.slice(1) : n.op === 'get' ? n.args.slice(0, 1) : n.args);
const isEnumLiteral = (v) => isTypedLiteral(v) && isIdentifier(v.enum) && isId(v.member);
// Shape rules for canonical AST nodes (grammar-and-lowering.md, Canonical AST): a ref names an input,
// derived value or context by strings only; a lit holds one value and, for quantities, a dimension: a
// finite double (rule 1) with non-zero integer exponents of base units, or else a safe integer
// (rule 3), a boolean, a string or an enum member. Every other argument is a node itself.
export function checkAst(n) {
  known(n.op);
  const malformed = () => new Error(`malformed ${n.op} ${JSON.stringify(n)}`);
  if (n.op === 'ref' && !(n.args.length > 0 && n.args.every((a) => typeof a === 'string'))) throw malformed();
  if (n.op === 'lit') {
    const [v, dim] = n.args;
    if (n.args.length === 1 ? !(Number.isSafeInteger(v) || ['boolean', 'string'].includes(typeof v) || isEnumLiteral(v))
      : !(n.args.length === 2 && Number.isFinite(v) && isPlainObject(dim)
        && Object.entries(dim).every(([k, e]) => BASE_UNITS.has(k) && Number.isInteger(e) && e !== 0))) throw malformed();
    if (dim && Object.values(dim).some((e) => Math.abs(e) > MAX_EXPONENT)) throw coded('limitExponent', `a unit exponent past ${MAX_EXPONENT}`);
  }
  if ((n.op === 'lambda' || n.op === 'get') && n.args.length !== 2) throw malformed();
  if (!childNodes(n).every(isAstNode)) throw malformed();
  // An AST names what text could name: ref segments, a get field and a lambda variable are identifiers.
  if (n.op === 'ref') n.args.forEach((a) => identifier(a, 'a name'));
  if (n.op === 'get') identifier(n.args[1], 'a field');
  if (n.op === 'lambda') identifier(n.args[0], 'a lambda variable');
  checkCall(n);
}
// The same checks on every node of a parsed tree.
const checkTree = (n) => { checkAst(n); childNodes(n).forEach(checkTree); };
// The path of member or item k of x, in the form the other load errors use.
const under = (x, where, k) => (Array.isArray(x) ? `${where}[${k}]` : `${where}.${k}`);
// A literal-only value holds no AST node at any depth. A string there is a string, even one
// beginning with `=`: that marks expression text only in fields that accept expressions.
// Both checks return the value with its strings in NFC.
function checkLiteral(x, where) {
  if (isAstNode(x)) throw new Error(`expression in a literal-only field: ${where}`);
  if (x && typeof x === 'object') for (const [k, v] of Object.entries(x)) checkLiteral(v, under(x, where, k));
  return nfcDeep(x);
}
// A structural value holds no expression text and no AST node at any depth.
function checkStructural(x, where) {
  if (isExpressionText(x) || isAstNode(x)) throw new Error(`expression in a structural member: ${where}`);
  if (x && typeof x === 'object') for (const [k, v] of Object.entries(x)) checkStructural(v, under(x, where, k));
  return nfcDeep(x);
}
// A member list the sketch closes: any other member is a load error.
function closed(x, members, where) {
  for (const k of Object.keys(x)) if (!members.includes(k)) throw new Error(`unknown member ${k} at ${where}`);
  return x;
}
// JSON nesting depth, measured without recursion so a hostile document cannot overflow the stack.
// The same walk rejects an object key that holds a lone surrogate.
function jsonDepth(x) {
  let max = 0; const stack = [[x, 1]];
  while (stack.length) {
    const [v, d] = stack.pop();
    if (v === null || typeof v !== 'object') continue;
    if (d > max) max = d;
    if (max > DOCUMENT_DEPTH) return max;
    for (const [k, c] of Object.entries(v)) {
      if (!Array.isArray(v) && !k.isWellFormed()) throw new Error(`key ${JSON.stringify(k)} holds a lone surrogate`);
      stack.push([c, d + 1]);
    }
  }
  return max;
}
// limitName (spec/limits.md): a name holds at most 256 characters, counted as code points after NFC. Each
// member name of any object is one, and each id a string holds: the document's `id` and `version`,
// an enum member's `id`, a representation's `targetView`, and the `id`, `part` and `index` of an
// op. Runs before any other rule but the nesting depth, and throws at the first name past it, else
// at an object key that is not NFC.
const MAX_NAME = 256;
function boundNames(doc) {
  const fits = (name, where) => {
    const n = [...name.normalize('NFC')].length;
    if (n > MAX_NAME) throw coded('limitName', `a name of ${n} characters, past limitName (${MAX_NAME}): ${where.slice(0, 80)}`);
  };
  // The members of `v` whose strings are ids: `section` is the root member `v` is in, `depth` its
  // depth below the root, `k` its own name, and `map` whether the object around it is a map of ops
  // the author keys, where `values` and `label` are names of ops like any other. `entry` says that it is a
  // representation entry, of the definition or of an `element`.
  const ids = (v, section, depth, k, map, entry) => {
    if (depth === 0) return ['id', 'version'];
    if (section === 'enums') return depth === 3 ? ['id'] : [];
    if (entry) return ['targetView'];
    const op = ['representations', 'interface'].includes(section) && (map || !['values', 'label', 'description'].includes(k))
      && typeof v.op === 'string' && Object.hasOwn(OPS, v.op);
    return op ? ['id', 'part', 'index'] : [];
  };
  const stack = [[doc, undefined, 0, '', false, false]];
  let notNfc;
  while (stack.length) {
    const [v, section, depth, at, map, place] = stack.pop();
    let op = false;
    if (v === null || typeof v !== 'object') continue;
    // An enum member written as its id alone.
    if (section === 'enums' && depth === 2 && Array.isArray(v)) for (const m of v) if (typeof m === 'string') fits(m, 'id');
    if (!Array.isArray(v)) {
      for (const k of Object.keys(v)) {
        fits(k, k);
        if (k !== k.normalize('NFC')) notNfc = k;
      }
      const named = ids(v, section, depth, at, map, place === 'entry');
      op = named.includes('part');
      for (const k of named) if (typeof v[k] === 'string') fits(v[k], k);
    }
    const below = (k) => (place === 'entries' && Array.isArray(v) ? 'entry' : k === 'representations' && (depth === 0 || (op && v.op === 'element')) ? 'entries' : undefined);
    for (const [k, c] of Object.entries(v)) stack.push([c, section ?? k, depth + 1, k, !op && ['cases', 'envelopes', 'voids'].includes(at), below(k)]);
  }
  if (notNfc !== undefined) throw new Error(`key ${JSON.stringify(notNfc)} is not NFC`);
}
// Throws on a cycle in a graph of name -> names it reads. Walked with an explicit stack, like
// jsonDepth, so a long valid chain cannot overflow the call stack.
function acyclic(graph, what) {
  const state = new Map();
  for (const root of Object.keys(graph)) {
    if (state.has(root)) continue;
    state.set(root, 1); const stack = [[root, 0]];
    while (stack.length) {
      const top = stack[stack.length - 1]; const [n, i] = top;
      if (i === graph[n].length) { state.set(n, 2); stack.pop(); continue; }
      top[1]++; const m = graph[n][i];
      if (state.get(m) === 1) throw new Error(`${what} cycle through ${m}`);
      if (state.has(m) || !Object.hasOwn(graph, m)) continue;
      state.set(m, 1); stack.push([m, 0]);
    }
  }
}
// The names an expression reads: the first argument of every ref. A lambda variable shadows any
// name in its body, as in visitAst, so a ref to it there reads nothing outside.
const refsOf = (x, out = new Set(), bound = new Set()) => {
  if (isAstNode(x)) {
    if (x.op === 'ref') { if (!bound.has(x.args[0])) out.add(x.args[0]); }
    else if (x.op === 'lambda') refsOf(x.args[1], out, new Set([...bound, x.args[0]]));
    else if (x.op !== 'lit') x.args.forEach((a) => refsOf(a, out, bound));
  } else if (x !== null && typeof x === 'object') Object.values(x).forEach((v) => refsOf(v, out, bound));
  return out;
};
// The names a derived value and a datum read. A datum also reads the datums its members name (offset,
// midpoint, mirror, about, in).
const derivedReads = (d) => Object.fromEntries(Object.entries(d.derived || {}).map(([id, e]) => [id, [...refsOf(e?.expr)]]));
const datumNames = (x) => ['offset', 'midpoint', 'mirror', 'about', 'in'].flatMap((m) => [].concat(x?.[m] ?? [])).filter((v) => typeof v === 'string');
export const nameReads = (d) => ({ ...derivedReads(d), ...Object.fromEntries(Object.entries(d.datums || {}).map(([id, x]) => [id, [...refsOf(x), ...datumNames(x)]])) });
// The first instance-scoped input or context, `handedness` included, that the expressions in x read, directly or
// through derived values and datums of d. What reads none is a type's: `ifc.type`, and a property on the type node.
export function instanceRead(d, x) {
  const graph = nameReads(d); const reads = new Set(); const pending = [...refsOf(x)];
  while (pending.length) {
    const n = pending.pop(); if (reads.has(n)) continue; reads.add(n);
    if (Object.hasOwn(graph, n)) pending.push(...graph[n]);
  }
  return [...reads].find((n) => n === 'handedness' || Object.hasOwn(d.context || {}, n) || own(d.inputs, n)?.scope === 'instance');
}
// A value type that is ordered and stepped: a quantity or an integer.
const ordered = (t) => !!VALUE_TYPES[t]?.dim || t === 'integer';
// The id grammar: `[A-Za-z][A-Za-z0-9_]*` other than the literals (Annex C item 46).
const isId = (s) => typeof s === 'string' && /^[A-Za-z][A-Za-z0-9_]*$/.test(s) && !BOOL_LITERALS.has(s);
// A localised text key: the language tag pattern of common-1.schema.json localisedText.
const LANG = /^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*$/;
const DOC_ID = /^[a-z0-9-]+(\.[a-z0-9-]+)+(\/[a-z0-9][a-z0-9-]*)+$/;
const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-((0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(\.(0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(\+[0-9a-zA-Z-]+(\.[0-9a-zA-Z-]+)*)?$/;
// An absolute https URI without userinfo or backslashes (a URL parser reads `\` as `/`), and one a
// WHATWG URL parser accepts: that settles the host, an IP literal and the port. The path, query and
// fragment are not otherwise restricted.
const HTTPS = /^https:\/\/[^\s/?#@\\"<>^`{|}]+([/?#][^\s\\]*)?$/;
const parsesAsHttps = (u) => { try { return new URL(u).protocol === 'https:'; } catch { return false; } };
const https = (u, where) => { if (typeof u !== 'string' || !HTTPS.test(u) || !parsesAsHttps(u)) throw new Error(`${where} is not an absolute https URI`); };
const INPUT_MEMBERS = [...INPUT_STRUCTURAL, ...INPUT_LITERAL, 'ui'];
const PORT_MEMBERS = ['frame', 'domain', 'flow', 'system', ...PORT_VALUES, 'when', ...TEXT_MEMBERS];
// The envelope kinds, each with the op it takes and that op's own members.
const BLOCK_ENVELOPE = { op: 'block', members: ['x', 'y', 'z'] };
const ENVELOPE_KINDS = {
  installation: BLOCK_ENVELOPE, operation: BLOCK_ENVELOPE, maintenance: BLOCK_ENVELOPE, functional: BLOCK_ENVELOPE,
  cutOut: { op: 'extrude', members: ['profile', 'depth'] },
};
// An `ifc` attribute is settable on the class and its value fits (types.mjs, `ifcError`).
function checkIfc(map, node, doc, cls, where) {
  for (const [k, v] of ifcAttributes(map)) {
    const e = ifcError(cls, node, k, v, doc);
    if (e) throw new Error(`${where}.${k} ${e.message} (${e.code})`);
  }
}
// Releases. SINCE holds the Release columns of the sketch's tables: kind -> name -> the release that
// first allows the construct. A construct with no row is in no release, so every member list is
// closed in every release. A document that declares a release has every construct it uses checked
// against it; a document with no `language` gets no release check.
export const RELEASES = ['1.0', '1.1', '1.2', '1.3'];
export const LANGUAGES = RELEASES.map((r) => `ifcx-param/${r}`);
// A table's release as its position in RELEASES; a release the list lacks is a mistake in a table.
function releaseIndex(release) {
  const i = RELEASES.indexOf(release);
  if (i < 0) throw new Error(`release ${release} in a release table is not a release`);
  return i;
}
const COMMON = { ...rows('1.0', ['id', 'op', 'when', 'emit', 'at']), ...rows('1.0', TEXT_MEMBERS) };
const SOLID = { ...rows('1.0', ['material', 'part']), clips: '1.2' };
const PLANAR = rows('1.1', ['class', 'style']);
// An Ops row: the op's release and its members: the common ones, those named (of the op's
// release) and any others.
const opRow = (release, names, extra = {}) => ({ release, members: { ...COMMON, ...rows(release, names), ...extra } });
// A profile takes no `emit` (Annex C item 148).
const profileRow = (names) => { const row = opRow('1.0', names); delete row.members.emit; return row; };
const OPS = {
  rectangle: profileRow(['x', 'y', 'origin']), rectangleHollow: profileRow(['x', 'y', 'wall', 'origin']),
  circle: profileRow(['radius', 'origin']), circleHollow: profileRow(['radius', 'wall', 'origin']),
  polygon: profileRow(['points']), block: opRow('1.0', ['x', 'y', 'z'], SOLID),
  extrude: opRow('1.0', ['profile', 'depth'], SOLID), revolve: opRow('1.0', ['profile', 'angle'], SOLID),
  difference: opRow('1.0', ['of'], SOLID), union: opRow('1.0', ['of'], SOLID),
  mesh: opRow('1.0', ['digest', 'material', 'part']),
  group: opRow('1.0', ['ops']), place: opRow('1.1', ['of']), mirror: opRow('1.1', ['of', 'plane']),
  switch: opRow('1.0', ['on', 'cases']), repeat: opRow('1.0', ['count', 'max', 'index', 'key', 'keyKind', 'body']),
  use: opRow('1.0', ['ref', 'slot', 'values', 'shared'], { context: '1.1' }),
  element: opRow('1.1', ['class', 'material', 'ifc', 'representations', 'properties']),
  line: opRow('1.1', ['from', 'to'], PLANAR), arc: opRow('1.1', ['center', 'radius', 'start', 'end'], PLANAR),
  polyline: opRow('1.1', ['points', 'closed'], PLANAR),
  sweep: opRow('1.2', ['profile', 'path'], SOLID),
  sweepLayers: opRow('1.2', ['layers', 'path', 'height', 'offset'], SOLID),
  polyline3: opRow('1.2', ['path', 'style']),
};
const SINCE = {
  member: { ...rows('1.0', ['form', 'kind', 'id', 'version', 'language', 'class', 'manufacturer', 'uri', 'classification', 'frameConvention',
    'licence', 'outputGrant', 'disclaimer', 'enums', 'inputs', 'tables', 'derived', 'checks', 'representations', 'interface',
    'properties', 'ifc', 'migrations', 'flex']), ...rows('1.0', TEXT_MEMBERS), context: '1.1', datums: '1.1' },
  package: { ...rows('1.0', ['form', 'kind', 'id', 'version', 'for', 'language', 'licence', 'outputGrant', 'columns', 'rows', 'keys',
    'migrations', 'accessories']), ...rows('1.0', TEXT_MEMBERS) },
  interface: { ...rows('1.0', ['anchors', 'ports', 'envelopes']), ...rows('1.0', TEXT_MEMBERS), ...rows('1.1', ['outputs', 'voids']) },
  representation: { ...rows('1.0', ['identifier', 'targetView', 'when', 'ops']), ...rows('1.0', TEXT_MEMBERS) },
  // Representation identifiers, the row of the sketch's Representations section.
  identifier: { ...rows('1.0', ['Body', 'Clearance']), ...rows('1.1', ['FootPrint', 'Annotation']), Axis: '1.2' },
  // Input types by name; `{enum}` and `{slot}` stand for the object forms.
  inputType: { ...rows('1.0', [...Object.keys(VALUE_TYPES), 'material', '{enum}', '{slot}']), ...rows('1.2', ['path', 'layerSet', 'profileSet']) },
  op: Object.fromEntries(Object.entries(OPS).map(([name, row]) => [name, row.release])),
  builtin: BUILTIN_SINCE,
  form: { frameExpression: '1.2', fieldPath: '1.1', sharedUseInRepeat: '1.1', elementInRepeat: '1.3' },
  frame: { ...rows('1.0', ['origin', 'axis', 'refDirection']), rotate: '1.3' },
  datum: { ...rows('1.1', ['plane', 'at', 'offset', 'by', 'midpoint', 'mirror', 'about']), ...rows('1.1', TEXT_MEMBERS), ...rows('1.3', ['frame', 'in']) },
  context: { ...rows('1.1', ['from', 'kind', 'class', 'required', 'provides']), ...rows('1.1', TEXT_MEMBERS), max: '1.2' },
  contextFrom: { parent: '1.1' },
  contextKind: { viewCut: '1.1', ...rows('1.2', ['level', 'joins']) },
  // A flex case's context binds `handedness` or a context the definition declares.
  flexContext: { handedness: '1.0', declared: '1.1' },
};
// An input type's row name. The load checks have already rejected any other type.
// The release table for a document's own members.
const docRows = (d) => (d.kind === 'package' ? 'package' : 'member');
const inputTypeName = (t) => (typeof t === 'string' ? t : `{${Object.keys(t)[0]}}`);
const esc = (s) => String(s).replaceAll('~', '~0').replaceAll('/', '~1');
const seg = (base, k) => `${base}/${esc(k)}`;
// Calls see(release, kind, name, where, path) for every construct a lowered document uses; the release
// is undefined when no table lists the construct.
function uses(d, see) {
  // A name that is not a string has no row.
  const use = (kind, name, where, path) => see(typeof name === 'string' ? own(SINCE[kind], name) : undefined, kind, name, where, path);
  for (const k of Object.keys(d)) use(docRows(d), k, 'document', seg('', k));
  if (isPlainObject(d.interface)) for (const k of Object.keys(d.interface)) use('interface', k, 'interface', seg('/interface', k));
  for (const [id, inp] of Object.entries(d.inputs || {})) use('inputType', inputTypeName(inp.type), `inputs.${id}`, `${seg('/inputs', id)}/type`);
  for (const [n, c] of Object.entries(d.context || {})) {
    const cp = seg('/context', n);
    for (const k of Object.keys(c)) use('context', k, `context.${n}`, seg(cp, k));
    if (c.from !== undefined) use('contextFrom', c.from, `context.${n}`, `${cp}/from`);
    if (c.kind !== undefined) use('contextKind', c.kind, `context.${n}`, `${cp}/kind`);
  }
  // No type of an earlier release than 1.2 is a frame, so one written as an expression is 1.2 (Annex C item 149).
  const frame = (f, where, ptr) => { if (isMap(f)) for (const k of Object.keys(f)) use('frame', k, where, seg(ptr, k)); else if (f !== undefined) use('form', 'frameExpression', where, ptr); };
  for (const [n, x] of Object.entries(d.datums || {})) {
    const dp = seg('/datums', n);
    for (const k of Object.keys(x)) use('datum', k, `datums.${n}`, seg(dp, k));
    frame(x.frame, `datums.${n}.frame`, `${dp}/frame`);
  }
  for (const [n, p] of Object.entries(d.interface?.ports || {})) frame(p.frame, `interface.ports.${n}.frame`, `${seg('/interface/ports', n)}/frame`);
  for (const [n, e] of Object.entries(d.interface?.envelopes || {})) frame(e.at, `interface.envelopes.${n}.at`, `${seg('/interface/envelopes', n)}/at`);
  for (const [i, c] of (d.flex || []).entries()) for (const n of Object.keys(c.context || {})) {
    const declared = isPlainObject(d.context) && Object.hasOwn(d.context, n);
    const row = n === 'handedness' ? 'handedness' : declared ? 'declared' : undefined;
    see(row && SINCE.flexContext[row], 'flex context', n, `flex[${i}].context`, seg(`/flex/${i}/context`, n));
  }
  const ops = (x, inRepeat, where, ptr) => {
    if (Array.isArray(x)) return x.forEach((o, i) => ops(o, inRepeat, `${where}[${i}]`, `${ptr}/${i}`));
    if (!isPlainObject(x)) return;
    use('op', x.op, where, `${ptr}/op`);
    for (const k of Object.keys(x)) see(own(own(OPS, x.op)?.members, k), `${x.op} member`, k, where, seg(ptr, k));
    frame(x.at, `${where}.at`, `${ptr}/at`);
    if (inRepeat && x.op === 'use' && x.shared) use('form', 'sharedUseInRepeat', where, `${ptr}/shared`);
    if (inRepeat && x.op === 'element') use('form', 'elementInRepeat', where, `${ptr}/op`);
    const inner = inRepeat || x.op === 'repeat';
    for (const k of ['profile', 'body', 'ops']) if (x[k] !== undefined) ops(x[k], inner, `${where}.${k}`, `${ptr}/${k}`);
    for (const [c, v] of Object.entries(x.cases || {})) ops(v, inner, `${where}.cases.${c}`, seg(`${ptr}/cases`, c));
    if (x.op === 'element') reps(x.representations || [], inner, `${where}.representations`, `${ptr}/representations`);
  };
  const reps = (list, inRepeat, where, ptr) => list.forEach((r, i) => {
    const rp = `${ptr}/${i}`;
    for (const k of Object.keys(r)) use('representation', k, `${where}[${i}]`, seg(rp, k));
    use('identifier', r.identifier, `${where}[${i}].identifier`, `${rp}/identifier`);
    ops(r.ops || [], inRepeat, `${where}[${i}].ops`, `${rp}/ops`);
  });
  reps(d.representations || [], false, 'representations', '/representations');
  for (const [n, e] of Object.entries(d.interface?.envelopes || {})) ops(e.profile, false, `interface.envelopes.${n}.profile`, `${seg('/interface/envelopes', n)}/profile`);
  for (const [n, v] of Object.entries(d.interface?.voids || {})) ops(v, false, `interface.voids.${n}`, seg('/interface/voids', n));
  const visit = (n, where, ptr) => {
    use('builtin', n.op, where, ptr);
    if (n.op === 'ref' && n.args.length > 1) use('form', 'fieldPath', where, ptr);
    if (n.op !== 'lit') for (const a of n.args) if (typeof a !== 'string') visit(a, where, ptr);
  };
  const walk = (x, where, ptr) => {
    if (isAstNode(x)) return visit(x, where, ptr);
    if (x && typeof x === 'object') for (const [k, v] of Object.entries(x)) walk(v, under(x, where, k), seg(ptr, k));
  };
  for (const [k, v] of Object.entries(d)) if (WALKED.includes(k)) walk(v, k, seg('', k));
}
// The release check: a construct no table lists, or one of a later release than the document
// declares, is a load error. Returns the lint warning for a document that declares a later release
// than its constructs need.
function releaseCheck(d) {
  if (!Object.hasOwn(d, 'language')) return [];
  const declared = LANGUAGES.indexOf(d.language);
  let needed = 0;
  uses(d, (since, kind, name, where, path) => {
    if (since === undefined) throw Object.assign(new Error(`${where}: ${kind} ${typeof name === 'string' ? name : JSON.stringify(name)} is in no release`), { code: 'load', path });
    const i = releaseIndex(since);
    if (i > declared) throw Object.assign(new Error(`${where}: ${kind} ${name} needs ifcx-param/${since}`), { code: 'load', path });
    if (i > needed) needed = i;
  });
  return needed < declared ? [`declares ${d.language}; its constructs need only ifcx-param/${RELEASES[needed]}`] : [];
}
// Whether a document that declares this language may use a construct of this release. A language
// this loader does not implement allows everything: that error belongs to the document's own load.
export function releaseAllows(language, release) {
  const declared = LANGUAGES.indexOf(language);
  return declared < 0 || releaseIndex(release) <= declared;
}
// Load rules on a lowered document that the lowering itself does not enforce.
// The pointer of each `targetView` whose baked child name could not be stored or be taken twice
// (hashes-records.md, Material partition; Annex C item 151): a view with a `/`, or one that is another
// entry's view, a dot and an id, as the name of a part of that entry is. The entries of an `element` are
// those of a node of its own.
export function childNameErrors(d) {
  const all = everyEntry(d);
  const key = (element, r, view) => JSON.stringify([element, r?.identifier, view]);
  const known = new Set(all.map(({ entry, element }) => key(element, entry, entry?.targetView)));
  return all.flatMap(({ entry, path, element }) => {
    if (typeof entry?.targetView !== 'string') return [];
    const [, view, part] = /^(.*)\.([^.]*)$/su.exec(entry.targetView) ?? [];
    return entry.targetView.includes('/') || (isId(part) && known.has(key(element, entry, view))) ? [`${path}/targetView`] : [];
  });
}
// The members of a context declaration past `from` and `kind` (spec/context.md, Declaration).
export function contextDeclaration(c, where, enums) {
  const host = Object.hasOwn(c, 'from');
  if (Object.hasOwn(c, 'required') && typeof c.required !== 'boolean') throw new Error(`${where}.required is not a boolean`);
  if (Object.hasOwn(c, 'class')) {
    if (!host) throw new Error(`${where}: only a parent has a class`);
    if (!Array.isArray(c.class) || !c.class.length || c.class.some((x) => typeof x !== 'string') || new Set(c.class).size !== c.class.length) throw new Error(`${where}.class is a list of distinct classes`);
  }
  if (Object.hasOwn(c, 'provides') && !isPlainObject(c.provides)) throw new Error(`${where}.provides is a map of field to a declaration`);
  for (const [f, x] of Object.entries(c.provides || {})) {
    const at = `${where}.provides.${f}`;
    if (!isId(f) || !isPlainObject(x)) throw new Error(`${at} is not an object under an id`);
    closed(x, ['type', 'from'], at);
    const t = x.type;
    if (!(typeof t === 'string' ? Object.hasOwn(VALUE_TYPES, t) : isPlainObject(t) && Object.keys(t).join() === 'enum' && Object.hasOwn(enums, t.enum))) throw new Error(`${at}: ${JSON.stringify(t)} is not a value type`);
    if (c.kind === 'viewCut' && (f !== 'height' || t !== 'length')) throw new Error(`${at}: a viewCut provides only height, a length`);
    if (!Object.hasOwn(x, 'from')) continue;
    if (c.kind === 'viewCut') throw new Error(`${at}.from: the project gives the height of a viewCut`);
    if (!isPlainObject(x.from) || !Object.keys(x.from).length) throw new Error(`${at}.from names an output, an attribute or both`);
    closed(x.from, ['output', 'attribute'], `${at}.from`);
    for (const [k, v] of Object.entries(x.from)) if (typeof v !== 'string' || !v) throw new Error(`${at}.from.${k} is not a name`);
  }
}
function loadChecks(d, checkNames, checkFields) {
  for (const at of childNameErrors(d)) throw new Error(`${at} gives a baked child name with a / or that of a part of another entry`);
  // A context declaration is an object with exactly one of `from` and `kind`, a string;
  // `handedness` is reserved. `flex` is a list.
  if (Object.hasOwn(d, 'context') && !isPlainObject(d.context)) throw new Error('context is a map of context name to a declaration');
  for (const [n, c] of Object.entries(d.context || {})) {
    if (n === 'handedness') throw new Error('context handedness is reserved');
    if (!isPlainObject(c)) throw new Error(`context.${n} is not an object`);
    const source = ['from', 'kind'].filter((k) => Object.hasOwn(c, k));
    if (source.length !== 1 || typeof c[source[0]] !== 'string') throw new Error(`context.${n} needs exactly one of from and kind, a string`);
    contextDeclaration(c, `context.${n}`, d.enums || {});
  }
  if (Object.hasOwn(d, 'flex') && !Array.isArray(d.flex)) throw new Error('flex is a list of cases');
  // `form` and `kind` take their listed values; a package is canonical and names its definition;
  // `licence` and `outputGrant` are never null.
  if (Object.hasOwn(d, 'form') && !['source', 'canonical'].includes(d.form)) throw new Error('form is source or canonical: ' + d.form);
  if (Object.hasOwn(d, 'kind') && !['definition', 'package'].includes(d.kind)) throw new Error('kind is definition or package: ' + d.kind);
  if (d.kind === 'package' && (d.form === 'source' || !Object.hasOwn(d, 'for'))) throw new Error('a package is canonical and has for');
  for (const k of ['licence', 'outputGrant']) if (d[k] === null) throw new Error(`${k} is null`);
  if (Object.hasOwn(d, 'id') && !DOC_ID.test(d.id)) throw new Error('id does not match the id grammar: ' + d.id);
  if (Object.hasOwn(d, 'version') && !SEMVER.test(d.version)) throw new Error('version is not semantic versioning 2.0.0: ' + d.version);
  if (Object.hasOwn(d, 'uri')) https(d.uri, 'uri');
  if (Object.hasOwn(d, 'classification') && !(Array.isArray(d.classification) && d.classification.every(isPlainObject))) throw new Error('classification is a list of entries');
  for (const [i, c] of (d.classification || []).entries()) {
    closed(c, ['system', 'code', 'version', 'uri'], `classification[${i}]`);
    if (typeof c.system !== 'string' || typeof c.code !== 'string') throw new Error(`classification[${i}] needs system and code`);
    if (Object.hasOwn(c, 'uri')) https(c.uri, `classification[${i}].uri`);
  }
  // A package's accessories: id to {input, label?}. packageErrors in packages.mjs checks the columns
  // that name them. Whether `input` names a boolean, type-scoped input of the `for` definition needs
  // that definition, which the loader does not have; catalogErrors checks it.
  if (Object.hasOwn(d, 'accessories') && !isPlainObject(d.accessories)) throw new Error('accessories is a map of accessory id to an accessory');
  for (const [id, a] of Object.entries(d.accessories || {})) {
    if (!isId(id) || !isPlainObject(a)) throw new Error(`accessories.${id} is not an object under an id`);
    closed(a, ['input', 'label'], `accessories.${id}`);
    if (!isId(a.input)) throw new Error(`accessories.${id} needs an input id`);
    const t = a.label;
    if (t !== undefined && !(isPlainObject(t) && Object.keys(t).length && Object.entries(t).every(([k, v]) => LANG.test(k) && typeof v === 'string'))) {
      throw new Error(`accessories.${id}.label is localised text`);
    }
  }
  if (Object.hasOwn(d, 'enums') && !isPlainObject(d.enums)) throw new Error('enums is a map of enum name to a member list');
  const enums = d.enums || {};
  for (const [name, members] of Object.entries(enums)) {
    if (!Array.isArray(members)) throw new Error(`enums.${name} is a list of members`);
    for (const m of members) {
      if (!isPlainObject(m) || typeof m.id !== 'string') throw new Error(`a member of enums.${name} has no id`);
      closed(m, ['id', 'code', ...TEXT_MEMBERS], `enums.${name}`);
      if (!isId(m.id)) throw new Error(`enum member id ${JSON.stringify(m.id)} of ${name} does not match the id grammar`);
    }
  }
  // The shared namespace: one name, one declaration; `handedness` is reserved, `true` and `false` are literals.
  const shared = new Set();
  for (const n of ['inputs', 'derived', 'tables', 'enums', 'datums', 'context'].flatMap((m) => (isPlainObject(d[m]) ? Object.keys(d[m]) : []))) {
    if (shared.has(n) || n === 'handedness' || BOOL_LITERALS.has(n)) throw new Error(`${n} is declared twice or reserved in the shared namespace`);
    shared.add(n);
  }
  for (const [id, inp] of Object.entries(d.inputs || {})) {
    if (!isId(id)) throw new Error(`input id ${JSON.stringify(id)} does not match the id grammar`);
    if (!Object.hasOwn(inp, 'default') && inp.optional !== true) throw new Error(`inputs.${id} has no default and is not optional`);
    closed(inp, INPUT_MEMBERS, `inputs.${id}`);
    const t = inp.type;
    const known = typeof t === 'string' ? !t.startsWith('{') && Object.hasOwn(SINCE.inputType, t)
      : isPlainObject(t) && ((Object.keys(t).join() === 'enum' && Object.hasOwn(enums, t.enum)) || Object.keys(t).join() === 'slot');
    if (!known) throw new Error(`inputs.${id}: unknown input type ${JSON.stringify(t)}`);
    // Default, range and step literals have the input's type. Only quantity and integer inputs
    // take a range (two bounds) or a step; an angle's range and step all use `deg` or none does.
    // These literals take a unit their type lists (types-numerics.md, Units of an input's literals).
    const stepped = ordered(t);
    if (!stepped && (Object.hasOwn(inp, 'range') || Object.hasOwn(inp, 'step'))) throw new Error(`inputs.${id}: range and step need a quantity or integer input`);
    if (Object.hasOwn(inp, 'range') && !(Array.isArray(inp.range) && inp.range.length === 2)) throw new Error(`inputs.${id}: range is a list of two bounds`);
    const bounds = [...(inp.range || []), ...(Object.hasOwn(inp, 'step') ? [inp.step] : [])];
    const fits = (b) => inputLiteral(t, b, enums);
    // `null` is a literal of no type, so a null default is a load error like any other mistyped one.
    const literals = { 'range[0]': inp.range?.[0], 'range[1]': inp.range?.[1], step: inp.step, default: inp.default };
    for (const [member, b] of Object.entries(literals)) {
      if (b !== undefined && (b === null || !fits(b))) throw new Error(`inputs.${id}.${member} is not a literal of the input's type`);
    }
    if (Object.hasOwn(inp, 'step') && !(si(inp.step) > 0)) throw new Error(`inputs.${id}: step must be positive`);
    if (new Set(bounds.map((b) => b?.u === 'deg')).size > 1) throw new Error(`inputs.${id}: range and step mix deg with another angle unit`);
    // Range bounds are inclusive. A reversed range, or a default outside the range or off the step, is a load error.
    if (inp.range && si(inp.range[0]) > si(inp.range[1])) throw new Error(`inputs.${id}: range is reversed`);
    const why = stepped && inp.default != null ? rangeStepError(inp, si(inp.default)) : null;
    if (why) throw new Error(`inputs.${id}: default ${why === 'range' ? 'outside its range' : 'off its step'}`);
    if (inp.schedulable && !Object.hasOwn(inp, 'uri')) throw new Error(`inputs.${id}: a schedulable input needs a uri`);
    if (Object.hasOwn(inp, 'uri')) https(inp.uri, `inputs.${id}.uri`);
    if (isPlainObject(inp.default) && Object.hasOwn(inp.default, 'uri')) https(inp.default.uri, `inputs.${id}.default.uri`);
  }
  // A value type: a name in the value-type table, or an enum of this document. A package names
  // its definition's enums, which it does not carry, so there any enum name passes.
  const valueType = (t, where) => {
    const ok = typeof t === 'string' ? Object.hasOwn(VALUE_TYPES, t)
      : isPlainObject(t) && Object.keys(t).join() === 'enum' && (d.kind === 'package' || Object.hasOwn(enums, t.enum));
    if (!ok) throw new Error(`${where}: ${JSON.stringify(t)} is not a value type`);
  };
  for (const [where, m] of [['derived', d.derived], ['interface.outputs', d.interface?.outputs]]) {
    for (const [id, e] of Object.entries(m || {})) { closed(e, ['type', 'expr', ...TEXT_MEMBERS], `${where}.${id}`); valueType(e.type, `${where}.${id}`); }
  }
  for (const [id, a] of Object.entries(d.interface?.anchors || {})) closed(a, ['point', ...TEXT_MEMBERS], `interface.anchors.${id}`);
  // A lookup or property column has a value type; an input column takes its input's type, and any
  // other column states one only optionally. A property column names its property and that one's URI.
  const columns = [['columns', d.columns], ...Object.entries(d.tables || {}).map(([t, x]) => [`tables.${t}.columns`, x.columns])];
  for (const [where, cols] of columns) for (const [id, c] of Object.entries(cols || {})) {
    if (Object.hasOwn(c, 'type') || c.role === 'lookup' || c.role === 'property') valueType(c.type, `${where}.${id}`);
    if (c.role !== 'property') continue;
    if (typeof c.property !== 'string') throw new Error(`${where}.${id}: a property column needs a property`);
    https(c.uri, `${where}.${id}.uri`);
  }
  // The other rules of tables and of a package by itself: roles, cells, unique keys and limitTable.
  const [bad] = d.kind === 'package' ? packageErrors(d) : inlineTableErrors(d);
  if (bad) throw Object.assign(new Error(`${bad.path}: ${bad.what}`), { code: bad.code });
  for (const [id, c] of Object.entries(d.checks || {})) closed(c, ['expr', 'severity', 'message', ...TEXT_MEMBERS], `checks.${id}`);
  for (const [id, p] of Object.entries(d.interface?.ports || {})) {
    closed(p, PORT_MEMBERS, `interface.ports.${id}`);
    for (const m of ['frame', 'domain', 'flow']) if (!Object.hasOwn(p, m)) throw new Error(`interface.ports.${id} needs ${m}`);
    if (!Object.hasOwn(p, 'size') && p.domain !== 'CABLE') throw new Error(`interface.ports.${id} needs size unless its domain is CABLE`);
    if (Object.hasOwn(p, 'height') && !Object.hasOwn(p, 'size')) throw new Error(`interface.ports.${id} has a height and no size`);
    const types = propExpr(p.connectionTypes);
    if (types?.op === 'list') types.args.forEach((a, i) => { if (isLitOf(a, (v) => typeof v === 'string')) https(a.args[0], `interface.ports.${id}.connectionTypes[${i}]`); });
  }
  for (const { code, path, message } of [...portErrors(d), ...ifcPropertyErrors(d), ...displayUnitErrors(d)]) throw Object.assign(new Error(`${path} ${message} (${code})`), { code });
  for (const [id, e] of Object.entries(d.interface?.envelopes || {})) {
    const kind = own(ENVELOPE_KINDS, e.kind);
    if (!kind) throw new Error(`interface.envelopes.${id}: unknown kind ${e.kind}`);
    if (e.op !== kind.op) throw new Error(`interface.envelopes.${id}: a ${e.kind} envelope is one ${kind.op} op`);
    closed(e, ['kind', 'op', 'id', ...kind.members, 'when', 'at', ...TEXT_MEMBERS], `interface.envelopes.${id}`);
    if (e.kind === 'cutOut' && Object.keys(d.interface.voids ?? {}).length) throw new Error(`interface.envelopes.${id}: a cutOut beside interface.voids`);
    if (e.kind === 'cutOut' && e.profile?.op !== 'circle') throw new Error(`interface.envelopes.${id}: a cutOut is an extrude of a circle`);
  }
  for (const { path, what } of voidErrors(d)) throw new Error(`${path}: ${what}`);
  for (const [i, c] of (d.flex || []).entries()) {
    if (!isPlainObject(c) || !isPlainObject(c.values) || !isPlainObject(c.expect) || (Object.hasOwn(c, 'context') && !isPlainObject(c.context))) {
      throw new Error(`flex[${i}] is an object with values and expect, and context when present, as objects`);
    }
    closed(c, ['values', 'context', 'expect', ...TEXT_MEMBERS], `flex[${i}]`);
    closed(c.expect, ['derived', 'checks', 'ports', 'properties', 'error', 'geometry'], `flex[${i}].expect`);
  }
  if (d.ifc) { closed(d.ifc, ['type', 'occurrence'], 'ifc'); for (const node of ['type', 'occurrence']) checkIfc(d.ifc[node], node, d, d.class, `ifc.${node}`); }
  // Every AST: no field path on an input, a derived value, a table, an enum, a datum, `handedness`
  // or a repeat index in its repeat's key and body (field paths on a layerSet or profileSet input
  // and on a lambda variable are pending); lookup only on a lookup table; element ifc attributes.
  const pending = (t) => t === 'layerSet' || t === 'profileSet';
  const names = new Set([...Object.entries(d.inputs || {}).filter(([, x]) => !pending(x?.type)).map(([k]) => k),
    ...Object.keys(d.derived || {}), ...Object.keys(d.tables || {}), ...Object.keys(enums), ...Object.keys(d.datums || {}), 'handedness']);
  // `fieldless` holds the names in scope that cannot take a field: a repeat index joins it in its
  // repeat's key and body, and a lambda variable, which shadows any name, leaves it in its body.
  // `scope` holds every name a ref may read (lowering rule 5): the shared namespace but enums,
  // `handedness`, a repeat index in its repeat's key and body, and a lambda variable in its body.
  // A lambda is allowed only as a direct argument of `map`; one as a lambda's body is pending and loads.
  const declared = new Set([...shared].filter((n) => !Object.hasOwn(enums, n))).add('handedness');
  const visitAst = (n, fieldless, scope, parent, depth = 1) => {
    if (depth > AST_DEPTH) throw tooDeep();
    if (checkNames && n.op === 'ref' && !scope.has(n.args[0])) throw new Error(`name ${n.args[0]} is not declared or bound here`);
    // A context is read by its fields, and by its name in isBound alone (spec/context.md, Fields).
    if (checkFields && n.op === 'ref' && Object.hasOwn(d.context || {}, n.args[0]) && !scope.has(`lambda ${n.args[0]}`)) {
      const [name, field, ...rest] = n.args;
      // That of `joins` (1.2) is a list.
      if (field === undefined && parent !== 'isBound' && d.context[name].kind !== 'joins') throw new Error(`${name} is a context, and not a value`);
      if (field !== undefined && !Object.hasOwn(d.context[name].provides || {}, field)) throw new Error(`${name} provides no ${field}`);
      if (rest.length) throw new Error(`${name}.${field} has no field ${rest[0]}`);
    }
    if (n.op === 'ref' && n.args.length > 1 && fieldless.has(n.args[0])) throw new Error(`${n.args[0]} has no field ${n.args[1]}; only a context has fields`);
    if (n.op === 'lambda' && parent !== 'map' && parent !== 'lambda') throw new Error('a lambda is allowed only as an argument of map');
    // Enum names are not in `scope`, so one there is a lambda variable, which shadows the enum:
    // text cannot write this member (rule 5.1).
    if (n.op === 'lit' && isPlainObject(n.args[0]) && scope.has(n.args[0].enum) && Object.hasOwn(enums, n.args[0].enum)) throw new Error(`a member of the enum ${n.args[0].enum} inside a lambda whose variable is ${n.args[0].enum}`);
    if (n.op === 'lookup') {
      const t = own(d.tables, n.args[0].args[0]);
      if (!t || t.catalog) throw new Error(`lookup on ${n.args[0].args[0]}, which is not a lookup table`);
      // On an inline table: a lookup column, one key per key column, and one numeric key column for nearest and range.
      const col = (c) => own(t.columns, c);
      if (t.columns && col(n.args[2].args[0])?.role !== 'lookup') throw new Error(`lookup reads ${n.args[2].args[0]}, which is not a lookup column`);
      if (t.columns && Array.isArray(t.keys) && t.keys.some((k) => col(k) && col(k).role !== 'lookup')) throw new Error('lookup reads a key column that is not a lookup column');
      if (Array.isArray(t.keys) && n.args[1].args.length !== t.keys.length) throw new Error('lookup takes one key value per key column');
      if (t.columns && n.args[3].args[0] !== 'exact' && !(t.keys?.length === 1 && ordered(col(t.keys[0])?.type))) throw new Error('nearest and range need one numeric key column');
    }
    const inner = n.op === 'lambda' ? new Set([...fieldless].filter((x) => x !== n.args[0])) : fieldless;
    const innerScope = n.op === 'lambda' ? new Set([...scope, n.args[0], `lambda ${n.args[0]}`]) : scope;
    if (n.op !== 'lit') for (const a of n.args) if (typeof a !== 'string') visitAst(a, inner, innerScope, n.op, depth + 1);
  };
  const opIds = new Set(); const opOf = {};
  // `keyless`: inside the body of a repeat with no key, where a use or element is a load error.
  const walk = (x, fieldless, scope, keyless = false) => {
    if (isAstNode(x)) return visitAst(x, fieldless, scope);
    if (Array.isArray(x)) return x.forEach((v) => walk(v, fieldless, scope, keyless));
    if (!isPlainObject(x)) return;
    if (typeof x.op === 'string' && Object.hasOwn(OPS, x.op)) {
      // The members of these two maps are ids (wire-schemas.md, Unknown members).
      const [idMap, names] = x.op === 'use' ? ['values', x.values] : x.op === 'switch' ? ['cases', x.cases] : [];
      for (const k of Object.keys(names ?? {})) if (!isId(k)) throw new Error(`${JSON.stringify(k)} in the ${idMap} of ${x.op} ${x.id ?? ''} is outside the id grammar`);
      if ((x.op === 'use' || x.op === 'element') && typeof x.id !== 'string') throw new Error(`a ${x.op} op needs an id`);
      if (x.op === 'element' && typeof x.class !== 'string') throw new Error(`the element ${x.id} needs a class`);
      if (x.op === 'use' && Object.hasOwn(x, 'ref') === Object.hasOwn(x, 'slot')) throw new Error(`use ${x.id} takes exactly one of ref and slot`);
      if (x.op === 'use' && Object.hasOwn(x, 'context')) {
        const host = (n) => own(d.context, n)?.from === 'parent';
        if (!Array.isArray(x.context) || x.context.some((n) => !host(n)) || new Set(x.context).size !== x.context.length) throw new Error(`the context of use ${x.id} lists hosts that the definition declares, each once`);
      }
      if (keyless && (x.op === 'use' || x.op === 'element')) throw new Error('a repeat whose body holds a use or element needs a key');
      if (x.op === 'repeat' && (x.index === 'handedness' || shared.has(x.index))) throw new Error(`repeat index ${x.index} is a name of the shared namespace`);
      if (x.op === 'repeat' && Object.hasOwn(x, 'index')) {
        if (typeof x.index !== 'string') throw new Error(`expected a repeat index name, got ${JSON.stringify(x.index)}`);
        identifier(x.index, 'a repeat index name');
        // Past the shared namespace, a name in scope is an enclosing repeat's index (Annex C item 46).
        if (scope.has(x.index)) throw new Error(`repeat index ${x.index} equals an enclosing repeat's`);
      }
      // No builtin takes or gives a material, so one is a bare input name (Annex C item 147); a field
      // of a layer set (v1.2) is typed by its own release.
      if (Object.hasOwn(x, 'material') && !(x.material?.op === 'ref' && (x.material.args.length > 1 || own(d.inputs, x.material.args[0])?.type === 'material'))) {
        throw new Error(`the material of ${x.op} ${x.id ?? ''} is not a bare reference to a material input`);
      }
      if (Object.hasOwn(x, 'part') && !Object.hasOwn(x, 'material') && Object.hasOwn(OPS[x.op].members, 'part')) throw new Error(`the ${x.op} ${x.id ?? ''} has a part and no material`);
      if (Object.hasOwn(x, 'id')) {
        if (!isId(x.id) || opIds.has(x.id)) throw new Error(`op id ${JSON.stringify(x.id)} is outside the id grammar or not unique`);
        opIds.add(x.id); if (Array.isArray(x.of)) opOf[x.id] = x.of;
      }
    }
    if (x.op === 'element' && x.ifc) checkIfc(x.ifc, 'occurrence', { ...d, indices: new Set([...scope].filter((n) => !declared.has(n))) }, x.class, `element ${x.id} ifc`);
    const indexed = x.op === 'repeat' && typeof x.index === 'string';
    const inner = indexed ? new Set([...fieldless, x.index]) : fieldless;
    const innerScope = indexed ? new Set([...scope, x.index]) : scope;
    const innerKeyless = keyless || (x.op === 'repeat' && !Object.hasOwn(x, 'key'));
    for (const [k, v] of Object.entries(x)) {
      const own = k === 'key' || k === 'body';
      walk(v, own ? inner : fieldless, own ? innerScope : scope, k === 'body' ? innerKeyless : keyless);
    }
  };
  for (const [k, v] of Object.entries(d)) if (WALKED.includes(k)) walk(v, names, declared);
  // No cycle among derived values or among op references.
  acyclic(derivedReads(d), 'derived');
  // No cycle among datums, alone or through derived values.
  acyclic(nameReads(d), 'datum');
  // One form a datum, its names, parallel planes, and no datum in the slot of another axis.
  for (const { path, why } of datumErrors(d)) throw new Error(`${path}: ${why}`);
  // Check the release before resolving op references. A placement in
  // 1.0 is an error even if its targets are missing or form a cycle.
  const warnings = releaseCheck(d);
  acyclic(opOf, 'op');
  for (const at of misplacedElements(d)) throw new Error(`${at}: an element stands only in a Body entry`);
  // What an `of` may name.
  for (const { path, why } of ofErrors(d)) throw new Error(`${path}: ${why}`);
  // Only a `place` or `mirror` (1.1) draws what `emit: false` hides (Annex C item 126).
  for (const at of hiddenSharedUses(d)) throw new Error(`${at}: emit false hides a shared use, which no place or mirror draws`);
  // `ifc.type` reads no instance-scoped input and no context, directly or through derived values and datums.
  const instance = instanceRead(d, d.ifc?.type);
  if (instance !== undefined) throw new Error(`ifc.type reads ${instance}, which is instance-scoped or a context`);
  if (d.language) checkCurves(d);
  return warnings;
}
// `checkNames: false` skips the rule 5 check that every name is declared or bound; only the
// self-test, whose fixtures name undeclared inputs freely, turns it off.
// `checkFields: false` leaves the fields of a context path unread, for the vectors of the lowering itself.
export function lower(doc, { checkNames = true, checkFields = true } = {}) {
  if (jsonDepth(doc) > DOCUMENT_DEPTH) throw coded('limitJsonDepth', `document nesting deeper than ${DOCUMENT_DEPTH}`);
  boundNames(doc);
  const enums = doc.enums || {};
  let count = 0;
  // A typed enum literal names a member the document declares, as the expression text `Name.member` must.
  const checkEnumLit = (v, where) => {
    if (isTypedLiteral(v) && 'enum' in v && !(Object.hasOwn(enums, v.enum) && Array.isArray(enums[v.enum]) && enums[v.enum].some((m) => (typeof m === 'string' ? m : m?.id) === v.member))) throw new Error(`enum member ${v.member} is not declared by enum ${v.enum}: ${where}`);
  };
  // A JSON number is an integer literal when it is a safe integer, otherwise a dimensionless quantity.
  const scalar = (v, where) => {
    if (isExpressionText(v)) { count++; return new Parser(v, enums).parse(); }
    if (isTypedLiteral(v)) { checkEnumLit(v, where); return 'q' in v ? litQuantity(v) : ast('lit', v); }
    if (typeof v === 'number' && !Number.isFinite(v)) throw new Error('a JSON number that is not a finite binary64');
    if (typeof v === 'number') return Number.isSafeInteger(v) ? ast('lit', norm(v)) : ast('lit', norm(v), {});
    return ast('lit', typeof v === 'string' ? nfc(v) : v);
  };
  // A node as written, its strings in NFC and its enum members declared. No argument is lowered: one
  // that is a node must be written as one.
  const node = (x, where) => {
    checkAst(x);
    if (x.op === 'lit' && x.args.length === 1) checkEnumLit(x.args[0], where);
    return childNodes(x).length ? { op: x.op, args: x.args.map((a) => (isAstNode(a) ? node(a, where) : a)) } : nfcDeep(x);
  };
  const expr = (x, where) => {
    if (x === null) throw new Error(`null in an expression position: ${where}`);
    if (isAstNode(x)) return node(x, where);
    if (isMap(x)) throw new Error(`an object in an expression position: ${where}`);
    // A canonical document holds only AST nodes in expression positions.
    if (doc.form === 'canonical') throw new Error(`expression text or a literal in an expression position of a canonical document: ${where}`);
    if (Array.isArray(x)) return ast('list', ...x.map((v) => expr(v, where)));
    return scalar(x, where);
  };
  const shaped = (x, shape, where) => {
    if (!isPlainObject(x)) throw new Error(`expected an object at ${where}`);
    return Object.fromEntries(Object.entries(x).map(([k, v]) => [k, at(v, Object.hasOwn(shape, k) ? shape[k] : Object.hasOwn(TEXT, k) ? TEXT[k] : 'E', `${where}.${k}`)]));
  };
  // An object that holds an expression as its `expr`, with each of `required`.
  const guarded = (x, required, where) => {
    for (const k of required) if (!Object.hasOwn(x, k)) throw new Error(`${where} needs ${k}`);
    return shaped(x, { displayUnit: 'S', ifcProperty: 'S' }, where);
  };
  const at = (x, kind, where) => {
    if (kind === 'L') return checkLiteral(x, where);
    if (kind === 'S') return checkStructural(x, where);
    if (kind === 'E') return expr(x, where);
    // A use op's `values` and `properties` are id maps, never one expression for the whole map, so
    // keys `q` and `u`, or `enum` and `member`, are ids. A property is an expression, or
    // {expr, displayUnit, when, ifcProperty} when it states one of the last three.
    if (kind === 'ids' || kind === 'props') {
      if (!isPlainObject(x) || isAstNode(x)) throw new Error(`${where} is a map`);
      const prop = (v, w) => (isMap(v) ? guarded(closed(v, ['expr', 'displayUnit', 'when', 'ifcProperty'], w), ['expr'], w) : expr(v, w));
      return Object.fromEntries(Object.entries(x).map(([k, v]) => [k, (kind === 'props' ? prop : expr)(v, `${where}.${k}`)]));
    }
    if (kind === 'guarded') return isMap(x) ? guarded(closed(x, ['expr', 'when'], where), ['expr', 'when'], where) : expr(x, where);
    if (kind.object) {
      if (!isMap(x)) return expr(x, where);
      // A frame, its `rotate` or a mirror plane written as an object, in every release: its listed
      // members only (the release of `rotate` is left to the release check), a plane exactly one of
      // x, y, z.
      closed(x, Object.keys(kind.object), where);
      if (kind === MIRROR_PLANE && Object.keys(x).length !== 1) throw new Error(`${where}: a mirror plane has one of x, y, z`);
      return shaped(x, kind.object, where);
    }
    if (kind === 'op') return Array.isArray(x) ? at(x, 'ops', where) : shaped(x, OP, where);
    if (kind === 'ops' || kind === 'reps') {
      if (!Array.isArray(x)) throw new Error(`expected a list at ${where}`);
      return x.map((v, i) => shaped(v, kind === 'ops' ? OP : REPRESENTATION, `${where}[${i}]`));
    }
    if (kind === 'opMap') return at(x, mapOf('op'), where);
    if (kind.map) {
      if (!isPlainObject(x)) throw new Error(`expected an object at ${where}`);
      return Object.fromEntries(Object.entries(x).map(([k, v]) => [k, at(v, kind.map, `${where}.${k}`)]));
    }
    return shaped(x, kind, where);
  };
  // In a document that declares a release, an unknown member is reported by name before any
  // member-kind error, and an unsupported language before both.
  if (Object.hasOwn(doc, 'language')) {
    if (!LANGUAGES.includes(doc.language)) throw new Error(`language ${JSON.stringify(doc.language)} is not a release this loader implements`);
    const listed = SINCE[docRows(doc)];
    for (const k of Object.keys(doc)) if (!Object.hasOwn(listed, k)) throw Object.assign(new Error(`document: member ${k} is in no release`), { code: 'load', path: seg('', k) });
  }
  const out = {};
  for (const [k, v] of Object.entries(doc)) {
    if (Object.hasOwn(ROOT, k)) out[k] = at(v, ROOT[k], k);
    else if (k === 'inputs') {
      if (!isPlainObject(v)) throw new Error('inputs is a map of input id to an input');
      out[k] = Object.fromEntries(Object.entries(v).map(([id, inp]) => {
        if (!isPlainObject(inp)) throw new Error(`inputs.${id} is not an object`);
        if (Object.hasOwn(inp, 'ui') && !isPlainObject(inp.ui)) throw new Error(`inputs.${id}.ui is an object`);
        const copy = nfcDeep(inp);
        for (const f of INPUT_STRUCTURAL) if (Object.hasOwn(inp, f)) copy[f] = checkStructural(inp[f], `inputs.${id}.${f}`);
        for (const f of INPUT_LITERAL) if (Object.hasOwn(inp, f)) copy[f] = checkLiteral(inp[f], `inputs.${id}.${f}`);
        if (inp.ui) copy.ui = Object.fromEntries(Object.entries(inp.ui).map(([uk, uv]) => [uk,
          ['enabled', 'visible'].includes(uk) ? expr(uv, `inputs.${id}.ui.${uk}`) : checkLiteral(uv, `inputs.${id}.ui.${uk}`)]));
        return [id, copy];
      }));
    } else if (k === 'tables') {
      if (!isPlainObject(v)) throw new Error('tables is a map of table name to a table');
      for (const [name, t] of Object.entries(v)) {
        if (!isPlainObject(t)) throw new Error(`tables.${name} is not an object`);
        closed(t, TABLE_MEMBERS, `tables.${name}`);
        for (const f of TABLE_LITERAL) if (Object.hasOwn(t, f)) checkLiteral(t[f], `tables.${name}.${f}`);
        for (const f of TABLE_STRUCTURAL) if (Object.hasOwn(t, f)) checkStructural(t[f], `tables.${name}.${f}`);
        for (const [rid, row] of Object.entries(t.rows || {})) checkLiteral(row, `tables.${name}.rows.${rid}`);
      }
      out[k] = nfcDeep(v);
    } else if (ROOT_LITERAL.includes(k)) out[k] = checkLiteral(v, k);
    // A context declaration is structural, except its literal-only `label` and `description`.
    else if (k === 'context' && isPlainObject(v)) {
      // A declaration that is not an object passes unchanged; the load checks reject it.
      const decl = (n, c) => {
        if (!isPlainObject(c)) return c;
        return Object.fromEntries(Object.entries(c).map(([ck, cv]) => [ck, (Object.hasOwn(TEXT, ck) ? checkLiteral : checkStructural)(cv, `context.${n}.${ck}`)]));
      };
      out[k] = Object.fromEntries(Object.entries(v).map(([n, c]) => [n, decl(n, c)]));
    }
    // Lowering writes every enum member as an object, so a string member and {id} give one document.
    else if (k === 'enums' && isPlainObject(v)) {
      const member = (m) => (typeof m === 'string' ? { id: nfc(m) } : nfcDeep(m));
      out[k] = checkLiteral(Object.fromEntries(Object.entries(v).map(([n, ms]) => [n, Array.isArray(ms) ? ms.map(member) : ms])), k);
    }
    else out[k] = checkStructural(v, k);
  }
  for (const [id, c] of Object.entries(out.checks || {})) if (!['error', 'warning'].includes(c.severity)) throw new Error(`check ${id}: severity must be error or warning`);
  const warnings = loadChecks(out, checkNames, checkFields);
  out.form = 'canonical';
  // limitJsonDepth counts a source document in canonical form (spec/limits.md).
  if (jsonDepth(out) > DOCUMENT_DEPTH) throw coded('limitJsonDepth', `document nesting deeper than ${DOCUMENT_DEPTH}`);
  return { doc: out, count, warnings };
}
