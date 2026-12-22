use super::*;

use std::sync::Arc;

use bytes::BytesMut;
use proptest::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use crate::clock::ManualClock;
use crate::service::resp::{Close, Decoder, Limits, Protocol, Value, serve};

/// 1 January 2027, in Unix nanoseconds.
const T0: u64 = 1_798_761_600 * NS_PER_S;

struct Fixture {
    clock: Arc<ManualClock>,
    cmds: RedisCommands,
    session: Session,
}

impl Fixture {
    fn new() -> Fixture {
        Fixture::with(KeyspaceOptions {
            max_memory: 1 << 20,
            shards: 4,
        })
    }

    fn with(options: KeyspaceOptions) -> Fixture {
        let clock = Arc::new(ManualClock::new(T0));
        Fixture {
            cmds: RedisCommands::with_clock(&options, clock.clone()),
            clock,
            session: Session::new(5, None),
        }
    }

    /// Answers one command, given as its arguments, in the session's
    /// protocol.
    fn run(&mut self, args: &[&str]) -> Value {
        let bytes = multibulk(args);
        let mut decoder = Decoder::new(Limits::default());
        let (cmd, n) = decoder.next(&bytes).unwrap().unwrap();
        assert_eq!(n, bytes.len());
        let mut out = BytesMut::new();
        let mut enc = Encoder::new(&mut out, self.session.protocol());
        self.cmds.call(&mut self.session, &cmd, &mut enc);
        let (v, used) = Value::decode(&out, &Limits::default()).unwrap().unwrap();
        assert_eq!(used, out.len(), "one value per command");
        v
    }

    fn check(&self, args: &[&str]) -> Result<(), String> {
        let bytes = multibulk(args);
        let mut decoder = Decoder::new(Limits::default());
        let (cmd, _) = decoder.next(&bytes).unwrap().unwrap();
        self.cmds.check(&cmd)
    }

    fn advance_ms(&self, ms: u64) {
        self.clock.advance(ms * NS_PER_MS);
    }
}

fn multibulk(args: &[&str]) -> Vec<u8> {
    let mut b = format!("*{}\r\n", args.len()).into_bytes();
    for a in args {
        b.extend_from_slice(format!("${}\r\n{a}\r\n", a.len()).as_bytes());
    }
    b
}

fn int(n: i64) -> Value {
    Value::Integer(n)
}

fn bulk(s: &str) -> Value {
    Value::Bulk(s.as_bytes().to_vec())
}

fn ok() -> Value {
    Value::Simple(b"OK".to_vec())
}

fn err(s: &str) -> Value {
    Value::Error(s.as_bytes().to_vec())
}

fn cell(v: [i64; 5]) -> Value {
    Value::Array(v.iter().map(|&n| int(n)).collect())
}

fn text(v: &Value) -> String {
    match v {
        Value::Bulk(b) | Value::Error(b) | Value::Simple(b) => {
            String::from_utf8(b.clone()).unwrap()
        }
        Value::Verbatim(_, b) => String::from_utf8(b.clone()).unwrap(),
        other => panic!("not text: {other:?}"),
    }
}

#[test]
fn throttle_answers_as_redis_cell() {
    let mut f = Fixture::new();
    // The redis-cell README's example: 30 per minute, bursts of 16.
    let throttle = ["CL.THROTTLE", "user123", "15", "30", "60"];
    assert_eq!(f.run(&throttle), cell([0, 16, 15, -1, 2]));
    for remaining in (0..15).rev() {
        let reset = 2 * (16 - remaining);
        assert_eq!(f.run(&throttle), cell([0, 16, remaining, -1, reset]));
    }
    // Spent: the next is 2 s away, the bucket whole in 32 s.
    assert_eq!(f.run(&throttle), cell([1, 16, 0, 2, 32]));
    assert_eq!(
        f.run(&[&throttle[..], &["1"]].concat()),
        cell([1, 16, 0, 2, 32])
    );
    // Half a second on, both times have a millisecond part and round up.
    f.advance_ms(500);
    assert_eq!(f.run(&throttle), cell([1, 16, 0, 2, 32]));
    f.advance_ms(1500);
    assert_eq!(f.run(&throttle), cell([0, 16, 0, -1, 32]));
    // Quiet for a minute: whole again, and the key has expired.
    f.advance_ms(60_000);
    assert_eq!(f.run(&["EXISTS", "user123"]), int(0));
    assert_eq!(f.run(&throttle), cell([0, 16, 15, -1, 2]));
}

#[test]
fn throttle_quantity_peeks_and_charges() {
    let mut f = Fixture::new();
    // Quantity 0 looks without taking or creating the key.
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "4", "10", "10", "0"]),
        cell([0, 5, 5, -1, 0])
    );
    assert_eq!(f.run(&["EXISTS", "k"]), int(0));
    assert_eq!(
        f.run(&["cl.throttle", "k", "4", "10", "10", "3"]),
        cell([0, 5, 2, -1, 3])
    );
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "4", "10", "10", "0"]),
        cell([0, 5, 2, -1, 3])
    );
    // Three more do not fit; two do.
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "4", "10", "10", "3"]),
        cell([1, 5, 2, 1, 3])
    );
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "4", "10", "10", "2"]),
        cell([0, 5, 0, -1, 5])
    );
    // More than the limit never fits: no retry time, as redis-cell says.
    assert_eq!(
        f.run(&["CL.THROTTLE", "fresh", "4", "10", "10", "6"]),
        cell([1, 5, 5, -1, 0])
    );
}

