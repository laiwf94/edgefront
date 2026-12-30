//! The compact index entry: what the index keeps in memory for one object,
//! in 20 bytes and without the key.
//!
//! ```text
//! fingerprint  u64  a stable 64-bit hash of the key, never 0
//! location     u64  disk (6 bits), segment (26 bits), offset (32 bits)
//! size         u16  the frame's length class, rounded up
//! expiry       u16  the minute bucket the object expires in, or NEVER
//! ```
//!
//! The full key is not kept: a node with a hundred million objects would
//! spend more on keys than on everything else. Two keys can therefore share
//! a fingerprint, so a lookup is only a candidate until the record it points
//! at has been read and its own key compared with the one asked for
//! ([`resolve`]). The read happens anyway to serve the object, so the check
//! costs a comparison. With 64-bit fingerprints the chance that a given
//! lookup meets a stranger with its fingerprint is about n / 2^64: one in
//! 184 billion at a hundred million objects.
//!
//! **Location.** Six bits name the disk ([`MAX_DISKS`], the multi-disk
//! set's limit), 26 the segment and 32 the frame's offset in it. A segment
//! is 64 MiB by default, so 32 bits of offset cover any segment the store
//! writes up to 4 GiB, and 2^26 segments of 64 MiB are 4 PiB written to one
//! disk. [`Location::pack`] refuses a location outside those bounds rather
//! than truncate it.
//!
//! **Size class.** A 16-bit float: five bits of exponent and eleven of
//! mantissa. Lengths below 4,096 are exact, larger ones are rounded up by
//! less than one part in 2,048, and the largest class is just over 4 TiB.
//! A read asks for [`SizeClass::bound`] bytes and the frame header gives
//! the exact length, so rounding up costs at most 0.05% more read, never a
//! short one.
//!
//! **Expiry.** Minutes after the index's epoch, rounded up, so an entry is
//! never taken for expired before its record is: [`Expiry::is_expired`] is
//! a hint for eviction and lazy deletion, and the record's own freshness
//! still decides what is served. 65,534 buckets reach 45 days past the
//! epoch. Anything later, and an object that never expires, is
//! [`Expiry::NEVER`], which the record decides. [`Expiry::rebase`] moves a
//! bucket to a later epoch, so the index can advance its epoch as time
//! passes without losing the guarantee.

use std::io;

use crate::store::multidisk::MAX_DISKS;

/// Bits of a packed location that name the disk.
pub const DISK_BITS: u32 = 6;
/// Bits of a packed location that name the segment.
pub const SEGMENT_BITS: u32 = 26;
/// Bits of a packed location that hold the offset in the segment.
pub const OFFSET_BITS: u32 = 32;

const _: () = assert!(DISK_BITS + SEGMENT_BITS + OFFSET_BITS == 64);
const _: () = assert!(1usize << DISK_BITS == MAX_DISKS);

/// Seconds in one expiry bucket.
pub const EXPIRY_BUCKET_SECS: u64 = 60;

// wyhash's default secrets: odd, with balanced bits.
const S0: u64 = 0xa076_1d64_78bd_642f;
const S1: u64 = 0xe703_7ed1_a0b4_28db;
const S2: u64 = 0x8ebc_6af0_9c88_c6e3;

/// Multiplies to 128 bits and folds the halves together.
fn fold(a: u64, b: u64) -> u64 {
    let r = u128::from(a) * u128::from(b);
    (r as u64) ^ ((r >> 64) as u64)
}

/// The key's fingerprint: a 64-bit hash, the same on every run, build and
/// platform (a snapshot keeps it across restarts), and never 0, which an
/// empty slot of the index table uses.
pub fn fingerprint(key: &[u8]) -> u64 {
    let mut h = S0 ^ (key.len() as u64).wrapping_mul(S1);
    let (chunks, rest) = key.as_chunks::<8>();
    for chunk in chunks {
        h = fold(u64::from_le_bytes(*chunk) ^ S1, h ^ S2);
    }
    if !rest.is_empty() {
        let mut tail = [0u8; 8];
        tail[..rest.len()].copy_from_slice(rest);
        h = fold(u64::from_le_bytes(tail) ^ S2, h ^ S0);
    }
    let h = fold(h ^ S1, S2 ^ key.len() as u64);
    if h == 0 { 1 } else { h }
}

