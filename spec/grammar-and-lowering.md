# Text grammar and lowering

Status: draft, M0 deliverable 3 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is the normative text for expression text and for lowering an expression value to its
canonical AST. It replaces the Lowering and Operators sections of the
[spec sketch](../docs/spec-sketch.md#lowering), whose rule numbers it keeps, so "lowering rule 6"
means rule 6 below. [ADR 0003](../docs/adr/0003-expression-language-units-and-geometric-types.md)
records the decisions.

MUST and MUST NOT are used as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in
capitals. Every failure in this file is a *load error* ([Error kinds](../docs/spec-sketch.md#error-kinds)).
Error codes are in the [registry](error-codes.md); a load error that no registry row names carries
the code `load` ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 92). Points the
maintainer decided on 2026-12-07 are listed under [Decisions](#decisions).

**Out of scope.** Which members are expression positions (the sketch's
[Member kinds](../docs/spec-sketch.md#member-kinds)), operand types
([Types and numerics](types-numerics.md), M0 deliverable 4), builtin signatures beyond arity
([Builtin catalogue](builtins.md), deliverable 5), and the unit table
([Units](types-numerics.md#units), deliverable 4). Typing is a separate load step: text that
lowers may still fail typing, as `a < b < c` does.

## Contents

- [Expression values](#expression-values)
- [Notation](#notation)
- [Lexical grammar](#lexical-grammar)
- [Syntactic grammar](#syntactic-grammar)
- [Operators](#operators)
- [Canonical AST](#canonical-ast)
- [Lowering](#lowering)
- [JSON values](#json-values)
- [Test vectors](#test-vectors)
- [Decisions](#decisions)

## Expression values

In a source document, an expression position holds expression text or a JSON value
([Expression forms](../docs/spec-sketch.md#expression-forms)). Expression text is a JSON string
whose first code point is `=`; the *text* is the decoded string after that `=`. JSON escapes of
the document are decoded first, so the member `"= \"=x\""` has the text ` "=x"`, which holds one
string token. Lowering turns the value into one AST node. Two implementations that follow this
file produce the same node, and so the same RFC 8785 bytes and digests.

## Notation

The grammars use the EBNF of [W3C XML 1.0 (Fifth Edition), section 6](https://www.w3.org/TR/xml/#sec-notation):
`::=` defines a symbol, `"x"` is a literal string, `[a-z]` a character class, `A?` optional,
`A*` zero or more, `A+` one or more, `A | B` a choice and `A - B` A but not B. In the lexical
grammar, symbols match code points; in the syntactic grammar, they match tokens.

## Lexical grammar

The text is split into tokens from left to right. At each position, whitespace is skipped, then
the longest token that matches is taken, so `<=` is one token and `2mm` is the same two tokens
as `2 mm`. Whitespace may also stand before the first token and after the last.

```ebnf
Whitespace  ::= (#x20 | #x9 | #xA | #xD)+
Token       ::= Numeral | Name | String | Operator | Punct
Numeral     ::= Digits ("." Digits)?
Digits      ::= [0-9]+
Name        ::= [A-Za-z_] [A-Za-z0-9_]*
String      ::= '"' (Char | Escape)* '"'
Char        ::= [#x20-#x10FFFF] - ('"' | '\')
Escape      ::= '\' (["\/bfnrt] | "u" Hex Hex Hex Hex)
Hex         ::= [0-9A-Fa-f]
Operator    ::= "=>" | "||" | "&&" | "==" | "!=" | "<=" | ">=" | "<" | ">"
              | "+" | "-" | "*" | "/" | "!"
Punct       ::= "(" | ")" | "[" | "]" | "," | "."
```

* **Any other character** outside a string is an error: a lone `=`, `&` or `|`, `;`, `'`, `#`,
  and every whitespace code point other than the four above (U+00A0, U+000C, U+2028 included).
* **Numerals.** `Digits` take every adjacent digit, so `012` is one numeral. A numeral whose
  integer digits start with `0` and have more than one digit is an error (`012`, `00.5`; `0.05`
  is valid). A `.` belongs to the numeral only when a digit follows it; otherwise it is the
  punctuation `.`. So there is no exponent (`1e5` is the numeral `1` and the name `e5`, an error
  under the grammar), no bare fraction (`.5`), no trailing dot (`1.` alone is the numeral `1` and
  a `.` with no field after it, an error) and no sign; a minus is a token of its own (rule 4). A
  name after that `.` is a field of the literal: `1.x` and `1.e5` lower to `get` (rule 5.5),
  which typing then rejects. The leading-zero rule applies to expression text only: the `q` of a
  JSON quantity follows its own pattern ([JSON values](#json-values)), so `{"q": "012", "u": "mm"}`
  is 12 mm.
* **Names** are ASCII. `true` and `false` are names lexically and literals syntactically; no
  other name is reserved, unit names and builtin names included (rules 5 and 6).
* **Strings** use the JSON string syntax of RFC 8259 section 7. A control character U+0000 to
  U+001F inside a string is an error unless escaped; an escape outside the list (`\x41`, `\'`)
  and an unterminated string are errors. `\uD83D\uDE00` decodes to one code point. A string that
  decodes to a lone surrogate is an error. The decoded value is normalised to NFC.
* **Lone surrogates.** Text that holds a lone surrogate anywhere is an error.

## Syntactic grammar

```ebnf
Expr        ::= Lambda | Or
Lambda      ::= Name "=>" Expr
Or          ::= And ("||" And)*
And         ::= Equality ("&&" Equality)*
Equality    ::= Relation (("==" | "!=") Relation)*
Relation    ::= Sum (("<" | ">" | "<=" | ">=") Sum)*
Sum         ::= Product (("+" | "-") Product)*
Product     ::= Unary (("*" | "/") Unary)*
Unary       ::= ("-" | "!") Unary | Postfix
Postfix     ::= Primary ("." Name)*
Primary     ::= Number | String | "true" | "false" | Call | Name | List | "(" Expr ")"
Number      ::= "-"? Numeral Unit?
Unit        ::= UnitName UnitPart*
UnitPart    ::= ("." | "/") UnitName | "/" "(" UnitName ("." UnitName)* ")"
UnitName    ::= Name
Call        ::= Name "(" Args? ")"
List        ::= "[" Args? "]"
Args        ::= Expr ("," Expr)*
```

The whole text MUST match `Expr`; empty text and tokens left over (`a b`, `a)`) are errors.
These rules settle where the grammar alone would allow two parses:

1. **Lambda.** `Lambda` applies when a `Name` token is followed by `=>`. Its left side is one
   name: `(v) => v`, `v.x => v` and `b || v => v` are errors.
2. **Signed numbers.** A `Unary` that begins with `-` followed by a `Numeral` is a signed
   `Number` (lowering rule 4); a `-` after a complete operand is binary: `a -2` is `a - 2`.
3. **Units.** `UnitName` matches only a [named unit](types-numerics.md#named-units)
   (lowering rule 6) that `(` does not follow (rule 4); any other name after a numeral fails (`2 x`, `2 mmx`). Whitespace may
   stand between the numeral and the first `UnitName`, and nowhere else in a `Unit`. A
   `UnitPart` is read only whole, and the `Unit` takes every whole part that follows; a token
   that starts no whole part ends it. So `2 m/a` is `2 m` divided by `a`, and `2 m/s.x` is the
   field `x` of `2 m/s`. The `Unit`'s text MUST be a named or
   [compound unit](types-numerics.md#compound-units): `1 m/s/s`, `1 W/m2.K` and `1 deg/s`
   are errors.
4. **Calls.** A `Name` followed by `(` is a `Call`, whitespace or not, so `foo (a)` is a call.
5. **Literals.** The names `true` and `false` are always the boolean literals.
6. **Trailing commas** are errors: `min(a, b,)`, `[a,]`.

## Operators

Lowest precedence first: `x => y => x` is `x => (y => x)`, `!a == b` is `(!a) == b` and
`a - b - c` is `(a - b) - c`. Parentheses group and add no node.

| Precedence | Operators | Associativity | Release |
|---|---|---|---|
| 1 | `=>` | right | 1.2 ([Builtin catalogue](builtins.md#catalogue)) |
| 2 | `\|\|` | left | 1.0 |
| 3 | `&&` | left | 1.0 |
| 4 | `==`, `!=` | left | 1.0 |
| 5 | `<`, `>`, `<=`, `>=` | left | 1.0 |
| 6 | `+`, `-` | left | 1.0 |
| 7 | `*`, `/` | left | 1.0 |
| 8 | unary `-`, `!` | prefix | 1.0; a `-` before a numeral folds into it first (rule 4), so `-2.x` is a field of `-2` |
| 9 | call on a name, field `.` | postfix | call 1.0; field path 1.1; `.` after a value that is not a name 1.2 |

## Canonical AST

Every node is `{"op": <name>, "args": [...]}` with no other member. The nodes lowering writes:

| Node | `args` |
|---|---|
| `lit` | `[<integer>]`, `[<boolean>]`, `[<string>]`, `[{"enum": <name>, "member": <id>}]`, or `[<double>, <dimension>]` for a quantity |
| `ref` | one or more strings: a name, then each field of a field path |
| `list` | the elements, each a node |
| `neg`, `!` | one operand |
| `+ - * / < <= > >= == != && \|\|` | two operands, left then right; `op` is the symbol |
| a builtin name | the call's arguments, each a node |
| `get` | a node and a field name string (1.2) |
| `lambda` | the variable name string and the body node (1.2) |

A dimension is an object of non-zero integer base-unit exponents (`{"m": 1}`,
`{"kg": 1, "m": -1, "s": -2}`; `{}` for a dimensionless quantity). A `lit` never holds `{q, u}`.
A number in a `lit` is finite; RFC 8785 writes `-0` as `0`, so a zero literal is `0` whatever its
sign in the source.

## Lowering

Each rule maps a parse to a node. Lowering applies them bottom-up; the node of the whole text is
the result.

1. **Quantity literals.** A `Number` with a `Unit` other than `deg` lowers to
   `{"op": "lit", "args": [<SI double>, <dimension>]}`. The dimension is the unit's, from the
   [unit table](types-numerics.md#units). The double is the exact decimal, signed by rule 4,
   times the unit's exact rational factor, rounded once to the nearest binary64 with ties to
   even, subnormals included. A result that rounds past the largest finite binary64 is an error
   ([G2](#decisions)). `8.2 mm` is `0.0082` even though `8.2 / 1000` in binary64 is
   `0.008199999999999999`. An exact midpoint between two subnormals cannot be written within
   [`limitDigits`](limits.md#units-exponents-and-digits), so only ties among normal numbers have
   vectors.
2. **Degrees.** `deg` is the one exception: the signed decimal is rounded to binary64, then
   multiplied once by the fixed double `0.017453292519943295` in binary64, ties to even; the
   dimension is `{"rad": 1}`. `90 deg` is `1.5707963267948966`.
3. **Numbers without a unit, booleans, strings.** The lexeme decides: a `Numeral` without `.`
   is an integer and lowers to `lit` with no dimension; its signed value MUST lie within
   ±(2^53 − 1), otherwise it is an error. A `Numeral` with `.` is a dimensionless quantity:
   `lit` with the nearest binary64, as in rule 1 with factor 1, and dimension `{}`. So `1` is an
   integer and `1.0` is dimensionless. `true`, `false` and a `String` lower to `lit` with their
   value and no dimension; a string is in NFC.
4. **Minus folding.** A unary minus whose next token is a numeral folds into that literal, with or
   without whitespace: `-0.5 m` and `- 0.5 m` are `{"op": "lit", "args": [-0.5, {"m": 1}]}`, and
   `- -2` is `neg` of `lit -2`. Anywhere else unary `-` is `neg` and `!` is `!`: `-a` is
   `{"op": "neg", "args": [{"op": "ref", "args": ["a"]}]}`, `-(2)` is `neg` of `lit 2`. The fold
   happens before the range check of rule 3, so `-9007199254740991` is valid and
   `-9007199254740992` an error. It also happens before any field: a folded literal is a
   `Primary`, so `-2 mm.x` is `get(lit -0.002 m, "x")`, while `-host.x` is `neg` of the field path
   `ref host x`, since a name does not fold.
5. **Names, enum members and field paths.** A `Name` lowers by what it names, in this order:
   1. A lambda variable bound in an enclosing lambda body shadows every other name, an enum
      name, an input, a repeat index and `handedness` included; it lowers to `ref`. Text then
      cannot write a member of that enum inside the body, so an AST node holding one there
      (`{"op": "lit", "args": [{"enum": "DN", "member": "dn15"}]}` under a lambda whose
      variable is `DN`) is an error (amended 2026-12-11, so that such a node has a text form,
      ADR 0020 D15).
   2. A declared enum's name followed by `.` and a field is an enum member:
      `DN.dn25` is `{"op": "lit", "args": [{"enum": "DN", "member": "dn25"}]}`. A field that is
      not a member of the enum, and an enum name not followed by `.`, are errors. A unit part
      glued after a numeral's unit is not a `Name` (rule 6), so `2 m/K` is a unit.
   3. Input, derived value and table names, datum names (1.1), context names (1.1), `handedness`,
      and a `repeat` index name within that repeat's `key` and `body`, lower to
      `{"op": "ref", "args": ["depth"]}`. A name that is none of these, and not bound by a
      lambda, is an error, whether it is undeclared, an op id, or a repeat index outside its
      repeat's `key` and `body`. A repeat index equal to a name of the
      [shared namespace](../docs/spec-sketch.md#definition-documents), `handedness` included, is
      an error. Two repeats that are not nested may use the same index name; a nested repeat whose
      index equals an enclosing repeat's is an error (Annex C item 46; vector
      `repeat-index-nested`).
   4. Such a name followed by `.` and fields is a field path, which lowers to one `ref` whose args
      are the name and then each field: `host.thickness` is
      `{"op": "ref", "args": ["host", "thickness"]}`. A field path is allowed only on a context
      name, for a [field it declares](context.md#fields); on a datum, a table, a derived value, `handedness`, a `repeat` index or an input of
      any type other than `layerSet` and `profileSet` it is an error, and on a `layerSet` or
      `profileSet` input or a lambda variable its meaning is specified with the release that adds it (Annex C item 37), and
      it lowers as above.
   5. A field after a `Primary` that is not a `Name` (a parenthesised expression, a call, a list,
      a literal, an enum member) lowers to `{"op": "get", "args": [<node>, "<field>"]}`, one
      `get` per field: `(a).x.y` is `get(get(a, "x"), "y")` and `at(l, 0).t` is
      `get(at(l, 0), "t")`. A parenthesised name is not a name here: `(a).x` is `get`.

   A builtin name followed by `(` is a call (rule 10) and otherwise a name, so `floor` and `len`
   are valid ids; `true` and `false` are not. Neither is a field name, a lambda variable or a ref
   segment, in text or in an AST node: `host.true`, `(a).false` and
   `{"op": "ref", "args": ["host", "true"]}` are errors. The id grammar excludes both as well
   ([Definition documents](../docs/spec-sketch.md#definition-documents)), so no enum member is
   named `true` or `false`.
6. **Unit names.** A unit name directly after a numeral starts that numeral's unit (grammar
   rule 3); anywhere else it is a name under rule 5. Unit names are not reserved: with an input
   `m`, `2 m` is two metres and `2 * m` reads the input. A `/` or `.` glued on both sides
   continues the unit when a whole `UnitPart` follows: `1 l/s` is one litre per second, a
   quantity of dimension `{"m": 3, "s": -1}`, whether or not a name `s` is declared, and
   `2 W/(m2.K)` is one unit. Whitespace on either side of the `/` divides: `1 l / s`, `1 l/ s`
   and `1 l /s` are `1 l` divided by the name `s`. The quantity lowers by rule 1, with the
   compound unit's exact factor.
   **Amended 2026-12-11** ([ADR 0020](../docs/adr/implementation/0020-authoring-surfaces.md#decisions-d1-to-d17)
   D15, [ADR 0003](../docs/adr/0003-expression-language-units-and-geometric-types.md)): this
   rule read "A literal takes one unit and no compound: `1 l/s` is `1 l` divided by the name
   `s`". A glued unit part is read before names are resolved, whatever the scope binds, so text
   with a name that is also a unit after an unspaced `/` or `.` lowers to a different node under
   the two readings. That holds for every name of rules 5.1 to 5.3, for example an input
   (`1 l/s` or `2 m/(s)` with an input `s`), an enum (`2 m/K.x` with an enum `K`) or a lambda variable
   (`map(xs, s => 2 m/s)`). An enum name without a field (`2 m/K` with an enum `K`) was an error
   and now loads. After a unit, `(` groups a denominator and `.` joins units only as
   part of a whole `UnitPart`; otherwise they keep their meaning as grouping and field access
   (`2 m/(a)`, `2 mm.x`). A unit name followed by `(` is a call (grammar rule 4) and starts no
   unit or part: `2 m/min(3, 4)` divides by the call.
7. **`pow`.** `pow(x, n)` takes an integer literal `n` from 0 to the exponent limit
   ([Limits](limits.md#the-table)); v1.0 has no `pow` with a real
   exponent. Its multiplication order is in [Types and numerics](types-numerics.md#pow).
8. **`format`.** `format(x, pattern)` takes a pattern string literal (`"0"`, `"00"`, `"0.000"`); the
   [builtin catalogue](builtins.md#format) gives the pattern grammar and the result. Rules 7 and 8
   stay here to keep their numbers.
9. **Lists.** `[a, b]` lowers to one `list` node, element by element; `[0, -1, 0]` is a `list`
   of three integer `lit`s and `[]` a `list` with no args. A JSON array lowers the same way
   ([JSON values](#json-values)). This is the only form of a vector, point or list.
10. **Calls.** A `Call` lowers to `{"op": <name>, "args": [...]}`. A call to a name that is not a
    [builtin](builtins.md#catalogue) is an error, and so is a call to a name that is
    only an AST node: `lit`, `ref`, `list`, `neg`, `lambda`, and `get`
    ([G1](#decisions)). Builtin arity, literal-only arguments and argument types are
    checked at load, in untaken branches too. For a builtin whose signature a later milestone specifies (M3), only its
    name, its release and the constraints in its Builtins row are checked at load, and an
    expression containing the call is not typechecked further (Annex C item 37).
11. **Operators.** A binary operator lowers to its symbol with the left and right operand nodes; a
    lambda lowers to `{"op": "lambda", "args": ["<variable>", <body>]}` (1.2). Lower a lambda only as a
    direct argument of `map` or as the whole body of another lambda. The meaning of the latter
    remains open (Annex C item 37).

A construct marked 1.1 or 1.2 above lowers as shown in every document; the
[release rule](../docs/spec-sketch.md#definition-documents) then rejects it in a document that
declares an earlier release.

## JSON values

A JSON value that is not expression text, in an expression position of a source document, lowers
as follows. In a canonical document every expression position holds an AST node already.

| Value | Node |
|---|---|
| a number whose binary64 value is an integer within ±(2^53 − 1) | `lit` with that integer and no dimension; the binary64 the number rounds to decides, not the JSON lexeme, so `1.0`, `1e2` and `1.0000000000000001` are integers and `-0` is `0` |
| any other number | `lit` with the number and dimension `{}`; a number that does not round to a finite binary64 is an error |
| `true`, `false` | `lit` with the boolean |
| a string not beginning with `=` | `lit` with the string in NFC |
| `{"q": <decimal>, "u": <unit>}` | rules 1 and 2; `q` matches `-?[0-9]+(\.[0-9]+)?` ([Expression forms](../docs/spec-sketch.md#expression-forms)) and `u` is a unit, otherwise an error |
| `{"enum": <name>, "member": <id>}` | `lit` with that object; a member the enum does not declare is an error |
| an array | `list` of its elements, each lowered as an expression value (text or JSON) |
| `null` | an error ([G3](#decisions)) |
| an AST node, an object with `op` and `args` | that node, as in a canonical document ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 73) |
| any other object | an error, except the object shapes [Member kinds](../docs/spec-sketch.md#member-kinds) allows in that position (a frame, its `rotate`, a mirror plane) |

## Test vectors

[vectors/lowering.json](vectors/lowering.json) holds source values and the node each lowers to,
and values that MUST be rejected. Each case has an `id`, the `rule` or section it exercises, a `text`
(expression text, with its `=`), a `value` (a JSON value) or a `valueJson`, and either `ast` or `error: "load"`
with a `why`. A `valueJson` is a JSON text the runner parses itself, used where the lexeme of a
JSON number matters (`1.0`, `1e400`) or would be lost by a JSON reader. A case lowers in a source
definition that declares the file's `scope`, with the case's own `scope` members replacing the
file's. `scope` holds `inputs` (input name to value type; each input is `{type, optional: true}`),
`derived` (each `{type: "integer", expr: 1}`), `tables` (each `{}`), `datums` (each
`{plane: "x", at: "= 0 m"}`), `contexts` (each `{from: "parent"}`) and `enums` (name to member
ids). A case without `host` places its
value in a check's `expr`. A case with `host` names an entry of the file's `hosts`: the ops of
one `Body` representation, with the value in place of the string `"$value"`. The vectors do not
test typing. A conforming lowering produces each `ast`
byte for byte under RFC 8785 and rejects each error case. An error case does not pin which rule
rejects it or which code it has: its `error` member holds only the error kind, `load`. The code
follows from the rule that rejects it, by the [registry](error-codes.md): `limitPow` when the `pow`
limit of rule 7 does; its `why` names the rule it targets.

The CI job "Docs and examples" runs `docs/examples/tools/check-lowering.mjs`, which checks the
example lowering against every vector and round-trips the AST of every vector that lowers and
every expression in `docs/examples`: each AST, from a vector, from source text or from a
canonical document, is printed as text and parsed back to the same AST. The printer is a test aid. This file does not fix one text form for a given AST.

## Decisions

The maintainer decided each item on 2026-12-07. They are in
[Annex C](../docs/spec-sketch.md#annex-c-open-items) as items 84 to 87, and the vectors follow
each decision.

* **G1.** Whether `get` has a call form in text. Decided: no; a field after a value that is
  not a name is the only text form, and `get(...)` is an error (rule 10).
* **G2.** A quantity or dimensionless literal whose exact value rounds past the largest finite
  binary64. Decided: an error at load, as for a JSON number ([JSON values](#json-values)).
* **G3.** `null` in an expression position. Decided: an error at load.
* **G4.** A record literal. The text grammar has no record syntax; record values reach
  expressions only through the object shapes of Member kinds and through context values.
  Decided: no later release adds one.