#[test]
fn throttle_keeps_its_arrival_time_under_the_key() {
    let mut f = Fixture::new();
    f.run(&["CL.THROTTLE", "k", "9", "10", "1"]);
    // 100 ms per token: the arrival time is 100 ms ahead, in Unix ns,
    // and the key expires then.
    assert_eq!(
        f.run(&["GET", "k"]),
        bulk(&(T0 + 100 * NS_PER_MS).to_string())
    );
    assert_eq!(f.run(&["PTTL", "k"]), int(100));
    assert_eq!(f.run(&["TTL", "k"]), int(0));
    f.run(&["SET", "s", "not a time"]);
    assert_eq!(
        f.run(&["CL.THROTTLE", "s", "9", "10", "1"]),
        err(msg::NOT_TAT)
    );
    f.run(&["SET", "n", "-5"]);
    assert_eq!(
        f.run(&["CL.THROTTLE", "n", "9", "10", "1"]),
        err(msg::NOT_TAT)
    );
    f.run(&["SET", "max", &i64::MAX.to_string()]);
    assert_eq!(
        f.run(&["CL.THROTTLE", "max", "9", "10", "1"]),
        err(msg::CELL_RANGE)
    );
}

#[test]
fn throttle_refuses_bad_arguments() {
    let mut f = Fixture::new();
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "1", "2"]),
        err("ERR wrong number of arguments for 'cl.throttle' command")
    );
    assert!(
        text(&f.run(&["CL.THROTTLE", "k", "1", "2", "3", "4", "5"]))
            .starts_with("ERR Usage: cl.throttle")
    );
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "x", "2", "3"]),
        err("ERR Couldn't parse as integer: x")
    );
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "1", "2", "3", "1.5"]),
        err("ERR Couldn't parse as integer: 1.5")
    );
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "1", "0", "3"]),
        err(msg::ZERO_RATE)
    );
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "1", "2", "0"]),
        err(msg::ZERO_RATE)
    );
    // Faster than a nanosecond a token.
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "1", "2000000000", "1"]),
        err(msg::ZERO_RATE)
    );
    for bad in [
        ["-1", "2", "3", "1"],
        ["1", "-2", "3", "1"],
        ["1", "2", "-3", "1"],
        ["1", "2", "3", "-1"],
    ] {
        let args: Vec<&str> = ["CL.THROTTLE", "k"].into_iter().chain(bad).collect();
        assert_eq!(f.run(&args), err(msg::CELL_RANGE), "{bad:?}");
    }
    // A tolerance or charge past 64 bits of nanoseconds.
    let huge = i64::MAX.to_string();
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", &huge, "1", "1"]),
        err(msg::CELL_RANGE)
    );
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "1", "1", "1", &huge]),
        err(msg::CELL_RANGE)
    );
    assert_eq!(f.run(&["DBSIZE"]), int(0));
}

#[test]
fn throttle_counts_sub_microsecond_rates_in_nanoseconds() {
    let mut f = Fixture::new();
    // Ten million a second: 100 ns a token, under redis-cell's
    // microsecond count.
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "99", "10000000", "1"]),
        cell([0, 100, 99, -1, 0])
    );
    assert_eq!(
        f.run(&["CL.THROTTLE", "k", "99", "10000000", "1", "50"]),
        cell([0, 100, 49, -1, 0])
    );
    // Neither time has a millisecond part, so neither rounds up.
    assert_eq!(f.run(&["PTTL", "k"]), int(1));
}

#[test]
fn cell_seconds_round_up_only_a_millisecond_part() {
    assert_eq!(cell_seconds(0), 0);
    assert_eq!(cell_seconds(999_999), 0);
    assert_eq!(cell_seconds(1_000_000), 1);
    assert_eq!(cell_seconds(1_000_500_000), 1);
    assert_eq!(cell_seconds(1_001_000_000), 2);
    assert_eq!(cell_seconds(-1_500_000_000), -1);
    assert_eq!(cell_seconds(i128::MAX), i64::MAX);
}