/// Where a frame lives: the disk, the segment on it and the offset in that
/// segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Location {
    /// The disk's index in the set.
    pub disk: u8,
    /// The segment's sequence number.
    pub segment: u64,
    /// The frame's offset in the segment.
    pub offset: u64,
}

impl Location {
    /// The location in 64 bits, or `None` if a field is out of range.
    pub fn pack(self) -> Option<u64> {
        if u32::from(self.disk) >= 1 << DISK_BITS
            || self.segment >= 1 << SEGMENT_BITS
            || self.offset >= 1 << OFFSET_BITS
        {
            return None;
        }
        Some(
            (u64::from(self.disk) << (SEGMENT_BITS + OFFSET_BITS))
                | (self.segment << OFFSET_BITS)
                | self.offset,
        )
    }

    /// The location [`Location::pack`] packed.
    pub fn unpack(packed: u64) -> Location {
        Location {
            disk: (packed >> (SEGMENT_BITS + OFFSET_BITS)) as u8,
            segment: (packed >> OFFSET_BITS) & ((1 << SEGMENT_BITS) - 1),
            offset: packed & ((1 << OFFSET_BITS) - 1),
        }
    }
}

/// A frame length class: a 16-bit float with a 5-bit exponent and an
/// 11-bit mantissa, rounded up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SizeClass(u16);

const MANTISSA_BITS: u32 = 11;
const MANTISSA: u64 = 1 << MANTISSA_BITS;

impl SizeClass {
    /// The largest class's bound, a little over 4 TiB.
    pub const MAX: u64 = (2 * MANTISSA - 1) << 30;

    /// The smallest class whose bound is at least `len`, or `None` above
    /// [`SizeClass::MAX`].
    pub fn of(len: u64) -> Option<SizeClass> {
        if len < 2 * MANTISSA {
            // Exponents 0 and 1 are exact: m, and 2,048 + m.
            return Some(if len < MANTISSA {
                SizeClass(len as u16)
            } else {
                SizeClass((1 << MANTISSA_BITS) | (len - MANTISSA) as u16)
            });
        }
        // len has 12 or more significant bits: keep the top 12, rounding up.
        let bits = 64 - len.leading_zeros();
        let mut shift = bits - (MANTISSA_BITS + 1);
        let mut top = len.div_ceil(1 << shift);
        if top == 2 * MANTISSA {
            top = MANTISSA;
            shift += 1;
        }
        let exponent = shift + 1;
        if exponent >= 1 << (16 - MANTISSA_BITS) {
            return None;
        }
        Some(SizeClass(
            ((exponent as u16) << MANTISSA_BITS) | (top - MANTISSA) as u16,
        ))
    }

    /// The most bytes a frame of this class can hold.
    pub fn bound(self) -> u64 {
        let exponent = u32::from(self.0 >> MANTISSA_BITS);
        let mantissa = u64::from(self.0) & (MANTISSA - 1);
        match exponent {
            0 => mantissa,
            e => (MANTISSA + mantissa) << (e - 1),
        }
    }

    /// The class's 16 bits.
    pub fn bits(self) -> u16 {
        self.0
    }

    /// The class with these 16 bits; every value is a class.
    pub fn from_bits(bits: u16) -> SizeClass {
        SizeClass(bits)
    }
}

/// An expiry bucket: minutes after the index's epoch, rounded up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Expiry(u16);

impl Expiry {
    /// No expiry the index can hold: none at all, or past the last bucket.
    /// The record decides.
    pub const NEVER: Expiry = Expiry(u16::MAX);
    /// The last bucket before [`Expiry::NEVER`], 45 days after the epoch.
    pub const LAST: u16 = u16::MAX - 1;

