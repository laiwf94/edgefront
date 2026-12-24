use super::*;
use crate::waf::seclang::{MacroPart, Variable, parse};
use proptest::prelude::*;
use std::collections::HashMap;

/// Compiles the operator of `SecRule ARGS "<op>" "id:1"`.
fn try_op(op: &str, dir: &Path) -> Result<Matcher, OperatorError> {
    let src = format!("SecRule ARGS \"{op}\" \"id:1,phase:1,pass\"");
    let directives = parse(&src, "test.conf").unwrap_or_else(|e| panic!("{op}: {e}"));
    let crate::waf::seclang::DirectiveKind::Rule(rule) = &directives[0].kind else {
        panic!("not a rule");
    };
    Matcher::new(&rule.operator, dir)
}

fn op(op: &str) -> Matcher {
    try_op(op, Path::new(".")).unwrap_or_else(|e| panic!("{op}: {e}"))
}

fn err(op: &str) -> String {
    match try_op(op, Path::new(".")) {
        Ok(_) => panic!("{op} compiled"),
        Err(e) => e.to_string(),
    }
}

fn is(m: &Matcher, v: &[u8]) -> bool {
    m.matches(v, &(), None)
}

fn caps(m: &Matcher, v: &[u8]) -> Option<Vec<String>> {
    let mut out = vec![b"stale".to_vec()];
    let matched = m.matches(v, &(), Some(&mut out));
    let strs = out
        .iter()
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect();
    if matched {
        Some(strs)
    } else {
        assert!(out.is_empty(), "a miss left captures {strs:?}");
        None
    }
}

/// Expands `%{tx.<key>}` from a map, as the engine will from the
/// transaction.
struct Tx(HashMap<&'static str, &'static str>);

impl Expand for Tx {
    fn expand(&self, argument: &MacroString) -> Vec<u8> {
        let mut out = Vec::new();
        for part in &argument.parts {
            match part {
                MacroPart::Literal(s) => out.extend_from_slice(s.as_bytes()),
                MacroPart::Var {
                    variable: Variable::Tx,
                    key: Some(k),
                } => out.extend_from_slice(self.0.get(k.as_str()).unwrap_or(&"").as_bytes()),
                MacroPart::Var { .. } => panic!("unexpected macro {part:?}"),
            }
        }
        out
    }
}

fn tx(pairs: &[(&'static str, &'static str)]) -> Tx {
    Tx(pairs.iter().copied().collect())
}

// rx

#[test]
fn rx_matches_bytes_with_dot_all_and_multi_line() {
    let m = op("@rx ^a.c$");
    assert!(is(&m, b"abc"));
    assert!(is(&m, b"a\nc"), "dot matches a newline");
    assert!(is(&m, b"x\nabc\ny"), "^ and $ match at line ends");
    assert!(is(&m, b"a\xffc"), "dot matches a byte that is not UTF-8");
    assert!(!is(&m, b"abd"));

    // Case matters unless the pattern says otherwise, and (?i) folds ASCII.
    assert!(!is(&op("@rx select"), b"SELECT"));
    assert!(is(&op("@rx (?i)select"), b"SeLeCt"));

    // No operator name is @rx, and an empty pattern matches everything.
    assert!(is(&op("^GET"), b"GET /"));
    assert!(compile_regex("").unwrap().is_match(b""));
    assert_eq!(op("x").kind(), OperatorKind::Rx);
}

#[test]
fn rx_captures_the_match_and_nine_groups() {
    let m = op("@rx (a)(b)?(c)");
    assert_eq!(caps(&m, b"xacx").unwrap(), ["ac", "a", "", "c"]);
    assert_eq!(caps(&m, b"zzz"), None);

    let twelve = op("@rx (a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)(l)");
    let got = caps(&twelve, b"abcdefghijkl").unwrap();
    assert_eq!(got.len(), MAX_CAPTURES);
    assert_eq!(got[0], "abcdefghijkl");
    assert_eq!(got[9], "i");
}