#[test]
fn incr_and_expire_make_a_fixed_window() {
    let mut f = Fixture::new();
    assert_eq!(f.run(&["INCR", "w"]), int(1));
    assert_eq!(f.run(&["TTL", "w"]), int(-1));
    assert_eq!(f.run(&["EXPIRE", "w", "60"]), int(1));
    assert_eq!(f.run(&["INCR", "w"]), int(2));
    // INCR keeps the expiry.
    assert_eq!(f.run(&["TTL", "w"]), int(60));
    assert_eq!(f.run(&["PTTL", "w"]), int(60_000));
    f.advance_ms(59_999);
    assert_eq!(f.run(&["INCRBY", "w", "5"]), int(7));
    assert_eq!(f.run(&["PTTL", "w"]), int(1));
    f.advance_ms(1);
    // The window has passed to the nanosecond.
    assert_eq!(f.run(&["GET", "w"]), Value::Null);
    assert_eq!(f.run(&["TTL", "w"]), int(-2));
    assert_eq!(f.run(&["INCR", "w"]), int(1));
    assert_eq!(f.run(&["EXPIRE", "w", "10", "NX"]), int(1));
    assert_eq!(f.run(&["EXPIRE", "w", "20", "NX"]), int(0));
    assert_eq!(f.run(&["TTL", "w"]), int(10));
    // SET ... EX NX then INCRBY, as rate-limiter-flexible counts.
    assert_eq!(f.run(&["SET", "r", "0", "EX", "5", "NX"]), ok());
    assert_eq!(f.run(&["SET", "r", "0", "EX", "5", "NX"]), Value::Null);
    assert_eq!(f.run(&["INCRBY", "r", "3"]), int(3));
    assert_eq!(f.run(&["DECRBY", "r", "1"]), int(2));
    assert_eq!(f.run(&["DECR", "r"]), int(1));
    assert_eq!(f.run(&["PTTL", "r"]), int(5000));
}

#[test]
fn incr_follows_redis_on_bad_values() {
    let mut f = Fixture::new();
    f.run(&["SET", "s", "abc"]);
    assert_eq!(f.run(&["INCR", "s"]), err(msg::NOT_INT));
    f.run(&["SET", "z", "007"]);
    assert_eq!(f.run(&["INCR", "z"]), err(msg::NOT_INT));
    assert_eq!(f.run(&["INCRBY", "n", "1.5"]), err(msg::NOT_INT));
    assert_eq!(f.run(&["INCRBY", "n", " 1"]), err(msg::NOT_INT));
    f.run(&["SET", "m", &i64::MAX.to_string()]);
    assert_eq!(f.run(&["INCR", "m"]), err(msg::OVERFLOW));
    assert_eq!(
        f.run(&["DECRBY", "n", &i64::MIN.to_string()]),
        err("ERR decrement would overflow")
    );
    assert_eq!(
        f.run(&["DECRBY", "n", &i64::MAX.to_string()]),
        int(-i64::MAX)
    );
    assert_eq!(f.run(&["DECR", "n"]), int(i64::MIN));
    assert_eq!(f.run(&["DECR", "n"]), err(msg::OVERFLOW));
    assert_eq!(f.run(&["GET", "n"]), bulk(&i64::MIN.to_string()));
    assert_eq!(
        f.run(&["INCR", "a", "b"]),
        err("ERR wrong number of arguments for 'incr' command")
    );
}

#[test]
fn set_follows_redis_options() {
    let mut f = Fixture::new();
    assert_eq!(f.run(&["SET", "k", "v1"]), ok());
    assert_eq!(f.run(&["SET", "k", "v2", "NX"]), Value::Null);
    assert_eq!(f.run(&["SET", "k", "v2", "XX", "GET"]), bulk("v1"));
    assert_eq!(f.run(&["SET", "nope", "v", "XX"]), Value::Null);
    assert_eq!(f.run(&["SET", "nope", "v", "XX", "GET"]), Value::Null);
    assert_eq!(f.run(&["EXISTS", "nope"]), int(0));
    assert_eq!(f.run(&["SET", "k", "v3", "PX", "1500"]), ok());
    assert_eq!(f.run(&["PTTL", "k"]), int(1500));
    assert_eq!(f.run(&["TTL", "k"]), int(2));
    assert_eq!(f.run(&["SET", "k", "v4", "KEEPTTL"]), ok());
    assert_eq!(f.run(&["PTTL", "k"]), int(1500));
    assert_eq!(f.run(&["SET", "k", "v5"]), ok());
    assert_eq!(f.run(&["TTL", "k"]), int(-1));
    let at = (T0 / NS_PER_S + 30).to_string();
    assert_eq!(f.run(&["SET", "k", "v", "EXAT", &at]), ok());
    assert_eq!(f.run(&["TTL", "k"]), int(30));
    let at_ms = (T0 / NS_PER_MS + 250).to_string();
    assert_eq!(f.run(&["set", "k", "v", "pxat", &at_ms]), ok());
    assert_eq!(f.run(&["PTTL", "k"]), int(250));
    // A deadline already past stores nothing.
    assert_eq!(f.run(&["SET", "k", "v", "EXAT", "1"]), ok());
    assert_eq!(f.run(&["EXISTS", "k"]), int(0));
    assert_eq!(f.run(&["SET", "k", "v", "EX", "10", "GET"]), Value::Null);
    assert_eq!(f.run(&["SET", "k", "w", "GET"]), bulk("v"));
    assert_eq!(f.run(&["SET", "i", "42"]), ok());
    assert_eq!(f.run(&["SET", "i", "43", "GET"]), bulk("42"));

    for bad in [
        &["SET", "k", "v", "NX", "XX"][..],
        &["SET", "k", "v", "EX", "1", "PX", "1"],
        &["SET", "k", "v", "EX", "1", "KEEPTTL"],
        &["SET", "k", "v", "EX"],
        &["SET", "k", "v", "BOGUS"],
    ] {
        assert_eq!(f.run(bad), err(msg::SYNTAX), "{bad:?}");
    }
    assert_eq!(f.run(&["SET", "k", "v", "EX", "x"]), err(msg::NOT_INT));
    for bad in ["0", "-1", &i64::MAX.to_string()] {
        assert_eq!(
            f.run(&["SET", "k", "v", "EX", bad]),
            err("ERR invalid expire time in 'set' command")
        );
    }
    assert_eq!(f.run(&["GET", "k"]), bulk("w"));
}

