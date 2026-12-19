use super::*;

use proptest::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

fn decode_all(input: &[u8]) -> Result<Vec<Vec<Vec<u8>>>, ProtocolError> {
    decode_all_with(input, Limits::default())
}

fn decode_all_with(input: &[u8], limits: Limits) -> Result<Vec<Vec<Vec<u8>>>, ProtocolError> {
    let mut decoder = Decoder::new(limits);
    let mut used = 0;
    let mut out = Vec::new();
    while let Some((cmd, n)) = decoder.next(&input[used..])? {
        out.push(cmd.args().map(<[u8]>::to_vec).collect());
        used += n;
    }
    assert_eq!(used, input.len(), "left over: {:?}", &input[used..]);
    Ok(out)
}

/// Feeds `input` one byte more at a time, as a slow client would, and
/// collects the commands.
fn decode_trickle(input: &[u8]) -> Vec<Vec<Vec<u8>>> {
    let mut decoder = Decoder::new(Limits::default());
    let mut start = 0;
    let mut out = Vec::new();
    for end in 0..=input.len() {
        while let Some((cmd, n)) = decoder.next(&input[start..end]).unwrap() {
            out.push(cmd.args().map(<[u8]>::to_vec).collect());
            start += n;
        }
    }
    assert_eq!(start, input.len());
    out
}

fn args(v: &[&str]) -> Vec<Vec<u8>> {
    v.iter().map(|s| s.as_bytes().to_vec()).collect()
}

fn multibulk(v: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", v.len()).into_bytes();
    for a in v {
        out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
        out.extend_from_slice(a);
        out.extend_from_slice(b"\r\n");
    }
    out
}

#[test]
fn decodes_multibulk_commands() {
    let input = b"*3\r\n$11\r\nCL.THROTTLE\r\n$4\r\nuser\r\n$0\r\n\r\n";
    assert_eq!(
        decode_all(input).unwrap(),
        vec![args(&["CL.THROTTLE", "user", ""])]
    );

    let mut decoder = Decoder::new(Limits::default());
    let (cmd, n) = decoder.next(input).unwrap().unwrap();
    assert_eq!(n, input.len());
    assert_eq!(cmd.len(), 3);
    assert!(!cmd.is_empty());
    assert!(cmd.is("cl.throttle"));
    assert!(!cmd.is("CL"));
    assert_eq!(cmd.name(), b"CL.THROTTLE");
    assert_eq!(cmd.arg(1), Some(&b"user"[..]));
    assert_eq!(cmd.arg(3), None);
    assert_eq!(decoder.limits(), &Limits::default());
}

#[test]
fn arguments_are_binary_safe() {
    let input = multibulk(&[b"SET", b"a\r\nb", b"\0\xff*$"]);
    assert_eq!(
        decode_all(&input).unwrap(),
        vec![vec![
            b"SET".to_vec(),
            b"a\r\nb".to_vec(),
            b"\0\xff*$".to_vec()
        ]]
    );
}

#[test]
fn decodes_a_pipeline_and_resumes_partial_commands() {
    let mut input = Vec::new();
    for i in 0..50 {
        input.extend(multibulk(&[b"INCR", format!("key{i}").as_bytes()]));
        input.extend_from_slice(format!("PING \"hello {i}\"\r\n").as_bytes());
    }
    let whole = decode_all(&input).unwrap();
    assert_eq!(whole.len(), 100);
    assert_eq!(whole[98], args(&["INCR", "key49"]));
    assert_eq!(whole[99], args(&["PING", "hello 49"]));
    assert_eq!(decode_trickle(&input), whole);
}

#[test]
fn empty_requests_are_empty_commands() {
    let commands = decode_all(b"*0\r\n*-1\r\n\r\n   \n*1\r\n$4\r\nPING\r\n").unwrap();
    assert_eq!(
        commands,
        vec![vec![], vec![], vec![], vec![], args(&["PING"])]
    );
    let mut decoder = Decoder::new(Limits::default());
    let (cmd, _) = decoder.next(b"*0\r\n").unwrap().unwrap();
    assert!(cmd.is_empty());
    assert_eq!(cmd.name(), b"");
}

#[test]
fn decodes_inline_commands_with_redis_quoting() {
    let cases: &[(&[u8], &[&[u8]])] = &[
        (b"PING\r\n", &[b"PING"]),
        (b"ping\n", &[b"ping"]),
        (b"  INCRBY \t k   5  \r\n", &[b"INCRBY", b"k", b"5"]),
        (b"SET k \"a b\"\n", &[b"SET", b"k", b"a b"]),
        (
            b"SET \"\\n\\r\\t\\b\\a\\\\\\\"\\q\" x\n",
            &[b"SET", b"\n\r\t\x08\x07\\\"q", b"x"],
        ),
        (b"SET \"\\x41\\x7a\\xzz\\x4\"\n", &[b"SET", b"Azxzzx4"]),
        (b"SET 'it\\'s' 'a\\b'\n", &[b"SET", b"it's", b"a\\b"]),
        (b"SET a\"b c\" x\n", &[b"SET", b"ab c", b"x"]),
        (b"SET '' \"\"\n", &[b"SET", b"", b""]),
    ];
    for (input, want) in cases {
        let want: Vec<Vec<u8>> = want.iter().map(|a| a.to_vec()).collect();
        assert_eq!(decode_all(input).unwrap(), vec![want], "{input:?}");
    }
}