    /// The bucket for an object that expires at `at` (Unix seconds), or
    /// never, relative to `epoch` (Unix seconds). The bucket ends at or
    /// after `at`.
    pub fn at(at: Option<u64>, epoch: u64) -> Expiry {
        let Some(at) = at else {
            return Expiry::NEVER;
        };
        let bucket = at.saturating_sub(epoch).div_ceil(EXPIRY_BUCKET_SECS);
        if bucket > u64::from(Expiry::LAST) {
            Expiry::NEVER
        } else {
            Expiry(bucket as u16)
        }
    }

    /// When the bucket ends (Unix seconds), or `None` for
    /// [`Expiry::NEVER`].
    pub fn end(self, epoch: u64) -> Option<u64> {
        (self != Expiry::NEVER).then(|| epoch + u64::from(self.0) * EXPIRY_BUCKET_SECS)
    }

    /// Whether the object has certainly expired by `now` (Unix seconds).
    /// `false` may still be expired; the record decides.
    pub fn is_expired(self, now: u64, epoch: u64) -> bool {
        self.end(epoch).is_some_and(|end| end <= now)
    }

    /// The same expiry relative to a later epoch. The new bucket ends no
    /// earlier than the old one did; it is exact when the epochs differ by
    /// whole buckets and the old bucket does not end before the new epoch.
    /// One that does becomes the new first bucket, still expired.
    /// [`Expiry::NEVER`] stays so.
    pub fn rebase(self, from: u64, to: u64) -> Expiry {
        match self.end(from) {
            None => Expiry::NEVER,
            Some(end) => Expiry::at(Some(end), to),
        }
    }

    /// The bucket's 16 bits.
    pub fn bits(self) -> u16 {
        self.0
    }

    /// The bucket with these 16 bits; every value is a bucket.
    pub fn from_bits(bits: u16) -> Expiry {
        Expiry(bits)
    }
}

/// One object in the index: 20 bytes, aligned to 4.
///
/// The all-zero value is the empty entry, which no object has, because a
/// fingerprint is never 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CompactEntry {
    // Two halves each, so the entry is 20 bytes rather than 24.
    fingerprint: [u32; 2],
    location: [u32; 2],
    size: u16,
    expiry: u16,
}

const _: () = assert!(std::mem::size_of::<CompactEntry>() == 20);
const _: () = assert!(std::mem::align_of::<CompactEntry>() == 4);

fn split(v: u64) -> [u32; 2] {
    [v as u32, (v >> 32) as u32]
}

fn join(v: [u32; 2]) -> u64 {
    u64::from(v[0]) | (u64::from(v[1]) << 32)
}

impl CompactEntry {
    /// The empty entry.
    pub const EMPTY: CompactEntry = CompactEntry {
        fingerprint: [0; 2],
        location: [0; 2],
        size: 0,
        expiry: 0,
    };

    /// The entry for `key`, or `None` if its location or frame length is
    /// out of the compact entry's range, for the caller to keep elsewhere.
    pub fn new(key: &[u8], location: Location, frame: u64, expiry: Expiry) -> Option<Self> {
        Self::with_fingerprint(fingerprint(key), location, frame, expiry)
    }

    /// As [`CompactEntry::new`], from a fingerprint already computed. A
    /// fingerprint of 0 is taken as 1, as [`fingerprint`] does.
    pub fn with_fingerprint(
        fingerprint: u64,
        location: Location,
        frame: u64,
        expiry: Expiry,
    ) -> Option<Self> {
        Some(CompactEntry {
            fingerprint: split(fingerprint.max(1)),
            location: split(location.pack()?),
            size: SizeClass::of(frame)?.bits(),
            expiry: expiry.bits(),
        })
    }

    /// Whether this is the empty entry.
    pub fn is_empty(&self) -> bool {
        self.fingerprint == [0; 2]
    }

    /// The key's fingerprint.
    pub fn fingerprint(&self) -> u64 {
        join(self.fingerprint)
    }

    /// Where the frame is.
    pub fn location(&self) -> Location {
        Location::unpack(join(self.location))
    }

    /// The frame's length class.
    pub fn size(&self) -> SizeClass {
        SizeClass::from_bits(self.size)
    }