#[test]
fn setex_psetex_and_mget_follow_redis() {
    let mut f = Fixture::new();
    // SETEX then INCRBY, as koa2-ratelimit opens a window.
    assert_eq!(f.run(&["SETEX", "w", "60", "1"]), ok());
    assert_eq!(f.run(&["TTL", "w"]), int(60));
    assert_eq!(f.run(&["INCRBY", "w", "2"]), int(3));
    assert_eq!(f.run(&["PTTL", "w"]), int(60_000));
    // SETEX replaces a value and its expiry, whatever they were.
    assert_eq!(f.run(&["SET", "p", "old"]), ok());
    assert_eq!(f.run(&["psetex", "p", "1500", "new"]), ok());
    assert_eq!(f.run(&["GET", "p"]), bulk("new"));
    assert_eq!(f.run(&["PTTL", "p"]), int(1500));
    f.advance_ms(1500);
    assert_eq!(f.run(&["EXISTS", "p"]), int(0));

    assert_eq!(f.run(&["SETEX", "w", "x", "1"]), err(msg::NOT_INT));
    for (cmd, name) in [("SETEX", "setex"), ("PSETEX", "psetex")] {
        for bad in ["0", "-5", &i64::MAX.to_string()] {
            assert_eq!(
                f.run(&[cmd, "w", bad, "1"]),
                err(&format!("ERR invalid expire time in '{name}' command")),
                "{cmd} {bad}"
            );
        }
        assert_eq!(
            f.run(&[cmd, "w", "1"]),
            err(&format!(
                "ERR wrong number of arguments for '{name}' command"
            ))
        );
    }
    // A refused SETEX leaves the window alone.
    assert_eq!(f.run(&["GET", "w"]), bulk("3"));

    // MGET, as go-chi/httprate-redis reads a sliding window: integers
    // come back as bulk strings, a missing or expired key as null.
    assert_eq!(f.run(&["SET", "s", "text"]), ok());
    assert_eq!(
        f.run(&["MGET", "w", "nope", "s", "p"]),
        Value::Array(vec![bulk("3"), Value::Null, bulk("text"), Value::Null])
    );
    assert_eq!(f.run(&["MGET", "w"]), Value::Array(vec![bulk("3")]));
    assert_eq!(
        f.run(&["MGET"]),
        err("ERR wrong number of arguments for 'mget' command")
    );
}

#[test]
fn expire_follows_redis_options() {
    let mut f = Fixture::new();
    assert_eq!(f.run(&["EXPIRE", "missing", "10"]), int(0));
    f.run(&["SET", "k", "v"]);
    assert_eq!(f.run(&["EXPIRE", "k", "10", "XX"]), int(0));
    assert_eq!(f.run(&["EXPIRE", "k", "10", "GT"]), int(0));
    assert_eq!(f.run(&["EXPIRE", "k", "10", "LT"]), int(1));
    assert_eq!(f.run(&["EXPIRE", "k", "20", "XX", "LT"]), int(0));
    assert_eq!(f.run(&["EXPIRE", "k", "20", "GT"]), int(1));
    assert_eq!(f.run(&["PEXPIRE", "k", "1500", "lt"]), int(1));
    assert_eq!(f.run(&["PTTL", "k"]), int(1500));
    assert_eq!(f.run(&["PERSIST", "k"]), int(1));
    assert_eq!(f.run(&["PERSIST", "k"]), int(0));
    assert_eq!(f.run(&["PERSIST", "missing"]), int(0));
    assert_eq!(f.run(&["TTL", "k"]), int(-1));
    // A deadline now or past deletes the key.
    assert_eq!(f.run(&["EXPIRE", "k", "0"]), int(1));
    assert_eq!(f.run(&["EXISTS", "k"]), int(0));
    f.run(&["SET", "k", "v"]);
    assert_eq!(f.run(&["PEXPIRE", "k", "-5"]), int(1));
    assert_eq!(f.run(&["EXISTS", "k"]), int(0));

    assert_eq!(f.run(&["EXPIRE", "k", "x"]), err(msg::NOT_INT));
    assert_eq!(
        f.run(&["EXPIRE", "k", "1", "YY"]),
        err("ERR Unsupported option YY")
    );
    assert_eq!(
        f.run(&["EXPIRE", "k", "1", "NX", "XX"]),
        err("ERR NX and XX, GT or LT options at the same time are not compatible")
    );
    assert_eq!(
        f.run(&["EXPIRE", "k", "1", "GT", "LT"]),
        err("ERR GT and LT options at the same time are not compatible")
    );
    assert_eq!(
        f.run(&["EXPIRE", "k", &i64::MAX.to_string()]),
        err("ERR invalid expire time in 'expire' command")
    );
    assert_eq!(
        f.run(&["PEXPIRE", "k", &i64::MAX.to_string()]),
        err("ERR invalid expire time in 'pexpire' command")
    );
}

