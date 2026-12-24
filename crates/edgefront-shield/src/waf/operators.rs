//! The operators: how a rule tests each value once its transformations
//! have run.
//!
//! [`Matcher::new`] compiles a parsed [`Operator`] once, when the ruleset
//! loads: regexes, phrase automata, address lists and byte ranges are built
//! then, and data files are read then, so a request never compiles or reads
//! anything. [`Matcher::matches`] tests one value. Operators whose argument
//! holds macros (`@ge %{tx.inbound_anomaly_score_threshold}`) expand it per
//! test through [`Expand`]; a literal argument is prepared at compile time.
//!
//! Each operator follows ModSecurity's (libmodsecurity 3) semantics, so CRS
//! rules match the same values here:
//!
//! - `@rx` and `@rxGlobal` compile with dot-all and multi-line on, as
//!   ModSecurity does, and match bytes rather than text: `.` matches any
//!   byte, and `(?i)` folds ASCII only, as PCRE does without its UTF mode.
//!   An empty pattern matches everything. They run on the regex crate,
//!   which matches in time linear in the input whatever the pattern, so no
//!   value can make a rule backtrack; the price is that backreferences and
//!   lookaround are refused when the rule loads, and no CRS rule uses them.
//! - `@pm` matches any of its phrases anywhere in the value, ignoring ASCII
//!   case; `@pmFromFile` reads its phrases one per line from files next to
//!   the rule file. Both run on one Aho-Corasick automaton per list.
//! - `@eq`, `@ge`, `@gt`, `@le` and `@lt` read both sides as integers the
//!   way C's `stoi` does: leading whitespace, a sign and the digits up to
//!   the first other byte, and 0 when there are none or they overflow.
//! - `@beginsWith`, `@endsWith`, `@contains`, `@containsWord`, `@streq`,
//!   `@strmatch` and `@within` compare bytes exactly, with case.
//! - `@ipMatch` and `@ipMatchFromFile` take IPv4 and IPv6 addresses and
//!   CIDR blocks and match a value that is an address inside one of them.
//! - `@validateByteRange`, `@validateUrlEncoding` and
//!   `@validateUtf8Encoding` match when the value breaks the rule: a byte
//!   outside the ranges, a `%` without two hex digits, or bytes that are
//!   not UTF-8 (overlong forms, surrogates and code points past U+10FFFF
//!   included).
//!
//! With `capture`, a matching `@rx` gives its whole match and up to nine
//! groups for `TX:0` to `TX:9`, `@rxGlobal` the same for every match in
//! turn, and `@pm`, `@pmFromFile`, `@contains`, `@containsWord`,
//! `@strmatch` and `@within` the bytes they found. A negated operator
//! captures nothing.
//!
//! `@detectSQLi` and `@detectXSS` are not compiled here yet: they are
//! ports of libinjection and get their own module.

use std::borrow::Cow;
use std::fmt;
use std::net::IpAddr;
use std::path::Path;

use aho_corasick::AhoCorasick;
use regex::bytes::{Regex, RegexBuilder};

use super::seclang::{MacroString, Operator, OperatorKind};

/// The most groups a capture keeps from one match: the match itself and
/// nine groups, `TX:0` to `TX:9`, as ModSecurity keeps.
pub const MAX_CAPTURES: usize = 10;

/// The largest program, and lazy DFA cache, one `@rx` may compile to:
/// above the regex crate's 10 MiB default, so the CRS's long word lists
/// fit with room to spare, and still a bound on what one rule can cost.
const REGEX_SIZE_LIMIT: usize = 32 << 20;

/// Why an operator could not be compiled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorError(pub String);

impl fmt::Display for OperatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OperatorError {}

/// Expands the macros of an operator's argument while a rule runs: the
/// engine resolves `%{tx.allowed_methods}` and the like from the
/// transaction.
pub trait Expand {
    fn expand(&self, argument: &MacroString) -> Vec<u8>;
}

/// No macros to expand, for operators whose argument is a literal.
impl Expand for () {
    fn expand(&self, argument: &MacroString) -> Vec<u8> {
        argument.to_string().into_bytes()
    }
}

/// A compiled operator, ready to test values.
#[derive(Clone, Debug)]
pub struct Matcher {
    kind: OperatorKind,
    negated: bool,
    imp: Imp,
}

