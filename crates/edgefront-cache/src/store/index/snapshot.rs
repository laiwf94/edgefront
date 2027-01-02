//! The tiered index's snapshot: `tier.snap` in the index's directory,
//! written on a clean shutdown so the next start has the index back without
//! reading a record or rehashing an entry.
//!
//! ```text
//! header     magic 8 "EFTSN\0\0\x01", shards u32, flags u32 (0),
//!            epoch u64, run seq u64
//! directory  per shard: slots u64, entries u64, run seq u64 (0: no run),
//!            run count u64, run file length u64, run sum 32 bytes,
//!            section digest 32 bytes
//! sum        32 bytes SHA-256 of header and directory
//! sections   per shard, in order: its slot array, slots × 20 bytes
//!            (CompactEntry::to_bytes, the empty slot as zeros), then
//!            run count / 64 rounded up × u64, the run's promoted bits
//! ```
//!
//! Integers are big-endian. A section's digest is the SHA-256 of its shard
//! number (u32) and its bytes, so a damaged or misplaced section is caught.
//!
//! **Writing** ([`write`]) freezes the index ([`TieredIndex::frozen`]): no
//! spill runs and every shard's run is write-locked, so the snapshot is of
//! one point in time. The sections are encoded and written by several
//! threads at once with positioned writes, then the header, and the file is
//! synced and renamed into place.
//!
//! **Loading** ([`load`]) reads the file with plain positioned reads, no
//! memory map, so a damaged or short file is an error and never a fault.
//! Several threads read the sections at once, a chunk at a time, each
//! checking its section's digest and putting the slot array into the table
//! as it is ([`Table::install_shard`], which checks that the array is a
//! valid shard in one pass). A run is not read at all: only its file's
//! length is checked, and it comes back as [`Run::lazy`], holding its
//! promoted bits, so its fence and Bloom filter are read the first time a
//! lookup reaches its shard. The snapshot is removed once read, whether it
//! loaded or not, since the index changes from then on; runs it does not
//! name are removed once it has loaded.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use sha2::{Digest, Sha256};

use super::entry::{CompactEntry, ENTRY_BYTES};
use super::spill::{Run, TieredIndex, parse_run_name, run_name};
use super::table::{MAX_SHARDS, Table};

/// The snapshot's file name, in the index's directory.
pub const FILE: &str = "tier.snap";
const TEMP: &str = "tier.snap.tmp";
const MAGIC: &[u8; 8] = b"EFTSN\0\0\x01";
const HEADER: usize = 32;
const DIR_BYTES: usize = 5 * 8 + 32 + 32;
const SUM: usize = 32;

/// Slots encoded or decoded at a time: 1.25 MiB of file.
const CHUNK: usize = 1 << 16;

/// The most threads a snapshot is read or written with.
const MAX_THREADS: usize = 16;

/// Whether `name` is a snapshot file, or one being written.
pub(super) fn is_snapshot_file(name: &str) -> bool {
    name == FILE || name == TEMP
}

fn invalid(what: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("index snapshot: {what}"),
    )
}

/// What a snapshot held, or wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapshotStats {
    /// Shards.
    pub shards: usize,
    /// Entries in the table.
    pub resident: usize,
    /// Shards with a run.
    pub runs: usize,
    /// Entries live in those runs.
    pub spilled: usize,
    /// The snapshot file's length.
    pub bytes: u64,
}

/// An index loaded from its snapshot.
#[derive(Debug)]
pub struct Loaded {
    /// The index, its runs not read yet.
    pub index: TieredIndex,
    /// The epoch given to [`write`]: the one the entries' expiry buckets
    /// count from.
    pub epoch: u64,
    /// What the snapshot held.
    pub stats: SnapshotStats,
}

/// The fixed part of the file before the directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Header {
    shards: u32,
    flags: u32,
    epoch: u64,
    seq: u64,
}

impl Header {
    fn to_bytes(self) -> [u8; HEADER] {
        let mut b = [0u8; HEADER];
        b[..8].copy_from_slice(MAGIC);
        b[8..12].copy_from_slice(&self.shards.to_be_bytes());
        b[12..16].copy_from_slice(&self.flags.to_be_bytes());
        b[16..24].copy_from_slice(&self.epoch.to_be_bytes());
        b[24..32].copy_from_slice(&self.seq.to_be_bytes());
        b
    }

    fn from_bytes(b: &[u8; HEADER]) -> io::Result<Header> {
        if &b[..8] != MAGIC {
            return Err(invalid("not an index snapshot"));
        }
        Ok(Header {
            shards: u32::from_be_bytes(b[8..12].try_into().expect("4 bytes")),
            flags: u32::from_be_bytes(b[12..16].try_into().expect("4 bytes")),
            epoch: u64::from_be_bytes(b[16..24].try_into().expect("8 bytes")),
            seq: u64::from_be_bytes(b[24..32].try_into().expect("8 bytes")),
        })
    }
}

