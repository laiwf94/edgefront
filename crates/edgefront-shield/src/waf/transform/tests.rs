use super::*;
use proptest::prelude::*;

fn t(name: &str, input: &[u8]) -> Vec<u8> {
    let tr = Transform::from_name(name).unwrap_or_else(|| panic!("no transformation {name}"));
    tr.apply(input).into_owned()
}

/// Checks each (input, output) pair, naming the case that fails.
fn cases(name: &str, pairs: &[(&[u8], &[u8])]) {
    for &(input, want) in pairs {
        let got = t(name, input);
        assert_eq!(
            got,
            want,
            "{name}({:?}) gave {:?}, want {:?}",
            String::from_utf8_lossy(input),
            String::from_utf8_lossy(&got),
            String::from_utf8_lossy(want)
        );
    }
}

fn borrowed(name: &str, input: &[u8]) -> bool {
    matches!(
        Transform::from_name(name).unwrap().apply(input),
        Cow::Borrowed(_)
    )
}

#[test]
fn every_transformation_runs_on_every_byte() {
    let all: Vec<u8> = (0..=255).collect();
    for &tr in Transform::ALL {
        // Must not panic, on the whole range nor on every short prefix.
        for n in 0..all.len() {
            let _ = tr.apply(&all[..n]);
        }
        let _ = tr.apply(b"");
    }
}

#[test]
fn pipeline_clears_at_none() {
    use Transform::*;
    assert_eq!(
        pipeline([Lowercase, None, UrlDecodeUni, HtmlEntityDecode]),
        vec![UrlDecodeUni, HtmlEntityDecode]
    );
    assert_eq!(pipeline([Lowercase, UrlDecode]), vec![Lowercase, UrlDecode]);
    assert_eq!(pipeline([Lowercase, None]), vec![]);
    assert_eq!(pipeline([]), vec![]);
}

#[test]
fn apply_all_runs_in_order() {
    use Transform::*;
    let v = b"  %3CScRiPt%3E  ";
    assert_eq!(
        &*apply_all(&[UrlDecodeUni, Lowercase, Trim], v),
        b"<script>"
    );
    // Trim on an owned value, and trim first on a borrowed one.
    assert_eq!(&*apply_all(&[Lowercase, Trim], b" A "), b"a");
    assert_eq!(&*apply_all(&[Trim, Lowercase], b" A "), b"a");
    assert_eq!(&*apply_all(&[Lowercase, Trim, Length], b" Ab "), b"2");
    assert!(matches!(
        apply_all(&[Lowercase, UrlDecode, None, Trim], b"abc"),
        Cow::Borrowed(_)
    ));
    // An owned value that a later step leaves alone stays owned.
    assert_eq!(&*apply_all(&[Lowercase, RemoveNulls], b"AB"), b"ab");
    assert_eq!(&*apply_all(&[], b"x"), b"x");
}

#[test]
fn clean_values_are_borrowed() {
    for (name, v) in [
        ("lowercase", &b"select from"[..]),
        ("uppercase", b"SELECT"),
        ("urlDecode", b"/a/b.html"),
        ("urlDecodeUni", b"/a/b.html"),
        ("htmlEntityDecode", b"<b>"),
        ("jsDecode", b"alert(1)"),
        ("cssDecode", b"color: red"),
        ("escapeSeqDecode", b"abc"),
        ("removeNulls", b"abc"),
        ("replaceNulls", b"abc"),
        ("removeWhitespace", b"abc"),
        ("compressWhitespace", b"a b c"),
        ("cmdLine", b"cat -n x"),
        ("normalizePath", b"/a/b/c"),
        ("normalizePathWin", b"/a/b/c"),
        ("normalizePath", b"/a/b.c"),
        ("removeComments", b"a b"),
        ("removeCommentsChar", b"a b"),
        ("replaceComments", b"a b"),
        ("sqlHexDecode", b"0x"),
        ("trim", b"a b"),
        ("trimLeft", b"a "),
        ("trimRight", b" a"),
        ("urlEncode", b"abc*09"),
        ("utf8toUnicode", b"abc"),
        ("none", b"ABC"),
    ] {
        assert!(borrowed(name, v), "{name} copied {v:?}");
    }
}