#[derive(Clone, Debug)]
enum Imp {
    Rx(Regex),
    RxGlobal(Regex),
    Pm(Phrases),
    Num(Cmp, Arg<i64>),
    Str(StrOp, Arg<Vec<u8>>),
    StrMatch(Vec<u8>),
    Ip(Vec<Cidr>),
    ByteRange(Box<[bool; 256]>),
    UrlEncoding,
    Utf8Encoding,
    Always(bool),
}

/// An argument as written: known at compile time, or with macros to
/// expand per test.
#[derive(Clone, Debug)]
enum Arg<T> {
    Literal(T),
    Macro(MacroString),
}

#[derive(Clone, Copy, Debug)]
enum Cmp {
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
}

#[derive(Clone, Copy, Debug)]
enum StrOp {
    BeginsWith,
    EndsWith,
    Contains,
    ContainsWord,
    StrEq,
    Within,
}

/// A phrase list on one automaton.
#[derive(Clone, Debug)]
struct Phrases {
    automaton: AhoCorasick,
}

/// An address block: an address and a prefix length in bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cidr {
    addr: IpAddr,
    prefix: u8,
}

impl Matcher {
    /// Compiles `op`. `dir` is the directory `@pmFromFile` and
    /// `@ipMatchFromFile` read their files from: the rule file's own.
    pub fn new(op: &Operator, dir: &Path) -> Result<Matcher, OperatorError> {
        use OperatorKind as K;
        let lit = || -> Result<&str, OperatorError> {
            op.argument.as_literal().ok_or_else(|| {
                OperatorError(format!("@{} takes no macros: {}", op.kind, op.argument))
            })
        };
        let imp = match op.kind {
            K::Rx => Imp::Rx(compile_regex(lit()?)?),
            K::RxGlobal => Imp::RxGlobal(compile_regex(lit()?)?),
            K::Pm => Imp::Pm(Phrases::new(&pm_phrases(lit()?)?)?),
            K::PmFromFile => Imp::Pm(Phrases::new(&phrases_from_files(lit()?, dir)?)?),
            K::Eq => num(Cmp::Eq, &op.argument),
            K::Ge => num(Cmp::Ge, &op.argument),
            K::Gt => num(Cmp::Gt, &op.argument),
            K::Le => num(Cmp::Le, &op.argument),
            K::Lt => num(Cmp::Lt, &op.argument),
            K::BeginsWith => string(StrOp::BeginsWith, &op.argument),
            K::EndsWith => string(StrOp::EndsWith, &op.argument),
            K::Contains => string(StrOp::Contains, &op.argument),
            K::ContainsWord => string(StrOp::ContainsWord, &op.argument),
            K::StrEq => string(StrOp::StrEq, &op.argument),
            K::Within => string(StrOp::Within, &op.argument),
            K::StrMatch => Imp::StrMatch(lit()?.as_bytes().to_vec()),
            K::IpMatch => Imp::Ip(parse_cidrs(lit()?.split(','))?),
            K::IpMatchFromFile => {
                let mut lines = Vec::new();
                for (_, text) in read_data_files(lit()?, dir)? {
                    lines.extend(text.lines().map(str::to_owned));
                }
                Imp::Ip(parse_cidrs(lines.iter().map(String::as_str))?)
            }
            K::ValidateByteRange => Imp::ByteRange(parse_byte_ranges(lit()?)?),
            K::ValidateUrlEncoding => Imp::UrlEncoding,
            K::ValidateUtf8Encoding => Imp::Utf8Encoding,
            K::UnconditionalMatch => Imp::Always(true),
            K::NoMatch => Imp::Always(false),
            K::DetectSqli | K::DetectXss => {
                return Err(OperatorError(format!(
                    "@{} needs the libinjection port, which is not built yet",
                    op.kind
                )));
            }
        };
        Ok(Matcher {
            kind: op.kind,
            negated: op.negated,
            imp,
        })
    }

    /// The operator this was compiled from.
    pub fn kind(&self) -> OperatorKind {
        self.kind
    }

    /// Whether the operator is negated (`!@rx`).
    pub fn negated(&self) -> bool {
        self.negated
    }