/// One shard's line of the directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct DirEntry {
    slots: u64,
    len: u64,
    run_seq: u64,
    run_count: u64,
    run_len: u64,
    run_sum: [u8; 32],
    digest: [u8; 32],
}

impl DirEntry {
    fn to_bytes(self) -> [u8; DIR_BYTES] {
        let mut b = [0u8; DIR_BYTES];
        for (i, v) in [
            self.slots,
            self.len,
            self.run_seq,
            self.run_count,
            self.run_len,
        ]
        .into_iter()
        .enumerate()
        {
            b[i * 8..i * 8 + 8].copy_from_slice(&v.to_be_bytes());
        }
        b[40..72].copy_from_slice(&self.run_sum);
        b[72..].copy_from_slice(&self.digest);
        b
    }

    fn from_bytes(b: &[u8; DIR_BYTES]) -> DirEntry {
        let u = |i: usize| u64::from_be_bytes(b[i * 8..i * 8 + 8].try_into().expect("8 bytes"));
        DirEntry {
            slots: u(0),
            len: u(1),
            run_seq: u(2),
            run_count: u(3),
            run_len: u(4),
            run_sum: b[40..72].try_into().expect("32 bytes"),
            digest: b[72..].try_into().expect("32 bytes"),
        }
    }

    /// The section's length: the slot array and the promoted bits. `None`
    /// if it overflows.
    fn section_len(&self) -> Option<u64> {
        self.slots
            .checked_mul(ENTRY_BYTES as u64)?
            .checked_add(self.run_count.div_ceil(64).checked_mul(8)?)
    }
}

/// The header, the directory and their sum.
fn seal(header: Header, dir: &[DirEntry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + dir.len() * DIR_BYTES + SUM);
    out.extend_from_slice(&header.to_bytes());
    for d in dir {
        out.extend_from_slice(&d.to_bytes());
    }
    let sum = Sha256::digest(&out);
    out.extend_from_slice(&sum);
    out
}

fn section_hasher(shard: usize) -> Sha256 {
    let mut h = Sha256::new();
    h.update((shard as u32).to_be_bytes());
    h
}

fn threads(shards: usize) -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(shards)
        .clamp(1, MAX_THREADS)
}

/// Runs `work` on every shard from `0..shards`, spread over a few threads,
/// and returns its results by shard, or the first error.
fn per_shard<T: Send>(
    shards: usize,
    work: impl Fn(usize) -> io::Result<T> + Sync,
) -> io::Result<Vec<T>> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let out: Mutex<Vec<Option<T>>> = Mutex::new((0..shards).map(|_| None).collect());
    let error: Mutex<Option<io::Error>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..threads(shards) {
            s.spawn(|| {
                while !failed.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= shards {
                        break;
                    }
                    match work(i) {
                        Ok(v) => out.lock().unwrap_or_else(|p| p.into_inner())[i] = Some(v),
                        Err(e) => {
                            failed.store(true, Ordering::Relaxed);
                            error
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .get_or_insert(e);
                        }
                    }
                }
            });
        }
    });
    if let Some(e) = error.into_inner().unwrap_or_else(|p| p.into_inner()) {
        return Err(e);
    }
    Ok(out
        .into_inner()
        .unwrap_or_else(|p| p.into_inner())
        .into_iter()
        .map(|v| v.expect("every shard done"))
        .collect())
}

