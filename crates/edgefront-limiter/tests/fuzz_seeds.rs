//! Keeps the `limiter_config` and `resp` fuzz targets' seeds and
//! dictionaries in step with what they fuzz, so the fuzzer starts from
//! inputs that get past the first line and knows every word the reader
//! takes and every command the Redis front end answers.

use std::fs;
use std::path::{Path, PathBuf};

use edgefront_limiter::config::{directive_names, parse_pacerd};
use edgefront_limiter::service::resp::{Decoder, Limits, Value};
use edgefront_limiter::service::resp_cmds::command_names;

fn fuzz_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz")
}

/// The dictionary's entries, unescaped as libFuzzer reads them: one
/// `"..."` per line, `#` lines are comments, `\xNN` and `\\` escapes.
fn dictionary(name: &str) -> Vec<Vec<u8>> {
    let text = fs::read_to_string(fuzz_dir().join(name)).unwrap();
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let body = line
            .strip_prefix('"')
            .and_then(|l| l.strip_suffix('"'))
            .unwrap_or_else(|| panic!("dictionary line {}: {line:?} is not quoted", n + 1));
        let mut word = Vec::new();
        let mut bytes = body.bytes();
        while let Some(c) = bytes.next() {
            if c != b'\\' {
                word.push(c);
                continue;
            }
            match bytes.next() {
                Some(b'x') => {
                    let hex: Vec<u8> = bytes.by_ref().take(2).collect();
                    let hex = std::str::from_utf8(&hex).unwrap();
                    word.push(u8::from_str_radix(hex, 16).unwrap_or_else(|_| {
                        panic!("dictionary line {}: bad escape \\x{hex}", n + 1)
                    }));
                }
                Some(c @ (b'\\' | b'"')) => word.push(c),
                other => panic!("dictionary line {}: bad escape {other:?}", n + 1),
            }
        }
        assert!(!word.is_empty(), "dictionary line {}: empty entry", n + 1);
        out.push(word);
    }
    out
}

#[test]
fn dictionary_has_every_directive_and_keyword() {
    let dict = dictionary("limiter_config.dict");
    let has = |w: &[u8]| dict.iter().any(|d| d == w);
    for name in directive_names() {
        assert!(
            has(name.as_bytes()),
            "{name} is missing from the dictionary"
        );
    }
    for word in [
        "listener", "{", "}", "per", "off", "burst", "deny", "evict", "debug", "info", "warn",
        "error", "/s", "/m", "/h", "#", "\n",
    ] {
        assert!(
            has(word.as_bytes()),
            "{word:?} is missing from the dictionary"
        );
    }
    let mut sorted = dict.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), dict.len(), "the dictionary repeats an entry");
}

#[test]
fn every_seed_is_an_accepted_config() {
    let dir = fuzz_dir().join("corpus/limiter_config");
    let seeds = seeds(&dir);
    assert!(seeds.len() >= 3, "seeds in {}: {seeds:?}", dir.display());
    let mut listeners = 0;
    for seed in &seeds {
        let cfg = parse_pacerd(&fs::read(seed).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", seed.display()));
        listeners += cfg.listeners.len();
    }
    // Together the seeds reach past one listener per file.
    assert!(listeners > seeds.len(), "{listeners} listeners");
}

/// The `seed-*` files in `dir`, in name order.
fn seeds(dir: &Path) -> Vec<PathBuf> {
    let mut seeds: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("seed-"))
        })
        .collect();
    seeds.sort();
    seeds
}

#[test]
fn resp_dictionary_has_every_command_and_type() {
    let dict = dictionary("resp.dict");
    let has = |w: &[u8]| dict.iter().any(|d| d == w);
    // The commands RedisCommands answers, and those serve answers itself.
    let served = ["hello", "auth", "quit", "multi", "exec", "discard"];
    for name in command_names().chain(served) {
        assert!(has(name.as_bytes()), "{name} is missing from resp.dict");
    }
    // Every RESP2 and RESP3 type byte, the line end, and inline quoting.
    for tag in "*$+-:_#,(=%~>|!".bytes() {
        assert!(
            dict.iter().any(|d| d.first() == Some(&tag)),
            "no entry starts with {:?}",
            char::from(tag)
        );
    }
    for word in ["\r\n", "\"", "'", "\\x"] {
        assert!(has(word.as_bytes()), "{word:?} is missing from resp.dict");
    }
    let mut sorted = dict.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), dict.len(), "resp.dict repeats an entry");
}

/// Decodes a `resp` seed's stream, after its 8-byte header, as requests,
/// returning each command's name, or the error that stopped it.
fn decode_requests(stream: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut decoder = Decoder::new(Limits::default());
    let mut names = Vec::new();
    let mut used = 0;
    while used < stream.len() {
        match decoder.next(&stream[used..]) {
            Ok(Some((cmd, n))) => {
                names.push(cmd.name().to_ascii_uppercase());
                used += n;
            }
            Ok(None) => return Err(format!("cut short at byte {used}")),
            Err(e) => return Err(format!("{e} at byte {used}")),
        }
    }
    Ok(names)
}

#[test]
fn every_resp_seed_reaches_past_the_framing() {
    let dir = fuzz_dir().join("corpus/resp");
    let seeds = seeds(&dir);
    assert!(seeds.len() >= 5, "seeds in {}: {seeds:?}", dir.display());
    let mut names: Vec<Vec<u8>> = Vec::new();
    let mut answers = 0;
    for seed in &seeds {
        let data = fs::read(seed).unwrap();
        let (header, stream) = data
            .split_first_chunk::<8>()
            .unwrap_or_else(|| panic!("{}: no 8-byte header", seed.display()));
        // A seed under the default limits is whole commands; one under
        // limits the header picks may end in a command too big for them,
        // which is what it is there to reach.
        if header[0] & 2 != 0 {
            match decode_requests(stream) {
                Ok(n) => names.extend(n),
                Err(e) => {
                    // Or it is a stream of answers, for Value::decode.
                    let mut used = 0;
                    while used < stream.len() {
                        let (_, n) = Value::decode(&stream[used..], &Limits::default())
                            .unwrap_or_else(|_| panic!("{}: {e}", seed.display()))
                            .unwrap_or_else(|| panic!("{}: {e}", seed.display()));
                        used += n;
                        answers += 1;
                    }
                }
            }
        }
    }
    // Together the seeds send the limiter commands, a transaction, HELLO
    // and QUIT, and a stream of answers of every RESP3 type.
    for want in [
        "CL.THROTTLE",
        "INCR",
        "EXPIRE",
        "MULTI",
        "EXEC",
        "HELLO",
        "QUIT",
    ] {
        assert!(
            names.iter().any(|n| n == want.as_bytes()),
            "no seed sends {want}"
        );
    }
    assert!(answers >= 5, "{answers} answers");
}
