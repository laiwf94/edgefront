//! The tiered index: a [`Table`] in memory whose cold shards are written to
//! sorted runs on disk, each with a Bloom filter, and promoted back an
//! entry at a time when they are asked for.
//!
//! **Runs.** Spilling a shard writes every entry it holds, merged with the
//! live entries of the shard's previous run if it has one, to a new file
//! sorted by fingerprint, and takes them out of the table, whose array then
//! shrinks. A shard has at most one run.
//!
//! ```text
//! header   magic 8 "EFRUN\0\0\x01", count u64, bloom words u64,
//!          hashes u32, block u32
//! entries  count × 20 bytes (CompactEntry::to_bytes), by fingerprint
//! fence    per block of BLOCK entries: first fingerprint u64, digest 8 bytes
//! bloom    bloom words × u64
//! sum      32 bytes SHA-256 of header, fence and bloom
//! ```
//!
//! Integers are big-endian. A block's digest is the first 8 bytes of the
//! SHA-256 of its number and its bytes, so a damaged or misplaced block is
//! caught when it is read. Opening a run ([`Run::open`]) reads only the
//! header, fence and Bloom filter and checks their sum: the entries stay on
//! disk until asked for. What the index keeps in memory for a spilled entry
//! is its share of the Bloom filter (10 bits), of the fence (16 bytes a
//! block of 64) and one bit marking it promoted: about 1.6 bytes.
//!
//! **Lookups.** Every operation on a key first makes sure that no entry with
//! the key's fingerprint is left in the shard's run. When the run's Bloom
//! filter says the fingerprint may be there, the fence names the one block
//! (two, if the fingerprint's entries cross a block's end) that would hold
//! it, which is read with one positioned read and checked against its
//! digest. Each live entry found is promoted: inserted into the table and
//! marked dead in the run. Only then does the operation run on the table,
//! so the table's own collision handling sees every candidate. A run whose
//! entries are all promoted is deleted.
//!
//! **Locks.** Each shard's run sits behind a read-write lock taken before
//! the table's shard lock. An operation holds the read lock from the check
//! of the run to the end of its table work, so a spill cannot take entries
//! out from under it. Promotion and the end of a spill take the write lock.
//! A spill copies the shard and writes the run under the read lock, then
//! under the write lock removes from the table exactly the entries it wrote
//! and marks dead in the new run any that changed or were promoted
//! meanwhile.
//!
//! **Cold shards.** Every operation sets its shard's accessed bit.
//! [`TieredIndex::spill_cold`] runs a clock over the shards: a shard whose
//! bit is set is spared and its bit cleared, one whose bit is clear is
//! spilled, until the table holds no more than the entries asked for.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use sha2::{Digest, Sha256};

use super::entry::{CompactEntry, ENTRY_BYTES, fingerprint};
use super::table::Table;

/// Entries in one block of a run: the unit a lookup reads and checks.
pub const BLOCK: usize = 64;

/// Bloom filter bits a spilled entry.
pub const BLOOM_BITS_PER_ENTRY: usize = 10;

/// Bloom filter probes a lookup: the best number for ten bits an entry,
/// which leaves a false positive rate near 0.8%.
pub const BLOOM_HASHES: u32 = 7;

const MAGIC: &[u8; 8] = b"EFRUN\0\0\x01";
const HEADER: usize = 32;
const FENCE_BYTES: usize = 16;
const SUM: usize = 32;
const MAX_HASHES: u32 = 32;

/// The file name prefix and extension of a run in the index's directory.
const RUN_PREFIX: &str = "run-";
const RUN_EXT: &str = ".efr";

/// The file name of shard `shard`'s run number `seq`.
pub(super) fn run_name(shard: usize, seq: u64) -> String {
    format!("{RUN_PREFIX}{shard:05}-{seq:010}{RUN_EXT}")
}

/// The shard and number in a run's file name, if `name` is one.
pub(super) fn parse_run_name(name: &str) -> Option<(usize, u64)> {
    let rest = name.strip_prefix(RUN_PREFIX)?.strip_suffix(RUN_EXT)?;
    let (shard, seq) = rest.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(shard) || !digits(seq) {
        return None;
    }
    Some((shard.parse().ok()?, seq.parse().ok()?))
}

fn invalid(path: &Path, what: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("index run {}: {what}", path.display()),
    )
}

/// splitmix64's finalizer: the Bloom filter's probes must not follow the
/// fingerprint's top bits, which every entry of a shard shares.
fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The bits `fp` sets in a Bloom filter of `words` words: double hashing
/// over two mixes of the fingerprint, each reduced to the filter's length
/// by a multiply rather than a division.
fn probes(fp: u64, words: usize, hashes: u32) -> impl Iterator<Item = usize> {
    let h1 = mix(fp);
    let h2 = mix(fp ^ 0x9e37_79b9_7f4a_7c15) | 1;
    let bits = words as u128 * 64;
    (0..u64::from(hashes)).map(move |i| {
        let h = h1.wrapping_add(i.wrapping_mul(h2));
        ((u128::from(h) * bits) >> 64) as usize
    })
}

fn block_digest(block: usize, bytes: &[u8]) -> [u8; 8] {
    let mut h = Sha256::new();
    h.update((block as u64).to_be_bytes());
    h.update(bytes);
    h.finalize()[..8].try_into().expect("8 bytes")
}

/// What a run's lookup of one fingerprint found.
#[derive(Debug, Default)]
pub struct Probe {
    /// Whether the Bloom filter let the lookup read a block.
    pub read: bool,
    /// Whether any entry, live or promoted, had the fingerprint.
    pub matched: bool,
    /// The live entries with the fingerprint, by their number in the run.
    pub live: Vec<(usize, CompactEntry)>,
}

/// What is read from a run's file to look entries up in it: the open file,
/// the fence and the Bloom filter.
#[derive(Debug)]
struct RunMeta {
    file: File,
    firsts: Box<[u64]>,
    digests: Box<[[u8; 8]]>,
    bloom: Box<[u64]>,
    hashes: u32,
}

impl RunMeta {
    fn may_hold(&self, fp: u64) -> bool {
        probes(fp, self.bloom.len(), self.hashes)
            .all(|bit| self.bloom[bit / 64] >> (bit % 64) & 1 == 1)
    }

    fn memory(&self) -> usize {
        self.firsts.len() * 8 + self.digests.len() * 8 + self.bloom.len() * 8
    }
}

/// One sorted run on disk, with what the index keeps of it in memory: the
/// fence, the Bloom filter and a bit an entry marking it promoted. A run
/// named by an index snapshot ([`Run::lazy`]) holds only its promoted bits
/// until it is first looked in, when its fence and filter are read.
#[derive(Debug)]
pub struct Run {
    path: PathBuf,
    count: usize,
    len: u64,
    sum: [u8; SUM],
    meta: OnceLock<RunMeta>,
    dead: Box<[u64]>,
    live: usize,
}