#[test]
fn unbalanced_inline_quotes_are_protocol_errors() {
    for input in [
        &b"SET \"abc\n"[..],
        b"SET 'abc\n",
        b"SET \"abc\"def\n",
        b"SET 'abc'def\n",
        b"SET \"abc\\\n",
    ] {
        assert_eq!(
            decode_all(input),
            Err(ProtocolError::UnbalancedQuotes),
            "{input:?}"
        );
    }
}

#[test]
fn malformed_multibulk_is_a_protocol_error() {
    let cases: &[(&[u8], ProtocolError)] = &[
        (b"*x\r\n", ProtocolError::InvalidMultibulkLength),
        (b"*01\r\n", ProtocolError::InvalidMultibulkLength),
        (b"*\r\n", ProtocolError::InvalidMultibulkLength),
        (b"*-0\r\n", ProtocolError::InvalidMultibulkLength),
        (b"*1025\r\n", ProtocolError::InvalidMultibulkLength),
        (
            b"*99999999999999999999\r\n",
            ProtocolError::InvalidMultibulkLength,
        ),
        (
            b"*1111111111111111111111111111111111",
            ProtocolError::TooBigMultibulkCount,
        ),
        (b"*1\rx", ProtocolError::ExpectedCrlf),
        (b"*1\r\n+PING\r\n", ProtocolError::ExpectedDollar(b'+')),
        (b"*1\r\n$-1\r\n", ProtocolError::InvalidBulkLength),
        (b"*1\r\n$1x\r\n", ProtocolError::InvalidBulkLength),
        (b"*1\r\n$65537\r\n", ProtocolError::InvalidBulkLength),
        (
            b"*1\r\n$1111111111111111111111111111111111",
            ProtocolError::TooBigBulkCount,
        ),
        (b"*1\r\n$4\r\nPINGxx", ProtocolError::ExpectedCrlf),
    ];
    for (input, want) in cases {
        assert_eq!(decode_all(input).as_ref(), Err(want), "{input:?}");
    }
}

#[test]
fn limits_bound_what_a_command_may_declare() {
    let limits = Limits {
        max_args: 2,
        max_bulk: 4,
        max_inline: 8,
        ..Limits::default()
    };
    assert_eq!(
        decode_all_with(b"*2\r\n$4\r\nPING\r\n$4\r\nabcd\r\n", limits.clone()).unwrap(),
        vec![args(&["PING", "abcd"])]
    );
    assert_eq!(
        decode_all_with(b"*3\r\n", limits.clone()),
        Err(ProtocolError::InvalidMultibulkLength)
    );
    assert_eq!(
        decode_all_with(b"*1\r\n$5\r\n", limits.clone()),
        Err(ProtocolError::InvalidBulkLength)
    );
    assert_eq!(
        decode_all_with(b"PING abc\n", limits.clone()).unwrap(),
        vec![args(&["PING", "abc"])]
    );
    let mut decoder = Decoder::new(limits.clone());
    assert!(decoder.next(b"PING abc").unwrap().is_none());
    assert_eq!(
        decoder.next(b"PING abcd").unwrap_err(),
        ProtocolError::TooBigInline
    );
    // A declared count reserves nothing: a million arguments are refused
    // before any is read, and a partly sent maximal command holds only
    // what has arrived.
    let mut decoder = Decoder::new(Limits::default());
    assert!(decoder.next(b"*1024\r\n$65536\r\nab").unwrap().is_none());
    assert!(decoder.ranges.capacity() <= 4);
}

#[test]
fn display_matches_redis_messages() {
    let cases = [
        (
            ProtocolError::InvalidMultibulkLength,
            "Protocol error: invalid multibulk length",
        ),
        (
            ProtocolError::InvalidBulkLength,
            "Protocol error: invalid bulk length",
        ),
        (
            ProtocolError::TooBigMultibulkCount,
            "Protocol error: too big mbulk count string",
        ),
        (
            ProtocolError::TooBigBulkCount,
            "Protocol error: too big bulk count string",
        ),
        (
            ProtocolError::ExpectedDollar(b'+'),
            "Protocol error: expected '$', got '+'",
        ),
        (
            ProtocolError::ExpectedDollar(b'\n'),
            "Protocol error: expected '$', got '\\n'",
        ),
        (
            ProtocolError::TooBigInline,
            "Protocol error: too big inline request",
        ),
        (
            ProtocolError::UnbalancedQuotes,
            "Protocol error: unbalanced quotes in request",
        ),
        (
            ProtocolError::ExpectedCrlf,
            "Protocol error: expected CRLF after bulk string",
        ),
        (
            ProtocolError::QueryBufferLimit,
            "Protocol error: query buffer limit exceeded",
        ),
        (
            ProtocolError::UnknownType(b'@'),
            "Protocol error: unknown type '@'",
        ),
        (ProtocolError::InvalidValue, "Protocol error: invalid value"),
        (ProtocolError::TooDeep, "Protocol error: nested too deep"),
    ];
    for (e, want) in cases {
        assert_eq!(e.to_string(), want);
    }
}

