// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! RFC 8785 canonicaliser: the shared vector file, a number corpus checked against V8, and the
//! edge cases the vectors do not state. See `vectors/jcs/PROVENANCE.md`.

use std::collections::BTreeMap;

use ifcx_param::jcs::{canonical_bytes, canonical_string, parse, JcsError, Value, MAX_DEPTH};

const VECTORS: &str = include_str!("vectors/jcs/rfc8785.json");
const NUMBERS: &str = include_str!("vectors/jcs/numbers.txt");

fn canon(json: &str) -> String {
    canonical_string(&parse(json).unwrap_or_else(|e| panic!("{json:?} did not parse: {e}")))
        .unwrap()
}

fn fails(json: &str) -> JcsError {
    match parse(json).and_then(|v| canonical_string(&v)) {
        Ok(out) => panic!("{json:?} should be rejected, got {out:?}"),
        Err(e) => e,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn member<'a>(v: &'a Value, key: &str) -> &'a Value {
    match v {
        Value::Object(m) => m.get(key).unwrap_or_else(|| panic!("no member {key}")),
        _ => panic!("not an object"),
    }
}

fn text(v: &Value) -> &str {
    match v {
        Value::String(s) => s,
        _ => panic!("not a string"),
    }
}

fn list(v: &Value) -> &[Value] {
    match v {
        Value::Array(a) => a,
        _ => panic!("not an array"),
    }
}

// The shared vector file: a byte-identical copy of ifc-lite's, which gates the TypeScript one.