/// Writes `index`'s snapshot to [`FILE`] in its directory, replacing any,
/// with `epoch`, the time its entries' expiry buckets count from, for the
/// loader. The index is frozen while it is written (module documentation).
pub fn write(index: &TieredIndex, epoch: u64) -> io::Result<SnapshotStats> {
    let dir_path = index.dir().to_owned();
    let temp = dir_path.join(TEMP);
    let stats = index.frozen(|seq, runs| write_frozen(index, runs, seq, epoch, &temp));
    let stats = match stats {
        Ok(s) => s,
        Err(e) => {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
    };
    fs::rename(&temp, dir_path.join(FILE))?;
    File::open(&dir_path)?.sync_all()?;
    Ok(stats)
}

fn write_frozen(
    index: &TieredIndex,
    runs: &[Option<&Run>],
    seq: u64,
    epoch: u64,
    temp: &Path,
) -> io::Result<SnapshotStats> {
    let table = index.table();
    let shards = table.shards();
    let mut stats = SnapshotStats {
        shards,
        ..SnapshotStats::default()
    };
    // The directory, less the digests, and where each section goes.
    let mut dir = Vec::with_capacity(shards);
    let mut at = Vec::with_capacity(shards);
    let mut offset = (HEADER + shards * DIR_BYTES + SUM) as u64;
    for (i, run) in runs.iter().enumerate() {
        let (slots, len) =
            table.with_shard_slots(i, |s| (s.len(), s.iter().filter(|e| !e.is_empty()).count()));
        let mut d = DirEntry {
            slots: slots as u64,
            len: len as u64,
            ..DirEntry::default()
        };
        stats.resident += len;
        if let Some(r) = run {
            let name = r.path().file_name().and_then(|n| n.to_str());
            let named = name
                .and_then(parse_run_name)
                .filter(|&(shard, _)| shard == i);
            let Some((_, run_seq)) = named else {
                return Err(invalid(format_args!(
                    "shard {i}'s run {} is not named as its run",
                    r.path().display()
                )));
            };
            d.run_seq = run_seq;
            d.run_count = r.count() as u64;
            d.run_len = r.file_len();
            d.run_sum = r.sum();
            stats.runs += 1;
            stats.spilled += r.live();
        }
        at.push(offset);
        offset += d.section_len().expect("a section in memory fits");
        dir.push(d);
    }
    stats.bytes = offset;

    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(temp)?;
    file.set_len(offset)?;
    let digests = per_shard(shards, |i| {
        let mut h = section_hasher(i);
        let mut buf = Vec::with_capacity(CHUNK * ENTRY_BYTES);
        let mut pos = at[i];
        let mut flush = |buf: &mut Vec<u8>, h: &mut Sha256| -> io::Result<()> {
            h.update(&buf[..]);
            file.write_all_at(buf, pos)?;
            pos += buf.len() as u64;
            buf.clear();
            Ok(())
        };
        // The array is copied a chunk at a time under the shard's read
        // lock, which nothing else wants while the index is frozen.
        table.with_shard_slots(i, |slots| -> io::Result<()> {
            // Only a change through the bare table could do this.
            if slots.len() as u64 != dir[i].slots {
                return Err(invalid(format_args!(
                    "shard {i} changed while it was written"
                )));
            }
            for chunk in slots.chunks(CHUNK) {
                for e in chunk {
                    buf.extend_from_slice(&e.to_bytes());
                }
                flush(&mut buf, &mut h)?;
            }
            Ok(())
        })?;
        if let Some(r) = runs[i] {
            for w in r.dead_words() {
                buf.extend_from_slice(&w.to_be_bytes());
            }
            flush(&mut buf, &mut h)?;
        }
        Ok(<[u8; 32]>::from(h.finalize()))
    })?;
    for (d, digest) in dir.iter_mut().zip(digests) {
        d.digest = digest;
    }
    let header = Header {
        shards: shards as u32,
        flags: 0,
        epoch,
        seq,
    };
    file.write_all_at(&seal(header, &dir), 0)?;
    file.sync_all()?;
    Ok(stats)
}

/// Loads the index snapshot in `dir` (module documentation). `NotFound` if
/// there is none; `InvalidData` if it is damaged in any way or a run it
/// names is gone or changed in length. Either way the snapshot is removed,
/// and the caller builds the index again ([`TieredIndex::create`], which
/// removes the runs).
pub fn load(dir: impl Into<PathBuf>) -> io::Result<Loaded> {
    let dir = dir.into();
    let path = dir.join(FILE);
    let file = File::open(&path)?;
    let loaded = load_from(&file, &dir);
    drop(file);
    let removed = fs::remove_file(&path);
    let loaded = loaded?;
    removed?;
    // Whatever the snapshot does not name is left from after it was
    // written, or from before.
    for f in fs::read_dir(&dir)? {
        let f = f?;
        let name = f.file_name();
        let name = name.to_string_lossy();
        let stale = match parse_run_name(&name) {
            Some((shard, _)) => {
                shard >= loaded.stats.shards
                    || loaded.index.run_path(shard).is_none_or(|p| p != f.path())
            }
            None => name == TEMP,
        };
        if stale {
            fs::remove_file(f.path())?;
        }
    }
    Ok(loaded)
}

fn load_from(file: &File, dir: &Path) -> io::Result<Loaded> {
    let file_len = file.metadata()?.len();
    let mut head = [0u8; HEADER];
    file.read_exact_at(&mut head, 0)
        .map_err(|_| invalid("shorter than its header"))?;
    let header = Header::from_bytes(&head)?;
    let shards = header.shards as usize;
    if header.flags != 0 || shards == 0 || shards > MAX_SHARDS || !shards.is_power_of_two() {
        return Err(invalid("header out of range"));
    }
    let meta_len = HEADER + shards * DIR_BYTES + SUM;
    if file_len < meta_len as u64 {
        return Err(invalid("shorter than its directory"));
    }
    let mut meta = vec![0u8; meta_len];
    file.read_exact_at(&mut meta, 0)?;
    let (body, sum) = meta.split_at(meta_len - SUM);
    if Sha256::digest(body)[..] != *sum {
        return Err(invalid("header or directory damaged"));
    }
    let dir_entries: Vec<DirEntry> = body[HEADER..]
        .as_chunks::<DIR_BYTES>()
        .0
        .iter()
        .map(DirEntry::from_bytes)
        .collect();
    let mut at = Vec::with_capacity(shards);
    let mut offset = meta_len as u64;
    for (i, d) in dir_entries.iter().enumerate() {
        let no_run = DirEntry {
            slots: d.slots,
            len: d.len,
            digest: d.digest,
            ..DirEntry::default()
        };
        let fits = usize::try_from(d.slots).is_ok() && usize::try_from(d.run_count).is_ok();
        if !fits
            || d.run_seq > header.seq
            || (d.run_seq == 0 && *d != no_run)
            || (d.run_seq != 0 && d.run_count == 0)
        {
            return Err(invalid(format_args!("shard {i}: directory out of range")));
        }
        at.push(offset);
        offset = d
            .section_len()
            .and_then(|l| offset.checked_add(l))
            .ok_or_else(|| invalid(format_args!("shard {i}: directory out of range")))?;
    }
    if offset != file_len {
        return Err(invalid(format_args!(
            "{file_len} bytes, its directory says {offset}"
        )));
    }

    let table = Table::with_shards(shards);
    debug_assert_eq!(table.shards(), shards);
    let runs = per_shard(shards, |i| {
        let d = &dir_entries[i];
        let slots = d.slots as usize;
        let mut h = section_hasher(i);
        let mut array = Vec::with_capacity(slots);
        let mut buf = vec![0u8; CHUNK.min(slots.max(1)) * ENTRY_BYTES];
        let mut pos = at[i];
        let mut left = slots;
        // An all-zero slot is empty; one with only its fingerprint zero is
        // nothing the writer wrote.
        let mut stray = false;
        while left > 0 {
            let n = left.min(CHUNK);
            let bytes = &mut buf[..n * ENTRY_BYTES];
            file.read_exact_at(bytes, pos)?;
            h.update(&bytes[..]);
            array.extend(bytes.as_chunks::<ENTRY_BYTES>().0.iter().map(|b| {
                CompactEntry::from_bytes(b).unwrap_or_else(|| {
                    stray |= b.iter().any(|&x| x != 0);
                    CompactEntry::EMPTY
                })
            }));
            pos += bytes.len() as u64;
            left -= n;
        }
        let mut dead = vec![0u8; d.run_count.div_ceil(64) as usize * 8];
        file.read_exact_at(&mut dead, pos)?;
        h.update(&dead);
        if h.finalize()[..] != d.digest {
            return Err(invalid(format_args!("shard {i}: section damaged")));
        }
        if stray {
            return Err(invalid(format_args!(
                "shard {i}: an empty slot is not zero"
            )));
        }
        let len = table.install_shard(i, array).map_err(invalid)?;
        if len as u64 != d.len {
            return Err(invalid(format_args!(
                "shard {i}: {len} entries, its directory says {}",
                d.len
            )));
        }
        if d.run_seq == 0 {
            return Ok(None);
        }
        let path = dir.join(run_name(i, d.run_seq));
        let on_disk = fs::metadata(&path)
            .map_err(|e| invalid(format_args!("shard {i}: run {}: {e}", path.display())))?
            .len();
        if on_disk != d.run_len {
            return Err(invalid(format_args!(
                "shard {i}: run {} is {on_disk} bytes, not {}",
                path.display(),
                d.run_len
            )));
        }
        let dead = dead
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&w| u64::from_be_bytes(w))
            .collect();
        Run::lazy(&path, d.run_count as usize, d.run_len, d.run_sum, dead)
            .map(Some)
            .map_err(|e| invalid(format_args!("shard {i}: {e}")))
    })?;
    let stats = SnapshotStats {
        shards,
        resident: table.len(),
        runs: runs.iter().flatten().count(),
        spilled: runs.iter().flatten().map(Run::live).sum(),
        bytes: file_len,
    };
    Ok(Loaded {
        index: TieredIndex::from_parts(table, dir.to_owned(), runs, header.seq),
        epoch: header.epoch,
        stats,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;

    use super::*;
    use crate::store::index::entry::{Expiry, Location, fingerprint};
    use crate::store::segment::tests::TempDir;

    /// The entry for key `id` at version `v`: the location names both.
    fn entry_for(id: u32, v: u32) -> CompactEntry {
        let loc = Location {
            disk: (id % 64) as u8,
            segment: u64::from(id),
            offset: u64::from(v),
        };
        CompactEntry::new(&key(id), loc, 100 + u64::from(id), Expiry::NEVER).unwrap()
    }

    fn key(id: u32) -> Vec<u8> {
        format!("example.com/{id}").into_bytes()
    }

    fn stored(e: &CompactEntry) -> io::Result<Option<Vec<u8>>> {
        Ok(Some(key(e.location().segment as u32)))
    }

    fn filled(dir: &TempDir, shards: usize, ids: std::ops::Range<u32>) -> TieredIndex {
        let t = TieredIndex::create(Table::with_shards(shards), &dir.0).unwrap();
        for id in ids {
            assert_eq!(t.insert(&key(id), entry_for(id, 0), stored).unwrap(), None);
        }
        t
    }

    fn entries(t: &TieredIndex) -> HashSet<CompactEntry> {
        let mut all = HashSet::new();
        t.for_each(|e| assert!(all.insert(*e), "{e:?} twice"))
            .unwrap();
        all
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// An index of 8 shards, 4 of them spilled, some spilled entries
    /// promoted and changed, some removed wherever they were.
    fn mixed(dir: &TempDir) -> TieredIndex {
        let t = filled(dir, 8, 0..4_000);
        for shard in [1, 2, 5, 6] {
            assert!(t.spill_shard(shard).unwrap() > 0);
        }
        for id in (0..4_000).step_by(7) {
            // Promoted, then changed in the table.
            let e = t.get(&key(id), stored).unwrap().unwrap();
            assert!(t.replace_entry(&e, entry_for(id, 1)).unwrap());
        }
        for id in (3..4_000).step_by(11) {
            // Removed, from a run or the table.
            assert!(t.remove(&key(id), stored).unwrap().is_some());
        }
        t.check().unwrap();
        t
    }

    #[test]
    fn a_snapshot_brings_the_index_back_with_its_runs_unread() {
        let dir = TempDir::new("tier-snap");
        let t = mixed(&dir);
        let before = entries(&t);
        let (len, resident, runs) = (t.len(), t.resident(), t.stats().runs);
        assert_eq!(runs, 4);
        let slots = t.table().slots();
        let written = write(&t, 1_234).unwrap();
        assert_eq!(
            (
                written.shards,
                written.resident,
                written.runs,
                written.spilled
            ),
            (8, resident, 4, len - resident)
        );
        assert_eq!(fs::metadata(dir.0.join(FILE)).unwrap().len(), written.bytes);
        drop(t);

        let loaded = load(&dir.0).unwrap();
        assert_eq!(loaded.epoch, 1_234);
        assert_eq!(loaded.stats, written);
        let t = loaded.index;
        assert!(!dir.0.join(FILE).exists(), "a loaded snapshot is removed");
        assert_eq!((t.len(), t.resident()), (len, resident));
        assert_eq!(
            t.table().slots(),
            slots,
            "the arrays come back as they were"
        );
        let s = t.stats();
        assert_eq!((s.runs, s.unloaded, s.spilled), (4, 4, len - resident));
        assert_eq!(s.block_reads, 0);

        // A lookup in one spilled shard reads that shard's run alone.
        let id = (0..4_000)
            .find(|&id| {
                id % 7 != 0 && id % 11 != 3 && t.table().shard_of(fingerprint(&key(id))) == 5
            })
            .unwrap();
        assert_eq!(t.get(&key(id), stored).unwrap(), Some(entry_for(id, 0)));
        assert_eq!(t.stats().unloaded, 3);

        // Every entry is there once, promoted and removed ones included.
        assert_eq!(entries(&t), before);
        t.check().unwrap();
        for id in 0..4_000 {
            let want = if id % 11 == 3 {
                None
            } else if id % 7 == 0 {
                Some(entry_for(id, 1))
            } else {
                Some(entry_for(id, 0))
            };
            assert_eq!(t.get(&key(id), stored).unwrap(), want, "key {id}");
        }
        t.check().unwrap();
    }

    #[test]
    fn a_loaded_index_spills_again_without_reusing_a_run_name() {
        let dir = TempDir::new("tier-snap-again");
        let t = mixed(&dir);
        write(&t, 0).unwrap();
        drop(t);
        let t = load(&dir.0).unwrap().index;
        for id in 4_000..5_000 {
            t.insert(&key(id), entry_for(id, 0), stored).unwrap();
        }
        // Every shard, the ones with runs merging their unread runs.
        for shard in 0..8 {
            t.spill_shard(shard).unwrap();
        }
        assert_eq!(t.resident(), 0);
        assert_eq!(t.stats().runs, 8);
        assert_eq!(files(&dir.0).len(), 8, "{:?}", files(&dir.0));
        t.check().unwrap();
        let want = 5_000 - (3..4_000).step_by(11).count();
        assert_eq!(t.len(), want);
        assert_eq!(entries(&t).len(), want);

        // And round trips again, all of it spilled.
        write(&t, 9).unwrap();
        drop(t);
        let loaded = load(&dir.0).unwrap();
        assert_eq!(loaded.stats.resident, 0);
        assert_eq!(loaded.stats.spilled, want);
        assert_eq!(loaded.index.len(), want);
        loaded.index.check().unwrap();
    }

    #[test]
    fn load_removes_runs_the_snapshot_does_not_name() {
        let dir = TempDir::new("tier-snap-stale");
        let t = mixed(&dir);
        write(&t, 0).unwrap();
        // A spill after the snapshot: its run is not named, and the run it
        // replaced must stay for the snapshot.
        let after = t.dir().join(run_name(3, 999));
        fs::write(&after, b"left over").unwrap();
        let beyond = t.dir().join(run_name(70, 1));
        fs::write(&beyond, b"another index's").unwrap();
        fs::write(t.dir().join(TEMP), b"half written").unwrap();
        fs::write(t.dir().join("other.txt"), b"not the index's").unwrap();
        drop(t);
        let t = load(&dir.0).unwrap().index;
        assert!(!after.exists());
        assert!(!beyond.exists());
        assert!(!dir.0.join(TEMP).exists());
        assert!(dir.0.join("other.txt").exists());
        assert_eq!(files(&dir.0).len(), 5);
        t.check().unwrap();
    }

    #[test]
    fn an_empty_index_and_a_missing_snapshot() {
        let dir = TempDir::new("tier-snap-empty");
        assert_eq!(
            load(&dir.0).unwrap_err().kind(),
            io::ErrorKind::NotFound,
            "no directory"
        );
        let t = TieredIndex::create(Table::with_shards(1), &dir.0).unwrap();
        assert_eq!(load(&dir.0).unwrap_err().kind(), io::ErrorKind::NotFound);
        let s = write(&t, 5).unwrap();
        assert_eq!(s.bytes as usize, HEADER + DIR_BYTES + SUM);
        let loaded = load(&dir.0).unwrap();
        assert!(loaded.index.is_empty());
        assert_eq!(loaded.index.table().shards(), 1);
        // A snapshot is read once.
        assert_eq!(load(&dir.0).unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn create_removes_a_snapshot_with_its_runs() {
        let dir = TempDir::new("tier-snap-create");
        let t = mixed(&dir);
        write(&t, 0).unwrap();
        drop(t);
        let t = TieredIndex::create(Table::with_shards(8), &dir.0).unwrap();
        assert!(t.is_empty());
        assert!(files(&dir.0).is_empty());
    }

    /// A small snapshot with a run, and its bytes.
    fn small(dir: &TempDir) -> Vec<u8> {
        let t = filled(dir, 2, 0..300);
        t.spill_shard(1).unwrap();
        let id = (0..300)
            .find(|&id| t.table().shard_of(fingerprint(&key(id))) == 1)
            .unwrap();
        t.get(&key(id), stored).unwrap();
        write(&t, 7).unwrap();
        fs::read(dir.0.join(FILE)).unwrap()
    }

    fn load_bytes(dir: &TempDir, bytes: &[u8]) -> io::Result<Loaded> {
        fs::write(dir.0.join(FILE), bytes).unwrap();
        let r = load(&dir.0);
        assert!(!dir.0.join(FILE).exists(), "a snapshot is read once");
        r
    }

    fn refused(dir: &TempDir, bytes: &[u8], what: &str) {
        let e = load_bytes(dir, bytes).expect_err(what);
        assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{what}: {e}");
    }

    #[test]
    fn every_damage_is_refused() {
        let dir = TempDir::new("tier-snap-damage");
        let bytes = small(&dir);
        for i in 0..bytes.len() {
            let mut b = bytes.clone();
            b[i] ^= 0x10;
            refused(&dir, &b, &format!("byte {i}"));
        }
        for cut in [0, 8, HEADER, HEADER + 1, bytes.len() - 1] {
            refused(&dir, &bytes[..cut], &format!("cut at {cut}"));
        }
        let mut long = bytes.clone();
        long.push(0);
        refused(&dir, &long, "a byte too many");
        // The bytes unchanged still load.
        load_bytes(&dir, &bytes).unwrap().index.check().unwrap();
    }

    /// The snapshot's parts, to change and seal again.
    struct Parts {
        header: Header,
        dir: Vec<DirEntry>,
        sections: Vec<Vec<u8>>,
    }

    impl Parts {
        fn of(bytes: &[u8]) -> Parts {
            let header = Header::from_bytes(bytes[..HEADER].try_into().unwrap()).unwrap();
            let n = header.shards as usize;
            let dir: Vec<DirEntry> = bytes[HEADER..HEADER + n * DIR_BYTES]
                .as_chunks::<DIR_BYTES>()
                .0
                .iter()
                .map(DirEntry::from_bytes)
                .collect();
            let mut at = HEADER + n * DIR_BYTES + SUM;
            let sections = dir
                .iter()
                .map(|d| {
                    let len = d.section_len().unwrap() as usize;
                    at += len;
                    bytes[at - len..at].to_vec()
                })
                .collect();
            Parts {
                header,
                dir,
                sections,
            }
        }

        /// The file, every digest and the sum made right again.
        fn seal(mut self) -> Vec<u8> {
            for (i, (d, s)) in self.dir.iter_mut().zip(&self.sections).enumerate() {
                let mut h = section_hasher(i);
                h.update(s);
                d.digest = h.finalize().into();
            }
            let mut out = seal(self.header, &self.dir);
            for s in &self.sections {
                out.extend_from_slice(s);
            }
            out
        }
    }

    /// What a case is called and how it changes the snapshot.
    type Case<'a> = (&'static str, Box<dyn Fn(&mut Parts) + 'a>);

    #[test]
    fn resealed_fields_out_of_range_are_refused() {
        let dir = TempDir::new("tier-snap-reseal");
        let bytes = small(&dir);
        assert_eq!(
            Parts::of(&bytes).seal(),
            bytes,
            "resealing alone changes nothing"
        );
        let run = |p: &Parts| p.dir[1].run_seq;
        assert_ne!(run(&Parts::of(&bytes)), 0);
        let cases: Vec<Case> = vec![
            ("three shards", Box::new(|p| p.header.shards = 3)),
            ("no shards", Box::new(|p| p.header.shards = 0)),
            ("flags", Box::new(|p| p.header.flags = 1)),
            (
                "a run numbered past the last",
                Box::new(|p| p.header.seq = run(p) - 1),
            ),
            (
                "a run's fields without a run",
                Box::new(|p| p.dir[0].run_count = 5),
            ),
            (
                "a run with no entries",
                Box::new(|p| p.dir[1].run_count = 0),
            ),
            (
                "an entry count that does not match",
                Box::new(|p| p.dir[0].len += 1),
            ),
            (
                "a slot count that overflows",
                Box::new(|p| p.dir[0].slots = u64::MAX / 4),
            ),
            (
                "a run of another length",
                Box::new(|p| p.dir[1].run_len += 1),
            ),
            (
                "a missing run",
                Box::new(|p| {
                    p.dir[1].run_seq += 1;
                    p.header.seq += 1;
                }),
            ),
            (
                "shards swapped",
                Box::new(|p| {
                    p.dir.swap(0, 1);
                    p.sections.swap(0, 1);
                }),
            ),
            (
                "an empty slot that is not zero",
                Box::new(|p| {
                    let s = &mut p.sections[0];
                    let at = s
                        .chunks(ENTRY_BYTES)
                        .position(|c| c.iter().all(|&b| b == 0))
                        .unwrap();
                    s[at * ENTRY_BYTES + 19] = 1;
                }),
            ),
            (
                "an entry moved out of Robin Hood order",
                Box::new(|p| {
                    let s = &mut p.sections[0];
                    let chunks: Vec<Vec<u8>> = s.chunks(ENTRY_BYTES).map(<[u8]>::to_vec).collect();
                    let full = chunks.iter().position(|c| c[0] != 0).unwrap();
                    let empty = (full + 1..chunks.len())
                        .chain(0..full)
                        .find(|&i| chunks[i].iter().all(|&b| b == 0))
                        .unwrap();
                    // Past an empty slot, its search never finds it.
                    let to = (empty + 1) % chunks.len();
                    let to = if chunks[to][0] == 0 { to } else { empty };
                    let (a, b) = (full * ENTRY_BYTES, to * ENTRY_BYTES);
                    let moved = s[a..a + ENTRY_BYTES].to_vec();
                    s[a..a + ENTRY_BYTES].fill(0);
                    s[b..b + ENTRY_BYTES].copy_from_slice(&moved);
                }),
            ),
            (
                "promoted bits past the run's end",
                Box::new(|p| {
                    let s = &mut p.sections[1];
                    let n = s.len();
                    s[n - 8] |= 0x80;
                }),
            ),
            (
                "every run entry promoted",
                Box::new(|p| {
                    let count = p.dir[1].run_count as usize;
                    let s = &mut p.sections[1];
                    let n = s.len();
                    let words = count.div_ceil(64);
                    for w in 0..words {
                        let bits = if w + 1 == words && !count.is_multiple_of(64) {
                            (1u64 << (count % 64)) - 1
                        } else {
                            u64::MAX
                        };
                        let at = n - words * 8 + w * 8;
                        s[at..at + 8].copy_from_slice(&bits.to_be_bytes());
                    }
                }),
            ),
        ];
        for (what, change) in cases {
            let mut p = Parts::of(&bytes);
            change(&mut p);
            refused(&dir, &p.seal(), what);
        }
        load_bytes(&dir, &bytes).unwrap().index.check().unwrap();
    }

    #[test]
    fn a_run_changed_after_loading_fails_only_its_shard() {
        let dir = TempDir::new("tier-snap-swap");
        let t = filled(&dir, 2, 0..600);
        t.spill_shard(0).unwrap();
        t.spill_shard(1).unwrap();
        write(&t, 0).unwrap();
        let run0 = t.run_path(0).unwrap();
        drop(t);
        let t = load(&dir.0).unwrap().index;
        // Another run of the same length in shard 0's place.
        let mut bytes = fs::read(&run0).unwrap();
        let n = bytes.len();
        bytes[n - 1] ^= 1;
        fs::write(&run0, &bytes).unwrap();
        let in_shard = |s: usize| {
            (0..600u32)
                .find(|&id| t.table().shard_of(fingerprint(&key(id))) == s)
                .unwrap()
        };
        let e = t.get(&key(in_shard(0)), stored).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{e}");
        assert_eq!(
            t.get(&key(in_shard(1)), stored).unwrap(),
            Some(entry_for(in_shard(1), 0))
        );
    }

    #[test]
    fn a_run_removed_after_loading_fails_its_lookups() {
        let dir = TempDir::new("tier-snap-gone");
        let t = filled(&dir, 1, 0..100);
        t.spill_shard(0).unwrap();
        write(&t, 0).unwrap();
        let run = t.run_path(0).unwrap();
        drop(t);
        let t = load(&dir.0).unwrap().index;
        fs::remove_file(&run).unwrap();
        assert_eq!(
            t.get(&key(1), stored).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(t.check().is_err());
    }

    #[test]
    fn a_snapshot_written_under_writers_is_one_point_in_time() {
        let dir = TempDir::new("tier-snap-live");
        let t = Arc::new(filled(&dir, 16, 0..20_000));
        for shard in (0..16).step_by(3) {
            t.spill_shard(shard).unwrap();
        }
        let first = entries(&t);
        let stop = Arc::new(AtomicBool::new(false));
        let writers: Vec<_> = (0..4u32)
            .map(|w| {
                let (t, stop) = (t.clone(), stop.clone());
                std::thread::spawn(move || {
                    let mut id = 100_000 + w * 100_000;
                    while !stop.load(Ordering::Relaxed) {
                        t.insert(&key(id), entry_for(id, 0), stored).unwrap();
                        // Keys of the first set, promoted and written.
                        let old = id % 20_000;
                        t.insert(&key(old), entry_for(old, 0), stored).unwrap();
                        id += 1;
                    }
                    id
                })
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&t, 0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        stop.store(true, Ordering::Relaxed);
        for w in writers {
            w.join().unwrap();
        }
        let last = entries(&t);
        let dir2 = TempDir::new("tier-snap-live-copy");
        fs::create_dir_all(&dir2.0).unwrap();
        for f in files(&dir.0) {
            fs::copy(dir.0.join(&f), dir2.0.join(&f)).unwrap();
        }
        let loaded = load(&dir2.0).unwrap().index;
        loaded.check().unwrap();
        let mid = entries(&loaded);
        assert!(mid.is_superset(&first));
        assert!(mid.is_subset(&last));
        // The writers add keys in order: what the snapshot holds of each
        // writer's keys has no gap.
        for w in 0..4u32 {
            let base = 100_000 + w * 100_000;
            let got = mid
                .iter()
                .map(|e| e.location().segment as u32)
                .filter(|&id| (base..base + 100_000).contains(&id))
                .count() as u32;
            for id in base..base + got {
                assert!(mid.contains(&entry_for(id, 0)), "writer {w} key {id}");
            }
        }
    }
}