#[test]
fn parse_int_follows_string2ll() {
    assert_eq!(parse_int(b"0"), Some(0));
    assert_eq!(parse_int(b"-7"), Some(-7));
    assert_eq!(parse_int(b"9223372036854775807"), Some(i64::MAX));
    assert_eq!(parse_int(b"-9223372036854775808"), Some(i64::MIN));
    for bad in [
        &b""[..],
        b"-",
        b"-0",
        b"007",
        b"+1",
        b"1 ",
        b"9223372036854775808",
        b"-9223372036854775809",
    ] {
        assert_eq!(parse_int(bad), None, "{bad:?}");
    }
}

fn encode(protocol: Protocol, f: impl FnOnce(&mut Encoder<'_>)) -> Vec<u8> {
    let mut buf = BytesMut::new();
    let mut enc = Encoder::new(&mut buf, protocol);
    assert_eq!(enc.protocol(), protocol);
    f(&mut enc);
    buf.to_vec()
}

#[test]
fn encodes_resp3_types_and_their_resp2_forms() {
    type Write = fn(&mut Encoder<'_>);
    let cases: &[(Write, &[u8], &[u8])] = &[
        (|e| e.simple("OK"), b"+OK\r\n", b"+OK\r\n"),
        (
            |e| e.error("ERR bad\r\nthing"),
            b"-ERR bad  thing\r\n",
            b"-ERR bad  thing\r\n",
        ),
        (|e| e.integer(-42), b":-42\r\n", b":-42\r\n"),
        (
            |e| e.integer(i64::MIN),
            b":-9223372036854775808\r\n",
            b":-9223372036854775808\r\n",
        ),
        (
            |e| e.bulk(b"a\r\nb"),
            b"$4\r\na\r\nb\r\n",
            b"$4\r\na\r\nb\r\n",
        ),
        (|e| e.null(), b"_\r\n", b"$-1\r\n"),
        (|e| e.array(3), b"*3\r\n", b"*3\r\n"),
        (|e| e.map(2), b"%2\r\n", b"*4\r\n"),
        (|e| e.set(2), b"~2\r\n", b"*2\r\n"),
        (|e| e.push(2), b">2\r\n", b"*2\r\n"),
        (|e| e.boolean(true), b"#t\r\n", b":1\r\n"),
        (|e| e.boolean(false), b"#f\r\n", b":0\r\n"),
        (|e| e.double(1.5), b",1.5\r\n", b"$3\r\n1.5\r\n"),
        (|e| e.double(f64::INFINITY), b",inf\r\n", b"$3\r\ninf\r\n"),
        (
            |e| e.double(f64::NEG_INFINITY),
            b",-inf\r\n",
            b"$4\r\n-inf\r\n",
        ),
        (|e| e.double(f64::NAN), b",nan\r\n", b"$3\r\nnan\r\n"),
        (
            |e| e.big_number("-123456789012345678901234567890"),
            b"(-123456789012345678901234567890\r\n",
            b"$31\r\n-123456789012345678901234567890\r\n",
        ),
        (
            |e| e.verbatim(*b"txt", b"# Server\r\n"),
            b"=14\r\ntxt:# Server\r\n\r\n",
            b"$10\r\n# Server\r\n\r\n",
        ),
    ];
    for (write, resp3, resp2) in cases {
        assert_eq!(encode(Protocol::Resp3, write), *resp3);
        assert_eq!(encode(Protocol::Resp2, write), *resp2);
    }
}

#[test]
fn encodes_values_in_either_protocol() {
    let v = Value::Map(vec![
        (Value::Bulk(b"allowed".to_vec()), Value::Boolean(true)),
        (
            Value::Simple(b"set".to_vec()),
            Value::Set(vec![Value::Integer(1), Value::Null]),
        ),
        (
            Value::Error(b"ERR x".to_vec()),
            Value::Push(vec![Value::Double(0.25), Value::BigNumber(b"7".to_vec())]),
        ),
        (
            Value::Verbatim(*b"mkd", b"hi".to_vec()),
            Value::Array(vec![]),
        ),
    ]);
    assert_eq!(
        encode(Protocol::Resp3, |e| e.value(&v)),
        b"%4\r\n$7\r\nallowed\r\n#t\r\n+set\r\n~2\r\n:1\r\n_\r\n-ERR x\r\n>2\r\n,0.25\r\n(7\r\n\
          =6\r\nmkd:hi\r\n*0\r\n"
    );
    assert_eq!(
        encode(Protocol::Resp2, |e| e.value(&v)),
        b"*8\r\n$7\r\nallowed\r\n:1\r\n+set\r\n*2\r\n:1\r\n$-1\r\n-ERR x\r\n*2\r\n$4\r\n0.25\r\n\
          $1\r\n7\r\n$2\r\nhi\r\n*0\r\n"
    );
    let resp2 = encode(Protocol::Resp2, |e| e.value(&v));
    let (back, n) = Value::decode(&resp2, &Limits::default()).unwrap().unwrap();
    assert_eq!(n, resp2.len());
    assert!(matches!(back, Value::Array(ref items) if items.len() == 8));
}

#[test]
fn decodes_every_reply_type() {
    let limits = Limits::default();
    let cases: &[(&[u8], Value)] = &[
        (b"+OK\r\n", Value::Simple(b"OK".to_vec())),
        (b"-ERR no\r\n", Value::Error(b"ERR no".to_vec())),
        (b"!5\r\nERR x\r\n", Value::Error(b"ERR x".to_vec())),
        (b":12\r\n", Value::Integer(12)),
        (b"$-1\r\n", Value::Null),
        (b"*-1\r\n", Value::Null),
        (b"_\r\n", Value::Null),
        (b"$0\r\n\r\n", Value::Bulk(Vec::new())),
        (b"#t\r\n", Value::Boolean(true)),
        (b"#f\r\n", Value::Boolean(false)),
        (b",-1.5e3\r\n", Value::Double(-1500.0)),
        (b",+inf\r\n", Value::Double(f64::INFINITY)),
        (b",-inf\r\n", Value::Double(f64::NEG_INFINITY)),
        (b"(-12\r\n", Value::BigNumber(b"-12".to_vec())),
        (
            b"=7\r\ntxt:abc\r\n",
            Value::Verbatim(*b"txt", b"abc".to_vec()),
        ),
        (b"|1\r\n+ttl\r\n:3\r\n:7\r\n", Value::Integer(7)),
        (
            b"*2\r\n~1\r\n:1\r\n>1\r\n+m\r\n",
            Value::Array(vec![
                Value::Set(vec![Value::Integer(1)]),
                Value::Push(vec![Value::Simple(b"m".to_vec())]),
            ]),
        ),
        (
            b"%1\r\n+k\r\n_\r\n",
            Value::Map(vec![(Value::Simple(b"k".to_vec()), Value::Null)]),
        ),
    ];
    for (input, want) in cases {
        let (v, n) = Value::decode(input, &limits).unwrap().unwrap();
        assert_eq!(&v, want, "{input:?}");
        assert_eq!(n, input.len());
    }
    let (nan, _) = Value::decode(b",nan\r\n", &limits).unwrap().unwrap();
    assert!(matches!(nan, Value::Double(d) if d.is_nan()));
}

#[test]
fn malformed_replies_are_errors_and_partial_ones_wait() {
    let limits = Limits {
        max_args: 4,
        max_bulk: 8,
        max_inline: 16,
        ..Limits::default()
    };
    let bad: &[(&[u8], ProtocolError)] = &[
        (b"@1\r\n", ProtocolError::UnknownType(b'@')),
        (b":x\r\n", ProtocolError::InvalidValue),
        (b"_x\r\n", ProtocolError::InvalidValue),
        (b"#x\r\n", ProtocolError::InvalidValue),
        (b",abc\r\n", ProtocolError::InvalidValue),
        (b",1..2\r\n", ProtocolError::InvalidValue),
        (b",\xff\r\n", ProtocolError::InvalidValue),
        (b"(\r\n", ProtocolError::InvalidValue),
        (b"(1a\r\n", ProtocolError::InvalidValue),
        (b"$9\r\n", ProtocolError::InvalidBulkLength),
        (b"!-1\r\n", ProtocolError::InvalidBulkLength),
        (b"$x\r\n", ProtocolError::InvalidBulkLength),
        (b"$1\r\nab\r\n", ProtocolError::ExpectedCrlf),
        (b"=2\r\nab\r\n", ProtocolError::InvalidValue),
        (b"*5\r\n", ProtocolError::InvalidMultibulkLength),
        (b"*-2\r\n", ProtocolError::InvalidMultibulkLength),
        (b"~-1\r\n", ProtocolError::InvalidMultibulkLength),
        (b"%-1\r\n", ProtocolError::InvalidMultibulkLength),
        (b"*x\r\n", ProtocolError::InvalidMultibulkLength),
        (b"+aaaaaaaaaaaaaaaaaaaaaaaa", ProtocolError::TooBigInline),
    ];
    for (input, want) in bad {
        assert_eq!(
            Value::decode(input, &limits).as_ref(),
            Err(want),
            "{input:?}"
        );
    }
    let deep = "*1\r\n".repeat(MAX_DEPTH + 1) + ":1\r\n";
    assert_eq!(
        Value::decode(deep.as_bytes(), &Limits::default()),
        Err(ProtocolError::TooDeep)
    );
    let ok = "*1\r\n".repeat(MAX_DEPTH) + ":1\r\n";
    assert!(
        Value::decode(ok.as_bytes(), &Limits::default())
            .unwrap()
            .is_some()
    );

    let whole: &[u8] = b"%2\r\n+a\r\n*2\r\n$3\r\nabc\r\n:1\r\n+b\r\n|1\r\n+x\r\n+y\r\n#t\r\n";
    for end in 0..whole.len() {
        assert_eq!(Value::decode(&whole[..end], &limits), Ok(None), "{end}");
    }
    assert!(Value::decode(whole, &limits).unwrap().is_some());
}

fn value() -> impl Strategy<Value = Value> {
    let blob = proptest::collection::vec(any::<u8>(), 0..12);
    let line = "[a-zA-Z0-9 :._-]{0,12}".prop_map(String::into_bytes);
    let leaf = prop_oneof![
        line.clone().prop_map(Value::Simple),
        line.prop_map(Value::Error),
        any::<i64>().prop_map(Value::Integer),
        blob.clone().prop_map(Value::Bulk),
        Just(Value::Null),
        any::<bool>().prop_map(Value::Boolean),
        any::<f64>()
            .prop_filter("nan is not equal to itself", |d| !d.is_nan())
            .prop_map(Value::Double),
        "-?[1-9][0-9]{0,40}".prop_map(|s| Value::BigNumber(s.into_bytes())),
        ("[a-z]{3}", blob).prop_map(|(f, t)| {
            let f = f.as_bytes();
            Value::Verbatim([f[0], f[1], f[2]], t)
        }),
    ];
    leaf.prop_recursive(4, 48, 6, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            proptest::collection::vec(inner.clone(), 0..6).prop_map(Value::Set),
            proptest::collection::vec(inner.clone(), 0..6).prop_map(Value::Push),
            proptest::collection::vec((inner.clone(), inner), 0..4).prop_map(Value::Map),
        ]
    })
}