    /// Tests `value`, negation applied. With `captures`, a match that
    /// captures fills it (cleared first) with at most [`MAX_CAPTURES`]
    /// values for `@rx` and those of every match for `@rxGlobal`; it is
    /// left empty otherwise.
    pub fn matches(
        &self,
        value: &[u8],
        env: &dyn Expand,
        mut captures: Option<&mut Vec<Vec<u8>>>,
    ) -> bool {
        if let Some(c) = captures.as_deref_mut() {
            c.clear();
        }
        if self.negated {
            return !self.test(value, env, None);
        }
        self.test(value, env, captures)
    }

    fn test(&self, v: &[u8], env: &dyn Expand, captures: Option<&mut Vec<Vec<u8>>>) -> bool {
        match &self.imp {
            Imp::Rx(re) => match captures {
                None => re.is_match(v),
                Some(out) => match re.captures(v) {
                    None => false,
                    Some(caps) => {
                        push_groups(out, &caps);
                        true
                    }
                },
            },
            Imp::RxGlobal(re) => match captures {
                None => re.is_match(v),
                Some(out) => {
                    for caps in re.captures_iter(v) {
                        push_groups(out, &caps);
                    }
                    !out.is_empty()
                }
            },
            Imp::Pm(p) => match p.automaton.find(v) {
                None => false,
                Some(m) => {
                    capture(captures, &v[m.range()]);
                    true
                }
            },
            Imp::Num(cmp, arg) => {
                let rhs = match arg {
                    Arg::Literal(n) => *n,
                    Arg::Macro(m) => stoi(&env.expand(m)),
                };
                let lhs = stoi(v);
                match cmp {
                    Cmp::Eq => lhs == rhs,
                    Cmp::Ge => lhs >= rhs,
                    Cmp::Gt => lhs > rhs,
                    Cmp::Le => lhs <= rhs,
                    Cmp::Lt => lhs < rhs,
                }
            }
            Imp::Str(op, arg) => {
                let expanded;
                let p: &[u8] = match arg {
                    Arg::Literal(p) => p,
                    Arg::Macro(m) => {
                        expanded = env.expand(m);
                        &expanded
                    }
                };
                match op {
                    StrOp::BeginsWith => v.starts_with(p),
                    StrOp::EndsWith => v.ends_with(p),
                    StrOp::StrEq => v == p,
                    StrOp::Contains => find(v, p).is_some_and(|_| {
                        capture(captures, p);
                        true
                    }),
                    StrOp::ContainsWord => contains_word(v, p).is_some_and(|_| {
                        capture(captures, p);
                        true
                    }),
                    // The value is looked for in the argument, and an empty
                    // value is within anything.
                    StrOp::Within => {
                        (v.is_empty() || find(p, v).is_some()) && {
                            capture(captures, v);
                            true
                        }
                    }
                }
            }
            Imp::StrMatch(p) => find(v, p).is_some_and(|_| {
                capture(captures, p);
                true
            }),
            Imp::Ip(blocks) => parse_ip(v).is_some_and(|ip| blocks.iter().any(|b| b.contains(ip))),
            Imp::ByteRange(allowed) => v.iter().any(|&b| !allowed[usize::from(b)]),
            Imp::UrlEncoding => !valid_url_encoding(v),
            Imp::Utf8Encoding => std::str::from_utf8(v).is_err(),
            Imp::Always(m) => *m,
        }
    }
}

fn push_groups(out: &mut Vec<Vec<u8>>, caps: &regex::bytes::Captures<'_>) {
    out.extend(
        caps.iter()
            .take(MAX_CAPTURES)
            .map(|g| g.map_or_else(Vec::new, |m| m.as_bytes().to_vec())),
    );
}

fn capture(captures: Option<&mut Vec<Vec<u8>>>, found: &[u8]) {
    if let Some(c) = captures {
        c.push(found.to_vec());
    }
}

// Regexes.

fn compile_regex(pattern: &str) -> Result<Regex, OperatorError> {
    // ModSecurity reads an empty pattern as `.*`.
    let pattern = if pattern.is_empty() {
        Cow::Borrowed(".*")
    } else {
        from_pcre(pattern)
    };
    RegexBuilder::new(&pattern)
        .unicode(false)
        .dot_matches_new_line(true)
        .multi_line(true)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| OperatorError(format!("@rx pattern does not compile: {e}")))
}

