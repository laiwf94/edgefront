//! The transformation functions: what `t:name` does to a value before the
//! operator sees it.
//!
//! [`Transform::apply`] runs one, [`apply_all`] runs a rule's list in order,
//! and [`pipeline`] works out that list from the `t:` actions as written,
//! where `t:none` drops every transformation before it.
//!
//! Each function follows ModSecurity's, byte for byte, so that rules
//! written against ModSecurity (the Core Rule Set above all) see the same
//! values here. Values are bytes, not text: a request can hold any byte,
//! and evasions live in exactly the bytes that are not valid UTF-8.
//!
//! A transformation that leaves a value as it was returns it borrowed, and
//! most check for the bytes they act on before they copy anything, so a
//! clean value (the usual case) costs a scan and no allocation.
//!
//! # Where this differs from ModSecurity
//!
//! - `urlDecodeUni` has no Unicode map (`SecUnicodeMapFile`): a `%uHHHH`
//!   escape gives its low byte, with full-width ASCII (U+FF01 to U+FF5E)
//!   mapped to ASCII, as ModSecurity does when no map is loaded.
//! - `base64Decode` and `hexDecode` decode up to the first byte that is not
//!   part of a valid encoding and drop the rest, where ModSecurity either
//!   gives up on the whole value or decodes garbage.
//! - `normalizePathWin` turns every backslash into a slash before it
//!   normalises, where ModSecurity can leave one in a run of three or more.
//! - `normalizePath` keeps the root slash of an absolute path that
//!   resolves to the root (`/a/..` gives `/`), where ModSecurity gives an
//!   empty value.
//! - `removeComments` drops everything from `--` or `#` on, where
//!   ModSecurity also drops the byte after each closed comment.
//! - `utf8toUnicode` copies a malformed, overlong or surrogate sequence's
//!   lead byte as it is and carries on with the next byte.

use std::borrow::Cow;

use super::seclang::Transform;

/// The transformations a rule runs, in order, from its `t:` actions as
/// written (those from `SecDefaultAction` first): `t:none` drops every one
/// before it, and is itself left out.
pub fn pipeline(written: impl IntoIterator<Item = Transform>) -> Vec<Transform> {
    let mut out = Vec::new();
    for t in written {
        if t == Transform::None {
            out.clear();
        } else {
            out.push(t);
        }
    }
    out
}

/// Runs `transforms` over `value` in order. [`Transform::None`] does
/// nothing here; use [`pipeline`] to apply its clearing first.
pub fn apply_all<'a>(transforms: &[Transform], value: &'a [u8]) -> Cow<'a, [u8]> {
    let mut v = Cow::Borrowed(value);
    for &t in transforms {
        v = match v {
            Cow::Borrowed(b) => t.apply(b),
            Cow::Owned(o) => {
                // A borrowed result is `o` itself or, from the trims, a
                // shorter slice of it.
                let next = match t.apply(&o) {
                    Cow::Owned(n) => Some(n),
                    Cow::Borrowed(s) if s.len() != o.len() => Some(s.to_vec()),
                    Cow::Borrowed(_) => None,
                };
                Cow::Owned(next.unwrap_or(o))
            }
        };
    }
    v
}