impl Run {
    /// Writes `count` entries, sorted by fingerprint, to a new file at
    /// `path` and returns the run, every entry live. The file is synced
    /// before it is used. On failure the file is removed.
    pub fn write(
        path: &Path,
        count: usize,
        entries: impl IntoIterator<Item = CompactEntry>,
    ) -> io::Result<Run> {
        assert!(count > 0, "a run holds at least one entry");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)?;
        match Self::write_to(path, file, count, entries) {
            Ok(run) => Ok(run),
            Err(e) => {
                let _ = fs::remove_file(path);
                Err(e)
            }
        }
    }

    fn write_to(
        path: &Path,
        file: File,
        count: usize,
        entries: impl IntoIterator<Item = CompactEntry>,
    ) -> io::Result<Run> {
        let blocks = count.div_ceil(BLOCK);
        let words = (count * BLOOM_BITS_PER_ENTRY).div_ceil(64).max(1);
        let mut bloom = vec![0u64; words].into_boxed_slice();
        let mut firsts = Vec::with_capacity(blocks);
        let mut digests = Vec::with_capacity(blocks);
        let mut header = [0u8; HEADER];
        header[..8].copy_from_slice(MAGIC);
        header[8..16].copy_from_slice(&(count as u64).to_be_bytes());
        header[16..24].copy_from_slice(&(words as u64).to_be_bytes());
        header[24..28].copy_from_slice(&BLOOM_HASHES.to_be_bytes());
        header[28..32].copy_from_slice(&(BLOCK as u32).to_be_bytes());

        let mut out = BufWriter::with_capacity(1 << 20, &file);
        out.write_all(&header)?;
        let mut block = Vec::with_capacity(BLOCK * ENTRY_BYTES);
        let mut written = 0usize;
        let mut last = 0u64;
        for e in entries {
            assert!(!e.is_empty(), "a run holds no empty entry");
            let fp = e.fingerprint();
            assert!(fp >= last, "a run's entries are sorted by fingerprint");
            last = fp;
            if block.is_empty() {
                firsts.push(fp);
            }
            for bit in probes(fp, words, BLOOM_HASHES) {
                bloom[bit / 64] |= 1 << (bit % 64);
            }
            block.extend_from_slice(&e.to_bytes());
            written += 1;
            if block.len() == BLOCK * ENTRY_BYTES || written == count {
                digests.push(block_digest(digests.len(), &block));
                out.write_all(&block)?;
                block.clear();
            }
            if written == count {
                break;
            }
        }
        assert_eq!(
            written, count,
            "the run was given fewer entries than its count"
        );

        let mut sum = Sha256::new();
        sum.update(header);
        for (first, digest) in firsts.iter().zip(&digests) {
            let mut fence = [0u8; FENCE_BYTES];
            fence[..8].copy_from_slice(&first.to_be_bytes());
            fence[8..].copy_from_slice(digest);
            sum.update(fence);
            out.write_all(&fence)?;
        }
        for w in bloom.iter() {
            sum.update(w.to_be_bytes());
            out.write_all(&w.to_be_bytes())?;
        }
        let sum: [u8; SUM] = sum.finalize().into();
        out.write_all(&sum)?;
        out.flush()?;
        drop(out);
        file.sync_data()?;
        let blocks = firsts.len();
        let len = (HEADER + count * ENTRY_BYTES + blocks * FENCE_BYTES + words * 8 + SUM) as u64;
        let meta = RunMeta {
            file,
            firsts: firsts.into_boxed_slice(),
            digests: digests.into_boxed_slice(),
            bloom,
            hashes: BLOOM_HASHES,
        };
        Ok(Run {
            path: path.to_owned(),
            count,
            len,
            sum,
            meta: OnceLock::from(meta),
            dead: vec![0u64; count.div_ceil(64)].into_boxed_slice(),
            live: count,
        })
    }

    /// Opens the run at `path`, every entry live, reading its header, fence
    /// and Bloom filter and checking their sum, but none of its entries:
    /// a block is checked against its digest when it is read.
    pub fn open(path: &Path) -> io::Result<Run> {
        let (count, len, sum, meta) = Self::read_meta(path)?;
        Ok(Run {
            path: path.to_owned(),
            count,
            len,
            sum,
            meta: OnceLock::from(meta),
            dead: vec![0u64; count.div_ceil(64)].into_boxed_slice(),
            live: count,
        })
    }

    /// The run at `path` as an index snapshot recorded it: `count` entries
    /// in a file of `len` bytes whose sum is `sum`, with the promoted bits
    /// `dead`. Nothing is read until the run is first looked in, when the
    /// file must still be that run ([`Run::open`]'s checks, and the same
    /// count, length and sum) or the lookup fails with `InvalidData`.
    pub fn lazy(
        path: &Path,
        count: usize,
        len: u64,
        sum: [u8; SUM],
        dead: Box<[u64]>,
    ) -> io::Result<Run> {
        if count == 0 || dead.len() != count.div_ceil(64) {
            return Err(invalid(path, "promoted bits do not match the count"));
        }
        if !count.is_multiple_of(64) && dead[dead.len() - 1] >> (count % 64) != 0 {
            return Err(invalid(path, "promoted bits past the last entry"));
        }
        let gone = dead.iter().map(|w| w.count_ones() as usize).sum::<usize>();
        if gone >= count {
            return Err(invalid(path, "no live entry"));
        }
        Ok(Run {
            path: path.to_owned(),
            count,
            len,
            sum,
            meta: OnceLock::new(),
            dead,
            live: count - gone,
        })
    }

    /// The fence and Bloom filter, read from the file the first time.
    fn meta(&self) -> io::Result<&RunMeta> {
        if let Some(m) = self.meta.get() {
            return Ok(m);
        }
        let (count, len, sum, meta) = Self::read_meta(&self.path)?;
        if count != self.count || len != self.len || sum != self.sum {
            return Err(invalid(&self.path, "not the run the index named"));
        }
        // Two threads may both read it; either copy will do.
        let _ = self.meta.set(meta);
        Ok(self.meta.get().expect("just set"))
    }

    /// Reads and checks a run's header, fence and Bloom filter: its count,
    /// file length, sum and what lookups need.
    fn read_meta(path: &Path) -> io::Result<(usize, u64, [u8; SUM], RunMeta)> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut header = [0u8; HEADER];
        file.read_exact_at(&mut header, 0)
            .map_err(|_| invalid(path, "shorter than its header"))?;
        if &header[..8] != MAGIC {
            return Err(invalid(path, "not a run"));
        }
        let field = |r: std::ops::Range<usize>| -> u64 {
            header[r].iter().fold(0, |v, &b| v << 8 | u64::from(b))
        };
        let (count, words, hashes, block) =
            (field(8..16), field(16..24), field(24..28), field(28..32));
        if block != BLOCK as u64
            || hashes == 0
            || hashes > u64::from(MAX_HASHES)
            || count == 0
            || words == 0
        {
            return Err(invalid(path, "header out of range"));
        }
        let blocks = count.div_ceil(BLOCK as u64);
        let meta = (|| {
            let entries = count.checked_mul(ENTRY_BYTES as u64)?;
            let fence = blocks.checked_mul(FENCE_BYTES as u64)?;
            let bloom = words.checked_mul(8)?;
            let total = (HEADER as u64)
                .checked_add(entries)?
                .checked_add(fence)?
                .checked_add(bloom)?
                .checked_add(SUM as u64)?;
            Some((HEADER as u64 + entries, fence + bloom, total))
        })();
        let Some((meta_at, meta_len, total)) = meta else {
            return Err(invalid(path, "header out of range"));
        };
        if total != len {
            return Err(invalid(
                path,
                format!("{len} bytes, its header says {total}"),
            ));
        }
        let mut tail = vec![0u8; meta_len as usize + SUM];
        file.read_exact_at(&mut tail, meta_at)?;
        let (body, sum) = tail.split_at(meta_len as usize);
        let mut h = Sha256::new();
        h.update(header);
        h.update(body);
        if h.finalize()[..] != *sum {
            return Err(invalid(path, "header, fence or Bloom filter damaged"));
        }
        let sum: [u8; SUM] = sum.try_into().expect("SUM bytes");
        let (fence, bloom) = body.split_at((blocks as usize) * FENCE_BYTES);
        let mut firsts = Vec::with_capacity(blocks as usize);
        let mut digests = Vec::with_capacity(blocks as usize);
        for f in fence.as_chunks::<FENCE_BYTES>().0 {
            let first = u64::from_be_bytes(f[..8].try_into().expect("8 bytes"));
            if firsts.last().is_some_and(|&prev| prev > first) || first == 0 {
                return Err(invalid(path, "fence out of order"));
            }
            firsts.push(first);
            digests.push(f[8..].try_into().expect("8 bytes"));
        }
        let bloom = bloom
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&w| u64::from_be_bytes(w))
            .collect();
        let meta = RunMeta {
            file,
            firsts: firsts.into_boxed_slice(),
            digests: digests.into_boxed_slice(),
            bloom,
            hashes: hashes as u32,
        };
        Ok((count as usize, len, sum, meta))
    }

    /// The run's file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The entries the run holds, promoted or not.
    pub fn count(&self) -> usize {
        self.count
    }

    /// The entries not yet promoted.
    pub fn live(&self) -> usize {
        self.live
    }

    /// The length of the run's file.
    pub fn file_len(&self) -> u64 {
        self.len
    }

    /// The SHA-256 that ends the run's file, over its header, fence and
    /// Bloom filter.
    pub fn sum(&self) -> [u8; SUM] {
        self.sum
    }

    /// The promoted bits, one an entry, 64 to a word.
    pub fn dead_words(&self) -> &[u64] {
        &self.dead
    }

    /// Whether the fence and Bloom filter have been read.
    pub fn is_loaded(&self) -> bool {
        self.meta.get().is_some()
    }

    /// The bytes the index keeps in memory for the run.
    pub fn memory(&self) -> usize {
        std::mem::size_of::<Run>()
            + self.path.as_os_str().len()
            + self.meta.get().map_or(0, RunMeta::memory)
            + self.dead.len() * 8
    }

    /// Whether entry `i` has been promoted.
    pub fn is_dead(&self, i: usize) -> bool {
        self.dead[i / 64] >> (i % 64) & 1 == 1
    }

    /// Marks entry `i` promoted.
    pub fn kill(&mut self, i: usize) {
        if !self.is_dead(i) {
            self.dead[i / 64] |= 1 << (i % 64);
            self.live -= 1;
        }
    }

    /// Whether the Bloom filter lets `fp` through, reading it first if
    /// need be.
    pub fn may_hold(&self, fp: u64) -> io::Result<bool> {
        Ok(self.meta()?.may_hold(fp))
    }

    /// Reads block `b` into `buf` and checks it against its digest and the
    /// fence.
    fn read_block<'b>(
        &self,
        m: &RunMeta,
        b: usize,
        buf: &'b mut [u8; BLOCK * ENTRY_BYTES],
    ) -> io::Result<&'b [u8]> {
        let start = b * BLOCK;
        let n = BLOCK.min(self.count - start);
        let bytes = &mut buf[..n * ENTRY_BYTES];
        m.file
            .read_exact_at(bytes, (HEADER + start * ENTRY_BYTES) as u64)
            .map_err(|e| invalid(&self.path, format_args!("block {b}: {e}")))?;
        if block_digest(b, bytes) != m.digests[b] {
            return Err(invalid(&self.path, format_args!("block {b} damaged")));
        }
        Ok(bytes)
    }

    fn decode(&self, bytes: &[u8; ENTRY_BYTES]) -> io::Result<CompactEntry> {
        CompactEntry::from_bytes(bytes).ok_or_else(|| invalid(&self.path, "empty entry"))
    }

    /// Looks `fp` up: the Bloom filter, then the block or blocks the fence
    /// names.
    pub fn find(&self, fp: u64) -> io::Result<Probe> {
        let mut probe = Probe::default();
        let m = self.meta()?;
        if !m.may_hold(fp) {
            return Ok(probe);
        }
        probe.read = true;
        // The fingerprint's entries start in the last block that begins
        // below it, or in the first that begins with it.
        let mut b = m.firsts.partition_point(|&f| f < fp).saturating_sub(1);
        let mut buf = [0u8; BLOCK * ENTRY_BYTES];
        while b < m.firsts.len() && m.firsts[b] <= fp {
            let bytes = self.read_block(m, b, &mut buf)?;
            for (j, raw) in bytes.as_chunks::<ENTRY_BYTES>().0.iter().enumerate() {
                let e = self.decode(raw)?;
                if e.fingerprint() > fp {
                    return Ok(probe);
                }
                if e.fingerprint() == fp {
                    probe.matched = true;
                    let i = b * BLOCK + j;
                    if !self.is_dead(i) {
                        probe.live.push((i, e));
                    }
                }
            }
            b += 1;
        }
        Ok(probe)
    }

    /// Calls `f` with every live entry and its number, in order, reading
    /// the run a block at a time and checking each.
    pub fn for_each_live(&self, mut f: impl FnMut(usize, CompactEntry)) -> io::Result<()> {
        let m = self.meta()?;
        let mut buf = [0u8; BLOCK * ENTRY_BYTES];
        let mut last = 0;
        for b in 0..m.firsts.len() {
            let bytes = self.read_block(m, b, &mut buf)?;
            for (j, raw) in bytes.as_chunks::<ENTRY_BYTES>().0.iter().enumerate() {
                let e = self.decode(raw)?;
                let fp = e.fingerprint();
                if fp < last || (j == 0 && fp != m.firsts[b]) {
                    return Err(invalid(&self.path, format_args!("block {b} out of order")));
                }
                last = fp;
                let i = b * BLOCK + j;
                if !self.is_dead(i) {
                    f(i, e);
                }
            }
        }
        Ok(())
    }

    /// Closes the run and removes its file.
    fn delete(self) {
        let Run { path, meta, .. } = self;
        drop(meta);
        if let Err(e) = fs::remove_file(&path) {
            tracing::warn!(path = %path.display(), error = %e, "cannot remove a spent index run");
        }
    }
}