/// Rewrites what PCRE and the regex crate read differently, so a pattern
/// means here what it means to ModSecurity:
///
/// - PCRE takes a backslash before any byte that is not a letter or digit
///   as that byte, where the regex crate reads `\<` and `\>` as word
///   boundaries (and refuses them in a class): they become `<` and `>`.
/// - PCRE takes a `{` that does not open a counted repetition (`{2}`,
///   `{2,}`, `{2,5}`) as a literal brace; the regex crate refuses it.
/// - In a class, PCRE takes `[` (unless it opens `[:alpha:]`), `&&`, `--`
///   and `~~` literally, where the regex crate reads a nested class and
///   set operations.
fn from_pcre(pattern: &str) -> Cow<'_, str> {
    let b = pattern.as_bytes();
    let mut out = String::with_capacity(pattern.len() + 8);
    let mut changed = false;
    let mut in_class = false;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b'\\' => match b.get(i + 1) {
                Some(&e @ (b'<' | b'>')) => {
                    out.push(char::from(e));
                    changed = true;
                    i += 2;
                    continue;
                }
                Some(&e) if e.is_ascii() => {
                    out.push('\\');
                    out.push(char::from(e));
                    i += 2;
                    continue;
                }
                // A backslash before a non-ASCII byte escapes that byte.
                Some(_) => {
                    changed = true;
                    i += 1;
                    continue;
                }
                None => {}
            },
            b'[' if !in_class => {
                in_class = true;
                out.push('[');
                i += 1;
                // A `]` first in the class (after an optional `^`) is literal.
                if b.get(i) == Some(&b'^') {
                    out.push('^');
                    i += 1;
                }
                if b.get(i) == Some(&b']') {
                    out.push_str("\\]");
                    changed = true;
                    i += 1;
                }
                continue;
            }
            b'[' if b.get(i + 1) == Some(&b':') => {
                // A POSIX class inside a class: copy it to its `:]`.
                if let Some(end) = pattern[i + 2..].find(":]") {
                    out.push_str(&pattern[i..i + 2 + end + 2]);
                    i += 2 + end + 2;
                    continue;
                }
                out.push_str("\\[");
                changed = true;
                i += 1;
                continue;
            }
            b'[' => {
                out.push_str("\\[");
                changed = true;
                i += 1;
                continue;
            }
            b']' if in_class => in_class = false,
            b'&' | b'~' | b'-' if in_class && b.get(i + 1) == Some(&c) => {
                out.push('\\');
                out.push(char::from(c));
                changed = true;
                i += 1;
                continue;
            }
            b'{' if !in_class && !opens_repetition(&b[i..]) => {
                out.push_str("\\{");
                changed = true;
                i += 1;
                continue;
            }
            _ if !c.is_ascii() => {
                // PCRE without its UTF mode reads the pattern as bytes, so a
                // non-ASCII character is its UTF-8 bytes, each one its own
                // member of a class and a quantifier after it repeating its
                // last byte. `\xHH` says the same to the regex crate.
                use std::fmt::Write as _;
                let _ = write!(out, "\\x{c:02X}");
                changed = true;
                i += 1;
                continue;
            }
            _ => {}
        }
        out.push(char::from(c));
        i += 1;
    }
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(pattern)
    }
}

/// Whether `s`, which starts with `{`, opens `{n}`, `{n,}` or `{n,m}`.
fn opens_repetition(s: &[u8]) -> bool {
    let Some(end) = s.iter().position(|&b| b == b'}') else {
        return false;
    };
    let inner = &s[1..end];
    let (lo, hi) = match inner.iter().position(|&b| b == b',') {
        Some(p) => (&inner[..p], Some(&inner[p + 1..])),
        None => (inner, None),
    };
    !lo.is_empty()
        && lo.iter().all(u8::is_ascii_digit)
        && hi.is_none_or(|h| h.iter().all(u8::is_ascii_digit))
}

// Phrases.

impl Phrases {
    fn new(phrases: &[Vec<u8>]) -> Result<Phrases, OperatorError> {
        if phrases.is_empty() {
            return Err(OperatorError("phrase list is empty".to_owned()));
        }
        let automaton = AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build(phrases)
            .map_err(|e| OperatorError(format!("phrase list does not build: {e}")))?;
        Ok(Phrases { automaton })
    }
}