proptest! {
    #[test]
    fn resp3_values_round_trip(v in value()) {
        let bytes = encode(Protocol::Resp3, |e| e.value(&v));
        let (back, n) = Value::decode(&bytes, &Limits::default()).unwrap().unwrap();
        prop_assert_eq!(n, bytes.len());
        prop_assert_eq!(back, v);
        for end in 0..bytes.len() {
            prop_assert_eq!(Value::decode(&bytes[..end], &Limits::default()), Ok(None));
        }
    }

    #[test]
    fn resp2_answers_decode(v in value()) {
        let bytes = encode(Protocol::Resp2, |e| e.value(&v));
        let (back, n) = Value::decode(&bytes, &Limits::default()).unwrap().unwrap();
        prop_assert_eq!(n, bytes.len());
        prop_assert!(resp2_only(&back), "{:?}", back);
    }

    #[test]
    fn multibulk_round_trips_in_any_split(
        commands in proptest::collection::vec(
            proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..20), 1..5),
            1..6,
        ),
        split in any::<prop::sample::Index>(),
    ) {
        let mut input = Vec::new();
        for c in &commands {
            let parts: Vec<&[u8]> = c.iter().map(Vec::as_slice).collect();
            input.extend(multibulk(&parts));
        }
        prop_assert_eq!(decode_all(&input).unwrap(), commands.clone());
        // Two reads, split anywhere.
        let at = split.index(input.len() + 1);
        let mut decoder = Decoder::new(Limits::default());
        let mut got = Vec::new();
        let mut start = 0;
        for end in [at, input.len()] {
            while let Some((cmd, n)) = decoder.next(&input[start..end]).unwrap() {
                got.push(cmd.args().map(<[u8]>::to_vec).collect::<Vec<_>>());
                start += n;
            }
        }
        prop_assert_eq!(got, commands);
    }

    #[test]
    fn decoder_never_panics(input in proptest::collection::vec(any::<u8>(), 0..64)) {
        let mut decoder = Decoder::new(Limits { max_args: 4, max_bulk: 8, max_inline: 16, ..Limits::default() });
        let mut used = 0;
        while let Ok(Some((_, n))) = decoder.next(&input[used..]) {
            prop_assert!(n > 0);
            used += n;
        }
        let _ = Value::decode(&input, &Limits::default());
    }
}

