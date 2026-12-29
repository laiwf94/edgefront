//! Fuzzes the cluster's sealed datagrams (`cluster::wire`) and the
//! forwarding frames they carry.
//!
//! The input's first byte picks a mode:
//!
//! - **Even: the bytes as a datagram.** The rest is a datagram from the
//!   network, opened by a node holding the fuzzing keys. It must never
//!   open, since nothing in the input can make a Poly1305 tag; it must be
//!   refused without a panic, and refused for being malformed whenever
//!   its header does not read.
//! - **Odd: a genuine datagram, then changes.** The rest is a frame. A
//!   peer seals it for the node, which must open it to the same bytes once
//!   and refuse it as a replay after. The input then picks, from its
//!   second byte on, changes to the sealed bytes: a byte to flip, the
//!   length to cut it to, and bytes to append. Any changed datagram must
//!   be refused and leave the node's windows as they were, so the
//!   untouched datagram that follows still opens.
//!
//! Every frame that opens is then read as a forwarding frame: its header,
//! and its requests or replies, must parse or be refused without a panic.

#![no_main]

use std::net::SocketAddr;
use std::sync::Arc;

use edgefront_limiter::clock::ManualClock;
use edgefront_limiter::cluster::forward::{Kind, decode_reply, decode_request, read_header};
use edgefront_limiter::cluster::wire::{self, Key, OVERHEAD, Rejection, Sealer, WireConfig};
use libfuzzer_sys::fuzz_target;

/// 2023-11-14, in nanoseconds since the Unix epoch.
const T0: u64 = 1_700_000_000_000_000_000;

fn node(i: u8, clock: &Arc<ManualClock>) -> Sealer {
    let at = SocketAddr::from(([10, 0, 0, i], 7947));
    let key = Key {
        id: 7,
        secret: [0x5A; 32],
    };
    Sealer::with_sender(WireConfig::new(at), key, clock.clone(), u64::from(i)).unwrap()
}

fn parse_frame(frame: &[u8]) {
    match read_header(frame).map(|h| h.kind) {
        Ok(Kind::Request | Kind::Charge) => {
            let _ = decode_request(frame);
        }
        Ok(Kind::Reply) => {
            let _ = decode_reply(frame);
        }
        Err(_) => {}
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let clock = Arc::new(ManualClock::new(T0));
    let receiver = node(2, &clock);
    if mode & 1 == 0 {
        let got = receiver.open_datagram(rest);
        assert!(got.is_err(), "a datagram from the input opened");
        if wire::read_header(rest).is_err() {
            assert_eq!(got, Err(Rejection::Malformed));
        }
        return;
    }

    // The frame is what follows the change's three bytes, if any.
    let (change, frame) = if rest.len() >= 3 {
        rest.split_at(3)
    } else {
        (&[][..], rest)
    };
    let sender = node(1, &clock);
    let to = receiver.config().address;
    let sealed = sender.seal_to(to, frame).unwrap();
    assert_eq!(sealed.len(), frame.len() + OVERHEAD);

    if let [at, cut, append] = *change {
        let mut changed = sealed.clone();
        match (mode >> 1) & 3 {
            0 => changed[usize::from(at) % sealed.len()] ^= 1 << (append % 8),
            1 => changed.truncate(usize::from(cut) % sealed.len()),
            2 => changed.extend(std::iter::repeat_n(append, usize::from(cut % 16) + 1)),
            _ => {
                let i = usize::from(at) % sealed.len();
                changed[i] = changed[i].wrapping_add(append | 1);
            }
        }
        assert!(
            receiver.open_datagram(&changed).is_err(),
            "a changed datagram opened"
        );
        assert_eq!(receiver.stats().senders, 0);
    }

    let opened = receiver
        .open_datagram(&sealed)
        .expect("a genuine datagram opens");
    assert_eq!(opened, frame);
    assert_eq!(receiver.open_datagram(&sealed), Err(Rejection::Replayed));
    parse_frame(&opened);
});