/// `@pm`'s phrases: split at whitespace after the argument's surrounding
/// double quotes are dropped and `|hex|` runs decoded, as ModSecurity's
/// `parse_pm_content` does. A backslash is an ordinary byte, as in
/// libmodsecurity 3.
fn pm_phrases(arg: &str) -> Result<Vec<Vec<u8>>, OperatorError> {
    let mut s = arg.trim().as_bytes();
    if let [b'"', inner @ .., b'"'] = s {
        s = inner;
    }
    let mut out = Vec::new();
    let mut phrase = Vec::new();
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'|' => {
                let Some(len) = s[i + 1..].iter().position(|&b| b == b'|') else {
                    return Err(OperatorError(format!("@pm {arg}: | has no closing |")));
                };
                let hex: Vec<u8> = s[i + 1..i + 1 + len]
                    .iter()
                    .copied()
                    .filter(|b| !b.is_ascii_whitespace())
                    .collect();
                if !hex.len().is_multiple_of(2) {
                    return Err(OperatorError(format!(
                        "@pm {arg}: odd number of hex digits between | and |"
                    )));
                }
                for pair in hex.chunks(2) {
                    match (hex_val(pair[0]), hex_val(pair[1])) {
                        (Some(h), Some(l)) => phrase.push(h << 4 | l),
                        _ => {
                            return Err(OperatorError(format!(
                                "@pm {arg}: not a hex digit between | and |"
                            )));
                        }
                    }
                }
                i += len + 2;
            }
            b if b.is_ascii_whitespace() => {
                if !phrase.is_empty() {
                    out.push(std::mem::take(&mut phrase));
                }
                i += 1;
            }
            b => {
                phrase.push(b);
                i += 1;
            }
        }
    }
    if !phrase.is_empty() {
        out.push(phrase);
    }
    Ok(out)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Reads each file the argument names (space-separated, relative to `dir`
/// unless absolute). Remote files are refused: a ruleset loads from disk.
fn read_data_files(arg: &str, dir: &Path) -> Result<Vec<(String, String)>, OperatorError> {
    let mut out = Vec::new();
    for name in arg.split_ascii_whitespace() {
        if name.starts_with("http://") || name.starts_with("https://") {
            return Err(OperatorError(format!(
                "{name}: data files are read from disk, not fetched"
            )));
        }
        let path = dir.join(name);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| OperatorError(format!("{}: {e}", path.display())))?;
        out.push((name.to_owned(), text));
    }
    Ok(out)
}

/// `@pmFromFile`'s phrases: one per line, without the line end; blank
/// lines and lines starting with `#` are skipped.
fn phrases_from_files(arg: &str, dir: &Path) -> Result<Vec<Vec<u8>>, OperatorError> {
    let mut out = Vec::new();
    for (_, text) in read_data_files(arg, dir)? {
        for line in text.lines() {
            if !line.is_empty() && !line.starts_with('#') {
                out.push(line.as_bytes().to_vec());
            }
        }
    }
    Ok(out)
}

// Numbers.

fn num(cmp: Cmp, arg: &MacroString) -> Imp {
    let arg = match arg.as_literal() {
        Some(s) => Arg::Literal(stoi(s.as_bytes())),
        None => Arg::Macro(arg.clone()),
    };
    Imp::Num(cmp, arg)
}

/// Reads an integer as C's `stoi` does, with 0 for anything it would throw
/// on: no digits after the optional whitespace and sign, or an overflow.
fn stoi(v: &[u8]) -> i64 {
    let mut i = 0;
    while i < v.len() && matches!(v[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
        i += 1;
    }
    let negative = match v.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let mut n: i64 = 0;
    let start = i;
    while let Some(d) = v.get(i).filter(|b| b.is_ascii_digit()) {
        let d = i64::from(d - b'0');
        let next = n.checked_mul(10).and_then(|n| {
            if negative {
                n.checked_sub(d)
            } else {
                n.checked_add(d)
            }
        });
        match next {
            Some(x) => n = x,
            None => return 0,
        }
        i += 1;
    }
    if i == start { 0 } else { n }
}

// Strings.

fn string(op: StrOp, arg: &MacroString) -> Imp {
    let arg = match arg.as_literal() {
        Some(s) => Arg::Literal(s.as_bytes().to_vec()),
        None => Arg::Macro(arg.clone()),
    };
    Imp::Str(op, arg)
}

/// The first offset of `needle` in `haystack`; an empty needle is at 0.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > haystack.len() {
        return None;
    }
    let (first, rest) = (needle[0], &needle[1..]);
    let last_start = haystack.len() - needle.len();
    let mut from = 0;
    while from <= last_start {
        let i = from
            + haystack[from..=last_start]
                .iter()
                .position(|&b| b == first)?;
        if &haystack[i + 1..i + needle.len()] == rest {
            return Some(i);
        }
        from = i + 1;
    }
    None
}