#[test]
fn case() {
    cases(
        "lowercase",
        &[(b"", b""), (b"ABC def \xC3\x89", b"abc def \xC3\x89")],
    );
    cases("uppercase", &[(b"abc DEF \xC3\xA9", b"ABC DEF \xC3\xA9")]);
}

#[test]
fn length() {
    cases(
        "length",
        &[(b"", b"0"), (b"abc", b"3"), (&[0u8; 1000], b"1000")],
    );
}

#[test]
fn nulls() {
    cases("removeNulls", &[(b"a\0b\0\0c", b"abc"), (b"\0", b"")]);
    cases("replaceNulls", &[(b"a\0b\0\0c", b"a b  c")]);
}

#[test]
fn whitespace() {
    cases(
        "removeWhitespace",
        &[
            (b" a\tb\nc\rd\x0be\x0cf\xa0g ", b"abcdefg"),
            (b"\x85", b"\x85"),
        ],
    );
    cases(
        "compressWhitespace",
        &[
            (b"a  b", b"a b"),
            (b"a\tb", b"a b"),
            (b"  a \t\n\r\x0b\x0c\xa0 b  ", b" a b "),
            (b"a\xa0b", b"a b"),
        ],
    );
    cases(
        "trim",
        &[
            (b" \t a b \r\n", b"a b"),
            (b"   ", b""),
            (b"\xa0a\xa0", b"\xa0a\xa0"),
        ],
    );
    cases("trimLeft", &[(b" \t a b \r\n", b"a b \r\n")]);
    cases("trimRight", &[(b" \t a b \r\n", b" \t a b")]);
}

#[test]
fn url_decoding() {
    cases(
        "urlDecode",
        &[
            (b"%41%42%43", b"ABC"),
            (b"a+b", b"a b"),
            (b"%2", b"%2"),
            (b"%", b"%"),
            (b"%zz%4", b"%zz%4"),
            (b"%%41", b"%A"),
            (b"%u0041", b"%u0041"),
            (b"%00%ff%FF", b"\0\xff\xff"),
            (b"%2541", b"%41"),
        ],
    );
    cases(
        "urlDecodeUni",
        &[
            (b"%41+%u0042", b"A B"),
            (b"%U0043", b"C"),
            (b"%u003c", b"<"),
            // Full-width ASCII maps onto ASCII; other code points give their low byte.
            (b"%uff1cscript%uFF1E", b"<script>"),
            (b"%uff00", b"\x00"),
            (b"%uff5e", b"~"),
            (b"%uff5f", b"\x5f"),
            (b"%u2215", b"\x15"),
            // Too short or not hex: the %u stays, and what follows is read again.
            (b"%u004", b"%u004"),
            (b"%u00g1", b"%u00g1"),
            (b"%u%41", b"%uA"),
            (b"%", b"%"),
            (b"%4", b"%4"),
            (b"%4g", b"%4g"),
        ],
    );
}

#[test]
fn url_encoding() {
    cases(
        "urlEncode",
        &[
            (b"a b", b"a+b"),
            (b"<script>*", b"%3cscript%3e*"),
            (b"\0\xff-_.~", b"%00%ff%2d%5f%2e%7e"),
        ],
    );
}