#[test]
fn del_exists_dbsize_and_flush() {
    let mut f = Fixture::new();
    for k in ["a", "b", "c"] {
        f.run(&["SET", k, "1"]);
    }
    f.run(&["PEXPIRE", "c", "1"]);
    assert_eq!(f.run(&["EXISTS", "a", "a", "b", "c", "d"]), int(4));
    assert_eq!(f.run(&["DBSIZE"]), int(3));
    f.advance_ms(1);
    assert_eq!(f.run(&["DBSIZE"]), int(2));
    assert_eq!(f.run(&["DEL", "a", "c", "d"]), int(1));
    assert_eq!(f.run(&["DBSIZE"]), int(1));
    assert_eq!(f.run(&["FLUSHDB"]), ok());
    assert_eq!(f.run(&["DBSIZE"]), int(0));
    f.run(&["SET", "a", "1"]);
    assert_eq!(f.run(&["FLUSHALL", "async"]), ok());
    assert_eq!(f.run(&["FLUSHDB", "SYNC"]), ok());
    assert_eq!(f.run(&["FLUSHDB", "NOW"]), err(msg::SYNTAX));
    assert_eq!(f.run(&["FLUSHDB", "SYNC", "x"]), err(msg::SYNTAX));
    assert_eq!(
        f.cmds.keyspace().stats(f.clock.now_ns()),
        KeyspaceStats::default()
    );
}

#[test]
fn connection_commands() {
    let mut f = Fixture::new();
    assert_eq!(f.run(&["PING"]), Value::Simple(b"PONG".to_vec()));
    assert_eq!(f.run(&["ping", "hi"]), bulk("hi"));
    assert_eq!(
        f.run(&["PING", "a", "b"]),
        err("ERR wrong number of arguments for 'ping' command")
    );
    assert_eq!(f.run(&["ECHO", "x y"]), bulk("x y"));
    assert_eq!(f.run(&["SELECT", "0"]), ok());
    assert_eq!(f.run(&["SELECT", "1"]), err("ERR DB index is out of range"));
    assert_eq!(f.run(&["SELECT", "a"]), err(msg::NOT_INT));
    assert_eq!(f.run(&["UNWATCH"]), ok());
    f.advance_ms(1234);
    let sec = (T0 / NS_PER_S + 1).to_string();
    assert_eq!(
        f.run(&["TIME"]),
        Value::Array(vec![bulk(&sec), bulk("234000")])
    );

    assert_eq!(f.run(&["CLIENT", "ID"]), int(5));
    assert_eq!(f.run(&["CLIENT", "GETNAME"]), Value::Null);
    assert_eq!(f.run(&["client", "setname", "app"]), ok());
    assert_eq!(f.run(&["CLIENT", "GETNAME"]), bulk("app"));
    assert_eq!(
        f.run(&["CLIENT", "SETNAME", "a b"]),
        err("ERR Client names cannot contain spaces, newlines or special characters.")
    );
    assert_eq!(f.run(&["CLIENT", "SETINFO", "LIB-NAME", "redis-py"]), ok());
    assert_eq!(f.run(&["CLIENT", "SETINFO", "lib-ver", "5.0.1"]), ok());
    assert_eq!(
        f.run(&["CLIENT", "SETINFO", "color", "red"]),
        err("ERR Unrecognized option 'color'")
    );
    assert_eq!(
        f.run(&["CLIENT", "KILL"]),
        err("ERR unknown subcommand 'KILL'. Try CLIENT HELP.")
    );
    for (args, name) in [
        (&["CLIENT", "ID", "x"][..], "id"),
        (&["CLIENT", "GETNAME", "x"], "getname"),
        (&["CLIENT", "SETNAME"], "setname"),
        (&["CLIENT", "SETINFO", "LIB-NAME"], "setinfo"),
    ] {
        assert_eq!(
            f.run(args),
            err(&format!(
                "ERR wrong number of arguments for 'client|{name}' command"
            ))
        );
    }
}