/// Whether a decoded value has only the types RESP2 has.
fn resp2_only(v: &Value) -> bool {
    match v {
        Value::Simple(_) | Value::Error(_) | Value::Integer(_) | Value::Bulk(_) | Value::Null => {
            true
        }
        Value::Array(items) => items.iter().all(resp2_only),
        _ => false,
    }
}

#[test]
fn credentials_compare_whole_and_hide_the_password() {
    let c = Credentials::password("s3cret");
    assert_eq!(c.username, "default");
    assert!(c.matches(b"default", b"s3cret"));
    assert!(!c.matches(b"default", b"s3cre"));
    assert!(!c.matches(b"default", b"s3cret!"));
    assert!(!c.matches(b"admin", b"s3cret"));
    assert!(!format!("{c:?}").contains("s3cret"));
    assert!(ct_eq(b"", b""));
    assert!(!ct_eq(b"a", b""));
}

#[test]
fn session_names_follow_redis_rules() {
    let mut s = Session::new(9, None);
    assert_eq!(s.id(), 9);
    assert_eq!(s.protocol(), Protocol::Resp2);
    assert!(s.authenticated());
    assert_eq!(s.name(), None);
    s.set_name(b"worker-1").unwrap();
    assert_eq!(s.name(), Some(&b"worker-1"[..]));
    assert!(s.set_name(b"a b").is_err());
    assert!(s.set_name(b"a\nb").is_err());
    assert_eq!(s.name(), Some(&b"worker-1"[..]));
    s.set_name(b"").unwrap();
    assert_eq!(s.name(), None);
    assert_eq!(Protocol::default(), Protocol::Resp2);
    assert_eq!(Protocol::Resp3.version(), 3);
}