    /// The expiry bucket.
    pub fn expiry(&self) -> Expiry {
        Expiry::from_bits(self.expiry)
    }

    /// The same entry with another expiry, after a revalidation.
    pub fn with_expiry(mut self, expiry: Expiry) -> Self {
        self.expiry = expiry.bits();
        self
    }

    /// Whether the entry may be `key`'s: its fingerprint matches. Only the
    /// record's own key can say that it is ([`resolve`]).
    pub fn may_be(&self, fingerprint: u64) -> bool {
        self.fingerprint() == fingerprint
    }

    /// The entry in [`ENTRY_BYTES`] big-endian bytes, as an on-disk run of
    /// the spilled index keeps it: fingerprint, packed location, size class
    /// and expiry bucket.
    pub fn to_bytes(&self) -> [u8; ENTRY_BYTES] {
        let mut out = [0u8; ENTRY_BYTES];
        out[..8].copy_from_slice(&self.fingerprint().to_be_bytes());
        out[8..16].copy_from_slice(&join(self.location).to_be_bytes());
        out[16..18].copy_from_slice(&self.size.to_be_bytes());
        out[18..].copy_from_slice(&self.expiry.to_be_bytes());
        out
    }

    /// The entry [`CompactEntry::to_bytes`] wrote, or `None` for the empty
    /// entry, which no run holds. Every packed location, size class and
    /// expiry bucket is valid, so nothing else is refused.
    pub fn from_bytes(bytes: &[u8; ENTRY_BYTES]) -> Option<Self> {
        let u64_at = |i: usize| u64::from_be_bytes(bytes[i..i + 8].try_into().expect("8 bytes"));
        let fingerprint = u64_at(0);
        if fingerprint == 0 {
            return None;
        }
        Some(CompactEntry {
            fingerprint: split(fingerprint),
            location: split(u64_at(8)),
            size: u16::from_be_bytes([bytes[16], bytes[17]]),
            expiry: u16::from_be_bytes([bytes[18], bytes[19]]),
        })
    }
}

/// The bytes of an entry on disk ([`CompactEntry::to_bytes`]).
pub const ENTRY_BYTES: usize = 20;

/// What [`resolve`] found.
#[derive(Debug, PartialEq, Eq)]
pub struct Resolved<'e> {
    /// The entry whose record holds the key, if any.
    pub entry: Option<&'e CompactEntry>,
    /// Entries whose fingerprint matched but whose record held another key.
    pub collisions: u32,
    /// Entries whose fingerprint matched but whose record was gone or
    /// damaged.
    pub missing: u32,
}

/// Finds `key` among `candidates` by fingerprint, confirming each match by
/// the full key: `stored_key` reads the key from the record an entry points
/// at, `Ok(None)` when the record is gone or damaged. Entries with another
/// fingerprint are never read. The first entry whose record holds `key`
/// wins; an error reading a record ends the search with it.
pub fn resolve<'e, I, F, K>(key: &[u8], candidates: I, stored_key: F) -> io::Result<Resolved<'e>>
where
    I: IntoIterator<Item = &'e CompactEntry>,
    F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
    K: AsRef<[u8]>,
{
    resolve_fingerprint(fingerprint(key), key, candidates, stored_key)
}