#[test]
fn info_reports_sections() {
    let mut f = Fixture::new();
    f.run(&["SET", "a", "1", "EX", "10"]);
    f.run(&["SET", "b", "1"]);
    f.advance_ms(3000);
    let all = text(&f.run(&["INFO"]));
    for line in [
        "# Server\r\n",
        "redis_version:7.2.0\r\n",
        "redis_mode:standalone\r\n",
        "uptime_in_seconds:3\r\n",
        "# Memory\r\n",
        "maxmemory:1048576\r\n",
        "maxmemory_policy:noeviction\r\n",
        "loading:0\r\n",
        "db0:keys=2,expires=1,avg_ttl=0\r\n",
    ] {
        assert!(all.contains(line), "{line:?} in {all}");
    }
    let used = 2 * (1 + ENTRY_OVERHEAD);
    assert!(all.contains(&format!("used_memory:{used}\r\n")), "{all}");
    assert_eq!(text(&f.run(&["INFO", "everything"])), all);
    let ks = text(&f.run(&["INFO", "Keyspace"]));
    assert_eq!(ks, "# Keyspace\r\ndb0:keys=2,expires=1,avg_ttl=0\r\n");
    let two = text(&f.run(&["INFO", "persistence", "clients"]));
    assert_eq!(
        two,
        "# Clients\r\nmaxclients:0\r\n\r\n# Persistence\r\nloading:0\r\n"
    );
    assert_eq!(text(&f.run(&["INFO", "nosuch"])), "");
    f.run(&["FLUSHDB"]);
    assert_eq!(text(&f.run(&["INFO", "keyspace"])), "# Keyspace\r\n");
    // RESP3 marks it as text.
    f.session = Session::new(5, None);
    let mut out = BytesMut::new();
    let mut s = Session::new(1, None);
    let bytes = multibulk(&["HELLO", "3"]);
    let mut d = Decoder::new(Limits::default());
    let (cmd, _) = d.next(&bytes).unwrap().unwrap();
    s.hello(&cmd, &mut out);
    assert_eq!(s.protocol(), Protocol::Resp3);
    f.session = s;
    assert!(matches!(f.run(&["INFO", "keyspace"]), Value::Verbatim(f, _) if &f == b"txt"));
}

#[test]
fn unknown_and_refused_commands_keep_the_connection() {
    let mut f = Fixture::new();
    assert_eq!(
        f.run(&["NOSUCH", "a", "b c"]),
        err("ERR unknown command 'NOSUCH', with args beginning with: 'a' 'b c' ")
    );
    assert_eq!(
        f.run(&["nosuch"]),
        err("ERR unknown command 'nosuch', with args beginning with: ")
    );
    let long = "x".repeat(1000);
    let m = text(&f.run(&["NOSUCH", &long, &long, &long]));
    assert!(m.len() < 600, "{}", m.len());
    assert_eq!(f.run(&["EVALSHA", "abc", "0"]), err(msg::SCRIPTS));
    assert_eq!(f.run(&["eval", "return 1", "0"]), err(msg::SCRIPTS));
    assert_eq!(f.run(&["SCRIPT", "LOAD", "return 1"]), err(msg::SCRIPTS));
    assert_eq!(f.run(&["WATCH", "k"]), err(msg::WATCH));
    assert_eq!(f.run(&["ZADD", "z", "1", "m"]), err(msg::ZSET));
    assert_eq!(f.run(&["SUBSCRIBE", "c"]), err(msg::PUBSUB));
    assert_eq!(
        f.run(&["EVAL"]),
        err("ERR wrong number of arguments for 'eval' command")
    );
    assert_eq!(f.check(&["incr", "k"]), Ok(()));
    assert_eq!(
        f.check(&["incr"]),
        Err("ERR wrong number of arguments for 'incr' command".into())
    );
    assert!(
        f.check(&["nosuch"])
            .unwrap_err()
            .starts_with("ERR unknown command 'nosuch'")
    );
    assert_eq!(f.run(&["PING"]), Value::Simple(b"PONG".to_vec()));
}

#[test]
fn a_full_shard_refuses_growth_and_drops_expired_keys() {
    let budget = 10 * (2 + ENTRY_OVERHEAD);
    let mut f = Fixture::with(KeyspaceOptions {
        max_memory: budget,
        shards: 1,
    });
    for i in 0..10 {
        assert_eq!(f.run(&["SET", &format!("k{i}"), "1", "PX", "100"]), ok());
    }
    assert_eq!(f.run(&["SET", "kx", "1"]), err(msg::OOM));
    assert_eq!(f.run(&["INCR", "kx"]), err(msg::OOM));
    assert_eq!(f.run(&["CL.THROTTLE", "kx", "1", "1", "1"]), err(msg::OOM));
    // Growing a value past the budget is refused and leaves it as it was.
    assert_eq!(f.run(&["SET", "k0", "a longer value"]), err(msg::OOM));
    assert_eq!(f.run(&["GET", "k0"]), bulk("1"));
    // What does not grow still runs.
    assert_eq!(f.run(&["INCR", "k0"]), int(2));
    assert_eq!(f.run(&["EXPIRE", "k0", "1"]), int(1));
    assert_eq!(f.run(&["DEL", "k9"]), int(1));
    assert_eq!(f.run(&["SET", "k9", "1"]), ok());
    assert_eq!(f.run(&["SET", "kx", "1"]), err(msg::OOM));
    // Once the first keys expire, the write sweeps them and fits.
    f.advance_ms(100);
    assert_eq!(f.run(&["SET", "kx", "1"]), ok());
    let st = f.cmds.keyspace().stats(f.clock.now_ns());
    assert_eq!((st.keys, st.expires), (3, 1));
    assert_eq!(st.used_memory, 3 * (2 + ENTRY_OVERHEAD));
    f.advance_ms(1000);
    assert_eq!(f.cmds.sweep(), 1);
    assert_eq!(f.cmds.sweep(), 0);
    assert_eq!(
        f.cmds.keyspace().stats(f.clock.now_ns()).used_memory,
        2 * (2 + ENTRY_OVERHEAD)
    );
}

