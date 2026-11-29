//! A descriptor's `metadata`: arbitrary YAML the service hands back to
//! the caller, in the response's dynamic metadata, for descriptors still
//! under their limit. The service reads it with Go's yaml.v2 into
//! `map[string]interface{}` and turns it into a `google.protobuf.Struct`,
//! and [`from_yaml`] reads it the same way:
//!
//! - Quoted scalars are strings. Plain ones resolve as yaml.v2 resolves
//!   them: `~`, `null` and nothing are null; `true`, `yes`, `on`, `y` and
//!   their capitalised forms are true, and `false`, `no`, `off`, `n`
//!   false; integers in decimal, `0x` hex, `0o` or leading-zero octal and
//!   `0b` binary, with `_` anywhere, and floats with an optional exponent
//!   or `.inf`, `-.inf` and `.nan`, are numbers (a `Struct` holds every
//!   number as a double). Anything else, timestamps included, is the
//!   string as written.
//! - The keys of the top map are taken as written. Keys of nested maps
//!   are resolved as values first and then printed as Go's `%v` prints
//!   them, so `0x10:` is `16`, `yes:` is `true` and `1.0e6:` is `1e+06`.
//! - The top value must be a map; anything else is refused with yaml.v2's
//!   message, and an empty map or no value at all is no metadata.

use std::sync::Arc;

use super::yaml::Node;

/// A metadata value, as a `google.protobuf.Value` holds it.
#[derive(Clone, Debug, PartialEq)]
pub enum MetaValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    List(Vec<MetaValue>),
    /// Keys in the order the file gives them, none twice.
    Map(Vec<(String, MetaValue)>),
}

/// A descriptor's metadata: the fields of its top map. Shared, since every
/// decision on the descriptor carries it.
pub type Metadata = Arc<Vec<(String, MetaValue)>>;

/// A plain scalar resolved as yaml.v2 resolves it.
fn resolve(text: &str) -> MetaValue {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return MetaValue::Null,
        "y" | "Y" | "yes" | "Yes" | "YES" | "true" | "True" | "TRUE" | "on" | "On" | "ON" => {
            return MetaValue::Bool(true);
        }
        "n" | "N" | "no" | "No" | "NO" | "false" | "False" | "FALSE" | "off" | "Off" | "OFF" => {
            return MetaValue::Bool(false);
        }
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => {
            return MetaValue::Number(f64::INFINITY);
        }
        "-.inf" | "-.Inf" | "-.INF" => return MetaValue::Number(f64::NEG_INFINITY),
        ".nan" | ".NaN" | ".NAN" => return MetaValue::Number(f64::NAN),
        _ => {}
    }
    match text.as_bytes()[0] {
        b'0'..=b'9' | b'+' | b'-' => {
            let plain: String = text.chars().filter(|&c| c != '_').collect();
            if let Some(n) = go_int(&plain) {
                return MetaValue::Number(n as f64);
            }
            if yaml_style_float(&plain)
                && let Ok(f) = plain.parse::<f64>()
                && f.is_finite()
            {
                return MetaValue::Number(f);
            }
        }
        // yaml.v2 hands a leading dot to Go's ParseFloat as written.
        b'.' => {
            if let Some(f) = go_dot_float(text) {
                return MetaValue::Number(f);
            }
        }
        _ => {}
    }
    MetaValue::String(text.to_owned())
}

