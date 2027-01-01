// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `pattern`s of the wire schemas, each as a small matcher. The schemas are read with the
//! regular expression semantics of ECMA-262 with the `u` flag, as ajv uses them: `.` and `[^…]`
//! match any code point but the excluded ones, `.` excludes the line terminators, and `$` is the
//! end of the string. A pattern with no matcher here is a bug the tests catch.

/// The matcher of `pattern`, or None when the crate has none.
pub(crate) fn matcher(pattern: &str) -> Option<fn(&str) -> bool> {
    Some(match pattern {
        "^(?!(?:true|false)$)[A-Za-z_][A-Za-z0-9_]*$" => name,
        "^(?!(?:true|false)$)[A-Za-z][A-Za-z0-9_]*$" => crate::expr::is_id,
        "^(?:0*[1-9][0-9]*(?:\\.[0-9]+)?|0+\\.[0-9]*[1-9][0-9]*)$" => positive_decimal,
        SEMVER => semver,
        "^(?:(?:Body|Clearance|FootPrint|Annotation|Axis)(?:@.*)?|Void(?:\\.[A-Za-z][A-Za-z0-9_]*)?)$" => representation_key,
        "^(?:[^=]|$)" => structural,
        TARGET => property_target,
        "^[^=]" => stated,
        "^Pset_." => standard_set,
        UNIT => unit,
        "^-?[0-9]+(?:\\.[0-9]+)?$" => decimal,
        "^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*$" => language_tag,
        "^[Hh][Tt][Tt][Pp][Ss]://[^\\s/?#@\\\\\"<>^`{|}]+(?:[/?#][^\\s\\\\]*)?$" => https_uri,
        "^[^#]*#(?:/[^/]*)+$" => fragment_pointer,
        "^[^/]+$" => no_slash,
        "^[a-z0-9-]+(?:\\.[a-z0-9-]+)*(?:/[a-z0-9][a-z0-9-]*)+$" => is_doc_id,
        PIN => pin,
        "^sha256-[0-9a-f]{64}$" => digest,
        _ => return None,
    })
}

const SEMVER: &str = "^(?:0|[1-9][0-9]*)\\.(?:0|[1-9][0-9]*)\\.(?:0|[1-9][0-9]*)(?:-(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*)(?:\\.(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*))*)?(?:\\+[0-9a-zA-Z-]+(?:\\.[0-9a-zA-Z-]+)*)?$";

const PIN: &str = "^[a-z0-9-]+(?:\\.[a-z0-9-]+)*(?:/[a-z0-9][a-z0-9-]*)+@(?:0|[1-9][0-9]*)\\.(?:0|[1-9][0-9]*)\\.(?:0|[1-9][0-9]*)(?:-(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*)(?:\\.(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*))*)?(?:\\+[0-9a-zA-Z-]+(?:\\.[0-9a-zA-Z-]+)*)?$";

const TARGET: &str =
    "^(?!(?:ifcxparam|usd)::|bsi::(?!ifc::prop::[\\s\\S])|bsi::ifc::prop::TypeName$)(?:[^=]|$)";

const UNIT: &str = "^(?:1|deg|(?:m|cm|mm|in|ft|m2|cm2|mm2|m3|cm3|mm3|l|kg|g|t|s|min|h|Hz|A|K|mol|cd|N|kN|Pa|kPa|mbar|bar|J|kJ|Wh|kWh|W|kW|V|rad)(?:\\.(?:m|cm|mm|in|ft|m2|cm2|mm2|m3|cm3|mm3|l|kg|g|t|s|min|h|Hz|A|K|mol|cd|N|kN|Pa|kPa|mbar|bar|J|kJ|Wh|kWh|W|kW|V|rad))*(?:/(?:(?:m|cm|mm|in|ft|m2|cm2|mm2|m3|cm3|mm3|l|kg|g|t|s|min|h|Hz|A|K|mol|cd|N|kN|Pa|kPa|mbar|bar|J|kJ|Wh|kWh|W|kW|V|rad)|\\((?:m|cm|mm|in|ft|m2|cm2|mm2|m3|cm3|mm3|l|kg|g|t|s|min|h|Hz|A|K|mol|cd|N|kN|Pa|kPa|mbar|bar|J|kJ|Wh|kWh|W|kW|V|rad)(?:\\.(?:m|cm|mm|in|ft|m2|cm2|mm2|m3|cm3|mm3|l|kg|g|t|s|min|h|Hz|A|K|mol|cd|N|kN|Pa|kPa|mbar|bar|J|kJ|Wh|kWh|W|kW|V|rad))*\\)))?)$";