#[test]
fn rx_global_captures_every_match() {
    let m = op("@rxGlobal ([a-z])([0-9])");
    assert_eq!(
        caps(&m, b"a1 b2 c3").unwrap(),
        ["a1", "a", "1", "b2", "b", "2", "c3", "c", "3"]
    );
    assert!(is(&m, b"--z9--"));
    assert!(!is(&m, b"--"));
    assert_eq!(caps(&m, b"--"), None);
}

#[test]
fn negated_operators_capture_nothing() {
    let m = op("!@rx ^a");
    assert!(m.negated());
    assert_eq!(caps(&m, b"bcd").unwrap(), Vec::<String>::new());
    assert_eq!(caps(&m, b"abc"), None);
}

#[test]
fn pcre_patterns_mean_what_they_mean_to_modsecurity() {
    // \< and \> are literal brackets in PCRE, in a class or out of one.
    assert!(is(&op(r"@rx [\<\>]"), b"<"));
    assert!(is(&op(r"@rx \<script\>"), b"<script>"));
    assert!(!is(&op(r"@rx \<script\>"), b"script"));
    // Other escaped punctuation stays escaped.
    assert!(is(&op(r"@rx [\!\~\=]"), b"~"));
    assert!(is(&op(r"@rx a\.b"), b"a.b"));
    assert!(!is(&op(r"@rx a\.b"), b"axb"));

    // A brace that opens no repetition is a literal brace.
    assert!(is(&op(r"@rx ^\(\s*\)\s+{"), b"() {"));
    assert!(is(&op("@rx a{2}"), b"aa"));
    assert!(!is(&op("@rx ^a{2}$"), b"a{2}"));
    assert!(is(&op("@rx ^a{2,}$"), b"aaaa"));
    assert!(is(&op("@rx ^a{1,2}$"), b"aa"));
    assert!(is(&op("@rx ^a{,2}$"), b"a{,2}"));
    assert!(is(&op("@rx ^a{x}$"), b"a{x}"));
    assert!(is(&op("@rx ^a{1,x}$"), b"a{1,x}"));
    assert!(is(&op("@rx ^a{$"), b"a{"));
    assert!(is(&op("@rx ^[{]$"), b"{"));

    // In a class: `]` first is literal, `[` is literal unless it opens a
    // POSIX class, and doubled `&`, `-` and `~` are not set operations.
    assert!(is(&op("@rx ^[]a]+$"), b"]a]"));
    assert!(is(&op("@rx ^[^]a]+$"), b"bc"));
    assert!(!is(&op("@rx ^[^]a]+$"), b"b]"));
    assert!(is(&op("@rx ^[[a]+$"), b"[a["));
    assert!(is(&op("@rx ^[[:digit:]x]+$"), b"1x2"));
    assert!(is(&op("@rx ^[[:x]+$"), b"[:x"));
    assert!(is(&op("@rx ^[a&&b]+$"), b"&a&b"));
    assert!(is(&op("@rx ^[~~]+$"), b"~"));
    assert!(is(&op("@rx ^[a--]+$"), b"-a"));

    // Without PCRE's UTF mode a non-ASCII character is its bytes: in a
    // class each byte is a member, and a quantifier repeats the last byte.
    let class = op("@rx ^[´]$");
    assert!(is(&class, b"\xc2"));
    assert!(is(&class, b"\xb4"));
    assert!(!is(&class, "´".as_bytes()), "two bytes are not one member");
    let repeat = op("@rx ^é+$");
    assert!(is(&repeat, "é".as_bytes()));
    assert!(is(&repeat, b"\xc3\xa9\xa9\xa9"));
    assert!(!is(&repeat, "éé".as_bytes()));
    // A backslash before a non-ASCII byte escapes that byte.
    assert!(is(&op(r"@rx ^\é$"), "é".as_bytes()));
    // A trailing backslash is refused, as PCRE refuses it. (SecLang cannot
    // write one in a quoted operator, where it escapes the quote.)
    assert!(compile_regex("a\\").is_err());
}

#[test]
fn rx_refuses_what_cannot_run_in_linear_time() {
    // Backreferences and lookaround would need backtracking.
    assert!(err(r"@rx (a)\1").contains("does not compile"));
    assert!(err("@rx (?=a)b").contains("does not compile"));
    assert!(err("@rx (?<!a)b").contains("does not compile"));
    assert!(err("@rx (").contains("does not compile"));
}