#[test]
fn an_expired_key_is_charged_until_touched() {
    let mut f = Fixture::new();
    f.run(&["SET", "k", "v", "PX", "1"]);
    f.advance_ms(1);
    let ks = f.cmds.keyspace();
    assert_eq!(
        ks.stats(f.clock.now_ns()).used_memory,
        1 + 1 + ENTRY_OVERHEAD
    );
    assert_eq!(f.run(&["INCR", "k"]), int(1));
    let st = f.cmds.keyspace().stats(f.clock.now_ns());
    assert_eq!(
        (st.keys, st.expires, st.used_memory),
        (1, 0, 1 + ENTRY_OVERHEAD)
    );
}

#[test]
fn keyspace_rounds_shards_and_debugs() {
    let ks = Keyspace::new(&KeyspaceOptions {
        max_memory: 1000,
        shards: 5,
    });
    assert_eq!(ks.shards.len(), 8);
    assert_eq!(ks.budget, 125);
    assert_eq!(ks.max_memory(), 1000);
    let d = KeyspaceOptions::default();
    assert!(d.shards.is_power_of_two() || d.shards >= 16);
    assert_eq!(d.max_memory, 256 << 20);
    let cmds = RedisCommands::new(&d);
    assert!(format!("{cmds:?}").starts_with("RedisCommands"));
}

#[test]
fn unix_clock_reads_the_system_time_and_never_goes_back() {
    let c = UnixClock::default();
    let sys = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    let a = c.now_ns();
    assert!(a.abs_diff(sys) < 5 * NS_PER_S, "{a} vs {sys}");
    let b = c.now_ns();
    assert!(b >= a);
}

#[test]
fn formats_every_integer() {
    let mut b = [0u8; 20];
    for n in [0, 7, -7, 10, i64::MAX, i64::MIN] {
        assert_eq!(format_int(n, &mut b), n.to_string().as_bytes());
    }
}

#[test]
fn concurrent_commands_are_atomic() {
    let f = Fixture::new();
    let cmds = &f.cmds;
    let now = f.clock.now_ns();
    let allowed = std::sync::atomic::AtomicI64::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..1000 {
                    let t = cmds.throttle(b"shared", 99, 1, 60, 1, now).unwrap();
                    if !t.limited {
                        allowed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    let mut out = BytesMut::new();
                    let bytes = multibulk(&["INCR", "count"]);
                    let mut d = Decoder::new(Limits::default());
                    let (cmd, _) = d.next(&bytes).unwrap().unwrap();
                    let mut session = Session::new(1, None);
                    cmds.call(
                        &mut session,
                        &cmd,
                        &mut Encoder::new(&mut out, Protocol::Resp2),
                    );
                }
            });
        }
    });
    // At one instant exactly the burst gets through.
    assert_eq!(allowed.into_inner(), 100);
    assert_eq!(
        cmds.keyspace()
            .read(b"count", now, |e| e.and_then(|e| e.val.int())),
        Some(8000)
    );
}

proptest! {
    /// Over any schedule, CL.THROTTLE lets through at most the burst plus
    /// one token per emission interval elapsed, and every answer is
    /// consistent with itself.
    #[test]
    fn throttle_never_passes_the_rate(
        burst in 0i64..20,
        count in 1i64..50,
        period in 1i64..10,
        steps in prop::collection::vec((0u64..2_000, 0i64..4), 1..200),
    ) {
        let f = Fixture::new();
        let emission = (period as f64 * 1e9 / count as f64) as u64;
        let start = f.clock.now_ns();
        let mut taken = 0u64;
        for (wait_ms, q) in steps {
            f.advance_ms(wait_ms);
            let now = f.clock.now_ns();
            let t = f.cmds.throttle(b"k", burst, count, period, q, now).unwrap();
            prop_assert_eq!(t.limit, burst + 1);
            prop_assert!(t.remaining >= 0 && t.remaining <= burst + 1);
            prop_assert!(t.reset_after >= 0);
            if t.limited {
                prop_assert!(q > 0);
                prop_assert!(t.retry_after == -1 || t.retry_after >= 0);
                prop_assert_eq!(t.retry_after == -1, q > burst + 1);
            } else {
                prop_assert_eq!(t.retry_after, -1);
                taken += q as u64;
            }
            let earned = (now - start) / emission + (burst as u64 + 1);
            prop_assert!(taken <= earned, "took {} with {} earned", taken, earned);
        }
    }
}