impl Transform {
    /// Transforms one value: borrowed when nothing changed.
    pub fn apply(self, v: &[u8]) -> Cow<'_, [u8]> {
        let out = match self {
            Transform::Base64Decode => Some(base64_decode(v, false)),
            Transform::Base64DecodeExt => Some(base64_decode(v, true)),
            Transform::Base64Encode => Some(base64_encode(v)),
            Transform::CmdLine => cmd_line(v),
            Transform::CompressWhitespace => compress_whitespace(v),
            Transform::CssDecode => css_decode(v),
            Transform::EscapeSeqDecode => escape_seq_decode(v),
            Transform::HexDecode => Some(hex_decode(v)),
            Transform::HexEncode => Some(hex_encode(v)),
            Transform::HtmlEntityDecode => html_entity_decode(v),
            Transform::JsDecode => js_decode(v),
            Transform::Length => Some(v.len().to_string().into_bytes()),
            Transform::Lowercase => {
                (v.iter().any(u8::is_ascii_uppercase)).then(|| v.to_ascii_lowercase())
            }
            Transform::Uppercase => {
                (v.iter().any(u8::is_ascii_lowercase)).then(|| v.to_ascii_uppercase())
            }
            Transform::Md5 => Some(md5(v).to_vec()),
            Transform::Sha1 => Some(
                ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, v)
                    .as_ref()
                    .to_vec(),
            ),
            Transform::None => None,
            Transform::NormalizePath => normalize_path(v, false),
            Transform::NormalizePathWin => normalize_path(v, true),
            Transform::RemoveComments => remove_comments(v),
            Transform::RemoveCommentsChar => remove_comments_char(v),
            Transform::RemoveNulls => v
                .contains(&0)
                .then(|| v.iter().copied().filter(|&b| b != 0).collect()),
            Transform::ReplaceNulls => v
                .contains(&0)
                .then(|| v.iter().map(|&b| if b == 0 { b' ' } else { b }).collect()),
            Transform::RemoveWhitespace => v.iter().any(|&b| is_space(b) || b == NBSP).then(|| {
                v.iter()
                    .copied()
                    .filter(|&b| !is_space(b) && b != NBSP)
                    .collect()
            }),
            Transform::ReplaceComments => replace_comments(v),
            Transform::SqlHexDecode => sql_hex_decode(v),
            Transform::Trim => return trim(v, true, true),
            Transform::TrimLeft => return trim(v, true, false),
            Transform::TrimRight => return trim(v, false, true),
            Transform::UrlDecode => url_decode(v, false),
            Transform::UrlDecodeUni => url_decode(v, true),
            Transform::UrlEncode => url_encode(v),
            Transform::Utf8ToUnicode => utf8_to_unicode(v),
        };
        match out {
            Some(o) if o != v => Cow::Owned(o),
            _ => Cow::Borrowed(v),
        }
    }
}

/// The non-breaking space in Latin-1, which ModSecurity counts as
/// whitespace in `compressWhitespace` and `removeWhitespace`.
const NBSP: u8 = 0xa0;

/// C's `isspace` in the C locale.
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

fn is_odigit(b: u8) -> bool {
    matches!(b, b'0'..=b'7')
}

fn hex_val(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

/// Two hex digits (both checked by the caller) as a byte.
fn x2c(hi: u8, lo: u8) -> u8 {
    (hex_val(hi) << 4) | hex_val(lo)
}

fn is_f(b: u8) -> bool {
    b == b'f' || b == b'F'
}

/// The byte a `\uHHHH` or `%uHHHH` escape gives: the low byte, except that
/// full-width ASCII (U+FF01 to U+FF5E) maps onto ASCII.
fn unicode_low_byte(h: [u8; 4]) -> u8 {
    let b = x2c(h[2], h[3]);
    if (0x01..0x5f).contains(&b) && is_f(h[0]) && is_f(h[1]) {
        b + 0x20
    } else {
        b
    }
}

/// Digits (all checked by the caller) in `radix`, saturating as C's
/// `strtol` does, then cut to a byte as ModSecurity's cast does.
fn strtol_byte(digits: &[u8], radix: u32) -> u8 {
    let mut n: i64 = 0;
    for &d in digits {
        n = n
            .saturating_mul(i64::from(radix))
            .saturating_add(i64::from(hex_val(d)));
    }
    n as u8
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `base64Decode` decodes up to the first byte outside the alphabet
/// (padding ends it, CR and LF are skipped); `base64DecodeExt` skips every
/// byte outside the alphabet. A final group of two or three characters
/// gives its whole bytes, and a lone character gives none.
fn base64_decode(v: &[u8], forgiving: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() / 4 * 3 + 2);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in v {
        match b64_val(b) {
            Some(x) => {
                acc = (acc << 6) | u32::from(x);
                bits += 6;
                if bits >= 8 {
                    bits -= 8;
                    out.push((acc >> bits) as u8);
                    acc &= (1 << bits) - 1;
                }
            }
            None if forgiving || b == b'\r' || b == b'\n' => {}
            None => break,
        }
    }
    out
}

fn base64_encode(v: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len().div_ceil(3) * 4);
    for chunk in v.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize]);
            } else {
                out.push(b'=');
            }
        }
    }
    out
}