#[test]
fn html_entities() {
    cases(
        "htmlEntityDecode",
        &[
            (b"&lt;script&gt;", b"<script>"),
            (b"&QUOT;&amp;&Lt;&nbsp;", b"\"&<\xa0"),
            (b"&lt&gt", b"<>"),
            (b"&#60;&#x3c;&#X3C;&#x3C", b"<<<<"),
            (b"&#0060;", b"<"),
            (b"&#x13c;", b"<"),
            (b"&#99999999999999999999999;", b"\xff"),
            // Not entities: copied as they are.
            (b"&foo;", b"&foo;"),
            (b"&", b"&"),
            (b"& ", b"& "),
            (b"&#", b"&#"),
            (b"&#;", b"&#;"),
            (b"&#x", b"&#x"),
            (b"&#xg", b"&#xg"),
            (b"&#a", b"&#a"),
            (b"a&&lt;", b"a&<"),
            (b"&foo&lt;", b"&foo<"),
        ],
    );
}

#[test]
fn js_escapes() {
    cases(
        "jsDecode",
        &[
            (b"\\x3cscript\\x3E", b"<script>"),
            (b"\\u003cscript\\u003E", b"<script>"),
            (b"\\uff1c\\uFF1e", b"<>"),
            (b"\\u2215", b"\x15"),
            (b"\\74\\074\\0740", b"<<<0"),
            (b"\\400", b"\x200"),
            (b"\\777", b"?7"),
            (
                b"\\a\\b\\f\\n\\r\\t\\v\\\\\\'\\\"\\q",
                b"\x07\x08\x0c\n\r\t\x0b\\'\"q",
            ),
            (b"\\u12", b"u12"),
            (b"\\x4", b"x4"),
            (b"\\", b"\\"),
            (b"a\\", b"a\\"),
            (b"\\U0041", b"U0041"),
        ],
    );
}

#[test]
fn css_escapes() {
    cases(
        "cssDecode",
        &[
            (b"\\3c script\\3e", b"<script>"),
            (b"\\3cabc", b"\xbc"),
            (b"\\00003c", b"<"),
            (b"\\0003c\\03c", b"<<"),
            (b"\\a", b"\x0a"),
            (b"\\ff1c", b"<"),
            (b"\\0ff1c", b"<"),
            (b"\\00ff1c", b"<"),
            (b"\\1ff1c", b"\x1c"),
            (b"\\01ff1c", b"\x1c"),
            (b"\\ff5f", b"\x5f"),
            (b"\\1234567", b"\x567"),
            (b"a\\\nb", b"ab"),
            (b"\\'\\\\", b"'\\"),
            (b"\\", b""),
            (b"ab\\", b"ab"),
            (b"\\41\t", b"A"),
            (b"\\41  ", b"A "),
        ],
    );
}

#[test]
fn ansi_c_escapes() {
    cases(
        "escapeSeqDecode",
        &[
            (
                b"\\a\\b\\f\\n\\r\\t\\v\\\\\\?\\'\\\"",
                b"\x07\x08\x0c\n\r\t\x0b\\?'\"",
            ),
            (b"\\x41\\X42", b"AB"),
            (b"\\x4", b"x4"),
            (b"\\xg1", b"xg1"),
            (b"\\101\\0\\08", b"A\0\x008"),
            (b"\\777", b"\xff"),
            (b"\\1011", b"A1"),
            (b"\\q", b"q"),
            (b"\\", b"\\"),
            (b"a\\", b"a\\"),
        ],
    );
}

#[test]
fn command_lines() {
    cases(
        "cmdLine",
        &[
            (b"C^a\"t' /E\\tc/Pass\"wd", b"cat/etc/passwd"),
            (b"cat ,; \t\r\n/etc", b"cat/etc"),
            (b"a,b;c", b"a b c"),
            (b"ping  (x)", b"ping(x)"),
            (b"a  b", b"a b"),
            (b"a \"\" b", b"a b"),
            (b"/bin/sh -c", b"/bin/sh -c"),
            (b"A", b"a"),
        ],
    );
}