/// Echoes a command's arguments back as an array, and answers `ID` and
/// `NAME` from the session, as a command handler would.
fn echo(session: &mut Session, cmd: &Command<'_>, out: &mut Encoder<'_>) {
    if cmd.is("ID") {
        return out.integer(session.id() as i64);
    }
    if cmd.is("NAME") {
        return match session.name() {
            Some(n) => out.bulk(n),
            None => out.null(),
        };
    }
    if cmd.is("BIG") {
        return out.bulk(&vec![b'x'; 100_000]);
    }
    out.array(cmd.len());
    cmd.args().for_each(|a| out.bulk(a));
}

/// Runs `requests` through [`serve`] on an in-memory socket and returns
/// what the client read and the report.
async fn run(
    requests: &[u8],
    credentials: Option<Credentials>,
    limits: Limits,
) -> (Vec<u8>, Report, Session) {
    let (mut client, server) = duplex(1 << 20);
    let mut session = Session::new(7, credentials.map(Arc::new));
    client.write_all(requests).await.unwrap();
    client.shutdown().await.unwrap();
    let report = serve(server, &mut session, &echo, &limits).await.unwrap();
    let mut answers = Vec::new();
    client.read_to_end(&mut answers).await.unwrap();
    (answers, report, session)
}

fn replies(mut bytes: &[u8]) -> Vec<Value> {
    let limits = Limits {
        max_bulk: 1 << 20,
        ..Limits::default()
    };
    let mut out = Vec::new();
    while !bytes.is_empty() {
        let (v, n) = Value::decode(bytes, &limits).unwrap().unwrap();
        out.push(v);
        bytes = &bytes[n..];
    }
    out
}

fn bulk(s: &str) -> Value {
    Value::Bulk(s.as_bytes().to_vec())
}

fn err(s: &str) -> Value {
    Value::Error(s.as_bytes().to_vec())
}

#[tokio::test]
async fn serves_a_pipeline_in_order() {
    let mut requests = Vec::new();
    for i in 0..200 {
        requests.extend(multibulk(&[b"ECHO", i.to_string().as_bytes()]));
    }
    requests.extend_from_slice(b"*0\r\n\r\nPING inline\r\n");
    let (answers, report, _) = run(&requests, None, Limits::default()).await;
    assert_eq!(report.commands, 201);
    assert_eq!(report.close, Close::Eof);
    let got = replies(&answers);
    assert_eq!(got.len(), 201);
    for (i, v) in got[..200].iter().enumerate() {
        assert_eq!(v, &Value::Array(vec![bulk("ECHO"), bulk(&i.to_string())]));
    }
    assert_eq!(got[200], Value::Array(vec![bulk("PING"), bulk("inline")]));
}

#[tokio::test]
async fn hello_negotiates_the_protocol() {
    let requests = b"HELLO\r\nNAME\r\nHELLO 3 SETNAME app\r\nNAME\r\nID\r\nhello 2\r\nNAME\r\n";
    let (answers, report, session) = run(requests, None, Limits::default()).await;
    assert_eq!(report.commands, 7);
    assert_eq!(session.protocol(), Protocol::Resp2);
    assert_eq!(session.name(), Some(&b"app"[..]));
    let hello = |proto: i64| {
        vec![
            (bulk("server"), bulk("edgefront")),
            (bulk("version"), bulk(REDIS_VERSION)),
            (bulk("proto"), Value::Integer(proto)),
            (bulk("id"), Value::Integer(7)),
            (bulk("mode"), bulk("standalone")),
            (bulk("role"), bulk("master")),
            (bulk("modules"), Value::Array(vec![])),
        ]
    };
    let flat = |pairs: Vec<(Value, Value)>| {
        Value::Array(pairs.into_iter().flat_map(|(k, v)| [k, v]).collect())
    };
    assert_eq!(
        replies(&answers),
        vec![
            flat(hello(2)),
            Value::Null,
            Value::Map(hello(3)),
            bulk("app"),
            Value::Integer(7),
            flat(hello(2)),
            bulk("app"),
        ]
    );
    // In RESP3 null is `_`, in RESP2 `$-1`.
    let (answers, _, _) = run(b"HELLO 3\r\nNAME\r\n", None, Limits::default()).await;
    assert!(answers.ends_with(b"_\r\n"));
}