/// Where `word` first occurs in `v` with no word byte (an ASCII letter,
/// digit or `_`) on either side. An empty word is found at 0.
fn contains_word(v: &[u8], word: &[u8]) -> Option<usize> {
    if word.is_empty() {
        return Some(0);
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut from = 0;
    while let Some(i) = find(&v[from..], word).map(|i| i + from) {
        let end = i + word.len();
        let before = i == 0 || !is_word(v[i - 1]);
        let after = end == v.len() || !is_word(v[end]);
        if before && after {
            return Some(i);
        }
        from = i + 1;
    }
    None
}

// Addresses.

impl Cidr {
    fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => prefix_eq(
                u128::from(u32::from(net)),
                u128::from(u32::from(ip)),
                self.prefix,
                32,
            ),
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                prefix_eq(u128::from(net), u128::from(ip), self.prefix, 128)
            }
            // An IPv4-mapped IPv6 value (::ffff:a.b.c.d) is tested as the
            // IPv4 address it carries.
            (IpAddr::V4(_), IpAddr::V6(ip)) => ip
                .to_ipv4_mapped()
                .is_some_and(|v4| self.contains(IpAddr::V4(v4))),
            (IpAddr::V6(_), IpAddr::V4(_)) => false,
        }
    }
}

fn prefix_eq(net: u128, ip: u128, prefix: u8, bits: u8) -> bool {
    let shift = u32::from(bits - prefix);
    // A shift of 128 (a /0 over IPv6) matches everything.
    net.checked_shr(shift).unwrap_or(0) == ip.checked_shr(shift).unwrap_or(0)
}

fn parse_cidrs<'a>(items: impl Iterator<Item = &'a str>) -> Result<Vec<Cidr>, OperatorError> {
    let mut out = Vec::new();
    for item in items {
        let item = item.trim();
        if item.is_empty() || item.starts_with('#') {
            continue;
        }
        let (addr, prefix) = match item.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (item, None),
        };
        let addr: IpAddr = addr
            .parse()
            .map_err(|_| OperatorError(format!("{item:?} is not an IP address or block")))?;
        let bits = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            None => bits,
            Some(p) => p
                .parse::<u8>()
                .ok()
                .filter(|&p| p <= bits)
                .ok_or_else(|| OperatorError(format!("{item:?} has a bad prefix length")))?,
        };
        out.push(Cidr { addr, prefix });
    }
    if out.is_empty() {
        return Err(OperatorError("address list is empty".to_owned()));
    }
    Ok(out)
}

fn parse_ip(v: &[u8]) -> Option<IpAddr> {
    std::str::from_utf8(v).ok()?.trim().parse().ok()
}

// Validation.

/// `@validateByteRange`'s argument: comma-separated bytes and inclusive
/// ranges such as `9,10,13,32-126`.
fn parse_byte_ranges(arg: &str) -> Result<Box<[bool; 256]>, OperatorError> {
    let mut allowed = Box::new([false; 256]);
    let byte = |s: &str| {
        s.trim()
            .parse::<u8>()
            .map_err(|_| OperatorError(format!("@validateByteRange {arg}: {s:?} is not 0 to 255")))
    };
    for item in arg.split(',') {
        let (lo, hi) = match item.split_once('-') {
            Some((lo, hi)) => (byte(lo)?, byte(hi)?),
            None => {
                let b = byte(item)?;
                (b, b)
            }
        };
        if lo > hi {
            return Err(OperatorError(format!(
                "@validateByteRange {arg}: range {lo}-{hi} runs backwards"
            )));
        }
        for b in lo..=hi {
            allowed[usize::from(b)] = true;
        }
    }
    Ok(allowed)
}

/// Whether every `%` is followed by two hex digits.
fn valid_url_encoding(v: &[u8]) -> bool {
    let mut i = 0;
    while let Some(p) = v[i..].iter().position(|&b| b == b'%') {
        let at = i + p;
        match v.get(at + 1..at + 3) {
            Some([h, l]) if h.is_ascii_hexdigit() && l.is_ascii_hexdigit() => i = at + 3,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests;