/// `cmdLine`, for command injection: drops `\ " ' ^`, turns runs of
/// spaces, tabs, CR, LF, commas and semicolons into one space, drops a
/// space before `/` or `(`, and lowercases.
fn cmd_line(v: &[u8]) -> Option<Vec<u8>> {
    let needed = v.iter().any(|&b| {
        b.is_ascii_uppercase()
            || matches!(
                b,
                b'"' | b'\'' | b'\\' | b'^' | b',' | b';' | b'\t' | b'\r' | b'\n'
            )
    }) || v
        .windows(2)
        .any(|w| w[0] == b' ' && matches!(w[1], b' ' | b'/' | b'('));
    if !needed {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut space = false;
    for &b in v {
        match b {
            b'"' | b'\'' | b'\\' | b'^' => {}
            b' ' | b',' | b';' | b'\t' | b'\r' | b'\n' => {
                if !space {
                    out.push(b' ');
                    space = true;
                }
            }
            b'/' | b'(' => {
                if space {
                    out.pop();
                }
                space = false;
                out.push(b);
            }
            _ => {
                out.push(b.to_ascii_lowercase());
                space = false;
            }
        }
    }
    Some(out)
}

/// `compressWhitespace`: each run of whitespace (with NBSP) becomes one
/// space.
fn compress_whitespace(v: &[u8]) -> Option<Vec<u8>> {
    let ws = |b: u8| is_space(b) || b == NBSP;
    let needed =
        v.iter().any(|&b| ws(b) && b != b' ') || v.windows(2).any(|w| ws(w[0]) && ws(w[1]));
    if !needed {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut in_ws = false;
    for &b in v {
        if ws(b) {
            if !in_ws {
                out.push(b' ');
                in_ws = true;
            }
        } else {
            in_ws = false;
            out.push(b);
        }
    }
    Some(out)
}

/// `cssDecode`: CSS 2 escapes. `\` and one to six hex digits give the low
/// byte of the code point (full-width ASCII mapped onto ASCII), and one
/// whitespace after them is eaten; `\` and a newline is dropped; `\` and
/// any other byte gives that byte; a trailing `\` is dropped.
fn css_decode(v: &[u8]) -> Option<Vec<u8>> {
    if !v.contains(&b'\\') {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        if v[i] != b'\\' {
            out.push(v[i]);
            i += 1;
            continue;
        }
        if i + 1 >= v.len() {
            break;
        }
        i += 1;
        let mut j = 0;
        while j < 6 && i + j < v.len() && v[i + j].is_ascii_hexdigit() {
            j += 1;
        }
        if j > 0 {
            let mut c = if j == 1 {
                hex_val(v[i])
            } else {
                x2c(v[i + j - 2], v[i + j - 1])
            };
            let full_check = match j {
                4 => true,
                5 => v[i] == b'0',
                6 => v[i] == b'0' && v[i + 1] == b'0',
                _ => false,
            };
            if full_check && (0x01..0x5f).contains(&c) && is_f(v[i + j - 3]) && is_f(v[i + j - 4]) {
                c += 0x20;
            }
            out.push(c);
            if i + j < v.len() && is_space(v[i + j]) {
                j += 1;
            }
            i += j;
        } else if v[i] == b'\n' {
            i += 1;
        } else {
            out.push(v[i]);
            i += 1;
        }
    }
    Some(out)
}

/// The value of one to three octal digits at `v[start..]`, as
/// ModSecurity's escape decoders read them, and how many there were.
fn octal(v: &[u8], start: usize, max: usize) -> (u8, usize) {
    let mut j = 0;
    while j < max && start + j < v.len() && is_odigit(v[start + j]) {
        j += 1;
    }
    (strtol_byte(&v[start..start + j], 8), j)
}

/// `escapeSeqDecode`: ANSI C escapes (`\a \b \f \n \r \t \v \\ \? \' \"`,
/// `\xHH` and up to three octal digits). `\` before anything else is
/// dropped, keeping the byte after it.
fn escape_seq_decode(v: &[u8]) -> Option<Vec<u8>> {
    if !v.contains(&b'\\') {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        if v[i] != b'\\' || i + 1 >= v.len() {
            out.push(v[i]);
            i += 1;
            continue;
        }
        let simple = match v[i + 1] {
            b'a' => Some(0x07),
            b'b' => Some(0x08),
            b'f' => Some(0x0c),
            b'n' => Some(b'\n'),
            b'r' => Some(b'\r'),
            b't' => Some(b'\t'),
            b'v' => Some(0x0b),
            b'\\' => Some(b'\\'),
            b'?' => Some(b'?'),
            b'\'' => Some(b'\''),
            b'"' => Some(b'"'),
            _ => None,
        };
        if let Some(c) = simple {
            out.push(c);
            i += 2;
        } else if matches!(v[i + 1], b'x' | b'X')
            && i + 3 < v.len()
            && v[i + 2].is_ascii_hexdigit()
            && v[i + 3].is_ascii_hexdigit()
        {
            out.push(x2c(v[i + 2], v[i + 3]));
            i += 4;
        } else if is_odigit(v[i + 1]) {
            let (c, n) = octal(v, i + 1, 3);
            out.push(c);
            i += 1 + n;
        } else {
            out.push(v[i + 1]);
            i += 2;
        }
    }
    Some(out)
}

/// `hexDecode`: pairs of hex digits as bytes, up to the first pair that is
/// not one.
fn hex_decode(v: &[u8]) -> Vec<u8> {
    v.as_chunks::<2>()
        .0
        .iter()
        .take_while(|&&[hi, lo]| hi.is_ascii_hexdigit() && lo.is_ascii_hexdigit())
        .map(|&[hi, lo]| x2c(hi, lo))
        .collect()
}

fn hex_encode(v: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = Vec::with_capacity(v.len() * 2);
    for &b in v {
        out.push(HEX[usize::from(b >> 4)]);
        out.push(HEX[usize::from(b & 15)]);
    }
    out
}

/// `htmlEntityDecode`: `&#DDD;`, `&#xHH;` (the semicolon optional, the
/// value cut to a byte), and the named `&quot; &amp; &lt; &gt; &nbsp;`
/// (`&nbsp;` giving 0xA0). Other names are left as they are.
fn html_entity_decode(v: &[u8]) -> Option<Vec<u8>> {
    if !v.contains(&b'&') {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        // How many bytes to copy as they are when no entity starts here.
        let mut copy = 1;
        if v[i] == b'&' && i + 1 < v.len() {
            let mut j = i + 1;
            let decoded = if v[j] == b'#' {
                copy += 1;
                j += 1;
                let hex = j < v.len() && matches!(v[j], b'x' | b'X');
                if hex {
                    copy += 1;
                    j += 1;
                }
                let k = j;
                while j < v.len()
                    && (if hex {
                        v[j].is_ascii_hexdigit()
                    } else {
                        v[j].is_ascii_digit()
                    })
                {
                    j += 1;
                }
                (j > k).then(|| strtol_byte(&v[k..j], if hex { 16 } else { 10 }))
            } else {
                let k = j;
                while j < v.len() && v[j].is_ascii_alphanumeric() {
                    j += 1;
                }
                let name = &v[k..j];
                let named = [
                    (&b"quot"[..], b'"'),
                    (b"amp", b'&'),
                    (b"lt", b'<'),
                    (b"gt", b'>'),
                    (b"nbsp", NBSP),
                ]
                .iter()
                .find(|(n, _)| name.eq_ignore_ascii_case(n))
                .map(|&(_, c)| c);
                if named.is_none() && j > k {
                    copy = j - k + 1;
                }
                named
            };
            if let Some(c) = decoded {
                out.push(c);
                i = if j < v.len() && v[j] == b';' {
                    j + 1
                } else {
                    j
                };
                continue;
            }
        }
        let end = (i + copy).min(v.len());
        out.extend_from_slice(&v[i..end]);
        i = end;
    }
    Some(out)
}

/// `jsDecode`: JavaScript escapes. `\uHHHH` gives its low byte (full-width
/// ASCII mapped onto ASCII), `\xHH` its byte, up to three octal digits
/// their byte (two when three would pass 0xFF), `\a \b \f \n \r \t \v`
/// their control bytes, and `\` before anything else that byte.
fn js_decode(v: &[u8]) -> Option<Vec<u8>> {
    if !v.contains(&b'\\') {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        if v[i] != b'\\' {
            out.push(v[i]);
            i += 1;
        } else if i + 5 < v.len()
            && v[i + 1] == b'u'
            && v[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit)
        {
            out.push(unicode_low_byte([v[i + 2], v[i + 3], v[i + 4], v[i + 5]]));
            i += 6;
        } else if i + 3 < v.len()
            && v[i + 1] == b'x'
            && v[i + 2].is_ascii_hexdigit()
            && v[i + 3].is_ascii_hexdigit()
        {
            out.push(x2c(v[i + 2], v[i + 3]));
            i += 4;
        } else if i + 1 < v.len() && is_odigit(v[i + 1]) {
            let max = if v[i + 1] > b'3' { 2 } else { 3 };
            let (c, n) = octal(v, i + 1, max);
            out.push(c);
            i += 1 + n;
        } else if i + 1 < v.len() {
            out.push(match v[i + 1] {
                b'a' => 0x07,
                b'b' => 0x08,
                b'f' => 0x0c,
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'v' => 0x0b,
                c => c,
            });
            i += 2;
        } else {
            out.push(v[i]);
            i += 1;
        }
    }
    Some(out)
}

/// `normalizePath`: drops empty segments (`//`), self references (`/./`)
/// and back references with the segment before them (`/x/../`), never
/// going above the root; a relative path keeps the back references it
/// cannot resolve. A trailing slash stays only if the value had one.
/// `normalizePathWin` first turns backslashes into slashes.
///
/// This is ModSecurity's `normalize_path_inplace`, state for state.
fn normalize_path(v: &[u8], win: bool) -> Option<Vec<u8>> {
    let needs =
        v.contains(&b'.') || v.windows(2).any(|w| w == b"//") || (win && v.contains(&b'\\'));
    if !needs {
        return None;
    }
    let mut b: Vec<u8> = if win {
        v.iter()
            .map(|&c| if c == b'\\' { b'/' } else { c })
            .collect()
    } else {
        v.to_vec()
    };
    let end = b.len() - 1;
    let relative = b[0] != b'/';
    let trailing = b[end] == b'/';
    let (mut src, mut dst) = (0usize, 0isize);
    let mut hit_root = false;
    let mut done = false;

    while !done && src <= end && dst <= end as isize {
        enum Step {
            Normalize,
            Copy,
            Skip,
        }
        let mut step = if src == end {
            done = true;
            Step::Normalize
        } else if b[src + 1] != b'/' {
            Step::Copy
        } else {
            Step::Normalize
        };
        if let Step::Normalize = step {
            step = Step::Copy;
            let at = |d: isize| b[d as usize];
            if src != end && b[src] == b'/' {
                // An empty segment: the copy skips the extra slashes.
            } else if b[src] == b'.' {
                if dst > 0 && at(dst - 1) == b'.' {
                    // A back reference.
                    if relative && (hit_root || dst - 2 <= 0) {
                        hit_root = true;
                    } else {
                        dst -= 3;
                        while dst > 0 && at(dst) != b'/' {
                            dst -= 1;
                        }
                        if dst <= 0 {
                            hit_root = true;
                            dst = 0;
                            if !relative && src == end {
                                dst += 1;
                            }
                        }
                        if done {
                            step = Step::Skip;
                        } else {
                            src += 1;
                        }
                    }
                } else if dst == 0 {
                    // A relative self reference.
                    if done {
                        step = Step::Skip;
                    } else {
                        src += 1;
                    }
                } else if at(dst - 1) == b'/' {
                    // A self reference.
                    if done {
                        step = Step::Skip;
                    } else {
                        dst -= 1;
                        src += 1;
                    }
                }
            } else if dst > 0 {
                hit_root = false;
            }
        }
        if let Step::Copy = step {
            if b[src] == b'/' {
                while src < end && b[src + 1] == b'/' {
                    src += 1;
                }
                if relative && dst == 0 {
                    src += 1;
                    continue;
                }
            }
            b[dst as usize] = b[src];
            dst += 1;
            src += 1;
        }
    }
    // ModSecurity checks `len > 0` here, which turns "/a/.." into an empty
    // value; the root slash is kept.
    let mut len = dst as usize;
    if !trailing && len > 1 && b[len - 1] == b'/' {
        len -= 1;
    }
    b.truncate(len);
    Some(b)
}

fn starts(v: &[u8], i: usize, pat: &[u8]) -> bool {
    v[i..].starts_with(pat)
}

/// `removeComments`: drops `/* ... */` and `<!-- ... -->` comments and
/// everything from `--` or `#` on. An unclosed comment leaves one space.
fn remove_comments(v: &[u8]) -> Option<Vec<u8>> {
    let needed = v.contains(&b'#')
        || v.windows(2).any(|w| w == b"/*" || w == b"--")
        || v.windows(4).any(|w| w == b"<!--");
    if !needed {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut in_comment = false;
    let mut i = 0;
    while i < v.len() {
        if !in_comment {
            if starts(v, i, b"/*") {
                in_comment = true;
                i += 2;
            } else if starts(v, i, b"<!--") {
                in_comment = true;
                i += 4;
            } else if starts(v, i, b"--") || v[i] == b'#' {
                break;
            } else {
                out.push(v[i]);
                i += 1;
            }
        } else if starts(v, i, b"*/") {
            in_comment = false;
            i += 2;
        } else if starts(v, i, b"-->") {
            in_comment = false;
            i += 3;
        } else {
            i += 1;
        }
    }
    if in_comment {
        out.push(b' ');
    }
    Some(out)
}

/// `removeCommentsChar`: drops the comment markers `/*`, `*/`, `<!--`,
/// `-->`, `--` and `#`, keeping what is between them.
fn remove_comments_char(v: &[u8]) -> Option<Vec<u8>> {
    let needed = v.contains(&b'#') || v.windows(2).any(|w| w == b"/*" || w == b"*/" || w == b"--");
    if !needed {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        let skip = [&b"<!--"[..], b"-->", b"/*", b"*/", b"--", b"#"]
            .iter()
            .find(|p| starts(v, i, p))
            .map_or(0, |p| p.len());
        if skip > 0 {
            i += skip;
        } else {
            out.push(v[i]);
            i += 1;
        }
    }
    Some(out)
}

/// `replaceComments`: each `/* ... */` comment, closed or not, becomes one
/// space.
fn replace_comments(v: &[u8]) -> Option<Vec<u8>> {
    if !v.windows(2).any(|w| w == b"/*") {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut in_comment = false;
    let mut i = 0;
    while i < v.len() {
        if !in_comment {
            if starts(v, i, b"/*") {
                in_comment = true;
                i += 2;
            } else {
                out.push(v[i]);
                i += 1;
            }
        } else if starts(v, i, b"*/") {
            in_comment = false;
            out.push(b' ');
            i += 2;
        } else {
            i += 1;
        }
    }
    if in_comment {
        out.push(b' ');
    }
    Some(out)
}

/// `sqlHexDecode`: `0x` followed by pairs of hex digits, as SQL writes
/// strings, gives those bytes.
fn sql_hex_decode(v: &[u8]) -> Option<Vec<u8>> {
    let starts_hex = |i: usize| {
        i + 3 < v.len()
            && v[i] == b'0'
            && matches!(v[i + 1], b'x' | b'X')
            && v[i + 2].is_ascii_hexdigit()
            && v[i + 3].is_ascii_hexdigit()
    };
    if !(0..v.len()).any(starts_hex) {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        if starts_hex(i) {
            i += 2;
            while i + 1 < v.len() && v[i].is_ascii_hexdigit() && v[i + 1].is_ascii_hexdigit() {
                out.push(x2c(v[i], v[i + 1]));
                i += 2;
            }
        } else {
            out.push(v[i]);
            i += 1;
        }
    }
    Some(out)
}

fn trim(v: &[u8], left: bool, right: bool) -> Cow<'_, [u8]> {
    let mut s = v;
    if left {
        while let [first, rest @ ..] = s {
            if !is_space(*first) {
                break;
            }
            s = rest;
        }
    }
    if right {
        while let [rest @ .., last] = s {
            if !is_space(*last) {
                break;
            }
            s = rest;
        }
    }
    Cow::Borrowed(s)
}

/// `urlDecode`: `%HH` and `+`; a `%` without two hex digits after it stays.
/// `urlDecodeUni` also decodes `%uHHHH` to its low byte (full-width ASCII
/// mapped onto ASCII); a `%u` without four hex digits stays.
fn url_decode(v: &[u8], uni: bool) -> Option<Vec<u8>> {
    if !v.iter().any(|&b| b == b'%' || b == b'+') {
        return None;
    }
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        match v[i] {
            b'%' if uni && i + 1 < v.len() && matches!(v[i + 1], b'u' | b'U') => {
                if i + 5 < v.len() && v[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit) {
                    out.push(unicode_low_byte([v[i + 2], v[i + 3], v[i + 4], v[i + 5]]));
                    i += 6;
                } else {
                    out.extend_from_slice(&v[i..i + 2]);
                    i += 2;
                }
            }
            b'%' if i + 2 < v.len()
                && v[i + 1].is_ascii_hexdigit()
                && v[i + 2].is_ascii_hexdigit() =>
            {
                out.push(x2c(v[i + 1], v[i + 2]));
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    Some(out)
}

/// `urlEncode`: a space as `+`, letters, digits and `*` as they are, and
/// every other byte as `%hh`.
fn url_encode(v: &[u8]) -> Option<Vec<u8>> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'*';
    if v.iter().all(|&b| plain(b)) {
        return None;
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = Vec::with_capacity(v.len() * 3);
    for &b in v {
        if b == b' ' {
            out.push(b'+');
        } else if plain(b) {
            out.push(b);
        } else {
            out.extend_from_slice(&[b'%', HEX[usize::from(b >> 4)], HEX[usize::from(b & 15)]]);
        }
    }
    Some(out)
}

/// `utf8toUnicode`: each well-formed UTF-8 sequence of two to four bytes
/// becomes `%u` and its code point in lowercase hex, at least four digits.
/// Other bytes are copied.
fn utf8_to_unicode(v: &[u8]) -> Option<Vec<u8>> {
    if v.is_ascii() {
        return None;
    }
    let mut out = Vec::with_capacity(v.len() * 2);
    let mut i = 0;
    while i < v.len() {
        let c = v[i];
        let (len, min, init) = match c {
            0xc0..=0xdf => (2, 0x80, u32::from(c & 0x1f)),
            0xe0..=0xef => (3, 0x800, u32::from(c & 0x0f)),
            0xf0..=0xf7 => (4, 0x1_0000, u32::from(c & 0x07)),
            _ => (1, 0, 0),
        };
        let cont = v
            .get(i + 1..i + len)
            .filter(|s| len > 1 && s.iter().all(|&b| b & 0xc0 == 0x80));
        let code = cont
            .map(|s| {
                s.iter()
                    .fold(init, |acc, &b| (acc << 6) | u32::from(b & 0x3f))
            })
            .filter(|&d| d >= min && d <= 0x10_ffff && !(0xd800..=0xdfff).contains(&d));
        match code {
            Some(d) => {
                out.extend_from_slice(format!("%u{d:04x}").as_bytes());
                i += len;
            }
            None => {
                out.push(c);
                i += 1;
            }
        }
    }
    Some(out)
}

/// MD5 (RFC 1321), for the `md5` transformation; ring has no MD5.
fn md5(v: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    // K[i] = floor(abs(sin(i + 1)) * 2^32).
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut msg = v.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((v.len() as u64).wrapping_mul(8)).to_le_bytes());
    let mut h: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in msg.as_chunks::<64>().0 {
        let m: [u32; 16] = std::array::from_fn(|i| {
            let w = block.as_chunks::<4>().0[i];
            u32::from_le_bytes(w)
        });
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (o, w) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *o = w.to_le_bytes();
    }
    out
}

#[cfg(test)]
mod tests;