/// Runs `requests` through [`serve`] with the commands and returns the
/// answers.
async fn serve_bytes(requests: &[u8], limits: Limits) -> (Vec<Value>, Close) {
    let cmds =
        RedisCommands::with_clock(&KeyspaceOptions::default(), Arc::new(ManualClock::new(T0)));
    let (mut client, server) = duplex(1 << 20);
    let mut session = Session::new(1, None);
    client.write_all(requests).await.unwrap();
    client.shutdown().await.unwrap();
    let report = serve(server, &mut session, &cmds, &limits).await.unwrap();
    let mut answers = Vec::new();
    client.read_to_end(&mut answers).await.unwrap();
    let mut out = Vec::new();
    let mut rest = &answers[..];
    while !rest.is_empty() {
        let (v, n) = Value::decode(rest, &Limits::default()).unwrap().unwrap();
        out.push(v);
        rest = &rest[n..];
    }
    (out, report.close)
}

fn queued() -> Value {
    Value::Simple(b"QUEUED".to_vec())
}

#[tokio::test]
async fn multi_runs_incr_and_expire_together() {
    let mut req = Vec::new();
    for c in [
        &["MULTI"][..],
        &["INCR", "w"],
        &["EXPIRE", "w", "60", "NX"],
        &["PTTL", "w"],
        &["EXEC"],
        &["GET", "w"],
    ] {
        req.extend(multibulk(c));
    }
    let (got, close) = serve_bytes(&req, Limits::default()).await;
    assert_eq!(close, Close::Eof);
    assert_eq!(
        got,
        vec![
            ok(),
            queued(),
            queued(),
            queued(),
            Value::Array(vec![int(1), int(1), int(60_000)]),
            bulk("1"),
        ]
    );
}

#[tokio::test]
async fn multi_aborts_on_a_refused_command_and_discards() {
    let mut req = Vec::new();
    for c in [
        &["EXEC"][..],
        &["DISCARD"],
        &["MULTI", "x"],
        &["MULTI"],
        &["INCR", "a"],
        &["NOSUCH"],
        &["INCR"],
        &["MULTI"],
        &["WATCH", "a"],
        &["AUTH", "pw"],
        &["HELLO", "3"],
        &["EXEC", "now"],
        &["EXEC"],
        &["GET", "a"],
        &["MULTI"],
        &["INCR", "a"],
        &["DISCARD"],
        &["EXISTS", "a"],
        &["MULTI"],
        &["EXEC"],
        &["MULTI"],
        &["DISCARD", "x"],
        &["DISCARD"],
        &["MULTI"],
        &["SET", "k", "v"],
        &["QUIT"],
        &["PING"],
    ] {
        req.extend(multibulk(c));
    }
    let (got, close) = serve_bytes(&req, Limits::default()).await;
    assert_eq!(close, Close::Quit);
    let unknown = "ERR unknown command 'NOSUCH', with args beginning with: ";
    assert_eq!(
        got,
        vec![
            err("ERR EXEC without MULTI"),
            err("ERR DISCARD without MULTI"),
            err("ERR wrong number of arguments for 'multi' command"),
            ok(),
            queued(),
            err(unknown),
            err("ERR wrong number of arguments for 'incr' command"),
            err("ERR MULTI calls can not be nested"),
            err("ERR WATCH inside MULTI is not allowed"),
            err("ERR Command not allowed inside a transaction"),
            err("ERR Command not allowed inside a transaction"),
            err("ERR wrong number of arguments for 'exec' command"),
            err("EXECABORT Transaction discarded because of previous errors."),
            Value::Null,
            ok(),
            queued(),
            ok(),
            int(0),
            ok(),
            Value::Array(vec![]),
            ok(),
            err("ERR wrong number of arguments for 'discard' command"),
            ok(),
            ok(),
            queued(),
            ok(),
        ]
    );
}

#[tokio::test]
async fn multi_holds_its_queue_to_the_query_limit() {
    let limits = Limits {
        max_query: 4096,
        ..Limits::default()
    };
    let value = "v".repeat(1000);
    let mut req = multibulk(&["MULTI"]);
    for i in 0..5 {
        req.extend(multibulk(&["SET", &format!("k{i}"), &value]));
    }
    req.extend(multibulk(&["EXEC"]));
    req.extend(multibulk(&["DBSIZE"]));
    let (got, _) = serve_bytes(&req, limits).await;
    assert_eq!(got[..4], [ok(), queued(), queued(), queued()]);
    for v in &got[4..6] {
        assert!(text(v).starts_with("ERR Transaction too large"), "{v:?}");
    }
    assert_eq!(
        got[6],
        err("EXECABORT Transaction discarded because of previous errors.")
    );
    assert_eq!(got[7], int(0));
    assert_eq!(got.len(), 8);
}