#[repr(align(64))]
#[derive(Debug, Default)]
struct Slot {
    run: RwLock<Option<Run>>,
    accessed: AtomicBool,
}

impl Slot {
    fn read(&self) -> RwLockReadGuard<'_, Option<Run>> {
        self.run.read().unwrap_or_else(|p| p.into_inner())
    }

    fn write(&self) -> RwLockWriteGuard<'_, Option<Run>> {
        self.run.write().unwrap_or_else(|p| p.into_inner())
    }

    fn touch(&self) {
        // A load first, so a hot shard's line is not written on every hit.
        if !self.accessed.load(Ordering::Relaxed) {
            self.accessed.store(true, Ordering::Relaxed);
        }
    }
}

#[derive(Debug, Default)]
struct SpillState {
    hand: usize,
    seq: u64,
}

#[derive(Debug, Default)]
struct Counters {
    spilled: AtomicU64,
    promoted: AtomicU64,
    block_reads: AtomicU64,
    bloom_false_positives: AtomicU64,
}

/// The tiered index's counters ([`TieredIndex::stats`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TierStats {
    /// Shards with a run on disk.
    pub runs: usize,
    /// Of those, runs named by a snapshot and not looked in since, whose
    /// fence and Bloom filter are not in memory yet.
    pub unloaded: usize,
    /// Entries live in those runs.
    pub spilled: usize,
    /// Entries written to runs from the table, ever.
    pub spilled_total: u64,
    /// Entries promoted from runs back to the table, ever.
    pub promoted: u64,
    /// Lookups that the Bloom filter let through to a block read.
    pub block_reads: u64,
    /// Of those, the ones that found no entry with the fingerprint.
    pub bloom_false_positives: u64,
}

/// What [`TieredIndex::spill_cold`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpillReport {
    /// Shards spilled.
    pub shards: usize,
    /// Entries taken out of the table.
    pub entries: usize,
    /// Shards spared because they had been used since the clock last
    /// passed them.
    pub spared: usize,
    /// Entries left in the table.
    pub resident: usize,
}

/// A [`Table`] whose cold shards spill to sorted runs on disk (module
/// documentation).
#[derive(Debug)]
pub struct TieredIndex {
    table: Table,
    slots: Box<[Slot]>,
    dir: PathBuf,
    spill: Mutex<SpillState>,
    counters: Counters,
}