/// The unit atoms of the `unit` pattern.
const ATOMS: &[&str] = &[
    "m", "cm", "mm", "in", "ft", "m2", "cm2", "mm2", "m3", "cm3", "mm3", "l", "kg", "g", "t", "s",
    "min", "h", "Hz", "A", "K", "mol", "cd", "N", "kN", "Pa", "kPa", "mbar", "bar", "J", "kJ",
    "Wh", "kWh", "W", "kW", "V", "rad",
];

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `[A-Za-z_][A-Za-z0-9_]*`, not `true` or `false`.
fn name(s: &str) -> bool {
    let mut b = s.bytes();
    b.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && s != "true"
        && s != "false"
}

/// A decimal above zero: digits with an optional fraction, some digit not `0`.
fn positive_decimal(s: &str) -> bool {
    let (whole, fraction) = match s.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (s, None),
    };
    digits(whole) && fraction.is_none_or(digits) && s.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

/// `-?[0-9]+(?:\.[0-9]+)?`.
pub(crate) fn decimal(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    match s.split_once('.') {
        Some((w, f)) => digits(w) && digits(f),
        None => digits(s),
    }
}

/// A representation identifier, then `@` and anything without a line terminator; or `Void`, then a dot and an id.
fn representation_key(s: &str) -> bool {
    if let Some(void) = s.strip_prefix("Void") {
        let id = void.strip_prefix('.').unwrap_or("v");
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        return (void.is_empty() || void.starts_with('.'))
            && id.starts_with(|c: char| c.is_ascii_alphabetic())
            && id.chars().all(word);
    }
    let (identifier, view) = match s.split_once('@') {
        Some((i, v)) => (i, Some(v)),
        None => (s, None),
    };
    ["Body", "Clearance", "FootPrint", "Annotation", "Axis"].contains(&identifier)
        && view.is_none_or(|v| !v.chars().any(line_terminator))
}

fn line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// ECMA-262 `\s`: white space and line terminators.
fn space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// Empty, or a first character that is not `=`.
pub(crate) fn structural(s: &str) -> bool {
    !s.starts_with('=')
}

/// A structural string that is no key of `ifcxparam::` or `usd::`, and of `bsi::` only a property,
/// `bsi::ifc::prop::` and a name, but the `TypeName`, which a writer writes itself.
pub(crate) fn property_target(s: &str) -> bool {
    if s.starts_with("bsi::") {
        let name = s.strip_prefix("bsi::ifc::prop::");
        return name.is_some_and(|name| !name.is_empty() && name != "TypeName");
    }
    structural(s) && !s.starts_with("ifcxparam::") && !s.starts_with("usd::")
}

/// A first character that is not `=`.
pub(crate) fn stated(s: &str) -> bool {
    !s.is_empty() && structural(s)
}

/// `Pset_` and a character that is no line terminator.
pub(crate) fn standard_set(s: &str) -> bool {
    s.strip_prefix("Pset_")
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| !line_terminator(c))
}

/// One atom, or atoms joined by `.`.
fn product(s: &str) -> bool {
    s.split('.').all(|a| ATOMS.contains(&a))
}

/// `1`, `deg`, or a product of atoms over an optional atom or parenthesised product.
fn unit(s: &str) -> bool {
    if s == "1" || s == "deg" {
        return true;
    }
    let (top, bottom) = match s.split_once('/') {
        Some((t, b)) => (t, Some(b)),
        None => (s, None),
    };
    product(top)
        && bottom.is_none_or(|b| {
            ATOMS.contains(&b)
                || b.strip_prefix('(')
                    .and_then(|b| b.strip_suffix(')'))
                    .is_some_and(product)
        })
}