#[test]
fn hex() {
    cases("hexEncode", &[(b"", b""), (b"\0\x01AZ\xff", b"0001415aff")]);
    cases(
        "hexDecode",
        &[
            (b"41425a", b"ABZ"),
            (b"4142F", b"AB"),
            (b"41zz42", b"A"),
            (b"", b""),
            (b"ff", b"\xff"),
        ],
    );
    cases(
        "sqlHexDecode",
        &[
            (b"0x414243", b"ABC"),
            (b"SELECT 0x61646D696E", b"SELECT admin"),
            (b"0x4142x", b"ABx"),
            (b"0x41424", b"AB4"),
            (b"0X41 0x4", b"A 0x4"),
            (b"0x", b"0x"),
            (b"00x41", b"0A"),
        ],
    );
}

#[test]
fn base64() {
    cases(
        "base64Encode",
        &[
            (b"", b""),
            (b"f", b"Zg=="),
            (b"fo", b"Zm8="),
            (b"foo", b"Zm9v"),
            (b"foob", b"Zm9vYg=="),
            (b"\xfb\xff", b"+/8="),
        ],
    );
    cases(
        "base64Decode",
        &[
            (b"Zm9vYmFy", b"foobar"),
            (b"Zm9vYg==", b"foob"),
            (b"Zm9vYg", b"foob"),
            (b"Zm9vY", b"foo"),
            (b"Zm9v\r\nYmFy", b"foobar"),
            (b"Zm9v.YmFy", b"foo"),
            (b"Zm9vYg==YmFy", b"foob"),
            (b"+/8=", b"\xfb\xff"),
            (b"", b""),
        ],
    );
    cases(
        "base64DecodeExt",
        &[(b"Zm9v.Ym Fy", b"foobar"), (b"!!!", b"")],
    );
}

#[test]
fn base64_ext_skips_padding_in_the_middle() {
    // Padding is skipped like any byte outside the alphabet, so the bits
    // run on: "Zg==Zg==" is "ZgZg", 24 bits, three bytes.
    assert_eq!(t("base64DecodeExt", b"Zg==Zg=="), b"f\x06\x60".to_vec());
}