#[tokio::test]
async fn hello_refuses_what_it_cannot_do_and_changes_nothing() {
    let requests = b"HELLO 4\r\nHELLO x\r\nHELLO 3 SETNAME\r\nHELLO 3 FOO bar\r\n\
        HELLO 3 SETNAME \"a b\"\r\nHELLO 3 AUTH bob pw\r\nNAME\r\n";
    let (answers, _, session) = run(requests, None, Limits::default()).await;
    assert_eq!(session.protocol(), Protocol::Resp2);
    assert_eq!(
        replies(&answers),
        vec![
            err("NOPROTO sorry, this protocol version is not supported."),
            err("ERR Protocol version is not an integer or out of range"),
            err("ERR Syntax error in HELLO option"),
            err("ERR Syntax error in HELLO option"),
            err("ERR Client names cannot contain spaces, newlines or special characters."),
            err(WRONGPASS),
            Value::Null,
        ]
    );
}

#[tokio::test]
async fn a_password_gates_every_command_until_auth() {
    let creds = Credentials::password("pw");
    let requests =
        b"PING\r\nHELLO\r\nHELLO 3\r\nAUTH nope\r\nAUTH a b c\r\nAUTH default pw\r\nPING\r\n";
    let (answers, _, session) = run(requests, Some(creds.clone()), Limits::default()).await;
    assert!(session.authenticated());
    assert_eq!(
        replies(&answers),
        vec![
            err(NOAUTH),
            err(NOAUTH_HELLO),
            err(NOAUTH_HELLO),
            err(WRONGPASS),
            err("ERR wrong number of arguments for 'auth' command"),
            Value::Simple(b"OK".to_vec()),
            Value::Array(vec![bulk("PING")]),
        ]
    );

    let (answers, _, session) = run(
        b"AUTH pw\r\nPING\r\n",
        Some(creds.clone()),
        Limits::default(),
    )
    .await;
    assert!(session.authenticated());
    assert_eq!(
        replies(&answers),
        vec![
            Value::Simple(b"OK".to_vec()),
            Value::Array(vec![bulk("PING")])
        ]
    );

    let (answers, _, session) = run(
        b"HELLO 3 AUTH default bad\r\nHELLO 3 AUTH default pw SETNAME me\r\nPING\r\n",
        Some(creds),
        Limits::default(),
    )
    .await;
    assert_eq!(session.protocol(), Protocol::Resp3);
    assert_eq!(session.name(), Some(&b"me"[..]));
    let got = replies(&answers);
    assert_eq!(got[0], err(WRONGPASS));
    assert!(matches!(got[1], Value::Map(ref m) if m.len() == 7));
    assert_eq!(got[2], Value::Array(vec![bulk("PING")]));
}

#[tokio::test]
async fn auth_without_a_password_configured_answers_as_redis() {
    let (answers, _, _) = run(
        b"AUTH pw\r\nAUTH default any\r\nAUTH bob any\r\n",
        None,
        Limits::default(),
    )
    .await;
    assert_eq!(
        replies(&answers),
        vec![
            err(NO_PASSWORD),
            Value::Simple(b"OK".to_vec()),
            err(WRONGPASS)
        ]
    );
}

#[tokio::test]
async fn quit_answers_and_closes() {
    let (answers, report, _) = run(b"PING\r\nQUIT\r\nPING\r\n", None, Limits::default()).await;
    assert_eq!(report.close, Close::Quit);
    assert_eq!(report.commands, 2);
    assert_eq!(
        replies(&answers),
        vec![
            Value::Array(vec![bulk("PING")]),
            Value::Simple(b"OK".to_vec())
        ]
    );
}

#[tokio::test]
async fn a_protocol_error_is_answered_then_the_connection_closed() {
    let (answers, report, _) = run(b"PING\r\n*1\r\n+X\r\nPING\r\n", None, Limits::default()).await;
    assert_eq!(
        report.close,
        Close::Protocol(ProtocolError::ExpectedDollar(b'+'))
    );
    assert_eq!(report.commands, 1);
    assert_eq!(
        replies(&answers),
        vec![
            Value::Array(vec![bulk("PING")]),
            err("ERR Protocol error: expected '$', got '+'"),
        ]
    );
}