impl TieredIndex {
    /// A tiered index over `table` that writes its runs to `dir`, which is
    /// created if need be. Runs left in `dir` by an earlier process are
    /// removed, with any index snapshot that named them
    /// ([`super::snapshot`]): to start from a snapshot, use
    /// [`super::snapshot::load`] instead.
    pub fn create(table: Table, dir: impl Into<PathBuf>) -> io::Result<TieredIndex> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        for f in fs::read_dir(&dir)? {
            let f = f?;
            let name = f.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(RUN_PREFIX) && name.ends_with(RUN_EXT)
                || super::snapshot::is_snapshot_file(&name)
            {
                fs::remove_file(f.path())?;
            }
        }
        let runs = (0..table.shards()).map(|_| None).collect();
        Ok(Self::from_parts(table, dir, runs, 0))
    }

    /// A tiered index over `table` with shard `i`'s run `runs[i]`, whose
    /// next run will be numbered above `seq`: how a snapshot is loaded.
    /// Nothing in `dir` is touched.
    pub(super) fn from_parts(
        table: Table,
        dir: PathBuf,
        runs: Vec<Option<Run>>,
        seq: u64,
    ) -> TieredIndex {
        assert_eq!(runs.len(), table.shards(), "a run slot a shard");
        let slots = runs
            .into_iter()
            .map(|run| Slot {
                run: RwLock::new(run),
                accessed: AtomicBool::new(false),
            })
            .collect();
        TieredIndex {
            table,
            slots,
            dir,
            spill: Mutex::new(SpillState { hand: 0, seq }),
            counters: Counters::default(),
        }
    }

    /// The file of shard `shard`'s run, if it has one.
    pub(super) fn run_path(&self, shard: usize) -> Option<PathBuf> {
        self.slots[shard].read().as_ref().map(|r| r.path.clone())
    }

    /// Runs `f` with the last run number used and every shard's run while
    /// nothing in the index can change: no spill runs, and every shard's
    /// run is write-locked, so no operation through the index reaches the
    /// table meanwhile. How a snapshot is written at one point in time.
    pub(super) fn frozen<R>(&self, f: impl FnOnce(u64, &[Option<&Run>]) -> R) -> R {
        let st = self.spill.lock().unwrap_or_else(|p| p.into_inner());
        // In shard order; every other path holds one run lock at a time.
        let guards: Vec<_> = self.slots.iter().map(Slot::write).collect();
        let runs: Vec<Option<&Run>> = guards.iter().map(|g| g.as_ref()).collect();
        f(st.seq, &runs)
    }

    /// The table of resident entries.
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// The directory the runs are written to.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Runs `f` on the table once no entry with fingerprint `fp` is left in
    /// its shard's run, holding the run's read lock so that no spill takes
    /// entries out of the table meanwhile.
    fn with_promoted<R>(&self, fp: u64, f: impl FnOnce(&Table) -> io::Result<R>) -> io::Result<R> {
        let fp = fp.max(1);
        let shard = self.table.shard_of(fp);
        let slot = &self.slots[shard];
        slot.touch();
        let mut f = Some(f);
        loop {
            {
                let run = slot.read();
                // A fingerprint with entries in the table has none live in
                // the run (every operation promotes them all first), so a
                // promoted entry costs no further block read.
                let pending = match run.as_ref() {
                    None => false,
                    Some(_) if !self.table.candidates(fp).is_empty() => false,
                    Some(run) => !self.probe(run, fp)?.live.is_empty(),
                };
                if !pending {
                    return (f.take().expect("runs once"))(&self.table);
                }
            }
            self.promote(shard, fp)?;
        }
    }

    fn probe(&self, run: &Run, fp: u64) -> io::Result<Probe> {
        let probe = run.find(fp)?;
        if probe.read {
            self.counters.block_reads.fetch_add(1, Ordering::Relaxed);
            if !probe.matched {
                self.counters
                    .bloom_false_positives
                    .fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(probe)
    }

    /// Moves every live entry with fingerprint `fp` from the shard's run to
    /// the table, deleting the run if that was its last.
    fn promote(&self, shard: usize, fp: u64) -> io::Result<()> {
        let mut run = self.slots[shard].write();
        let Some(r) = run.as_mut() else {
            return Ok(());
        };
        let probe = r.find(fp)?;
        for &(i, e) in &probe.live {
            r.kill(i);
            self.table.insert_entry(e);
        }
        self.counters
            .promoted
            .fetch_add(probe.live.len() as u64, Ordering::Relaxed);
        if r.live() == 0 {
            run.take().expect("a run").delete();
        }
        Ok(())
    }

    /// The entry for `key`, as [`Table::get`], promoted if it was spilled.
    pub fn get<F, K>(&self, key: &[u8], stored_key: F) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        self.get_fingerprint(fingerprint(key), key, stored_key)
    }

    /// As [`TieredIndex::get`], with `key`'s fingerprint already computed.
    pub fn get_fingerprint<F, K>(
        &self,
        fp: u64,
        key: &[u8],
        stored_key: F,
    ) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        self.with_promoted(fp, |t| t.get_fingerprint(fp, key, stored_key))
    }

    /// Puts `entry` in for `key`, as [`Table::insert`], and returns the
    /// entry it replaced, wherever that was.
    pub fn insert<F, K>(
        &self,
        key: &[u8],
        entry: CompactEntry,
        stored_key: F,
    ) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        self.with_promoted(entry.fingerprint(), |t| t.insert(key, entry, stored_key))
    }

    /// Removes `key`'s entry, as [`Table::remove`], wherever it was.
    pub fn remove<F, K>(&self, key: &[u8], stored_key: F) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        self.remove_fingerprint(fingerprint(key), key, stored_key)
    }

    /// As [`TieredIndex::remove`], with `key`'s fingerprint already
    /// computed.
    pub fn remove_fingerprint<F, K>(
        &self,
        fp: u64,
        key: &[u8],
        stored_key: F,
    ) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        self.with_promoted(fp, |t| t.remove_fingerprint(fp, key, stored_key))
    }

    /// Removes exactly `entry`, as [`Table::remove_entry`], wherever it
    /// was.
    pub fn remove_entry(&self, entry: &CompactEntry) -> io::Result<bool> {
        if entry.is_empty() {
            return Ok(false);
        }
        self.with_promoted(entry.fingerprint(), |t| Ok(t.remove_entry(entry)))
    }

    /// Replaces exactly `old` with `new`, as [`Table::replace_entry`],
    /// wherever `old` was.
    pub fn replace_entry(&self, old: &CompactEntry, new: CompactEntry) -> io::Result<bool> {
        assert_eq!(
            old.fingerprint(),
            new.fingerprint(),
            "a replacement keeps the fingerprint"
        );
        if old.is_empty() {
            return Ok(false);
        }
        self.with_promoted(old.fingerprint(), |t| Ok(t.replace_entry(old, new)))
    }

    /// The entries in the index, resident and spilled.
    pub fn len(&self) -> usize {
        self.slots
            .iter()
            .enumerate()
            .map(|(i, slot)| {
                let run = slot.read();
                self.table.shard_len(i) + run.as_ref().map_or(0, Run::live)
            })
            .sum()
    }

    /// Whether the index holds no entry.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The entries in the table.
    pub fn resident(&self) -> usize {
        self.table.len()
    }

    /// The bytes the index keeps in memory: the table's, and the fence,
    /// Bloom filter and promoted bits of every run.
    pub fn memory(&self) -> usize {
        self.table.memory()
            + std::mem::size_of_val(&*self.slots)
            + self
                .slots
                .iter()
                .map(|s| s.read().as_ref().map_or(0, Run::memory))
                .sum::<usize>()
    }

    /// The index's counters.
    pub fn stats(&self) -> TierStats {
        let (mut runs, mut unloaded, mut spilled) = (0, 0, 0);
        for slot in self.slots.iter() {
            if let Some(r) = slot.read().as_ref() {
                runs += 1;
                unloaded += usize::from(!r.is_loaded());
                spilled += r.live();
            }
        }
        TierStats {
            runs,
            unloaded,
            spilled,
            spilled_total: self.counters.spilled.load(Ordering::Relaxed),
            promoted: self.counters.promoted.load(Ordering::Relaxed),
            block_reads: self.counters.block_reads.load(Ordering::Relaxed),
            bloom_false_positives: self.counters.bloom_false_positives.load(Ordering::Relaxed),
        }
    }

    /// Calls `f` with every entry, resident or spilled, a shard at a time:
    /// nothing is promoted or spilled in a shard while it is visited, so no
    /// entry is seen twice or missed. Spilled entries are read from disk.
    pub fn for_each(&self, mut f: impl FnMut(&CompactEntry)) -> io::Result<()> {
        for (i, slot) in self.slots.iter().enumerate() {
            let run = slot.read();
            self.table.for_each_in(i, &mut f);
            if let Some(r) = run.as_ref() {
                r.for_each_live(|_, e| f(&e))?;
            }
        }
        Ok(())
    }

    /// Removes every entry for which `keep` is false, resident or spilled,
    /// and returns how many went. `keep` sees each entry once; spilled
    /// entries are read from disk and the ones dropped are marked dead.
    pub fn retain(&self, mut keep: impl FnMut(&CompactEntry) -> bool) -> io::Result<usize> {
        let mut gone = 0;
        for (i, slot) in self.slots.iter().enumerate() {
            let mut run = slot.write();
            gone += self.table.retain_in(i, &mut keep);
            if let Some(r) = run.as_mut() {
                let mut drop = Vec::new();
                r.for_each_live(|n, e| {
                    if !keep(&e) {
                        drop.push(n);
                    }
                })?;
                gone += drop.len();
                for n in drop {
                    r.kill(n);
                }
                if r.live() == 0 {
                    run.take().expect("a run").delete();
                }
            }
        }
        Ok(gone)
    }

    /// Writes shard `shard`'s entries, with the live ones of its run, to a
    /// new run and takes them out of the table. Returns how many left the
    /// table.
    pub fn spill_shard(&self, shard: usize) -> io::Result<usize> {
        let mut st = self.spill.lock().unwrap_or_else(|p| p.into_inner());
        self.spill_locked(&mut st, shard)
    }

    fn spill_locked(&self, st: &mut SpillState, shard: usize) -> io::Result<usize> {
        const FROM_TABLE: usize = usize::MAX;
        let slot = &self.slots[shard];
        // The shard and its run as they are, with where each came from.
        let (mut merged, copied): (Vec<(CompactEntry, usize)>, Option<PathBuf>) = {
            let run = slot.read();
            let resident = self.table.shard_entries(shard);
            if resident.is_empty() {
                return Ok(0);
            }
            let mut merged = Vec::with_capacity(resident.len() + run.as_ref().map_or(0, Run::live));
            merged.extend(resident.into_iter().map(|e| (e, FROM_TABLE)));
            if let Some(r) = run.as_ref() {
                r.for_each_live(|i, e| merged.push((e, i)))?;
            }
            (merged, run.as_ref().map(|r| r.path.clone()))
        };
        // The bytes start with the fingerprint, big-endian: sorting by them
        // sorts by fingerprint and makes the order of equal ones fixed.
        merged.sort_unstable_by_key(|(e, _)| e.to_bytes());
        st.seq += 1;
        let path = self.dir.join(run_name(shard, st.seq));
        let mut new = Run::write(&path, merged.len(), merged.iter().map(|&(e, _)| e))?;

        let mut run = slot.write();
        let (taken, at): (Vec<CompactEntry>, Vec<usize>) = merged
            .iter()
            .enumerate()
            .filter(|(_, (_, from))| *from == FROM_TABLE)
            .map(|(n, (e, _))| (*e, n))
            .unzip();
        let gone = self.table.remove_entries(shard, &taken);
        let mut moved = 0usize;
        for (n, there) in at.into_iter().zip(gone) {
            if there {
                moved += 1;
            } else {
                // Replaced or removed since it was copied.
                new.kill(n);
            }
        }
        // The run copied, if it is still there: a promotion that empties a
        // run deletes it, and then every entry copied from it was promoted.
        let old = run.as_ref().filter(|r| Some(&r.path) == copied.as_ref());
        for (n, &(_, from)) in merged.iter().enumerate() {
            if from != FROM_TABLE && old.is_none_or(|old| old.is_dead(from)) {
                // Promoted since it was copied.
                new.kill(n);
            }
        }
        // An operation may have put an entry beside one of these, with its
        // fingerprint, since the copy: hand those back to the table, and
        // with them every other entry with that fingerprint, so that no
        // fingerprint is split between the two.
        let mut back = 0;
        for (n, &(e, _)) in merged.iter().enumerate() {
            if !new.is_dead(n) && !self.table.candidates(e.fingerprint()).is_empty() {
                new.kill(n);
                back += 1;
                self.table.insert_entry(e);
            }
        }
        let old = run.take();
        if new.live() > 0 {
            *run = Some(new);
        } else {
            new.delete();
        }
        drop(run);
        if let Some(old) = old {
            old.delete();
        }
        self.counters
            .spilled
            .fetch_add(moved.saturating_sub(back) as u64, Ordering::Relaxed);
        Ok(moved.saturating_sub(back))
    }

    /// Spills cold shards until the table holds at most `max_resident`
    /// entries, by a clock over the shards: one used since the clock last
    /// passed it is spared, its accessed bit cleared, and one that was not
    /// is spilled. Two turns of the clock at most, so a shard spared on the
    /// first is spilled on the second if the table still holds too many.
    pub fn spill_cold(&self, max_resident: usize) -> io::Result<SpillReport> {
        let mut st = self.spill.lock().unwrap_or_else(|p| p.into_inner());
        let mut report = SpillReport::default();
        let n = self.slots.len();
        let mut resident = self.table.len();
        for _ in 0..2 * n {
            if resident <= max_resident {
                break;
            }
            let shard = st.hand;
            st.hand = (st.hand + 1) % n;
            if self.slots[shard].accessed.swap(false, Ordering::Relaxed) {
                report.spared += 1;
                continue;
            }
            let moved = self.spill_locked(&mut st, shard)?;
            if moved > 0 {
                report.shards += 1;
                report.entries += moved;
            }
            resident = self.table.len();
        }
        report.resident = resident;
        Ok(report)
    }

    /// Checks the table ([`Table::check`]) and every run: its count of live
    /// entries, its order, that each entry is in the shard its fingerprint
    /// names, and that no fingerprint has entries both in the table and
    /// live in a run. Reads every run. For tests and debugging.
    pub fn check(&self) -> Result<(), String> {
        self.table.check()?;
        for (i, slot) in self.slots.iter().enumerate() {
            let run = slot.read();
            let Some(r) = run.as_ref() else {
                continue;
            };
            let dead = r
                .dead
                .iter()
                .map(|w| w.count_ones() as usize)
                .sum::<usize>();
            if r.count - dead != r.live || r.live == 0 {
                return Err(format!(
                    "shard {i}: run counts {} live, {dead} of {} dead",
                    r.live, r.count
                ));
            }
            let mut bad = None;
            r.for_each_live(|n, e| {
                if bad.is_none() {
                    let fp = e.fingerprint();
                    if self.table.shard_of(fp) != i {
                        bad = Some(format!("shard {i}: run entry {n} belongs to another shard"));
                    } else if !self.table.candidates(fp).is_empty() {
                        bad = Some(format!("shard {i}: run entry {n} is also in the table"));
                    } else if !r.may_hold(fp).unwrap_or(false) {
                        bad = Some(format!(
                            "shard {i}: run entry {n} is not in the Bloom filter"
                        ));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
            if let Some(bad) = bad {
                return Err(bad);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;

    use proptest::prelude::*;

    use super::*;
    use crate::store::index::entry::{Expiry, Location};
    use crate::store::segment::tests::TempDir;

    /// The entry for key `id` at version `v`: the location names both, so
    /// a test's "disk" is the location itself.
    fn entry_for(fp: u64, id: u32, v: u32) -> CompactEntry {
        let loc = Location {
            disk: (id % 64) as u8,
            segment: u64::from(id),
            offset: u64::from(v),
        };
        CompactEntry::with_fingerprint(fp, loc, 100 + u64::from(id), Expiry::NEVER).unwrap()
    }

    fn key(id: u32) -> Vec<u8> {
        format!("example.com/{id}").into_bytes()
    }

    fn stored(e: &CompactEntry) -> io::Result<Option<Vec<u8>>> {
        Ok(Some(key(e.location().segment as u32)))
    }

    fn filled(dir: &TempDir, shards: usize, n: u32) -> (TieredIndex, Vec<CompactEntry>) {
        let t = TieredIndex::create(Table::with_shards(shards), &dir.0).unwrap();
        let entries: Vec<_> = (0..n)
            .map(|id| entry_for(fingerprint(&key(id)), id, 0))
            .collect();
        for (id, e) in entries.iter().enumerate() {
            assert_eq!(t.insert(&key(id as u32), *e, stored).unwrap(), None);
        }
        (t, entries)
    }

    fn run_files(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        v.sort();
        v
    }

    fn sorted(n: u64) -> Vec<CompactEntry> {
        // Pairs of colliding fingerprints, some crossing block ends.
        let mut v: Vec<_> = (0..n)
            .map(|i| entry_for(mix(i / 2 + 1) | 1, i as u32, 0))
            .collect();
        v.sort_unstable_by_key(CompactEntry::to_bytes);
        v
    }

    #[test]
    fn spilled_entries_are_found_and_promoted_on_access() {
        let dir = TempDir::new("spill-promote");
        let (t, entries) = filled(&dir, 4, 2000);
        let before = t.memory();
        for i in 0..4 {
            assert!(t.spill_shard(i).unwrap() > 0);
        }
        assert_eq!(t.resident(), 0);
        assert_eq!(t.len(), 2000);
        assert!(!t.is_empty());
        assert_eq!(run_files(&dir.0).len(), 4);
        assert!(t.memory() * 4 < before, "{} against {before}", t.memory());
        let s = t.stats();
        assert_eq!((s.runs, s.spilled, s.spilled_total), (4, 2000, 2000));
        t.check().unwrap();

        // The first lookup promotes, the second finds it resident.
        for (id, e) in entries.iter().enumerate().take(500) {
            assert_eq!(t.get(&key(id as u32), stored).unwrap(), Some(*e));
        }
        assert_eq!(t.resident(), 500);
        let reads = t.stats().block_reads;
        for (id, e) in entries.iter().enumerate().take(500) {
            assert_eq!(t.get(&key(id as u32), stored).unwrap(), Some(*e));
        }
        assert_eq!(t.stats().promoted, 500);
        assert_eq!(
            t.stats().block_reads,
            reads,
            "promoted entries are not read again"
        );
        assert_eq!(t.get(&key(9999), stored).unwrap(), None);
        t.check().unwrap();

        // Every write reaches a spilled entry.
        let e1 = entries[1000].with_expiry(Expiry::from_bits(5));
        assert!(t.replace_entry(&entries[1000], e1).unwrap());
        assert!(t.remove_entry(&entries[1001]).unwrap());
        assert_eq!(t.remove(&key(1002), stored).unwrap(), Some(entries[1002]));
        let e3 = entry_for(entries[1003].fingerprint(), 1003, 7);
        assert_eq!(
            t.insert(&key(1003), e3, stored).unwrap(),
            Some(entries[1003])
        );
        assert!(!t.remove_entry(&CompactEntry::EMPTY).unwrap());
        assert!(
            !t.replace_entry(&CompactEntry::EMPTY, CompactEntry::EMPTY)
                .unwrap()
        );
        assert_eq!(t.len(), 1998);
        t.check().unwrap();

        // Promoting the rest deletes every run.
        for id in 0..2000 {
            t.get(&key(id), stored).unwrap();
        }
        assert_eq!(t.stats().runs, 0);
        assert_eq!(t.resident(), 1998);
        assert!(run_files(&dir.0).is_empty());
        t.check().unwrap();
    }

    #[test]
    fn a_second_spill_merges_with_the_run() {
        let dir = TempDir::new("spill-merge");
        let (t, entries) = filled(&dir, 1, 1000);
        assert_eq!(t.spill_shard(0).unwrap(), 1000);
        assert_eq!(t.spill_shard(0).unwrap(), 0, "nothing resident");
        for id in 0..300 {
            t.get(&key(id), stored).unwrap();
        }
        for id in 1000..1100 {
            let e = entry_for(fingerprint(&key(id)), id, 0);
            t.insert(&key(id), e, stored).unwrap();
        }
        assert_eq!(t.spill_shard(0).unwrap(), 400);
        assert_eq!(run_files(&dir.0).len(), 1, "the old run is gone");
        assert_eq!(t.stats().spilled, 1100);
        let mut all = HashSet::new();
        t.for_each(|e| {
            assert!(all.insert(*e));
        })
        .unwrap();
        assert_eq!(all.len(), 1100);
        assert!(entries.iter().all(|e| all.contains(e)));
        t.check().unwrap();
    }

    #[test]
    fn runs_reopen_lazily_and_refuse_damage() {
        let dir = TempDir::new("spill-open");
        fs::create_dir_all(&dir.0).unwrap();
        let path = dir.0.join("run-00000-0000000001.efr");
        let entries = sorted(1000);
        let run = Run::write(&path, entries.len(), entries.iter().copied()).unwrap();
        assert!(
            Run::write(&path, 1, entries.iter().copied()).is_err(),
            "never overwrites"
        );
        let opened = Run::open(&path).unwrap();
        assert_eq!(opened.path(), path);
        assert_eq!((opened.count(), opened.live()), (1000, 1000));
        assert_eq!(opened.memory(), run.memory());
        for e in &entries {
            let p = opened.find(e.fingerprint()).unwrap();
            assert!(p.read && p.matched);
            let want: Vec<_> = entries
                .iter()
                .enumerate()
                .filter(|(_, o)| o.fingerprint() == e.fingerprint())
                .map(|(i, o)| (i, *o))
                .collect();
            assert_eq!(p.live, want);
        }
        let mut seen = Vec::new();
        opened.for_each_live(|_, e| seen.push(e)).unwrap();
        assert_eq!(seen, entries);

        let bytes = fs::read(&path).unwrap();
        let entries_end = HEADER + 1000 * ENTRY_BYTES;
        // Every byte of the header, fence, Bloom filter and sum is checked
        // on open.
        for i in (0..HEADER).chain(entries_end..bytes.len()) {
            let mut b = bytes.clone();
            b[i] ^= 0x10;
            fs::write(&path, &b).unwrap();
            assert!(Run::open(&path).is_err(), "byte {i}");
        }
        for cut in [0, 7, HEADER, bytes.len() - 1] {
            fs::write(&path, &bytes[..cut]).unwrap();
            assert!(Run::open(&path).is_err(), "cut at {cut}");
        }
        // An entry is checked when its block is read.
        let mut b = bytes.clone();
        b[HEADER + 70 * ENTRY_BYTES + 9] ^= 0x01;
        fs::write(&path, &b).unwrap();
        let damaged = Run::open(&path).unwrap();
        let e = damaged.find(entries[70].fingerprint()).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        assert!(e.to_string().contains("block 1 damaged"), "{e}");
        assert!(damaged.find(entries[0].fingerprint()).is_ok());
        assert!(damaged.for_each_live(|_, _| {}).is_err());
        // A file cut inside its entries is refused by its length.
        fs::write(&path, &bytes[..entries_end - 1]).unwrap();
        assert!(Run::open(&path).is_err());
        fs::write(&path, b"EFRUN\0\0\x02").unwrap();
        assert!(Run::open(&path).is_err());
    }

    #[test]
    fn header_fields_out_of_range_are_refused() {
        let dir = TempDir::new("spill-header");
        fs::create_dir_all(&dir.0).unwrap();
        let path = dir.0.join("run.efr");
        let entries = sorted(10);
        Run::write(&path, 10, entries.iter().copied()).unwrap();
        let bytes = fs::read(&path).unwrap();
        // Each with its sum recomputed, so only the check of the field
        // refuses it.
        let reseal = |mut b: Vec<u8>| {
            let n = b.len();
            let mut h = Sha256::new();
            h.update(&b[..HEADER]);
            h.update(&b[HEADER + 10 * ENTRY_BYTES..n - SUM]);
            b[n - SUM..].copy_from_slice(&h.finalize());
            b
        };
        assert!(Run::open(&path).is_ok());
        fs::write(&path, reseal(bytes.clone())).unwrap();
        assert!(Run::open(&path).is_ok(), "resealing alone changes nothing");
        for (at, value) in [(8, 0u64), (8, u64::MAX), (16, 0), (16, u64::MAX / 4)] {
            let mut b = bytes.clone();
            b[at..at + 8].copy_from_slice(&value.to_be_bytes());
            fs::write(&path, reseal(b)).unwrap();
            assert!(Run::open(&path).is_err(), "field at {at} = {value}");
        }
        for (at, value) in [(24, 0u32), (24, MAX_HASHES + 1), (28, 32)] {
            let mut b = bytes.clone();
            b[at..at + 4].copy_from_slice(&value.to_be_bytes());
            fs::write(&path, reseal(b)).unwrap();
            assert!(Run::open(&path).is_err(), "field at {at} = {value}");
        }
        // A fence out of order, or naming fingerprint 0.
        let fence = HEADER + 10 * ENTRY_BYTES;
        let mut b = bytes.clone();
        b[fence..fence + 8].copy_from_slice(&0u64.to_be_bytes());
        fs::write(&path, reseal(b)).unwrap();
        assert!(Run::open(&path).is_err());
        let path2 = dir.0.join("run2.efr");
        let many = sorted(200);
        Run::write(&path2, 200, many.iter().copied()).unwrap();
        let mut b = fs::read(&path2).unwrap();
        let fence = HEADER + 200 * ENTRY_BYTES;
        b[fence + FENCE_BYTES..fence + FENCE_BYTES + 8].copy_from_slice(&1u64.to_be_bytes());
        let n = b.len();
        let mut h = Sha256::new();
        h.update(&b[..HEADER]);
        h.update(&b[fence..n - SUM]);
        b[n - SUM..].copy_from_slice(&h.finalize());
        fs::write(&path2, &b).unwrap();
        assert!(Run::open(&path2).is_err());
    }

    #[test]
    fn a_damaged_run_fails_lookups_in_its_shard_only() {
        let dir = TempDir::new("spill-damage");
        let (t, _) = filled(&dir, 2, 400);
        t.spill_shard(0).unwrap();
        let path = run_files(&dir.0).pop().unwrap();
        let mut b = fs::read(&path).unwrap();
        for i in HEADER..HEADER + 10 * BLOCK * ENTRY_BYTES {
            if i < b.len() {
                b[i] ^= 0x55;
            }
        }
        fs::write(&path, &b).unwrap();
        let (mut failed, mut found) = (0, 0);
        for id in 0..400 {
            match t.get(&key(id), stored) {
                Err(e) => {
                    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
                    assert_eq!(t.table().shard_of(fingerprint(&key(id))), 0);
                    failed += 1;
                }
                Ok(got) => {
                    assert!(got.is_some());
                    found += 1;
                }
            }
        }
        assert!(
            failed > 100 && found > 100,
            "{failed} failed, {found} found"
        );
        assert!(t.for_each(|_| {}).is_err());
        assert!(t.retain(|_| true).is_err());
        assert!(t.check().is_err());
        // A shard with nothing resident has nothing to spill: the damaged
        // run is not read.
        assert_eq!(t.spill_shard(0).unwrap(), 0);
        // The other shard is untouched by it.
        let other = (6000..)
            .find(|&id| t.table().shard_of(fingerprint(&key(id))) == 1)
            .unwrap();
        let e = entry_for(fingerprint(&key(other)), other, 0);
        assert_eq!(t.insert(&key(other), e, stored).unwrap(), None);
        assert_eq!(t.get(&key(other), stored).unwrap(), Some(e));
    }

    #[test]
    fn the_bloom_filter_keeps_misses_off_the_disk() {
        let dir = TempDir::new("spill-bloom");
        let (t, _) = filled(&dir, 1, 50_000);
        t.spill_shard(0).unwrap();
        let s = t.stats();
        assert_eq!(s.block_reads, 0);
        for id in 1_000_000..1_100_000 {
            assert_eq!(t.get(&key(id), stored).unwrap(), None);
        }
        let s = t.stats();
        assert_eq!(s.block_reads, s.bloom_false_positives);
        // 0.82% expected; 1.2% is more than five standard deviations over.
        assert!(s.bloom_false_positives < 1_200, "{s:?}");
        assert!(s.bloom_false_positives > 400, "{s:?}");
    }

    #[test]
    fn a_spilled_entry_costs_under_two_bytes_of_memory() {
        let dir = TempDir::new("spill-memory");
        let (t, _) = filled(&dir, 8, 100_000);
        let resident = t.memory();
        assert!(resident > 100_000 * 22);
        for i in 0..8 {
            t.spill_shard(i).unwrap();
        }
        let spilled = t.memory() - std::mem::size_of_val(&*t.slots) - std::mem::size_of::<Table>();
        assert!(
            spilled < 100_000 * 2,
            "{spilled} bytes for 100,000 spilled entries"
        );
        assert_eq!(
            t.table().slots(),
            0,
            "the emptied shards gave their arrays back"
        );
    }

    #[test]
    fn cold_shards_spill_and_used_ones_are_spared() {
        let dir = TempDir::new("spill-cold");
        let (t, _) = filled(&dir, 8, 4000);
        assert_eq!(
            t.spill_cold(usize::MAX).unwrap(),
            SpillReport {
                resident: 4000,
                ..SpillReport::default()
            }
        );
        // Every shard was just used: the first turn spares them all, the
        // second spills the first one it meets.
        let r = t.spill_cold(3999).unwrap();
        assert_eq!((r.spared, r.shards), (8, 1));
        assert!(t.table().shard_len(0) == 0 && t.table().shard_len(1) > 0);
        // Use shards 3 and 6.
        let by_shard = |s: usize| {
            (0..4000)
                .find(|&id| t.table().shard_of(fingerprint(&key(id))) == s)
                .unwrap()
        };
        t.get(&key(by_shard(3)), stored).unwrap();
        t.get(&key(by_shard(6)), stored).unwrap();
        let keep = t.table().shard_len(3) + t.table().shard_len(6);
        let r = t.spill_cold(keep).unwrap();
        assert_eq!((r.spared, r.shards, r.resident), (2, 5, keep));
        for s in 0..8 {
            assert_eq!(t.table().shard_len(s) > 0, s == 3 || s == 6, "shard {s}");
        }
        assert_eq!(t.len(), 4000);
        // Nothing to spare any more: all of it goes.
        let r = t.spill_cold(0).unwrap();
        assert_eq!((r.resident, r.shards), (0, 2));
        t.check().unwrap();
    }

    #[test]
    fn retain_reaches_spilled_entries() {
        let dir = TempDir::new("spill-retain");
        let (t, entries) = filled(&dir, 4, 1000);
        t.spill_shard(0).unwrap();
        t.spill_shard(1).unwrap();
        let odd = |e: &CompactEntry| e.location().segment % 2 == 1;
        assert_eq!(t.retain(odd).unwrap(), 500);
        assert_eq!(t.len(), 500);
        for (id, e) in entries.iter().enumerate() {
            let want = (id % 2 == 1).then_some(*e);
            assert_eq!(t.get(&key(id as u32), stored).unwrap(), want);
        }
        t.check().unwrap();
        t.spill_shard(2).unwrap();
        assert_eq!(t.retain(|_| false).unwrap(), 500);
        assert!(t.is_empty());
        assert!(run_files(&dir.0).is_empty());
    }

    #[test]
    fn create_removes_runs_left_behind() {
        let dir = TempDir::new("spill-create");
        let (t, _) = filled(&dir, 2, 100);
        t.spill_shard(0).unwrap();
        fs::write(dir.0.join("index.snap"), b"other").unwrap();
        drop(t);
        let t = TieredIndex::create(Table::with_shards(2), &dir.0).unwrap();
        assert_eq!(t.dir(), dir.0);
        assert_eq!(run_files(&dir.0), vec![dir.0.join("index.snap")]);
        assert!(t.is_empty());
    }

    #[test]
    fn spills_race_with_writers_and_readers() {
        let dir = TempDir::new("spill-race");
        let t = Arc::new(TieredIndex::create(Table::with_shards(8), &dir.0).unwrap());
        let threads = 4u32;
        let per = 3000u32;
        let handles: Vec<_> = (0..threads)
            .map(|th| {
                let t = t.clone();
                std::thread::spawn(move || {
                    let mut mine = HashMap::new();
                    for round in 0..3u32 {
                        for i in 0..per {
                            let id = th * per + i;
                            // Keys of different threads collide, so a
                            // spill meets newcomers beside what it copied.
                            let fp = fingerprint(format!("fold {}", id % 1500).as_bytes());
                            match (i + round) % 5 {
                                0..=2 => {
                                    let e = entry_for(fp, id, round);
                                    let old = t.insert(&key(id), e, stored).unwrap();
                                    assert_eq!(old, mine.insert(id, e));
                                }
                                3 => {
                                    let got = t.remove_fingerprint(fp, &key(id), stored).unwrap();
                                    assert_eq!(got, mine.remove(&id));
                                }
                                _ => {
                                    let got = t.get_fingerprint(fp, &key(id), stored).unwrap();
                                    assert_eq!(got, mine.get(&id).copied());
                                }
                            }
                        }
                    }
                    mine
                })
            })
            .collect();
        // The spiller runs until every writer is done, so its spills meet
        // their work however the threads are scheduled.
        let writing = Arc::new(AtomicBool::new(true));
        let spiller = {
            let (t, writing) = (t.clone(), writing.clone());
            std::thread::spawn(move || {
                let mut i = 0;
                while writing.load(Ordering::Relaxed) {
                    t.spill_shard(i % 8).unwrap();
                    if i % 20 == 0 {
                        t.spill_cold(1000).unwrap();
                    }
                    i += 1;
                }
            })
        };
        let mut want: HashSet<CompactEntry> = HashSet::new();
        for h in handles {
            want.extend(h.join().unwrap().into_values());
        }
        writing.store(false, Ordering::Relaxed);
        spiller.join().unwrap();
        let s = t.stats();
        assert!(s.spilled_total > 0 && s.promoted > 0, "{s:?}");
        let mut all = HashSet::new();
        t.for_each(|e| {
            assert!(all.insert(*e), "{e:?} twice");
        })
        .unwrap();
        assert_eq!(all, want);
        assert_eq!(t.len(), want.len());
        t.check().unwrap();
    }

    #[derive(Clone, Debug)]
    enum Op {
        Insert(u32),
        Remove(u32),
        Get(u32),
        RemoveEntry(u32),
        Touch(u32),
        Retain(u32),
        Spill(usize),
        SpillCold(u16),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            6 => (0..96u32).prop_map(Op::Insert),
            3 => (0..96u32).prop_map(Op::Remove),
            3 => (0..96u32).prop_map(Op::Get),
            1 => (0..96u32).prop_map(Op::RemoveEntry),
            1 => (0..96u32).prop_map(Op::Touch),
            1 => (2..5u32).prop_map(Op::Retain),
            2 => (0..8usize).prop_map(Op::Spill),
            1 => any::<u16>().prop_map(Op::SpillCold),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(96))]

        /// The tiered index against a HashMap of key to entry, with
        /// fingerprints folded onto a few values so that keys collide and
        /// a promotion brings several entries back at once.
        #[test]
        fn matches_a_hash_map(
            ops in prop::collection::vec(op(), 1..250),
            folds in 1..40u32,
            shards in 0..9usize,
        ) {
            let dir = TempDir::new("spill-prop");
            let t = TieredIndex::create(Table::with_shards(shards), &dir.0).unwrap();
            let mut model: HashMap<u32, CompactEntry> = HashMap::new();
            let fp = |id: u32| fingerprint(format!("fold {}", id % folds).as_bytes());
            let mut version = 0u32;
            for op in ops {
                version += 1;
                match op {
                    Op::Insert(id) => {
                        let e = entry_for(fp(id), id, version);
                        let old = t.insert(&key(id), e, stored).unwrap();
                        prop_assert_eq!(old, model.insert(id, e));
                    }
                    Op::Remove(id) => {
                        let got = t.remove_fingerprint(fp(id), &key(id), stored).unwrap();
                        prop_assert_eq!(got, model.remove(&id));
                    }
                    Op::Get(id) => {
                        let got = t.get_fingerprint(fp(id), &key(id), stored).unwrap();
                        prop_assert_eq!(got, model.get(&id).copied());
                    }
                    Op::RemoveEntry(id) => {
                        let e = model.get(&id).copied().unwrap_or(entry_for(fp(id), id, 0));
                        prop_assert_eq!(t.remove_entry(&e).unwrap(), model.remove(&id).is_some());
                    }
                    Op::Touch(id) => {
                        let old = model.get(&id).copied().unwrap_or(entry_for(fp(id), id, 0));
                        let new = old.with_expiry(Expiry::from_bits(version as u16));
                        let there = model.contains_key(&id);
                        prop_assert_eq!(t.replace_entry(&old, new).unwrap(), there);
                        if there {
                            model.insert(id, new);
                        }
                    }
                    Op::Retain(m) => {
                        let keep = |e: &CompactEntry| !(e.location().segment as u32).is_multiple_of(m);
                        let before = model.len();
                        model.retain(|_, e| keep(e));
                        prop_assert_eq!(t.retain(keep).unwrap(), before - model.len());
                    }
                    Op::Spill(s) => {
                        let s = s % t.table().shards();
                        let resident = t.table().shard_len(s);
                        prop_assert_eq!(t.spill_shard(s).unwrap(), resident);
                        prop_assert_eq!(t.table().shard_len(s), 0);
                    }
                    Op::SpillCold(n) => {
                        let r = t.spill_cold(usize::from(n % 64)).unwrap();
                        prop_assert_eq!(r.resident, t.resident());
                    }
                }
                prop_assert_eq!(t.len(), model.len());
                t.check().map_err(TestCaseError::fail)?;
            }
            let mut all = HashSet::new();
            t.for_each(|e| { all.insert(*e); }).unwrap();
            let want: HashSet<_> = model.values().copied().collect();
            prop_assert_eq!(all, want);
            for id in 0..96 {
                let got = t.get_fingerprint(fp(id), &key(id), stored).unwrap();
                prop_assert_eq!(got, model.get(&id).copied());
            }
            // Runs on disk are exactly the runs the index holds.
            prop_assert_eq!(run_files(&dir.0).len(), t.stats().runs);
        }
    }
}