/// As [`resolve`], with `key`'s fingerprint already computed, as a table
/// that hashed it to find the candidates has.
pub fn resolve_fingerprint<'e, I, F, K>(
    fp: u64,
    key: &[u8],
    candidates: I,
    mut stored_key: F,
) -> io::Result<Resolved<'e>>
where
    I: IntoIterator<Item = &'e CompactEntry>,
    F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
    K: AsRef<[u8]>,
{
    let fp = fp.max(1);
    let mut found = Resolved {
        entry: None,
        collisions: 0,
        missing: 0,
    };
    for entry in candidates {
        if !entry.may_be(fp) {
            continue;
        }
        match stored_key(entry)? {
            Some(stored) if stored.as_ref() == key => {
                found.entry = Some(entry);
                return Ok(found);
            }
            Some(_) => found.collisions += 1,
            None => found.missing += 1,
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use proptest::prelude::*;

    use super::*;
    use crate::store::codec;
    use crate::store::segment::tests::entry as sample_entry;

    #[test]
    fn entry_bytes_round_trip() {
        let loc = Location {
            disk: 63,
            segment: (1 << SEGMENT_BITS) - 1,
            offset: 0x0123_4567,
        };
        let e =
            CompactEntry::with_fingerprint(0x0102_0304_0506_0708, loc, 5000, Expiry::from_bits(9))
                .unwrap();
        let b = e.to_bytes();
        assert_eq!(
            b[..8],
            [1, 2, 3, 4, 5, 6, 7, 8],
            "fingerprint first, big-endian"
        );
        assert_eq!(CompactEntry::from_bytes(&b), Some(e));
        assert_eq!(CompactEntry::from_bytes(&[0; ENTRY_BYTES]), None);
        assert_eq!(CompactEntry::EMPTY.to_bytes(), [0; ENTRY_BYTES]);
        // Every bit pattern past the fingerprint is an entry.
        let mut any = [0xff; ENTRY_BYTES];
        any[..8].copy_from_slice(&7u64.to_be_bytes());
        let e = CompactEntry::from_bytes(&any).unwrap();
        assert_eq!(e.to_bytes(), any);
        assert_eq!(e.expiry(), Expiry::NEVER);
    }

    #[test]
    fn fingerprints_are_stable_and_never_zero() {
        // Pinned: a snapshot written by one build is read by the next.
        assert_eq!(fingerprint(b""), fingerprint(b""));
        let pinned: Vec<u64> = [&b""[..], b"a", b"h/a", b"example.com/index.html"]
            .iter()
            .map(|k| fingerprint(k))
            .collect();
        // Worked out apart from this code, with Python's big integers.
        assert_eq!(
            pinned,
            [
                0x09ec_1eb6_8f0b_b84a,
                0xd86a_4e4a_1c9b_5980,
                0xa8e0_413c_18e8_0d9f,
                0x8e47_0207_49cc_cc8c,
            ]
        );
        assert_eq!(
            pinned,
            [
                fingerprint_reference(b""),
                fingerprint_reference(b"a"),
                fingerprint_reference(b"h/a"),
                fingerprint_reference(b"example.com/index.html"),
            ]
        );
        assert!(pinned.iter().all(|&f| f != 0));
        let distinct: HashSet<u64> = pinned.iter().copied().collect();
        assert_eq!(distinct.len(), pinned.len());
    }

    /// The fingerprint written out a byte at a time, as the format defines
    /// it, to hold the chunked code to it.
    fn fingerprint_reference(key: &[u8]) -> u64 {
        let mut h = S0 ^ (key.len() as u64).wrapping_mul(S1);
        let mut i = 0;
        while i + 8 <= key.len() {
            let mut w = 0u64;
            for (j, b) in key[i..i + 8].iter().enumerate() {
                w |= u64::from(*b) << (8 * j);
            }
            h = fold(w ^ S1, h ^ S2);
            i += 8;
        }
        if i < key.len() {
            let mut w = 0u64;
            for (j, b) in key[i..].iter().enumerate() {
                w |= u64::from(*b) << (8 * j);
            }
            h = fold(w ^ S2, h ^ S0);
        }
        let h = fold(h ^ S1, S2 ^ key.len() as u64);
        if h == 0 { 1 } else { h }
    }

    #[test]
    fn fingerprints_spread_over_low_and_high_bits() {
        // A million keys that differ only near their end, as cache keys do.
        let n = 1_000_000u32;
        let mut seen = HashSet::with_capacity(n as usize);
        let mut low = vec![0u32; 1024];
        let mut high = vec![0u32; 1024];
        for i in 0..n {
            let f = fingerprint(format!("example.com/assets/img/{i}.webp").as_bytes());
            assert!(seen.insert(f), "fingerprint collision at {i}");
            low[(f & 1023) as usize] += 1;
            high[(f >> 54) as usize] += 1;
        }
        // About 977 a bucket; a chi-squared over 1,023 degrees of freedom
        // passes 1,200 with odds under one in a hundred thousand.
        for counts in [&low, &high] {
            let expect = f64::from(n) / 1024.0;
            let chi: f64 = counts
                .iter()
                .map(|&c| (f64::from(c) - expect).powi(2) / expect)
                .sum();
            assert!(chi < 1200.0, "chi-squared {chi}");
        }
    }

    #[test]
    fn locations_pack_within_their_bits() {
        let edges = [
            Location {
                disk: 0,
                segment: 0,
                offset: 0,
            },
            Location {
                disk: 63,
                segment: (1 << 26) - 1,
                offset: u64::from(u32::MAX),
            },
            Location {
                disk: 5,
                segment: 123_456,
                offset: 64 << 20,
            },
        ];
        for loc in edges {
            assert_eq!(Location::unpack(loc.pack().unwrap()), loc);
        }
        let too_far = [
            Location {
                disk: 64,
                ..edges[0]
            },
            Location {
                segment: 1 << 26,
                ..edges[0]
            },
            Location {
                offset: 1 << 32,
                ..edges[0]
            },
        ];
        for loc in too_far {
            assert_eq!(loc.pack(), None, "{loc:?}");
        }
    }

    #[test]
    fn size_classes_round_up_by_under_one_part_in_2048() {
        for len in (0..10_000).chain([
            4_095,
            4_096,
            4_097,
            1 << 20,
            (1 << 20) + 1,
            64 << 20,
            u64::from(u32::MAX),
            SizeClass::MAX - 1,
            SizeClass::MAX,
        ]) {
            let class = SizeClass::of(len).unwrap();
            let bound = class.bound();
            assert!(bound >= len, "{len} -> {bound}");
            if len < 4096 {
                assert_eq!(bound, len);
            } else {
                assert!((bound - len) * 2048 <= len, "{len} -> {bound}");
            }
            assert_eq!(SizeClass::from_bits(class.bits()), class);
            // The smallest such class: the one below is too small.
            if class.bits() > 0 {
                assert!(SizeClass::from_bits(class.bits() - 1).bound() < len);
            }
        }
        assert_eq!(SizeClass::of(SizeClass::MAX + 1), None);
        assert_eq!(SizeClass::of(u64::MAX), None);
        assert_eq!(SizeClass::from_bits(u16::MAX).bound(), SizeClass::MAX);
    }

    #[test]
    fn size_class_bounds_rise_with_their_bits() {
        let mut last = None;
        for bits in 0..=u16::MAX {
            let bound = SizeClass::from_bits(bits).bound();
            if let Some(last) = last {
                assert!(bound > last, "bits {bits}");
            }
            assert_eq!(SizeClass::of(bound), Some(SizeClass::from_bits(bits)));
            last = Some(bound);
        }
    }

    #[test]
    fn expiry_is_never_early() {
        let epoch = 1_800_000_000;
        assert_eq!(Expiry::at(None, epoch), Expiry::NEVER);
        assert!(!Expiry::NEVER.is_expired(u64::MAX, epoch));
        assert_eq!(Expiry::NEVER.end(epoch), None);
        // Already expired at the epoch: the first bucket, gone at once.
        let past = Expiry::at(Some(epoch - 5), epoch);
        assert_eq!(past.bits(), 0);
        assert!(past.is_expired(epoch, epoch));
        for at in [
            epoch,
            epoch + 1,
            epoch + 59,
            epoch + 60,
            epoch + 61,
            epoch + 3600,
        ] {
            let e = Expiry::at(Some(at), epoch);
            let end = e.end(epoch).unwrap();
            assert!(end >= at && end < at + EXPIRY_BUCKET_SECS, "{at}: {end}");
            assert!(!e.is_expired(at - 1, epoch));
            assert!(e.is_expired(end, epoch));
        }
        // The horizon: the last bucket, then NEVER.
        let last = epoch + u64::from(Expiry::LAST) * EXPIRY_BUCKET_SECS;
        assert_eq!(Expiry::at(Some(last), epoch).bits(), Expiry::LAST);
        assert_eq!(Expiry::at(Some(last + 1), epoch), Expiry::NEVER);
    }

    #[test]
    fn rebase_keeps_the_end_or_later() {
        let from = 1_800_000_000;
        for to in [
            from,
            from + 60,
            from + 61,
            from + 86_400,
            from + 30 * 86_400,
        ] {
            for at in [
                from,
                from + 1,
                from + 120,
                from + 86_400 + 7,
                from + 40 * 86_400,
            ] {
                let old = Expiry::at(Some(at), from);
                let new = old.rebase(from, to);
                if let Some(end) = new.end(to) {
                    assert!(end >= old.end(from).unwrap());
                    if (to - from) % EXPIRY_BUCKET_SECS == 0 && old.end(from).unwrap() >= to {
                        assert_eq!(end, old.end(from).unwrap());
                    }
                } else {
                    assert_eq!(new, Expiry::NEVER);
                }
            }
        }
        assert_eq!(Expiry::NEVER.rebase(from, from + 60), Expiry::NEVER);
        // A bucket the new epoch has already passed is still expired.
        let gone = Expiry::at(Some(from + 60), from).rebase(from, from + 600);
        assert!(gone.is_expired(from + 600, from + 600));
    }

    #[test]
    fn an_entry_is_twenty_bytes_and_round_trips() {
        assert_eq!(std::mem::size_of::<CompactEntry>(), 20);
        assert!(CompactEntry::EMPTY.is_empty());
        assert_eq!(CompactEntry::default(), CompactEntry::EMPTY);
        let loc = Location {
            disk: 3,
            segment: 77,
            offset: 12_345,
        };
        let expiry = Expiry::at(Some(1_000_600), 1_000_000);
        let e = CompactEntry::new(b"h/a", loc, 5_000, expiry).unwrap();
        assert!(!e.is_empty());
        assert_eq!(e.fingerprint(), fingerprint(b"h/a"));
        assert!(e.may_be(fingerprint(b"h/a")));
        assert_eq!(e.location(), loc);
        assert!(e.size().bound() >= 5_000);
        assert_eq!(e.expiry(), expiry);
        let renewed = e.with_expiry(Expiry::NEVER);
        assert_eq!(renewed.expiry(), Expiry::NEVER);
        assert_eq!(renewed.location(), loc);
        // A zero fingerprint would read as empty: it is taken as 1.
        let z = CompactEntry::with_fingerprint(0, loc, 1, Expiry::NEVER).unwrap();
        assert!(!z.is_empty());
        assert_eq!(z.fingerprint(), 1);
        // Out of range: the caller keeps the object elsewhere.
        let far = Location {
            segment: 1 << 26,
            ..loc
        };
        assert_eq!(CompactEntry::new(b"h/a", far, 1, Expiry::NEVER), None);
        assert_eq!(
            CompactEntry::new(b"h/a", loc, SizeClass::MAX + 1, Expiry::NEVER),
            None
        );
    }

    /// Records on a pretend disk, by packed location, encoded as the
    /// segment store writes them, so the full-key check reads a real
    /// record's key.
    struct Disk(HashMap<Location, Vec<u8>>);

    impl Disk {
        fn put(&mut self, key: &str, loc: Location, fp: u64) -> CompactEntry {
            let record = codec::encode(key, &sample_entry("", "body")).unwrap();
            let len = record.len() as u64;
            self.0.insert(loc, record);
            CompactEntry::with_fingerprint(fp, loc, len, Expiry::NEVER).unwrap()
        }

        fn key(&self, e: &CompactEntry) -> io::Result<Option<String>> {
            Ok(self
                .0
                .get(&e.location())
                .and_then(|r| codec::decode_header(r).ok())
                .map(|h| h.key.to_string()))
        }
    }

    fn at(segment: u64) -> Location {
        Location {
            disk: 0,
            segment,
            offset: 0,
        }
    }

    #[test]
    fn a_shared_fingerprint_is_settled_by_the_full_key() {
        let mut disk = Disk(HashMap::new());
        // Three keys forced onto one fingerprint, and one with its own.
        let fp = fingerprint(b"h/wanted");
        let entries = [
            disk.put("h/other", at(1), fp),
            disk.put("h/elsewhere", at(2), fingerprint(b"h/elsewhere")),
            disk.put("h/third", at(3), fp),
            disk.put("h/wanted", at(4), fp),
        ];
        let mut reads = 0;
        let found = resolve(b"h/wanted", &entries, |e| {
            reads += 1;
            disk.key(e)
        })
        .unwrap();
        assert_eq!(found.entry, Some(&entries[3]));
        assert_eq!(found.collisions, 2);
        assert_eq!(found.missing, 0);
        // The entry with another fingerprint was never read.
        assert_eq!(reads, 3);

        // A key no entry holds, though its fingerprint matches three.
        let mut fake = entries;
        fake[3] = disk.put("h/not-wanted", at(5), fp);
        let found = resolve(b"h/wanted", &fake, |e| disk.key(e)).unwrap();
        assert_eq!(found.entry, None);
        assert_eq!(found.collisions, 3);

        // A record gone with its segment is counted, not matched.
        disk.0.remove(&at(4));
        let found = resolve(b"h/wanted", &entries, |e| disk.key(e)).unwrap();
        assert_eq!(found.entry, None);
        assert_eq!((found.collisions, found.missing), (2, 1));

        // A failing disk ends the search with its error.
        let err = resolve(b"h/wanted", &entries, |_| -> io::Result<Option<String>> {
            Err(io::Error::other("read failed"))
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "read failed");
    }

    proptest! {
        #[test]
        fn fingerprint_matches_its_definition(key in prop::collection::vec(any::<u8>(), 0..80)) {
            prop_assert_eq!(fingerprint(&key), fingerprint_reference(&key));
        }

        #[test]
        fn packed_fields_round_trip(
            disk in 0u8..64,
            segment in 0u64..(1 << 26),
            offset in 0u64..(1 << 32),
            frame in 0u64..=SizeClass::MAX,
            bucket in any::<u16>(),
            fp in 1u64..,
        ) {
            let loc = Location { disk, segment, offset };
            let e = CompactEntry::with_fingerprint(fp, loc, frame, Expiry::from_bits(bucket)).unwrap();
            prop_assert_eq!(e.fingerprint(), fp);
            prop_assert_eq!(e.location(), loc);
            prop_assert_eq!(e.expiry().bits(), bucket);
            let bound = e.size().bound();
            prop_assert!(bound >= frame);
            prop_assert!(bound - frame <= frame / 2048);
        }

        #[test]
        fn resolve_agrees_with_a_map_under_forced_collisions(
            keys in prop::collection::vec("[a-c]{1,3}", 1..24),
            fold_to in 1u64..4,
            ask in "[a-c]{1,3}",
        ) {
            // Fingerprints folded onto a few values, so most entries collide;
            // the newest put of a key is the one stored.
            let squash = |k: &[u8]| fingerprint(k) % fold_to;
            let mut disk = Disk(HashMap::new());
            let mut newest: HashMap<String, Location> = HashMap::new();
            let mut entries = Vec::new();
            for (i, k) in keys.iter().enumerate() {
                let loc = at(i as u64);
                let fp = squash(k.as_bytes()).max(1);
                entries.push(disk.put(k, loc, fp));
                newest.insert(k.clone(), loc);
            }
            // Newest first, as a table returns a key's latest entry first.
            entries.reverse();
            let fp = squash(ask.as_bytes()).max(1);
            let found = resolve_fingerprint(fp, ask.as_bytes(), &entries, |e| disk.key(e)).unwrap();
            let entry = found.entry.map(|e| e.location());
            prop_assert_eq!(entry, newest.get(&ask).copied());
            // Every other entry on the fingerprint read before it collided.
            let before = entries
                .iter()
                .take_while(|e| Some(e.location()) != entry)
                .filter(|e| e.may_be(fp))
                .count() as u32;
            prop_assert_eq!(found.collisions, before);
        }
    }
}