#[tokio::test]
async fn a_partial_command_over_the_query_limit_is_refused() {
    let limits = Limits {
        max_query: 64,
        read_chunk: 16,
        ..Limits::default()
    };
    let mut requests = b"PING\r\n".to_vec();
    requests.extend_from_slice(b"*1\r\n$1000\r\n");
    requests.extend(std::iter::repeat_n(b'a', 1000));
    let (answers, report, _) = run(&requests, None, limits).await;
    assert_eq!(
        report.close,
        Close::Protocol(ProtocolError::QueryBufferLimit)
    );
    assert_eq!(
        replies(&answers),
        vec![
            Value::Array(vec![bulk("PING")]),
            err("ERR Protocol error: query buffer limit exceeded"),
        ]
    );
}

#[tokio::test]
async fn large_answers_are_flushed_while_the_batch_runs() {
    let limits = Limits {
        flush_bytes: 1024,
        ..Limits::default()
    };
    let (mut client, server) = duplex(4096);
    let task = tokio::spawn(async move {
        let mut session = Session::new(1, None);
        serve(server, &mut session, &echo, &limits).await.unwrap()
    });
    // Ten 100 kB answers through a 4 kB pipe: the server can only get
    // through them by writing each as it goes while the client reads.
    client.write_all(&b"BIG\r\n".repeat(10)).await.unwrap();
    client.shutdown().await.unwrap();
    let mut answers = Vec::new();
    client.read_to_end(&mut answers).await.unwrap();
    let report = task.await.unwrap();
    assert_eq!(report.commands, 10);
    let got = replies(&answers);
    assert_eq!(got.len(), 10);
    assert!(
        got.iter()
            .all(|v| matches!(v, Value::Bulk(b) if b.len() == 100_000))
    );
}

#[tokio::test]
async fn commands_split_across_reads_are_served() {
    let (mut client, server) = duplex(64);
    let task = tokio::spawn(async move {
        let mut session = Session::new(1, None);
        let limits = Limits {
            read_chunk: 3,
            ..Limits::default()
        };
        serve(server, &mut session, &echo, &limits).await.unwrap()
    });
    let request = multibulk(&[b"CL.THROTTLE", b"user:1", b"15", b"30", b"60"]);
    for chunk in request.chunks(5) {
        client.write_all(chunk).await.unwrap();
        tokio::task::yield_now().await;
    }
    let mut buf = vec![0u8; 256];
    let mut answer = Vec::new();
    while Value::decode(&answer, &Limits::default())
        .unwrap()
        .is_none()
    {
        let n = client.read(&mut buf).await.unwrap();
        answer.extend_from_slice(&buf[..n]);
    }
    drop(client);
    assert_eq!(task.await.unwrap().commands, 1);
    let (v, _) = Value::decode(&answer, &Limits::default()).unwrap().unwrap();
    assert_eq!(
        v,
        Value::Array(vec![
            bulk("CL.THROTTLE"),
            bulk("user:1"),
            bulk("15"),
            bulk("30"),
            bulk("60")
        ])
    );
}

#[tokio::test]
async fn socket_errors_are_returned() {
    let (client, server) = duplex(64);
    drop(client);
    let mut session = Session::new(1, None);
    let report = serve(server, &mut session, &echo, &Limits::default())
        .await
        .unwrap();
    assert_eq!(report.close, Close::Eof);

    // A write to a peer that has gone fails.
    let (mut client, server) = duplex(8);
    client.write_all(b"BIG\r\n").await.unwrap();
    drop(client);
    let mut session = Session::new(1, None);
    assert!(
        serve(server, &mut session, &echo, &Limits::default())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_transaction_queues_for_any_handler_and_answers_in_one_array() {
    let requests = b"MULTI\r\nECHO a\r\nPING\r\nEXEC\r\nMULTI\r\nQUIT\r\n";
    let (answers, report, session) = run(requests, None, Limits::default()).await;
    assert_eq!(report.close, Close::Quit);
    assert!(session.in_transaction());
    let queued = Value::Simple(b"QUEUED".to_vec());
    let ok = Value::Simple(b"OK".to_vec());
    assert_eq!(
        replies(&answers),
        vec![
            ok.clone(),
            queued.clone(),
            queued,
            Value::Array(vec![
                Value::Array(vec![bulk("ECHO"), bulk("a")]),
                Value::Array(vec![bulk("PING")]),
            ]),
            ok.clone(),
            ok,
        ]
    );
}

#[tokio::test]
async fn a_transaction_needs_authentication_first() {
    let requests = b"MULTI\r\nEXEC\r\n";
    let (answers, _, session) = run(
        requests,
        Some(Credentials::password("pw")),
        Limits::default(),
    )
    .await;
    assert!(!session.in_transaction());
    assert_eq!(replies(&answers), vec![err(NOAUTH), err(NOAUTH)]);
}