#[test]
fn shared_vectors_canonicalise() {
    let doc = parse(VECTORS).unwrap();
    let cases = list(member(&doc, "cases"));
    assert!(cases.len() > 50, "vector file looks truncated");
    for case in cases {
        let name = text(member(case, "name"));
        let value = parse(text(member(case, "input"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        let expected = text(member(case, "expected"));
        assert_eq!(canonical_string(&value).unwrap(), expected, "{name}");
        assert_eq!(
            hex(&canonical_bytes(&value).unwrap()),
            text(member(case, "expectedUtf8Hex")),
            "{name}: UTF-8 bytes"
        );
        // Canonical text is a fixed point.
        assert_eq!(canon(expected), expected, "{name}: not idempotent");
    }
}

#[test]
fn shared_vectors_reject() {
    let doc = parse(VECTORS).unwrap();
    let errors = list(member(&doc, "errors"));
    assert!(!errors.is_empty());
    for case in errors {
        let name = text(member(case, "name"));
        let err = fails(text(member(case, "input")));
        // `code` is the TypeScript code; the Rust error maps to it where one exists.
        assert_eq!(err.code(), text(member(case, "code")), "{name}: {err}");
    }
}

// Numbers: bit patterns with V8's `String(x)`, from `vectors/jcs/gen-numbers.mjs`.

#[test]
fn number_corpus_matches_v8() {
    let mut n = 0;
    for line in NUMBERS.lines().filter(|l| !l.starts_with('#')) {
        let (bits, expected) = line.split_once(' ').unwrap();
        let x = f64::from_bits(u64::from_str_radix(bits, 16).unwrap());
        let got = canonical_string(&Value::Number(x)).unwrap();
        assert_eq!(got, expected, "bits {bits}");
        // The output reads back as the same number (-0 prints as 0, and -0.0 == 0.0).
        match parse(&got).unwrap() {
            Value::Number(y) => assert_eq!(y, x, "bits {bits}"),
            other => panic!("{got} parsed as {other:?}"),
        }
        n += 1;
    }
    assert!(n > 4500, "number corpus looks truncated: {n}");
}

#[test]
fn equally_near_digit_strings_pick_the_even_one() {
    // Both 17-digit strings round-trip and lie exactly 0.05 from the value; V8 takes the even
    // last digit. Rust's own shortest output takes `.3` here (see `write_number`).
    assert_eq!(canon("1424953923781206.25"), "1424953923781206.2");
    assert_eq!(canon("1424953923781206.75"), "1424953923781206.8");
    assert_eq!(canon("1125899906842623.25"), "1125899906842623.2");
    assert_eq!(canon("1125899906842623.75"), "1125899906842623.8");
    assert_eq!(canon("1125899906842622.25"), "1125899906842622.2");
    assert_eq!(canon("1125899906842622.75"), "1125899906842622.8");
}

#[test]
fn number_layout_thresholds() {
    // ECMAScript switches to exponent form at 1e21 and below 1e-6.
    assert_eq!(canon("100000000000000000000"), "100000000000000000000");
    assert_eq!(canon("1000000000000000000000"), "1e+21");
    assert_eq!(canon("123456789012345680000"), "123456789012345680000");
    assert_eq!(canon("0.000001"), "0.000001");
    assert_eq!(canon("0.0000001"), "1e-7");
    assert_eq!(canon("0.00000123"), "0.00000123");
    assert_eq!(canon("0.000000123"), "1.23e-7");
    assert_eq!(canon("1.5e-10"), "1.5e-10");
    assert_eq!(canon("-1.5e300"), "-1.5e+300");
}

#[test]
fn large_integers_round_to_binary64() {
    assert_eq!(canon("9223372036854775807"), "9223372036854776000");
    assert_eq!(canon("18446744073709551615"), "18446744073709552000");
    assert_eq!(canon("-9223372036854775808"), "-9223372036854776000");
    assert_eq!(canon("9007199254740993"), "9007199254740992");
    // Nearer the upper neighbour once any non-zero digit follows the halfway point.
    assert_eq!(
        canon("9007199254740993.0000000000000000000000001"),
        "9007199254740994"
    );
    // Exactly halfway stays ties-to-even, however many zeros trail.
    assert_eq!(
        canon("9007199254740993.00000000000000000000000"),
        "9007199254740992"
    );
    let long = format!("0.{}1", "0".repeat(400));
    assert_eq!(canon(&long), "0", "below the smallest subnormal");
}

#[test]
fn zero_in_all_spellings() {
    for s in [
        "0",
        "-0",
        "0.0",
        "-0.0",
        "0e5",
        "-0e-5",
        "0.000e+99",
        "1e-400",
        "-1e-400",
    ] {
        assert_eq!(canon(s), "0", "{s}");
    }
    assert_eq!(canonical_string(&Value::Number(-0.0)).unwrap(), "0");
    assert_eq!(canonical_string(&Value::Number(0.0)).unwrap(), "0");
}

#[test]
fn non_finite_numbers_are_rejected() {
    for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let err = canonical_string(&Value::Number(x)).unwrap_err();
        assert_eq!(err, JcsError::NonFiniteNumber);
        let nested = Value::Object(BTreeMap::from([(
            "a".into(),
            Value::Array(vec![Value::Number(x)]),
        )]));
        assert_eq!(
            canonical_string(&nested).unwrap_err(),
            JcsError::NonFiniteNumber
        );
    }
    for s in [
        "1e999",
        "-1e999",
        "1e99999999999999999999",
        "[1e309]",
        "{\"a\":1.8e308}",
    ] {
        assert_eq!(fails(s), JcsError::NonFiniteNumber, "{s}");
    }
    // The largest finite value is not rejected.
    assert_eq!(canon("1.7976931348623157e308"), "1.7976931348623157e+308");
}

// Strings and surrogates.

#[test]
fn surrogate_pairs_join_and_print_as_utf8() {
    assert_eq!(canon(r#""\ud83d\ude00""#), "\"\u{1F600}\"");
    assert_eq!(canon(r#""\uD83D\uDE00""#), "\"\u{1F600}\"");
    assert_eq!(canon(r#""\ud800\udc00""#), "\"\u{10000}\"");
    assert_eq!(canon(r#""\udbff\udfff""#), "\"\u{10FFFF}\"");
    assert_eq!(canon("\"\u{1F600}\""), "\"\u{1F600}\"");
    assert_eq!(
        canonical_bytes(&parse(r#""\ud83d\ude00""#).unwrap()).unwrap(),
        b"\"\xf0\x9f\x98\x80\""
    );
}

#[test]
fn lone_surrogate_escapes_are_rejected() {
    for s in [
        r#""\ud800""#,
        r#""\udbff""#,
        r#""\udc00""#,
        r#""\udfff""#,
        r#""\ud800x""#,
        r#""\ud800\u0041""#,
        r#""\ud800\ud800""#,
        r#""\udc00\ud800""#,
        r#""a\ud800""#,
        r#"{"\udc00":1}"#,
        r#"{"k":"\ud83d"}"#,
        r#"["\ud83d\\ude00"]"#,
    ] {
        assert!(matches!(fails(s), JcsError::LoneSurrogate { .. }), "{s}");
    }
    // The offset points at the first escape of the bad sequence.
    assert_eq!(
        fails(r#"["ab\ud800"]"#),
        JcsError::LoneSurrogate { offset: 4 }
    );
}

#[test]
fn escape_set_is_minimal() {
    assert_eq!(canon(r#""\u0041\u002f\u007f""#), "\"A/\u{7f}\"");
    assert_eq!(
        canon(r#""\u0008\u0009\u000a\u000c\u000d""#),
        r#""\b\t\n\f\r""#
    );
    assert_eq!(canon(r#""\u0000\u001f""#), r#""\u0000\u001f""#);
    assert_eq!(canon(r#""\u0022\u005c""#), r#""\"\\""#);
    assert_eq!(
        canon("\"\u{2028}\u{2029}\u{ffff}\u{fffe}\""),
        "\"\u{2028}\u{2029}\u{ffff}\u{fffe}\""
    );
    // Control characters in a key are escaped like those in a value.
    assert_eq!(canon(r#"{"\u0001":"\u001e"}"#), r#"{"\u0001":"\u001e"}"#);
}

#[test]
fn names_sort_by_utf16_code_unit() {
    // U+10000 is the pair D800 DC00, which sorts before U+FFFF and U+E000; by code point or by
    // UTF-8 byte it would sort after them. (ifc-lite evidence `jcs-utf16-key-order`.)
    let names = [
        "\u{ffff}",
        "\u{10000}",
        "\u{e000}",
        "\u{1f600}",
        "\u{d7ff}",
        "z",
        "\u{80}",
        "",
    ];
    let members: BTreeMap<String, Value> = names
        .iter()
        .map(|k| ((*k).to_string(), Value::Null))
        .collect();
    let out = canonical_string(&Value::Object(members)).unwrap();
    let mut expected: Vec<&str> = names.to_vec();
    expected.sort_by_key(|k| k.encode_utf16().collect::<Vec<u16>>());
    let want = format!(
        "{{{}}}",
        expected
            .iter()
            .map(|k| format!("\"{k}\":null"))
            .collect::<Vec<_>>()
            .join(",")
    );
    assert_eq!(out, want);
    assert_eq!(
        expected,
        [
            "",
            "z",
            "\u{80}",
            "\u{d7ff}",
            "\u{10000}",
            "\u{1f600}",
            "\u{e000}",
            "\u{ffff}"
        ]
    );
}

#[test]
fn names_compare_after_unescaping() {
    // "a" written two ways is one name, so this is a duplicate, not two members.
    assert!(matches!(
        fails(r#"{"a":1,"\u0061":2}"#),
        JcsError::DuplicateKey { .. }
    ));
    // Differently normalised names are different names: no NFC.
    assert_eq!(
        canon("{\"\u{e9}\":1,\"e\u{301}\":2}"),
        "{\"e\u{301}\":2,\"\u{e9}\":1}"
    );
}

// Duplicate names.

#[test]
fn duplicate_names_are_rejected_at_any_depth() {
    assert_eq!(
        fails(r#"{"a":1,"a":2}"#),
        JcsError::DuplicateKey { key: "a".into() }
    );
    assert_eq!(
        fails(r#"{"a":1,"a":1}"#),
        JcsError::DuplicateKey { key: "a".into() }
    );
    assert!(
        matches!(fails(r#"{"x":[{"b":1,"c":2,"b":3}]}"#), JcsError::DuplicateKey { key } if key == "b")
    );
    assert!(matches!(
        fails(r#"{"":1,"":2}"#),
        JcsError::DuplicateKey { .. }
    ));
    // The repeated name is reported ahead of a bad value after it.
    assert_eq!(fails(r#"{"a":1,"a":["#).code(), "duplicate-key");
    // The same name in sibling objects is fine.
    assert_eq!(canon(r#"[{"a":1},{"a":2}]"#), r#"[{"a":1},{"a":2}]"#);
    assert_eq!(fails(r#"{"a":1,"a":2}"#).code(), "duplicate-key");
}

// Nesting.

fn nested_text(depth: usize) -> String {
    format!("{}1{}", "[".repeat(depth), "]".repeat(depth))
}

/// Runs `f` on a thread with a stack well above what dropping 1024 nested levels needs in a
/// debug build (about 1 MiB; parsing, writing and cloning do not recurse), so the default
/// test-thread stack leaves no margin to fail on. wasm32 has no threads and runs it in place.
fn on_big_stack(f: impl FnOnce() + Send + 'static) {
    #[cfg(target_arch = "wasm32")]
    f();
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(panic) = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(f)
        .unwrap()
        .join()
    {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn nesting_limit_matches_typescript() {
    on_big_stack(nesting_limit_matches_typescript_body);
}

fn nesting_limit_matches_typescript_body() {
    assert_eq!(canon(&nested_text(MAX_DEPTH)).len(), 2 * MAX_DEPTH + 1);
    assert_eq!(
        fails(&nested_text(MAX_DEPTH + 1)),
        JcsError::TooDeep { limit: MAX_DEPTH }
    );
    // Object nesting counts the same way.
    let obj = |n: usize| format!("{}1{}", "{\"a\":".repeat(n), "}".repeat(n));
    assert_eq!(canon(&obj(MAX_DEPTH)).len(), 6 * MAX_DEPTH + 1);
    assert_eq!(
        fails(&obj(MAX_DEPTH + 1)),
        JcsError::TooDeep { limit: MAX_DEPTH }
    );
    // A clone copies every level and member. Compared through the writer: the derived `==`
    // still recurses and would overflow wasm32's default stack at this depth.
    let mixed = (0..MAX_DEPTH / 2).fold("1".to_string(), |v, i| {
        format!(r#"{{"a":[{i},{v}],"b":"x"}}"#)
    });
    let value = parse(&mixed).unwrap();
    assert_eq!(canonical_string(&value.clone()).unwrap(), canon(&mixed));
    // The parser stops at the limit before nesting further.
    assert_eq!(
        fails(&"[".repeat(1_000_000)),
        JcsError::TooDeep { limit: MAX_DEPTH }
    );
}

#[test]
fn nesting_limit_applies_to_built_values() {
    on_big_stack(nesting_limit_applies_to_built_values_body);
}

fn nesting_limit_applies_to_built_values_body() {
    let build = |n: usize| (0..n).fold(Value::Null, |v, _| Value::Array(vec![v]));
    assert!(canonical_string(&build(MAX_DEPTH)).is_ok());
    assert_eq!(
        canonical_string(&build(MAX_DEPTH + 1)).unwrap_err(),
        JcsError::TooDeep { limit: MAX_DEPTH }
    );
}

// Input that is not JSON.

#[test]
fn rejects_text_that_is_not_json() {
    for s in [
        "",
        " ",
        "\u{feff}1",
        "[1,]",
        "[,1]",
        "{,}",
        "{\"a\":1,}",
        "{\"a\"}",
        "{\"a\" 1}",
        "{a:1}",
        "{1:2}",
        "'a'",
        "[1 2]",
        "[1,,2]",
        "1 2",
        "[] []",
        "01",
        "-01",
        "00",
        "1.",
        ".5",
        "-.5",
        "+1",
        "-",
        "--1",
        "1e",
        "1e+",
        "1.e3",
        "0x10",
        "NaN",
        "Infinity",
        "-Infinity",
        "nan",
        "inf",
        "nul",
        "tru",
        "falsey",
        "nullx",
        "True",
        "\"abc",
        "\"a\\\"",
        "[",
        "[1",
        "{",
        "{\"a\":",
        "\"\\x\"",
        "\"\\u12\"",
        "\"\\u12G4\"",
        "\"\\u+123\"",
        "\"\\",
        "\"a\tb\"",
        "\"a\nb\"",
        "\"a\u{1}b\"",
        "// c\n1",
        "[1] // c",
    ] {
        let err = fails(s);
        assert!(matches!(err, JcsError::Syntax { .. }), "{s:?} gave {err:?}");
        assert_eq!(err.code(), "invalid-json");
    }
}

#[test]
fn whitespace_is_the_four_json_characters() {
    assert_eq!(canon(" \t\r\n[ \t\r\n1 \t\r\n] \t\r\n"), "[1]");
    // Vertical tab, form feed and no-break space are not JSON whitespace.
    for s in ["\u{b}1", "\u{c}1", "\u{a0}1", "1\u{2028}"] {
        assert!(matches!(fails(s), JcsError::Syntax { .. }), "{s:?}");
    }
}

#[test]
fn proto_and_inherited_names_are_ordinary_members() {
    assert_eq!(
        canon(r#"{"__proto__":{"a":1},"toString":2,"hasOwnProperty":3}"#),
        r#"{"__proto__":{"a":1},"hasOwnProperty":3,"toString":2}"#
    );
}

#[test]
fn empty_containers_and_literals() {
    assert_eq!(canon("{ }"), "{}");
    assert_eq!(canon("[ ]"), "[]");
    assert_eq!(canon("[[],{},[[]],{\"a\":{}}]"), "[[],{},[[]],{\"a\":{}}]");
    assert_eq!(canon("[true,false,null]"), "[true,false,null]");
}

#[test]
fn error_messages_name_the_problem() {
    // The offset of a bad `\u` escape points at the bad digit.
    assert_eq!(
        fails(r#""\u12G4""#),
        JcsError::Syntax {
            offset: 5,
            message: "invalid \\u escape"
        }
    );
    assert_eq!(
        fails("[1,]").to_string(),
        "invalid JSON at byte 3: unexpected character"
    );
    assert_eq!(
        fails(r#"{"a":1,"a":2}"#).to_string(),
        "duplicate member name \"a\""
    );
}