/// Go's `strconv.ParseInt(s, 0, 64)`, then `ParseUint(s, 0, 64)`: a sign
/// (for the signed form), then `0x`, `0o`, `0b` or a leading `0` for
/// octal, else decimal.
fn go_int(s: &str) -> Option<i128> {
    let (neg, body) = match s.as_bytes().first()? {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let lower = body.get(..2).map(str::to_ascii_lowercase);
    let (radix, digits) = match lower.as_deref() {
        Some("0x") => (16, &body[2..]),
        Some("0o") => (8, &body[2..]),
        Some("0b") => (2, &body[2..]),
        _ if body.len() > 1 && body.starts_with('0') => (8, &body[1..]),
        _ => (10, body),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    let n = i128::from(u64::from_str_radix(digits, radix).ok()?);
    if neg {
        // Down to i64::MIN; ParseUint takes no sign.
        (n <= 1 << 63).then_some(-n)
    } else {
        Some(n)
    }
}

/// yaml.v2's `^[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?$`.
fn yaml_style_float(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - start
    };
    if b.get(i) == Some(&b'.') {
        i += 1;
        if digits(&mut i) == 0 {
            return false;
        }
    } else {
        if digits(&mut i) == 0 {
            return false;
        }
        if b.get(i) == Some(&b'.') {
            i += 1;
            digits(&mut i);
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'-' | b'+')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == b.len()
}

/// Go's `ParseFloat` on a scalar starting with `.`: decimal digits, an
/// optional exponent, and `_` only between digits.
fn go_dot_float(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'_' {
            let digit = |j: Option<&u8>| j.is_some_and(u8::is_ascii_digit);
            if !digit(i.checked_sub(1).and_then(|j| b.get(j))) || !digit(b.get(i + 1)) {
                return None;
            }
        }
    }
    let plain: String = s.chars().filter(|&c| c != '_').collect();
    // Rust accepts `.5` and `.5e3` as Go does; refuse what Go would not
    // read as a decimal number, such as `.e5` or `.inf` spelled otherwise.
    if !yaml_style_float(&plain) {
        return None;
    }
    plain.parse::<f64>().ok().filter(|f| f.is_finite())
}

/// A plain key resolved and printed as Go's `fmt.Sprintf("%v", k)` prints
/// it, which is how the service names the keys of nested maps. An integer
/// stays an integer in Go, so it prints whole.
fn go_key(text: &str) -> String {
    match resolve(text) {
        MetaValue::Null => "<nil>".to_owned(),
        MetaValue::Bool(b) => b.to_string(),
        MetaValue::Number(f) => match go_int(&text.replace('_', "")) {
            Some(n) => n.to_string(),
            None => go_float(f),
        },
        _ => text.to_owned(),
    }
}

/// A float64 as Go's `%v` prints it (`strconv.FormatFloat(f, 'g', -1,
/// 64)`): the shortest digits that read back, in `%e` form with at least
/// two exponent digits when the exponent is below -4 or at least 6.
pub(crate) fn go_float(f: f64) -> String {
    if f.is_nan() {
        return "NaN".to_owned();
    }
    if f.is_infinite() {
        return if f > 0.0 { "+Inf" } else { "-Inf" }.to_owned();
    }
    if f == 0.0 {
        return if f.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    // Rust's `{:e}` is the shortest round-trip form: `d.ddde±x`.
    let sci = format!("{:e}", f.abs());
    let (mantissa, exp) = sci.split_once('e').expect("{:e} has an exponent");
    let exp: i32 = exp.parse().expect("an integer exponent");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let nd = i32::try_from(digits.len()).expect("few digits");
    let sign = if f < 0.0 { "-" } else { "" };
    if !(-4..6).contains(&exp) {
        let (first, rest) = digits.split_at(1);
        let frac = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let esign = if exp < 0 { '-' } else { '+' };
        return format!("{sign}{first}{frac}e{esign}{:02}", exp.abs());
    }
    // %f with just enough decimals for the digits.
    let point = exp + 1;
    let body = if point <= 0 {
        format!("0.{}{digits}", "0".repeat(point.unsigned_abs() as usize))
    } else if point >= nd {
        format!("{digits}{}", "0".repeat((point - nd) as usize))
    } else {
        let (int, frac) = digits.split_at(point as usize);
        format!("{int}.{frac}")
    };
    format!("{sign}{body}")
}

/// yaml.v2's tag for a scalar, for its type errors.
fn tag(n: &Node) -> &'static str {
    match n {
        Node::Scalar { quoted: true, .. } => "!!str",
        Node::Scalar { text, .. } => match resolve(text) {
            MetaValue::Null => "!!null",
            MetaValue::Bool(_) => "!!bool",
            MetaValue::Number(_) if go_int(&text.replace('_', "")).is_some() => "!!int",
            MetaValue::Number(_) => "!!float",
            _ => "!!str",
        },
        Node::Seq { .. } => "!!seq",
        Node::Map { .. } => "!!map",
        Node::Null { .. } => "!!null",
    }
}

fn value(n: &Node) -> MetaValue {
    match n {
        Node::Scalar {
            text, quoted: true, ..
        } => MetaValue::String(text.clone()),
        Node::Scalar { text, .. } => resolve(text),
        Node::Null { .. } => MetaValue::Null,
        Node::Seq { items, .. } => MetaValue::List(items.iter().map(value).collect()),
        Node::Map { entries, .. } => {
            MetaValue::Map(entries.iter().map(|(k, v)| (go_key(k), value(v))).collect())
        }
    }
}

/// A descriptor's `metadata` value read as the service reads it; `None`
/// for no metadata. The error is yaml.v2's, for a value that is not a map.
pub fn from_yaml(n: &Node) -> Result<Option<Metadata>, String> {
    match n {
        Node::Null { .. } => Ok(None),
        Node::Map { entries, .. } if entries.is_empty() => Ok(None),
        Node::Map { entries, .. } => Ok(Some(Arc::new(
            entries.iter().map(|(k, v)| (k.clone(), value(v))).collect(),
        ))),
        Node::Scalar { text, .. } => Err(format!(
            "yaml: unmarshal errors:\n  line {}: cannot unmarshal {} `{text}` into map[string]interface {{}}",
            n.line(),
            tag(n)
        )),
        Node::Seq { .. } => Err(format!(
            "yaml: unmarshal errors:\n  line {}: cannot unmarshal !!seq into map[string]interface {{}}",
            n.line()
        )),
    }
}

/// Merges `src` into `dest` as the service merges the metadata of the
/// descriptors that passed: a key `dest` lacks is added, two maps under
/// one key merge, and otherwise the value already there stays.
pub fn merge(dest: &mut Vec<(String, MetaValue)>, src: &[(String, MetaValue)]) {
    for (k, v) in src {
        match dest.iter_mut().find(|(dk, _)| dk == k) {
            None => dest.push((k.clone(), v.clone())),
            Some((_, MetaValue::Map(d))) => {
                if let MetaValue::Map(s) = v {
                    merge(d, s);
                }
            }
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::yaml::parse;
    use super::*;

    fn meta(yaml: &str) -> Result<Option<Metadata>, String> {
        let doc = parse(yaml).unwrap();
        let Node::Map { entries, .. } = doc else {
            panic!("a map")
        };
        from_yaml(&entries[0].1)
    }

    fn one(yaml: &str) -> MetaValue {
        let m = meta(&format!("m:\n  v: {yaml}\n")).unwrap().unwrap();
        m[0].1.clone()
    }

    #[test]
    fn scalars_resolve_as_yaml_v2_resolves_them() {
        use MetaValue::*;
        for (text, want) in [
            ("~", Null),
            ("null", Null),
            ("NULL", Null),
            ("yes", Bool(true)),
            ("On", Bool(true)),
            ("y", Bool(true)),
            ("TRUE", Bool(true)),
            ("off", Bool(false)),
            ("N", Bool(false)),
            ("42", Number(42.0)),
            ("-7", Number(-7.0)),
            ("+7", Number(7.0)),
            ("1_000", Number(1000.0)),
            ("0x1F", Number(31.0)),
            ("0o17", Number(15.0)),
            ("017", Number(15.0)),
            ("0b101", Number(5.0)),
            ("-0b101", Number(-5.0)),
            ("18446744073709551615", Number(18_446_744_073_709_551_615.0)),
            ("-9223372036854775808", Number(-9_223_372_036_854_775_808.0)),
            ("08", Number(8.0)),
            ("1.5", Number(1.5)),
            ("1.", Number(1.0)),
            ("-2.5e3", Number(-2500.0)),
            (".5", Number(0.5)),
            (".5e1", Number(5.0)),
            (".inf", Number(f64::INFINITY)),
            ("-.Inf", Number(f64::NEG_INFINITY)),
            ("'42'", String("42".into())),
            ("\"yes\"", String("yes".into())),
            ("service_1", String("service_1".into())),
            ("2001-12-14", String("2001-12-14".into())),
            ("1e999", String("1e999".into())),
            ("0x", String("0x".into())),
            ("-", String("-".into())),
            ("1.2.3", String("1.2.3".into())),
            (".", String(".".into())),
            (".e5", String(".e5".into())),
        ] {
            assert_eq!(one(text), want, "{text}");
        }
        assert!(matches!(one(".nan"), Number(f) if f.is_nan()));
    }

    #[test]
    fn nested_keys_print_as_go_prints_them() {
        let m = meta("m:\n  top 0x10: 1\n  n:\n    0x10: a\n    yes: b\n    1.0e6: c\n    -3: e\n    1.5: f\n    name: g\n    0xE: h\n    9223372036854775807: i\n")
            .unwrap()
            .unwrap();
        // The top map's keys are as written.
        assert_eq!(m[0].0, "top 0x10");
        let MetaValue::Map(n) = &m[1].1 else {
            panic!("a map")
        };
        let keys: Vec<&str> = n.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            [
                "16",
                "true",
                "1e+06",
                "-3",
                "1.5",
                "name",
                "14",
                "9223372036854775807"
            ]
        );
    }

    #[test]
    fn floats_print_as_go_prints_them() {
        for (f, want) in [
            (0.0, "0"),
            (-0.0, "-0"),
            (1.0, "1"),
            (1.5, "1.5"),
            (100_000.0, "100000"),
            (1_000_000.0, "1e+06"),
            (123_456.0, "123456"),
            (1_234_567.0, "1.234567e+06"),
            (12_345_678.9, "1.23456789e+07"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1.25e-7, "1.25e-07"),
            (-2.5e300, "-2.5e+300"),
            (f64::INFINITY, "+Inf"),
            (f64::NEG_INFINITY, "-Inf"),
            (f64::NAN, "NaN"),
        ] {
            assert_eq!(go_float(f), want, "{f}");
        }
    }

    #[test]
    fn lists_maps_and_empty_values() {
        let m = meta(
            "m:\n  service_with_quota:\n    name: \"service_1\"\n  tags: [a, 1, true]\n  none:\n",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            *m,
            vec![
                (
                    "service_with_quota".to_owned(),
                    MetaValue::Map(vec![(
                        "name".to_owned(),
                        MetaValue::String("service_1".into())
                    )])
                ),
                (
                    "tags".to_owned(),
                    MetaValue::List(vec![
                        MetaValue::String("a".into()),
                        MetaValue::Number(1.0),
                        MetaValue::Bool(true)
                    ])
                ),
                ("none".to_owned(), MetaValue::Null),
            ]
        );
        assert_eq!(meta("m:\n").unwrap(), None);
        assert_eq!(meta("m: {}\n").unwrap(), None);
    }

    #[test]
    fn a_metadata_value_that_is_not_a_map_is_refused_as_yaml_v2_refuses_it() {
        assert_eq!(
            meta("m: foo\n").unwrap_err(),
            "yaml: unmarshal errors:\n  line 1: cannot unmarshal !!str `foo` into map[string]interface {}"
        );
        assert_eq!(
            meta("\nm: 5\n").unwrap_err(),
            "yaml: unmarshal errors:\n  line 2: cannot unmarshal !!int `5` into map[string]interface {}"
        );
        assert_eq!(
            meta("m: 1.5\n").unwrap_err(),
            "yaml: unmarshal errors:\n  line 1: cannot unmarshal !!float `1.5` into map[string]interface {}"
        );
        assert_eq!(
            meta("m: yes\n").unwrap_err(),
            "yaml: unmarshal errors:\n  line 1: cannot unmarshal !!bool `yes` into map[string]interface {}"
        );
        assert_eq!(
            meta("m: '5'\n").unwrap_err(),
            "yaml: unmarshal errors:\n  line 1: cannot unmarshal !!str `5` into map[string]interface {}"
        );
        assert_eq!(
            meta("m:\n  - a\n").unwrap_err(),
            "yaml: unmarshal errors:\n  line 2: cannot unmarshal !!seq into map[string]interface {}"
        );
    }

    #[test]
    fn merging_keeps_the_first_value_and_joins_maps() {
        let mut dest = vec![
            ("a".to_owned(), MetaValue::Number(1.0)),
            (
                "m".to_owned(),
                MetaValue::Map(vec![("x".to_owned(), MetaValue::Bool(true))]),
            ),
        ];
        merge(
            &mut dest,
            &[
                ("a".to_owned(), MetaValue::Number(2.0)),
                (
                    "m".to_owned(),
                    MetaValue::Map(vec![
                        ("x".to_owned(), MetaValue::Bool(false)),
                        ("y".to_owned(), MetaValue::Null),
                    ]),
                ),
                ("b".to_owned(), MetaValue::String("new".into())),
            ],
        );
        assert_eq!(
            dest,
            vec![
                ("a".to_owned(), MetaValue::Number(1.0)),
                (
                    "m".to_owned(),
                    MetaValue::Map(vec![
                        ("x".to_owned(), MetaValue::Bool(true)),
                        ("y".to_owned(), MetaValue::Null)
                    ])
                ),
                ("b".to_owned(), MetaValue::String("new".into())),
            ]
        );
        // A map under a key holding a scalar leaves the scalar.
        let mut dest = vec![("a".to_owned(), MetaValue::Number(1.0))];
        merge(&mut dest, &[("a".to_owned(), MetaValue::Map(vec![]))]);
        assert_eq!(dest, vec![("a".to_owned(), MetaValue::Number(1.0))]);
    }
}