/// `[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*`.
pub(crate) fn language_tag(s: &str) -> bool {
    let mut parts = s.split('-');
    let first = parts.next().unwrap_or("");
    (2..=8).contains(&first.len())
        && first.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// `https://` in any case, a host of characters but white space and `/?#@\"<>^`{|}`, then
/// optionally `/`, `?` or `#` and anything without white space or `\`.
pub(crate) fn https_uri(s: &str) -> bool {
    let Some(scheme) = s.get(..8) else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https://") {
        return false;
    }
    let rest = &s[8..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(end);
    !host.is_empty()
        && !host
            .chars()
            .any(|c| space(c) || "/?#@\\\"<>^`{|}".contains(c))
        && !tail.chars().any(|c| space(c) || c == '\\')
}

/// Anything without `#`, then `#` and one or more `/`-led segments.
fn fragment_pointer(s: &str) -> bool {
    s.split_once('#')
        .is_some_and(|(_, pointer)| pointer.starts_with('/'))
}

fn no_slash(s: &str) -> bool {
    !s.is_empty() && !s.contains('/')
}

/// `docId@semver`.
pub(crate) fn pin(s: &str) -> bool {
    s.split_once('@')
        .is_some_and(|(d, v)| is_doc_id(d) && semver(v))
}

/// `sha256-` and 64 lowercase hex digits.
pub(crate) fn digest(s: &str) -> bool {
    s.strip_prefix("sha256-").is_some_and(|h| {
        h.len() == 64
            && h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// The `docId` grammar: lowercase DNS labels, then one or more path segments.
fn is_doc_id(s: &str) -> bool {
    let mut parts = s.split('/');
    let dns = parts.next().unwrap_or("");
    let label = |l: &str| {
        !l.is_empty()
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let segment = |p: &str| {
        p.bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && label(p)
    };
    let path: Vec<&str> = parts.collect();
    dns.split('.').all(label) && !path.is_empty() && path.into_iter().all(segment)
}

/// Semantic Versioning 2.0.0, as the `semver` pattern of the common schema.
pub(crate) fn semver(s: &str) -> bool {
    let number = |n: &str| digits(n) && (n == "0" || !n.starts_with('0'));
    let ident =
        |i: &str| !i.is_empty() && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let pre_ident = |i: &str| ident(i) && (!i.bytes().all(|b| b.is_ascii_digit()) || number(i));
    let (rest, build) = match s.split_once('+') {
        Some((r, b)) => (r, Some(b)),
        None => (s, None),
    };
    let (core, pre) = match rest.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (rest, None),
    };
    let core: Vec<&str> = core.split('.').collect();
    core.len() == 3
        && core.into_iter().all(number)
        && pre.is_none_or(|p| p.split('.').all(pre_ident))
        && build.is_none_or(|b| b.split('.').all(ident))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(pattern: &str, yes: &[&str], no: &[&str]) {
        let m = matcher(pattern).expect("a matcher");
        for s in yes {
            assert!(m(s), "{pattern} should match {s:?}");
        }
        for s in no {
            assert!(!m(s), "{pattern} should not match {s:?}");
        }
    }

    #[test]
    fn names_and_ids() {
        let name = "^(?!(?:true|false)$)[A-Za-z_][A-Za-z0-9_]*$";
        check(
            name,
            &["a", "_x1", "True", "trueish"],
            &["", "1a", "true", "false", "a-b", "é"],
        );
        let id = "^(?!(?:true|false)$)[A-Za-z][A-Za-z0-9_]*$";
        check(
            id,
            &["a", "aB9", "falsey", "A", "DN", "B600", "a_b", "True"],
            &["", "_a", "1a", "true", "false", "a-b", "é"],
        );
    }

    #[test]
    fn ifc_properties() {
        check(
            "^Pset_.",
            &["Pset_A", "Pset_é", "Pset_ ", "Pset_A\n"],
            &["", "Pset_", "pset_A", "Qto_A", " Pset_A", "Pset_\n"],
        );
        check("^[^=]", &["A", " =", "\n"], &["", "=", "=A"]);
    }

    #[test]
    fn decimals() {
        let positive = "^(?:0*[1-9][0-9]*(?:\\.[0-9]+)?|0+\\.[0-9]*[1-9][0-9]*)$";
        check(
            positive,
            &["1", "007", "1.0", "0.5", "00.001", "10"],
            &["0", "0.0", ".5", "1.", "-1", "", "0."],
        );
        check(
            "^-?[0-9]+(?:\\.[0-9]+)?$",
            &["0", "-1", "1.25", "-0.0"],
            &["", "-", "1.", ".1", "+1", "1e3"],
        );
    }

    #[test]
    fn versions_and_pins() {
        check(
            SEMVER,
            &[
                "0.0.0",
                "1.2.3",
                "1.0.0-alpha.1",
                "1.0.0-0a",
                "1.0.0+b.01",
                "1.0.0-x-y+z",
            ],
            &[
                "1.0",
                "01.0.0",
                "1.0.0-01",
                "1.0.0-",
                "1.0.0+",
                "1.0.0-a..b",
                "v1.0.0",
            ],
        );
        check(
            PIN,
            &["example.org/a@1.0.0", "a/b/c@0.1.0-rc.1"],
            &[
                "example.org@1.0.0",
                "Example.org/a@1.0.0",
                "a/b@1.0",
                "a/-b@1.0.0",
            ],
        );
        check(
            "^[a-z0-9-]+(?:\\.[a-z0-9-]+)*(?:/[a-z0-9][a-z0-9-]*)+$",
            &["example.org/a", "a/b-c/d"],
            &["example.org", "a//b", "a/", "a./b", "a/B"],
        );
    }

    #[test]
    fn representation_keys_and_structural_strings() {
        let key = "^(?:(?:Body|Clearance|FootPrint|Annotation|Axis)(?:@.*)?|Void(?:\\.[A-Za-z][A-Za-z0-9_]*)?)$";
        check(
            key,
            &[
                "Body",
                "Axis@",
                "Body@Plan view",
                "Body@a@b",
                "Void",
                "Void.a_1",
            ],
            &[
                "",
                "Void.",
                "Void.1",
                "Voids",
                "Void@a",
                "Void.a.b",
                "body",
                "Bodies",
                "Body@a\nb",
                "Body@\u{2028}",
            ],
        );
        check("^(?:[^=]|$)", &["", "a", "a=b", "\n"], &["=", "=a"]);
    }

    #[test]
    fn property_targets() {
        check(
            TARGET,
            &[
                "",
                "org.example::prop::Weight",
                "bsi::ifc::prop::Description",
                "bsi::ifc::prop::TypeNames",
                "bsi::ifc::prop::TypeName::a",
                "bsi::ifc::prop::\n",
                "bsi",
                "org.example::ifcxparam::row",
            ],
            &[
                "= a",
                "ifcxparam::row",
                "ifcxparam::",
                "usd::xformop",
                "bsi::ifc::class",
                "bsi::ifc::material",
                "bsi::ifc::classes",
                "bsi::ifc::presentation::opacity",
                "bsi::",
                "bsi::ifc::prop",
                "bsi::ifc::prop::",
                "bsi::ifc::prop::TypeName",
            ],
        );
    }

    #[test]
    fn units() {
        check(
            UNIT,
            &["1", "deg", "m", "kN.m", "m/s", "W/(m2.K)", "kg/m3", "m.m.m"],
            &[
                "", "deg/s", "1/h", "m/1", "1.m", "1.0", "%", "furlong", "m/", "m/(s", "m//s",
                "m/(s)/s", "(m)", "m/s.K", "m.",
            ],
        );
    }

    #[test]
    fn language_tags() {
        check(
            "^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*$",
            &["en", "de-CH", "zh-Hant-TW", "abcdefgh-12345678"],
            &["e", "abcdefghi", "en-", "en--CH", "en-123456789", "1a"],
        );
    }

    #[test]
    fn uris_and_pointers() {
        let uri = "^[Hh][Tt][Tt][Pp][Ss]://[^\\s/?#@\\\\\"<>^`{|}]+(?:[/?#][^\\s\\\\]*)?$";
        check(
            uri,
            &[
                "https://x.org",
                "HTTPS://x.org",
                "https://x.org/a?b#c",
                "https://x.org?q",
                "https://é.org/ü",
            ],
            &[
                "http://x.org",
                "https://",
                "https:///a",
                "https://a b.org",
                "https://u@x.org",
                "https://x.org/a b",
                "https://x.org/a\\b",
                "https://x.org/\u{3000}",
            ],
        );
        check(
            "^[^#]*#(?:/[^/]*)+$",
            &["#/a", "doc#/a/b", "x#/", "x#//", "a#/b#/c"],
            &["", "#", "#a", "x#a/b", "x"],
        );
        check("^[^/]+$", &["a", "a.b"], &["", "a/b", "/"]);
        check(
            "^sha256-[0-9a-f]{64}$",
            &["sha256-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"],
            &[
                "sha256-0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef",
                "sha256-00",
                "sha1-00",
            ],
        );
    }
}