#[test]
fn digests() {
    // RFC 1321's test suite.
    let md5 = |s: &[u8]| hex_encode(&t("md5", s));
    assert_eq!(md5(b""), b"d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5(b"a"), b"0cc175b9c0f1b6a831c399e269772661");
    assert_eq!(md5(b"abc"), b"900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(md5(b"message digest"), b"f96b697d7cb7938d525a2f31aaf161d0");
    assert_eq!(
        md5(b"abcdefghijklmnopqrstuvwxyz"),
        b"c3fcd3d76192e4007dfb496cca67e13b"
    );
    assert_eq!(
        md5(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"),
        b"d174ab98d277d9f5a5611c2c9f419d9f"
    );
    assert_eq!(
        md5(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"),
        b"57edf4a22be3c955ac49da2e2107b67a"
    );
    // 55 and 56 bytes: either side of the length fitting in the last block.
    assert_eq!(md5(&[b'a'; 55]), b"ef1772b6dff9a122358552954ad0df65");
    assert_eq!(md5(&[b'a'; 56]), b"3b0c8ac703f828b04c6c197006d17218");
    let sha1 = |s: &[u8]| hex_encode(&t("sha1", s));
    assert_eq!(sha1(b"abc"), b"a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(sha1(b""), b"da39a3ee5e6b4b0d3255bfef95601890afd80709");
}

#[test]
fn comments() {
    cases(
        "replaceComments",
        &[
            (b"UNION/**/SELECT", b"UNION SELECT"),
            (b"a/* x */b/*y*/c", b"a b c"),
            (b"a/* open", b"a "),
            (b"a*/b", b"a*/b"),
            (b"/*/", b" "),
        ],
    );
    cases(
        "removeComments",
        &[
            (b"UNION/**/SELECT", b"UNIONSELECT"),
            (b"a<!-- x -->b", b"ab"),
            (b"a/* x */b", b"ab"),
            (b"1 OR 1=1-- -", b"1 OR 1=1"),
            (b"1 OR 1=1# x", b"1 OR 1=1"),
            (b"a/* open", b"a "),
            (b"a<!-- open", b"a "),
            (b"a/* x --> */b", b"a */b"),
            (b"-", b"-"),
        ],
    );
    cases(
        "removeCommentsChar",
        &[
            (b"UNION/**/SELECT", b"UNIONSELECT"),
            (b"a/*x*/b", b"axb"),
            (b"a<!--x-->b", b"axb"),
            (b"a--b#c", b"abc"),
            (b"a-b", b"a-b"),
        ],
    );
}

#[test]
fn utf8_to_unicode() {
    cases(
        "utf8toUnicode",
        &[
            ("é".as_bytes(), b"%u00e9"),
            ("a€b".as_bytes(), b"a%u20acb"),
            ("😀".as_bytes(), b"%u1f600"),
            ("＜".as_bytes(), b"%uff1c"),
            // Malformed: a lone continuation byte, a cut sequence, an overlong
            // form, a surrogate and a lead byte past U+10FFFF.
            (b"\x80", b"\x80"),
            (b"\xc3", b"\xc3"),
            (b"\xc3A", b"\xc3A"),
            (b"\xc0\xaf", b"\xc0\xaf"),
            (b"\xed\xa0\x80", b"\xed\xa0\x80"),
            (b"\xf4\x90\x80\x80", b"\xf4\x90\x80\x80"),
            (b"\xf8\x88\x80\x80\x80", b"\xf8\x88\x80\x80\x80"),
        ],
    );
}

#[test]
fn normalize_path() {
    cases(
        "normalizePath",
        &[
            (b"", b""),
            (b"x", b"x"),
            (b".", b""),
            (b"..", b".."),
            (b"/", b"/"),
            (b"//", b"/"),
            (b"/foo/bar/baz", b"/foo/bar/baz"),
            (b"/foo/bar//baz", b"/foo/bar/baz"),
            (b"/foo/bar/../baz", b"/foo/baz"),
            (b"/foo/./bar", b"/foo/bar"),
            (
                b"/foo/bar baz/././././boo//eek/././../whoa",
                b"/foo/bar baz/boo/whoa",
            ),
            (
                b"./foo/bar baz/././././boo//eek/././../whoa",
                b"foo/bar baz/boo/whoa",
            ),
            (
                b"/./foo/bar baz/././././boo//eek/././../whoa",
                b"/foo/bar baz/boo/whoa",
            ),
            (
                b"//foo/bar baz/././././boo//eek/././../whoa",
                b"/foo/bar baz/boo/whoa",
            ),
            (
                b"//foo/bar baz/././././boo//eek/././../whoa/./",
                b"/foo/bar baz/boo/whoa/",
            ),
            (
                b"/./foo/bar baz/././././boo//eek/././../whoa//",
                b"/foo/bar baz/boo/whoa/",
            ),
            (b"/./../../../../../../../../etc/passwd", b"/etc/passwd"),
            (
                b"/./.././../../../../../../../\0/../etc/./passwd",
                b"/etc/passwd",
            ),
            (
                b"../../../../../../../../etc/passwd",
                b"../../../../../../../../etc/passwd",
            ),
            (b"foo/../../bar", b"../bar"),
            (b"/foo/..", b"/"),
            (b"/foo/.", b"/foo"),
            (b"/foo/bar/", b"/foo/bar/"),
            (b"foo/", b"foo/"),
            (b"a.b/c..d/.e", b"a.b/c..d/.e"),
        ],
    );
    cases(
        "normalizePathWin",
        &[
            (b"\\foo\\bar\\..\\baz", b"/foo/baz"),
            (b"C:\\a\\\\\\b\\.\\c", b"C:/a/b/c"),
            (b"\\..\\..\\windows\\win.ini", b"/windows/win.ini"),
        ],
    );
    // The British spelling is the same transformation.
    assert_eq!(
        Transform::from_name("normalisePath"),
        Some(Transform::NormalizePath)
    );
}

proptest! {
    #[test]
    fn url_encode_round_trips(v in proptest::collection::vec(any::<u8>(), 0..64)) {
        let enc = t("urlEncode", &v);
        prop_assert!(enc.iter().all(|b| b.is_ascii_alphanumeric() || b"*+%".contains(b)));
        prop_assert_eq!(t("urlDecode", &enc), v);
    }

    #[test]
    fn base64_round_trips(v in proptest::collection::vec(any::<u8>(), 0..64)) {
        let enc = t("base64Encode", &v);
        prop_assert_eq!(enc.len() % 4, 0);
        prop_assert_eq!(&t("base64Decode", &enc), &v);
        prop_assert_eq!(&t("base64DecodeExt", &enc), &v);
    }

    #[test]
    fn hex_round_trips(v in proptest::collection::vec(any::<u8>(), 0..64)) {
        prop_assert_eq!(t("hexDecode", &t("hexEncode", &v)), v);
    }

    #[test]
    fn utf8_to_unicode_then_url_decode_uni_keeps_ascii(s in "[ -~]{0,8}(\\PC[ -~]{0,8}){0,4}") {
        // Every %u escape decodes back to one byte, and the ASCII around
        // them survives the pair (bar '+' and '%', which urlDecodeUni reads).
        // Past U+FFFF the escape has five digits, of which %u reads four.
        let s: String = s.chars().filter(|&c| c != '+' && c != '%' && u32::from(c) <= 0xffff).collect();
        let out = t("urlDecodeUni", &t("utf8toUnicode", s.as_bytes()));
        prop_assert_eq!(out.len(), s.chars().count());
        for (o, c) in out.iter().zip(s.chars()) {
            if c.is_ascii() {
                prop_assert_eq!(*o, c as u8);
            }
        }
    }

    #[test]
    fn idempotent_where_modsecurity_is(v in proptest::collection::vec(any::<u8>(), 0..64)) {
        for name in [
            "lowercase", "uppercase", "removeNulls", "replaceNulls", "removeWhitespace",
            "compressWhitespace", "trim", "trimLeft", "trimRight", "cmdLine", "replaceComments",
        ] {
            let once = t(name, &v);
            prop_assert_eq!(&t(name, &once), &once, "{}", name);
        }
    }

    #[test]
    fn absolute_paths_normalise_in_one_pass(segs in proptest::collection::vec(
        prop_oneof![Just(&b""[..]), Just(&b"."[..]), Just(&b".."[..]), Just(&b"a"[..]), Just(&b"bc"[..])],
        0..10,
    )) {
        let mut path = Vec::new();
        for s in &segs {
            path.push(b'/');
            path.extend_from_slice(s);
        }
        let once = t("normalizePath", &path);
        prop_assert_eq!(&t("normalizePath", &once), &once);
        prop_assert!(!once.windows(2).any(|w| w == b"//"), "{:?}", once);
        prop_assert!(!once.split(|&b| b == b'/').any(|s| s == b"." || s == b".."), "{:?}", once);
        // Borrowed exactly when unchanged.
        prop_assert_eq!(borrowed("normalizePath", &path), once == path);
    }

    #[test]
    fn decoders_never_grow_a_value(v in proptest::collection::vec(any::<u8>(), 0..64)) {
        for name in [
            "urlDecode", "urlDecodeUni", "htmlEntityDecode", "jsDecode", "cssDecode",
            "escapeSeqDecode", "hexDecode", "sqlHexDecode", "base64Decode", "base64DecodeExt",
            "normalizePath", "normalizePathWin", "removeComments", "removeCommentsChar",
            "replaceComments", "cmdLine", "compressWhitespace",
        ] {
            prop_assert!(t(name, &v).len() <= v.len().max(1), "{}", name);
        }
    }
}