#[test]
fn rx_stays_linear_on_pathological_input() {
    // The classic catastrophic pattern for a backtracking engine: 40 a's
    // and no match would take 2^40 steps there.
    let m = op("@rx ^(a+)+$");
    let mut v = vec![b'a'; 100_000];
    v.push(b'!');
    let start = std::time::Instant::now();
    assert!(!is(&m, &v));
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}

// pm

#[test]
fn pm_matches_any_phrase_anywhere_without_case() {
    let m = op("@pm gzip compress deflate br zstd");
    assert!(is(&m, b"x-GZIP"));
    assert!(is(&m, b"zstd"));
    assert!(!is(&m, b"identity"));
    assert_eq!(caps(&m, b"a, DEFLATE").unwrap(), ["DEFLATE"]);

    let html = op("@pm document.cookie <!-- <![cdata[");
    assert!(is(&html, b"x<![CDATA[y"));
    assert!(is(&html, b"Document.Cookie"));
}

#[test]
fn pm_reads_quotes_and_hex_like_modsecurity() {
    let quoted = op(r#"@pm \"one two\""#);
    assert!(is(&quoted, b"TWO"));
    assert!(!is(&quoted, b"three"));

    let hex = op("@pm a|00 41|b |2f|etc");
    assert!(is(&hex, b"xa\x00Ab"));
    assert!(is(&hex, b"/ETC"));

    let backslash = op(r"@pm c:\windows");
    assert!(is(&backslash, br"C:\Windows"));

    assert!(err("@pm a|4").contains("no closing"));
    assert!(err("@pm |414|").contains("odd number"));
    assert!(err("@pm |zz|").contains("not a hex digit"));
    assert!(err("@pm ||").contains("empty"));
}

#[test]
fn pm_from_file_reads_phrases_beside_the_rules() {
    let dir = std::env::temp_dir().join(format!("shield-pmf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.data"), "# comment\n\n/etc/passwd\r\nboot.ini\n").unwrap();
    std::fs::write(dir.join("b.data"), "two words\n").unwrap();
    let m = try_op("@pmFromFile a.data b.data", &dir).unwrap();
    assert!(is(&m, b"../../ETC/PASSWD"));
    assert!(is(&m, b"c:/boot.ini"));
    assert!(is(&m, b"TWO WORDS"));
    assert!(!is(&m, b"# comment"));
    assert_eq!(caps(&m, b"x two words").unwrap(), ["two words"]);
    assert_eq!(
        try_op("@pmf a.data", &dir).unwrap().kind(),
        OperatorKind::PmFromFile
    );

    std::fs::write(dir.join("empty.data"), "# nothing\n").unwrap();
    let e = try_op("@pmFromFile empty.data", &dir).unwrap_err();
    assert!(e.0.contains("empty"), "{e}");
    let e = try_op("@pmFromFile missing.data", &dir).unwrap_err();
    assert!(e.0.contains("missing.data"), "{e}");
    let e = try_op("@pmFromFile https://example.com/list", &dir).unwrap_err();
    assert!(e.0.contains("not fetched"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

// Numbers.

#[test]
fn numeric_operators_compare_as_stoi_reads() {
    assert!(is(&op("@eq 0"), b"0"));
    assert!(is(&op("@eq 0"), b""), "no digits reads as 0");
    assert!(is(&op("@eq 0"), b"abc"));
    assert!(is(&op("@eq 12"), b"  12abc"));
    assert!(is(&op("@eq -3"), b"-3"));
    assert!(is(&op("@eq 3"), b"+3"));
    assert!(!is(&op("@eq 1"), b"2"));
    assert!(is(&op("@ge 4"), b"4"));
    assert!(!is(&op("@ge 4"), b"3"));
    assert!(is(&op("@gt 0"), b"1"));
    assert!(!is(&op("@gt 0"), b"0"));
    assert!(is(&op("@le 2"), b"2"));
    assert!(!is(&op("@le 2"), b"3"));
    assert!(is(&op("@lt 2"), b"1"));
    assert!(!is(&op("@lt 2"), b"2"));
    assert!(is(&op("!@lt 2"), b"5"));
}

#[test]
fn stoi_matches_c() {
    assert_eq!(stoi(b"42"), 42);
    assert_eq!(stoi(b"\t\n\x0b\x0c\r 7x"), 7);
    assert_eq!(stoi(b"-"), 0);
    assert_eq!(stoi(b"+"), 0);
    assert_eq!(stoi(b"- 1"), 0);
    assert_eq!(stoi(b"9223372036854775807"), i64::MAX);
    assert_eq!(stoi(b"-9223372036854775808"), i64::MIN);
    assert_eq!(stoi(b"9223372036854775808"), 0, "an overflow reads as 0");
    assert_eq!(stoi(b"-9223372036854775809"), 0);
}

#[test]
fn numeric_operators_expand_macros_per_test() {
    let m = op("@ge %{tx.inbound_anomaly_score_threshold}");
    assert!(m.matches(b"5", &tx(&[("inbound_anomaly_score_threshold", "5")]), None));
    assert!(!m.matches(b"4", &tx(&[("inbound_anomaly_score_threshold", "5")]), None));
    assert!(m.matches(b"4", &tx(&[("inbound_anomaly_score_threshold", "3")]), None));
}

// Strings.

#[test]
fn string_operators_compare_bytes_with_case() {
    assert!(is(&op("@beginsWith /admin"), b"/admin/x"));
    assert!(!is(&op("@beginsWith /admin"), b"/ADMIN"));
    assert!(!is(&op("@beginsWith /admin"), b"/ad"));
    assert!(is(&op("@endsWith .pdf"), b"/a.pdf"));
    assert!(!is(&op("@endsWith .pdf"), b"/a.PDF"));
    assert!(is(&op("@streq POST"), b"POST"));
    assert!(!is(&op("@streq POST"), b"POSTS"));
    assert!(is(&op("@streq GET /"), b"GET /"));

    let contains = op("@contains ../");
    assert_eq!(caps(&contains, b"a/../b").unwrap(), ["../"]);
    assert_eq!(caps(&contains, b"a/./b"), None);
    assert_eq!(
        caps(&op("@strmatch WebZIP"), b"Mozilla WebZIP/4").unwrap(),
        ["WebZIP"]
    );
    assert!(!is(&op("@strmatch WebZIP"), b"webzip"));
    assert!(!is(&op("@strmatch WebZIP"), b"Web"));
}

#[test]
fn contains_word_needs_a_boundary_on_each_side() {
    let m = op("@containsWord select");
    assert!(is(&m, b"select"));
    assert!(is(&m, b"1 select * from"));
    assert!(is(&m, b"(select)"));
    assert!(is(&m, b"selection select"), "a later occurrence can match");
    assert!(!is(&m, b"selection"));
    assert!(!is(&m, b"_select"));
    assert!(!is(&m, b"select2"));
    assert!(!is(&m, b"sel"));
    assert_eq!(caps(&m, b"x select").unwrap(), ["select"]);
}

#[test]
fn within_looks_for_the_value_in_the_argument() {
    let m = op("@within HTTP/2 HTTP/2.0 HTTP/3 HTTP/3.0");
    assert!(is(&m, b"HTTP/2.0"));
    assert!(is(&m, b"HTTP/3"));
    assert!(!is(&m, b"HTTP/1.1"));
    // As in ModSecurity, a substring of the list is within it, and so is
    // the empty value.
    assert!(is(&m, b"2 HTTP"));
    assert!(is(&m, b""));
    assert_eq!(caps(&m, b"HTTP/3").unwrap(), ["HTTP/3"]);

    let methods = op("@within %{tx.allowed_methods}");
    let env = tx(&[("allowed_methods", "GET HEAD POST OPTIONS")]);
    assert!(methods.matches(b"HEAD", &env, None));
    assert!(!methods.matches(b"DELETE", &env, None));
    let negated = op("!@within %{tx.allowed_methods}");
    assert!(negated.matches(b"DELETE", &env, None));
}

#[test]
fn string_operators_expand_macros() {
    let m = op("@endsWith .%{tx.host}");
    let env = tx(&[("host", "example.com")]);
    assert!(m.matches(b"a.example.com", &env, None));
    assert!(!m.matches(b"example.com", &env, None));
    let mut out = Vec::new();
    assert!(op("@contains %{tx.x}").matches(b"abc", &tx(&[("x", "b")]), Some(&mut out)));
    assert_eq!(out, [b"b".to_vec()]);
    assert!(op("@streq %{tx.2}").matches(b"v", &tx(&[("2", "v")]), None));
}

#[test]
fn literal_only_operators_refuse_macros() {
    let mut rule = match &parse("SecRule ARGS \"@rx a\" \"id:1\"", "t").unwrap()[0].kind {
        crate::waf::seclang::DirectiveKind::Rule(r) => r.operator.clone(),
        _ => unreachable!(),
    };
    rule.argument = MacroString {
        parts: vec![MacroPart::Var {
            variable: Variable::Tx,
            key: Some("x".into()),
        }],
    };
    let e = Matcher::new(&rule, Path::new(".")).unwrap_err();
    assert!(e.0.contains("takes no macros"), "{e}");
    // The unit expander writes a macro back as it was written.
    assert_eq!(().expand(&rule.argument), b"%{TX.x}");
}

// Addresses.

#[test]
fn ip_match_takes_addresses_and_blocks() {
    let m = op("@ipMatch 127.0.0.1,::1");
    assert!(is(&m, b"127.0.0.1"));
    assert!(is(&m, b"::1"));
    assert!(!is(&m, b"127.0.0.2"));
    assert!(!is(&m, b"localhost"));
    assert!(!is(&m, b"\xff"));

    let nets = op("@ipMatch 10.0.0.0/8, 192.168.1.0/24,2001:db8::/32");
    assert!(is(&nets, b"10.200.3.4"));
    assert!(is(&nets, b" 192.168.1.255 "));
    assert!(!is(&nets, b"192.168.2.1"));
    assert!(is(&nets, b"2001:db8:1::5"));
    assert!(!is(&nets, b"2001:db9::1"));
    assert!(
        is(&nets, b"::ffff:10.1.2.3"),
        "IPv4-mapped IPv6 is the IPv4 address"
    );
    assert!(
        !is(&op("@ipMatch ::/0"), b"10.0.0.1"),
        "an IPv6 block holds no IPv4"
    );

    assert!(is(&op("@ipMatch 0.0.0.0/0"), b"203.0.113.9"));
    assert!(is(&op("@ipMatch ::/0"), b"2001:db8::1"));
    assert!(is(&op("@ipMatch 0.0.0.0/0"), b"::ffff:1.2.3.4"));

    assert!(err("@ipMatch 10.0.0.0/33").contains("prefix"));
    assert!(err("@ipMatch ::/129").contains("prefix"));
    assert!(err("@ipMatch 10.0.0.0/x").contains("prefix"));
    assert!(err("@ipMatch example.com").contains("not an IP"));
    assert!(err("@ipMatch ,").contains("empty"));
}

#[test]
fn ip_match_from_file_reads_one_entry_per_line() {
    let dir = std::env::temp_dir().join(format!("shield-ipf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("ips.txt"),
        "# blocked\n198.51.100.0/24\n\n2001:db8::1\n",
    )
    .unwrap();
    let m = try_op("@ipMatchFromFile ips.txt", &dir).unwrap();
    assert!(is(&m, b"198.51.100.7"));
    assert!(is(&m, b"2001:db8::1"));
    assert!(!is(&m, b"198.51.101.7"));
    assert_eq!(
        try_op("@ipMatchF ips.txt", &dir).unwrap().kind(),
        OperatorKind::IpMatchFromFile
    );
    assert!(try_op("@ipMatchFromFile none.txt", &dir).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

// Validation.

#[test]
fn validate_byte_range_matches_a_byte_outside() {
    let m = op("@validateByteRange 9,10,13,32-126,128-255");
    assert!(!is(&m, b"plain text\r\n\t"));
    assert!(!is(&m, "caf\u{e9}".as_bytes()));
    assert!(is(&m, b"nul\x00"));
    assert!(is(&m, b"\x7f"));
    assert!(!is(&m, b""));
    assert!(is(&op("@validateByteRange 1-255"), b"a\x00"));
    assert!(!is(&op("@validateByteRange 0-255"), b"\x00\xff"));
    assert!(!is(&op("@validateByteRange 32 - 126"), b"~"));

    assert!(err("@validateByteRange 1-256").contains("0 to 255"));
    assert!(err("@validateByteRange a").contains("0 to 255"));
    assert!(err("@validateByteRange 9,").contains("0 to 255"));
    assert!(err("@validateByteRange 20-10").contains("backwards"));
}

#[test]
fn validate_url_encoding_matches_a_bad_escape() {
    let m = op("@validateUrlEncoding");
    assert!(!is(&m, b"a%20b%2F%2f"));
    assert!(!is(&m, b"no escapes"));
    assert!(is(&m, b"%"));
    assert!(is(&m, b"a%2"));
    assert!(is(&m, b"%zz"));
    assert!(is(&m, b"%20%g0"));
}

#[test]
fn validate_utf8_encoding_matches_bytes_that_are_not_utf8() {
    let m = op("@validateUtf8Encoding");
    assert!(!is(&m, "plain é 中 😀".as_bytes()));
    assert!(is(&m, b"\xc0\xaf"), "overlong /");
    assert!(is(&m, b"\xed\xa0\x80"), "a surrogate");
    assert!(is(&m, b"\xf4\x90\x80\x80"), "past U+10FFFF");
    assert!(is(&m, b"\xe4\xb8"), "truncated");
    assert!(is(&m, b"\xff"));
}

#[test]
fn unconditional_and_no_match() {
    assert!(is(&op("@unconditionalMatch"), b"anything"));
    assert!(!is(&op("@noMatch"), b"anything"));
    assert!(!is(&op("!@unconditionalMatch"), b""));
}

#[test]
fn libinjection_operators_wait_for_their_port() {
    assert!(err("@detectSQLi").contains("libinjection"));
    assert!(err("@detectXSS").contains("libinjection"));
}

#[test]
fn errors_display_their_message() {
    let e = OperatorError("bad".into());
    assert_eq!(e.to_string(), "bad");
    let _: &dyn std::error::Error = &e;
}

// Properties.

proptest! {
    #[test]
    fn find_agrees_with_a_naive_search(h in proptest::collection::vec(0u8..4, 0..40),
                                       n in proptest::collection::vec(0u8..4, 0..5)) {
        let naive = if n.is_empty() {
            Some(0)
        } else {
            h.windows(n.len()).position(|w| w == n.as_slice())
        };
        prop_assert_eq!(find(&h, &n), naive);
    }

    #[test]
    fn stoi_agrees_with_parse_on_numbers(n in any::<i64>(), pad in "[ \t]{0,3}", tail in "[a-z]{0,3}") {
        let s = format!("{pad}{n}{tail}");
        prop_assert_eq!(stoi(s.as_bytes()), n);
    }

    #[test]
    fn ascii_patterns_without_pcre_quirks_pass_through(p in "[a-z0-9.*+?()|^$ ]{0,20}") {
        prop_assert!(matches!(from_pcre(&p), Cow::Borrowed(_)));
    }

    #[test]
    fn pm_agrees_with_a_case_folded_search(v in "[a-cA-C ]{0,30}", words in proptest::collection::vec("[a-c]{1,3}", 1..4)) {
        let m = op(&format!("@pm {}", words.join(" ")));
        let lower = v.to_ascii_lowercase();
        let want = words.iter().any(|w| lower.contains(w.as_str()));
        prop_assert_eq!(is(&m, v.as_bytes()), want);
    }

    #[test]
    fn contains_word_agrees_with_a_word_regex(v in "[ab_ ]{0,20}", w in "[ab]{1,3}") {
        let re = regex::Regex::new(&format!(r"(^|[^A-Za-z0-9_]){w}($|[^A-Za-z0-9_])")).unwrap();
        prop_assert_eq!(contains_word(v.as_bytes(), w.as_bytes()).is_some(), re.is_match(&v));
    }
}
