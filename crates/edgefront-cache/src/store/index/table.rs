//! The index table: compact entries ([`CompactEntry`]) in open-addressing
//! shards, each behind its own lock.
//!
//! **Shards.** The top bits of an entry's fingerprint pick its shard, so
//! threads working on different keys rarely meet on a lock, and a shard's
//! read lock lets lookups run side by side. Each lock sits on a cache line
//! of its own.
//!
//! **Slots.** A shard is one array of 20-byte entries, a power of two long,
//! probed linearly from the slot the low bits of the fingerprint name, in
//! Robin Hood order: an entry further from its home slot takes the place of
//! one nearer to its own, so every run of entries stays sorted by home slot.
//! A search for a fingerprint stops at the first empty slot or the first
//! entry nearer its home than the search is to its own, which keeps misses
//! short at a high load. A removal shifts the entries after it back by one
//! rather than leave a tombstone. Nothing but the entries is stored: no
//! control bytes and no keys, so a shard costs 20 bytes a slot, 23 to 46
//! bytes an entry between its fullest ([`MAX_LOAD`]) and just after it
//! doubles.
//!
//! **Resize in place.** A shard that would pass [`MAX_LOAD`] doubles its
//! array where it is (the allocator grows it, without a second table beside
//! it) and moves each entry to its slot under the new mask inside that one
//! array. A bitmap of one bit a slot marks the entries already moved: they
//! form a valid table among themselves, in which an entry not yet moved
//! counts as an empty slot, so an entry being moved is inserted into that
//! table, and one not yet moved that it lands on is lifted out and moved in
//! turn. When every entry has moved, the table is whole again. The bitmap is
//! the only memory the resize needs beyond the array itself.
//!
//! **Collisions.** Two keys may share a fingerprint, so a lookup copies the
//! entries with the fingerprint out of the shard and confirms each by the
//! key in its record ([`resolve_fingerprint`]) with the shard unlocked: the
//! record read may go to disk. An insert or removal that decided on those
//! candidates then takes the write lock and checks that they are still the
//! shard's candidates for the fingerprint; if another thread changed them
//! in between, it reads them again.

use std::io;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use super::entry::{CompactEntry, fingerprint, resolve_fingerprint};

/// The most a shard is filled before it doubles: seven slots in eight.
pub const MAX_LOAD: (usize, usize) = (7, 8);

/// The fewest slots a shard holds once it holds anything.
pub const MIN_SLOTS: usize = 16;

/// The shards a table has by default.
pub const DEFAULT_SHARDS: usize = 64;

/// The most shards a table may have.
pub const MAX_SHARDS: usize = 1 << 16;

/// One shard's open-addressing array.
#[derive(Debug, Default)]
pub struct Shard {
    slots: Vec<CompactEntry>,
    len: usize,
}

impl Shard {
    fn mask(&self) -> usize {
        self.slots.len().wrapping_sub(1)
    }

    fn home(&self, fp: u64) -> usize {
        fp as usize & self.mask()
    }

    /// How far `pos` is past the home slot of the entry there.
    fn distance(&self, pos: usize, entry: &CompactEntry) -> usize {
        pos.wrapping_sub(self.home(entry.fingerprint())) & self.mask()
    }

    /// The entries in the shard.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the shard holds no entry.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The shard's slots.
    pub fn slots(&self) -> usize {
        self.slots.len()
    }

    /// Calls `f` with every entry whose fingerprint is `fp`, in slot order.
    fn each_candidate(&self, fp: u64, mut f: impl FnMut(usize, &CompactEntry)) {
        if self.slots.is_empty() {
            return;
        }
        let mask = self.mask();
        let mut pos = self.home(fp);
        for d in 0..=mask {
            let e = &self.slots[pos];
            if e.is_empty() || self.distance(pos, e) < d {
                return;
            }
            if e.may_be(fp) {
                f(pos, e);
            }
            pos = (pos + 1) & mask;
        }
    }

    /// The slot that holds exactly `entry`, if any.
    fn find_exact(&self, entry: &CompactEntry) -> Option<usize> {
        let mut found = None;
        self.each_candidate(entry.fingerprint(), |pos, e| {
            if found.is_none() && e == entry {
                found = Some(pos);
            }
        });
        found
    }

    /// Whether `seen` holds the shard's candidates for `fp`, in any order.
    fn same_candidates(&self, fp: u64, seen: &Candidates) -> bool {
        let mut now = Candidates::default();
        self.each_candidate(fp, |_, e| now.push(*e));
        now.len() == seen.len() && now.iter().all(|e| seen.iter().any(|s| s == e))
    }

    /// Grows the array to at least `slots` slots, a power of two.
    fn grow_to(&mut self, slots: usize) {
        let slots = slots.max(MIN_SLOTS).next_power_of_two();
        while self.slots.len() < slots {
            if self.slots.is_empty() {
                self.slots = vec![CompactEntry::EMPTY; MIN_SLOTS];
            } else {
                self.double();
            }
        }
    }

    /// Whether one more entry would pass [`MAX_LOAD`].
    fn full(&self) -> bool {
        (self.len + 1) * MAX_LOAD.1 > self.slots.len() * MAX_LOAD.0
    }

    /// Doubles the array in place and moves every entry to its slot under
    /// the new mask (module documentation, "Resize in place").
    fn double(&mut self) {
        let old = self.slots.len();
        self.slots.reserve_exact(old);
        self.slots.resize(old * 2, CompactEntry::EMPTY);
        let mut moved = vec![0u64; (old * 2).div_ceil(64)];
        let is_moved = |m: &[u64], pos: usize| m[pos / 64] >> (pos % 64) & 1 == 1;
        let mask = self.mask();
        for start in 0..old {
            if self.slots[start].is_empty() || is_moved(&moved, start) {
                continue;
            }
            let mut carry = std::mem::take(&mut self.slots[start]);
            // Insert `carry` among the moved entries, an unmoved one
            // counting as an empty slot.
            let mut pos = self.home(carry.fingerprint());
            let mut d = 0;
            loop {
                let here = self.slots[pos];
                if here.is_empty() || !is_moved(&moved, pos) {
                    self.slots[pos] = carry;
                    moved[pos / 64] |= 1 << (pos % 64);
                    if here.is_empty() {
                        break;
                    }
                    // An unmoved entry was here: move it next.
                    carry = here;
                    pos = self.home(carry.fingerprint());
                    d = 0;
                    continue;
                }
                let hd = self.distance(pos, &here);
                if hd < d {
                    self.slots[pos] = carry;
                    carry = here;
                    d = hd;
                }
                pos = (pos + 1) & mask;
                d += 1;
            }
        }
    }

    /// Adds `entry`, which must not be empty, beside any entry with its
    /// fingerprint, growing the array if it would pass [`MAX_LOAD`].
    fn insert(&mut self, entry: CompactEntry) {
        debug_assert!(!entry.is_empty());
        if self.slots.is_empty() || self.full() {
            self.grow_to(self.slots.len() * 2);
        }
        let mask = self.mask();
        let mut carry = entry;
        let mut pos = self.home(carry.fingerprint());
        let mut d = 0;
        loop {
            let here = self.slots[pos];
            if here.is_empty() {
                self.slots[pos] = carry;
                self.len += 1;
                return;
            }
            let hd = self.distance(pos, &here);
            if hd < d {
                self.slots[pos] = carry;
                carry = here;
                d = hd;
            }
            pos = (pos + 1) & mask;
            d += 1;
        }
    }

    /// Moves the entries into the smallest array that holds them within
    /// [`MAX_LOAD`], or frees the array when there are none, if that is at
    /// least four times smaller than the one there now. The new array is
    /// built beside the old one, which is freed after: a shrink follows a
    /// spill that has just emptied most of the shard.
    fn shrink(&mut self) {
        let want = if self.len == 0 {
            0
        } else {
            (self.len * MAX_LOAD.1)
                .div_ceil(MAX_LOAD.0)
                .max(MIN_SLOTS)
                .next_power_of_two()
        };
        if want * 4 > self.slots.len() {
            return;
        }
        let old = std::mem::take(&mut self.slots);
        self.len = 0;
        if want > 0 {
            self.slots = vec![CompactEntry::EMPTY; want];
            for e in old.into_iter().filter(|e| !e.is_empty()) {
                self.insert(e);
            }
        }
    }

    /// Removes the entry at `pos`, shifting the run after it back.
    fn remove_at(&mut self, mut pos: usize) -> CompactEntry {
        let removed = self.slots[pos];
        let mask = self.mask();
        loop {
            let next = (pos + 1) & mask;
            let e = self.slots[next];
            if e.is_empty() || self.distance(next, &e) == 0 {
                self.slots[pos] = CompactEntry::EMPTY;
                break;
            }
            self.slots[pos] = e;
            pos = next;
        }
        self.len -= 1;
        removed
    }

    /// Checks the shard's invariants: every entry is in Robin Hood order
    /// with no empty slot between it and its home, which makes it reachable
    /// by a search, the count is right and the load is within
    /// [`MAX_LOAD`]. For tests and debugging.
    pub fn check(&self) -> Result<(), String> {
        let n = self.slots.len();
        if n != 0 && !n.is_power_of_two() {
            return Err(format!("{n} slots, not a power of two"));
        }
        let mut count = 0;
        for (pos, e) in self.slots.iter().enumerate() {
            if e.is_empty() {
                continue;
            }
            count += 1;
            let d = self.distance(pos, e);
            // Every slot from home to here is full and no nearer its own
            // home than this entry is to its at that point, less one a step.
            for back in 1..=d {
                let p = pos.wrapping_sub(back) & self.mask();
                let o = &self.slots[p];
                if o.is_empty() {
                    return Err(format!("slot {pos}: empty slot {p} in its probe run"));
                }
                if self.distance(p, o) < d - back {
                    return Err(format!("slot {pos}: slot {p} out of Robin Hood order"));
                }
            }
        }
        if count != self.len {
            return Err(format!("{count} entries, counted {}", self.len));
        }
        if n != 0 && self.len * MAX_LOAD.1 > n * MAX_LOAD.0 {
            return Err(format!("{} entries in {n} slots", self.len));
        }
        Ok(())
    }
}

impl Shard {
    /// The shard whose array is `slots`, as [`Table::with_shard_slots`]
    /// gave it, if it holds: a power of two long (or empty), within
    /// [`MAX_LOAD`], with every entry reachable in Robin Hood order and in
    /// the shard `in_shard` accepts. One pass, where [`Shard::check`]
    /// walks back over each entry's probe run: an entry `d` past its home
    /// needs only the slot before it full and at least `d - 1` past its
    /// own, and by induction back along the run that is the whole rule.
    fn from_slots(
        slots: Vec<CompactEntry>,
        in_shard: impl Fn(u64) -> bool,
    ) -> Result<Shard, String> {
        let n = slots.len();
        if n != 0 && !n.is_power_of_two() {
            return Err(format!("{n} slots, not a power of two"));
        }
        let shard = Shard { slots, len: 0 };
        let mut len = 0;
        for (pos, e) in shard.slots.iter().enumerate() {
            if e.is_empty() {
                continue;
            }
            len += 1;
            if !in_shard(e.fingerprint()) {
                return Err(format!("slot {pos} belongs to another shard"));
            }
            let d = shard.distance(pos, e);
            if d == 0 {
                continue;
            }
            let p = pos.wrapping_sub(1) & shard.mask();
            let o = &shard.slots[p];
            if o.is_empty() {
                return Err(format!("slot {pos}: empty slot {p} in its probe run"));
            }
            if shard.distance(p, o) + 1 < d {
                return Err(format!("slot {pos}: slot {p} out of Robin Hood order"));
            }
        }
        if len * MAX_LOAD.1 > n * MAX_LOAD.0 {
            return Err(format!("{len} entries in {n} slots"));
        }
        Ok(Shard { len, ..shard })
    }
}

/// The entries that share a fingerprint, copied out of a shard: inline for
/// the usual one or two, so a lookup does not allocate.
#[derive(Clone, Debug, Default)]
pub struct Candidates {
    inline: [CompactEntry; 2],
    len: usize,
    more: Vec<CompactEntry>,
}

impl Candidates {
    fn push(&mut self, e: CompactEntry) {
        if self.len < self.inline.len() {
            self.inline[self.len] = e;
        } else {
            self.more.push(e);
        }
        self.len += 1;
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The entries, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = &CompactEntry> {
        self.inline[..self.len.min(2)]
            .iter()
            .chain(self.more.iter())
    }
}

#[repr(align(64))]
#[derive(Debug, Default)]
struct Padded(RwLock<Shard>);

/// The index table: [`CompactEntry`]s in sharded open-addressing arrays
/// (module documentation).
#[derive(Debug)]
pub struct Table {
    shards: Box<[Padded]>,
    shift: u32,
}

impl Default for Table {
    fn default() -> Self {
        Table::new()
    }
}

impl Table {
    /// A table with [`DEFAULT_SHARDS`] shards.
    pub fn new() -> Table {
        Table::with_shards(DEFAULT_SHARDS)
    }

    /// A table with `shards` shards: a power of two from 1 to
    /// [`MAX_SHARDS`], or the nearest one.
    pub fn with_shards(shards: usize) -> Table {
        let shards = shards.clamp(1, MAX_SHARDS).next_power_of_two();
        Table {
            shards: (0..shards).map(|_| Padded::default()).collect(),
            shift: 64 - shards.trailing_zeros(),
        }
    }

    /// The number of shards.
    pub fn shards(&self) -> usize {
        self.shards.len()
    }

    /// The shard `fp` falls in.
    pub fn shard_of(&self, fp: u64) -> usize {
        // Shifting a u64 by 64 is out of range; one shard takes them all.
        fp.checked_shr(self.shift).unwrap_or(0) as usize
    }

    fn read(&self, shard: usize) -> RwLockReadGuard<'_, Shard> {
        self.shards[shard]
            .0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write(&self, shard: usize) -> RwLockWriteGuard<'_, Shard> {
        self.shards[shard]
            .0
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Grows the shards so that `additional` more entries, spread by
    /// fingerprint, fit without a resize in all likelihood: each shard gets
    /// room for its share plus four standard deviations.
    pub fn reserve(&self, additional: usize) {
        let share = additional as f64 / self.shards.len() as f64;
        let share = (share + 4.0 * share.sqrt()).ceil() as usize;
        for i in 0..self.shards.len() {
            let mut shard = self.write(i);
            let want = shard.len + share;
            let slots = (want * MAX_LOAD.1).div_ceil(MAX_LOAD.0);
            if want > 0 && slots > shard.slots.len() {
                shard.grow_to(slots);
            }
        }
    }

    /// The entries in the table.
    pub fn len(&self) -> usize {
        (0..self.shards.len()).map(|i| self.read(i).len).sum()
    }

    /// Whether the table holds no entry.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The slots in all the shards.
    pub fn slots(&self) -> usize {
        (0..self.shards.len()).map(|i| self.read(i).slots()).sum()
    }

    /// The bytes the table takes: itself, the shards' locks and their slot
    /// arrays.
    pub fn memory(&self) -> usize {
        std::mem::size_of::<Table>()
            + self.shards.len() * std::mem::size_of::<Padded>()
            + self.slots() * std::mem::size_of::<CompactEntry>()
    }

    /// Copies out the entries whose fingerprint is `fp`.
    pub fn candidates(&self, fp: u64) -> Candidates {
        let fp = fp.max(1);
        let mut out = Candidates::default();
        self.read(self.shard_of(fp))
            .each_candidate(fp, |_, e| out.push(*e));
        out
    }

    /// The entry for `key`, confirmed by `stored_key` (as in
    /// [`resolve_fingerprint`]), which runs with no lock held.
    pub fn get<F, K>(&self, key: &[u8], stored_key: F) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        self.get_fingerprint(fingerprint(key), key, stored_key)
    }

    /// As [`Table::get`], with `key`'s fingerprint already computed.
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
        let candidates = self.candidates(fp);
        Ok(resolve_fingerprint(fp, key, candidates.iter(), stored_key)?
            .entry
            .copied())
    }

    /// Puts `entry` in for `key`: it replaces the entry whose record holds
    /// `key`, which it returns, or is added beside any others with its
    /// fingerprint. `entry` carries `key`'s fingerprint
    /// ([`CompactEntry::new`]); `stored_key` confirms candidates with no
    /// lock held.
    pub fn insert<F, K>(
        &self,
        key: &[u8],
        entry: CompactEntry,
        mut stored_key: F,
    ) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        assert!(!entry.is_empty(), "the empty entry cannot be inserted");
        let fp = entry.fingerprint();
        let shard = self.shard_of(fp);
        loop {
            let candidates = self.candidates(fp);
            let old = resolve_fingerprint(fp, key, candidates.iter(), &mut stored_key)?
                .entry
                .copied();
            let mut s = self.write(shard);
            if !s.same_candidates(fp, &candidates) {
                continue;
            }
            match old {
                Some(old) => {
                    let pos = s.find_exact(&old).expect("a candidate is in its shard");
                    // Same fingerprint, same home: the slot stays right.
                    s.slots[pos] = entry;
                }
                None => s.insert(entry),
            }
            return Ok(old);
        }
    }

    /// Removes `key`'s entry, confirmed by `stored_key` with no lock held,
    /// and returns it.
    pub fn remove<F, K>(&self, key: &[u8], stored_key: F) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        self.remove_fingerprint(fingerprint(key), key, stored_key)
    }

    /// As [`Table::remove`], with `key`'s fingerprint already computed.
    pub fn remove_fingerprint<F, K>(
        &self,
        fp: u64,
        key: &[u8],
        mut stored_key: F,
    ) -> io::Result<Option<CompactEntry>>
    where
        F: FnMut(&CompactEntry) -> io::Result<Option<K>>,
        K: AsRef<[u8]>,
    {
        let fp = fp.max(1);
        let shard = self.shard_of(fp);
        loop {
            let candidates = self.candidates(fp);
            let Some(old) = resolve_fingerprint(fp, key, candidates.iter(), &mut stored_key)?
                .entry
                .copied()
            else {
                return Ok(None);
            };
            let mut s = self.write(shard);
            if !s.same_candidates(fp, &candidates) {
                continue;
            }
            let pos = s.find_exact(&old).expect("a candidate is in its shard");
            s.remove_at(pos);
            return Ok(Some(old));
        }
    }

    /// Removes exactly `entry`, as eviction or a sweep of expired entries
    /// knows it, with no record read. Whether it was there.
    pub fn remove_entry(&self, entry: &CompactEntry) -> bool {
        if entry.is_empty() {
            return false;
        }
        let mut s = self.write(self.shard_of(entry.fingerprint()));
        match s.find_exact(entry) {
            Some(pos) => {
                s.remove_at(pos);
                true
            }
            None => false,
        }
    }

    /// Replaces exactly `old` with `new`, which has its fingerprint: a
    /// compaction moving the record, or a revalidation's new expiry.
    /// Whether `old` was there; if not, nothing changes.
    pub fn replace_entry(&self, old: &CompactEntry, new: CompactEntry) -> bool {
        assert_eq!(
            old.fingerprint(),
            new.fingerprint(),
            "a replacement keeps the fingerprint"
        );
        if old.is_empty() {
            return false;
        }
        let mut s = self.write(self.shard_of(old.fingerprint()));
        match s.find_exact(old) {
            Some(pos) => {
                s.slots[pos] = new;
                true
            }
            None => false,
        }
    }

    /// Adds exactly `entry`, which must not be empty, beside any entries
    /// with its fingerprint, with no record read: for an entry known to be
    /// the only one for its key, as one promoted from a spilled run is.
    pub fn insert_entry(&self, entry: CompactEntry) {
        assert!(!entry.is_empty(), "the empty entry cannot be inserted");
        self.write(self.shard_of(entry.fingerprint())).insert(entry);
    }

    /// The entries in shard `shard`.
    pub fn shard_len(&self, shard: usize) -> usize {
        self.read(shard).len
    }

    /// Copies out the entries in shard `shard`, in slot order.
    pub fn shard_entries(&self, shard: usize) -> Vec<CompactEntry> {
        let s = self.read(shard);
        let mut out = Vec::with_capacity(s.len);
        out.extend(s.slots.iter().filter(|e| !e.is_empty()));
        out
    }

    /// Removes each of `entries`, all in shard `shard`, that is there
    /// exactly, under one write lock, then shrinks the shard's array if it
    /// is now at most a quarter full. Whether each was there.
    pub fn remove_entries(&self, shard: usize, entries: &[CompactEntry]) -> Vec<bool> {
        let mut s = self.write(shard);
        let gone = entries
            .iter()
            .map(|e| {
                debug_assert!(e.is_empty() || self.shard_of(e.fingerprint()) == shard);
                match s.find_exact(e) {
                    Some(pos) if !e.is_empty() => {
                        s.remove_at(pos);
                        true
                    }
                    _ => false,
                }
            })
            .collect();
        s.shrink();
        gone
    }

    /// Runs `f` on shard `shard`'s slot array, empty slots included, under
    /// its read lock: what a snapshot writes, for
    /// [`Table::install_shard`] to put back as it was.
    pub fn with_shard_slots<R>(&self, shard: usize, f: impl FnOnce(&[CompactEntry]) -> R) -> R {
        f(&self.read(shard).slots)
    }

    /// Makes `slots` shard `shard`'s array, in place of what it held, if
    /// it is a valid one for the shard (see [`Table::with_shard_slots`]),
    /// and returns the entries it holds. Nothing is rehashed: the array is
    /// kept as it is, so a shard loads as fast as it can be read.
    pub fn install_shard(&self, shard: usize, slots: Vec<CompactEntry>) -> Result<usize, String> {
        let s = Shard::from_slots(slots, |fp| self.shard_of(fp) == shard)
            .map_err(|e| format!("shard {shard}: {e}"))?;
        let len = s.len;
        *self.write(shard) = s;
        Ok(len)
    }

    /// Calls `f` with every entry, one shard at a time under its read lock.
    pub fn for_each(&self, mut f: impl FnMut(&CompactEntry)) {
        for i in 0..self.shards.len() {
            self.for_each_in(i, &mut f);
        }
    }

    /// Calls `f` with every entry in shard `shard`, under its read lock.
    pub fn for_each_in(&self, shard: usize, f: impl FnMut(&CompactEntry)) {
        self.read(shard)
            .slots
            .iter()
            .filter(|e| !e.is_empty())
            .for_each(f);
    }

    /// Removes every entry for which `keep` is false, one shard at a time
    /// under its write lock, and returns how many went. `keep` sees each
    /// entry once.
    pub fn retain(&self, mut keep: impl FnMut(&CompactEntry) -> bool) -> usize {
        (0..self.shards.len())
            .map(|i| self.retain_in(i, &mut keep))
            .sum()
    }

    /// As [`Table::retain`], for shard `shard` alone.
    pub fn retain_in(&self, shard: usize, mut keep: impl FnMut(&CompactEntry) -> bool) -> usize {
        let mut gone = 0;
        let mut s = self.write(shard);
        let n = s.slots.len();
        // Start after an empty slot, which the load limit guarantees:
        // a removal shifts back only entries not yet seen, and never
        // across that slot, so nothing seen moves and nothing is missed.
        let Some(start) = s.slots.iter().position(CompactEntry::is_empty) else {
            return 0;
        };
        let mut step = 1;
        while step < n {
            let pos = (start + step) & s.mask();
            let e = s.slots[pos];
            if !e.is_empty() && !keep(&e) {
                s.remove_at(pos);
                gone += 1;
                // The next entry, unseen, may have shifted into `pos`.
                continue;
            }
            step += 1;
        }
        gone
    }

    /// Checks every shard ([`Shard::check`]) and that each entry is in the
    /// shard its fingerprint names.
    pub fn check(&self) -> Result<(), String> {
        for i in 0..self.shards.len() {
            let s = self.read(i);
            s.check().map_err(|e| format!("shard {i}: {e}"))?;
            if let Some(e) = s
                .slots
                .iter()
                .find(|e| !e.is_empty() && self.shard_of(e.fingerprint()) != i)
            {
                return Err(format!("shard {i} holds {e:?}"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use proptest::prelude::*;

    use super::*;
    use crate::store::index::entry::{Expiry, Location};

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

    /// Reads the key back from where an entry points, as a record read
    /// would.
    fn stored(e: &CompactEntry) -> io::Result<Option<Vec<u8>>> {
        Ok(Some(key(e.location().segment as u32)))
    }

    /// An entry whose home slot in a shard of `slots` slots is `home`.
    fn at_home(home: usize, id: u32) -> CompactEntry {
        // The top bits keep it from 0 and vary it beyond the mask.
        let fp = (u64::from(id) + 1) << 40 | home as u64;
        entry_for(fp, id, 0)
    }

    #[test]
    fn inserts_finds_replaces_and_removes() {
        let t = Table::with_shards(4);
        assert!(t.is_empty());
        assert_eq!(t.slots(), 0);
        assert_eq!(t.get(&key(1), stored).unwrap(), None);
        assert_eq!(t.remove(&key(1), stored).unwrap(), None);
        let e1 = entry_for(fingerprint(&key(1)), 1, 0);
        assert_eq!(t.insert(&key(1), e1, stored).unwrap(), None);
        assert_eq!(t.get(&key(1), stored).unwrap(), Some(e1));
        assert_eq!(t.get(&key(2), stored).unwrap(), None);
        let e1b = entry_for(fingerprint(&key(1)), 1, 9);
        assert_eq!(t.insert(&key(1), e1b, stored).unwrap(), Some(e1));
        assert_eq!(t.len(), 1);
        assert_eq!(t.get(&key(1), stored).unwrap(), Some(e1b));
        assert!(!t.replace_entry(&e1, e1b), "e1 is gone");
        let e1c = e1b.with_expiry(Expiry::from_bits(7));
        assert!(t.replace_entry(&e1b, e1c));
        assert_eq!(t.get(&key(1), stored).unwrap(), Some(e1c));
        assert_eq!(t.remove(&key(1), stored).unwrap(), Some(e1c));
        assert!(t.is_empty());
        assert!(!t.remove_entry(&e1c));
        assert!(!t.remove_entry(&CompactEntry::EMPTY));
        assert!(!t.replace_entry(&CompactEntry::EMPTY, CompactEntry::EMPTY));
        t.check().unwrap();
    }

    #[test]
    fn colliding_keys_are_told_apart_by_their_records() {
        let t = Table::new();
        let fp = 0xdead_beef_0000_0001;
        let entries: Vec<_> = (0..5).map(|id| entry_for(fp, id, 0)).collect();
        for (id, e) in entries.iter().enumerate() {
            assert_eq!(t.insert(&key(id as u32), *e, stored).unwrap(), None);
        }
        let c = t.candidates(fp);
        assert_eq!(c.len(), 5);
        assert!(!c.is_empty());
        assert_eq!(c.iter().copied().collect::<Vec<_>>(), entries);
        for (id, e) in entries.iter().enumerate() {
            assert_eq!(
                t.get_fingerprint(fp, &key(id as u32), stored).unwrap(),
                Some(*e)
            );
        }
        // Not among them, though its fingerprint matches.
        assert_eq!(t.get_fingerprint(fp, &key(99), stored).unwrap(), None);
        assert_eq!(
            t.remove_fingerprint(fp, &key(2), stored).unwrap(),
            Some(entries[2])
        );
        assert_eq!(t.get_fingerprint(fp, &key(2), stored).unwrap(), None);
        assert_eq!(t.candidates(fp).len(), 4);
        // A record read that fails fails the call and changes nothing.
        let failing = |_: &CompactEntry| -> io::Result<Option<Vec<u8>>> {
            Err(io::Error::other("disk gone"))
        };
        assert!(t.get_fingerprint(fp, &key(1), failing).is_err());
        assert!(t.insert(&key(7), entry_for(fp, 7, 0), failing).is_err());
        assert!(t.remove_fingerprint(fp, &key(1), failing).is_err());
        assert_eq!(t.len(), 4);
        t.check().unwrap();
    }

    #[test]
    fn grows_in_place_with_runs_that_wrap_around() {
        let mut s = Shard::default();
        s.grow_to(0);
        assert_eq!(s.slots(), MIN_SLOTS);
        // Runs piled at the end of the array spill over into its start.
        let mut all = Vec::new();
        for id in 0..12u32 {
            let home = MIN_SLOTS - 1 - (id as usize % 3);
            let e = at_home(home, id);
            s.insert(e);
            all.push(e);
        }
        s.check().unwrap();
        assert!(s.slots[0..4].iter().all(|e| !e.is_empty()), "wrapped");
        let before = s.slots();
        s.double();
        assert_eq!(s.slots(), before * 2);
        s.check().unwrap();
        for e in &all {
            assert!(s.find_exact(e).is_some(), "{e:?} lost");
        }
        // Growing on insert, many times over, from one slot's worth.
        let mut s = Shard::default();
        for id in 0..5000u32 {
            s.insert(at_home((id as usize * 7919) % 4096, id));
        }
        s.check().unwrap();
        assert_eq!(s.len(), 5000);
        assert!(!s.is_empty());
        assert_eq!(s.slots(), 8192);
    }

    #[test]
    fn retain_sees_each_entry_once_and_keeps_the_rest_reachable() {
        let t = Table::with_shards(1);
        // Wrapped runs, so the sweep's starting point matters.
        let mut s = t.write(0);
        for id in 0..13u32 {
            s.insert(at_home(MIN_SLOTS - 1 - (id as usize % 4), id));
        }
        drop(s);
        let mut seen = HashMap::new();
        let gone = t.retain(|e| {
            *seen.entry(*e).or_insert(0) += 1;
            e.location().segment % 2 == 0
        });
        assert_eq!(seen.len(), 13);
        assert!(seen.values().all(|&n| n == 1), "{seen:?}");
        assert_eq!(gone, 6);
        assert_eq!(t.len(), 7);
        t.check().unwrap();
        let mut left = Vec::new();
        t.for_each(|e| left.push(e.location().segment));
        left.sort();
        assert_eq!(left, [0, 2, 4, 6, 8, 10, 12]);
        assert_eq!(Table::new().retain(|_| false), 0);
    }

    #[test]
    fn shard_counts_and_reserve() {
        assert_eq!(Table::with_shards(0).shards(), 1);
        assert_eq!(Table::with_shards(3).shards(), 4);
        assert_eq!(Table::with_shards(usize::MAX).shards(), MAX_SHARDS);
        assert_eq!(Table::default().shards(), DEFAULT_SHARDS);
        let one = Table::with_shards(1);
        assert_eq!(one.shard_of(u64::MAX), 0);
        let four = Table::with_shards(4);
        assert_eq!(four.shard_of(u64::MAX), 3);
        assert_eq!(four.shard_of(1), 0);

        let t = Table::with_shards(16);
        t.reserve(0);
        assert_eq!(t.slots(), 0);
        t.reserve(100_000);
        let slots = t.slots();
        assert!(slots >= 100_000 * 8 / 7, "{slots}");
        for id in 0..100_000u32 {
            t.insert(&key(id), entry_for(fingerprint(&key(id)), id, 0), stored)
                .unwrap();
        }
        assert_eq!(t.slots(), slots, "reserved room was enough");
        // Reserving what is already there changes nothing.
        t.reserve(0);
        assert_eq!(t.slots(), slots);
        t.check().unwrap();
    }

    #[test]
    fn memory_per_entry_stays_within_the_load_bounds() {
        let t = Table::with_shards(8);
        let n = 300_000u32;
        let mut worst: f64 = 0.0;
        for id in 0..n {
            let fp = fingerprint(&key(id));
            t.insert(&key(id), entry_for(fp, id, 0), |_| Ok(None::<Vec<u8>>))
                .unwrap();
            if id > 10_000 && id % 1000 == 0 {
                worst = worst.max(t.memory() as f64 / f64::from(id + 1));
            }
        }
        let per = t.memory() as f64 / f64::from(n);
        // 20 bytes a slot, between 7/8 and 7/16 full, with each shard's
        // fill a little off the mean.
        assert!((22.0..=48.0).contains(&per), "{per} bytes an entry");
        assert!(worst <= 48.0, "{worst} bytes an entry at worst");
    }

    #[test]
    fn insert_and_remove_read_again_when_candidates_change() {
        let t = Arc::new(Table::with_shards(2));
        let fp = 0x8000_0000_0000_0042;
        t.insert(&key(1), entry_for(fp, 1, 0), stored).unwrap();
        // While key 2's insert reads key 1's record, another thread adds a
        // colliding key 3: the insert must look again, and find it.
        let calls = AtomicUsize::new(0);
        let other = Arc::clone(&t);
        let racing = |e: &CompactEntry| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                std::thread::scope(|s| {
                    s.spawn(|| other.insert(&key(3), entry_for(fp, 3, 0), stored).unwrap());
                });
            }
            stored(e)
        };
        assert_eq!(
            t.insert(&key(2), entry_for(fp, 2, 0), racing).unwrap(),
            None
        );
        assert!(calls.load(Ordering::SeqCst) >= 3, "read again");
        assert_eq!(t.candidates(fp).len(), 3);

        // And a removal whose candidate is replaced under it.
        let calls = AtomicUsize::new(0);
        let racing = |e: &CompactEntry| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                assert!(other.replace_entry(&entry_for(fp, 1, 0), entry_for(fp, 1, 5)));
            }
            stored(e)
        };
        assert_eq!(
            t.remove_fingerprint(fp, &key(1), racing).unwrap(),
            Some(entry_for(fp, 1, 5))
        );
        assert_eq!(t.candidates(fp).len(), 2);
        t.check().unwrap();
    }

    #[test]
    fn a_poisoned_shard_still_serves() {
        let t = Table::with_shards(1);
        t.insert(&key(1), entry_for(fingerprint(&key(1)), 1, 0), stored)
            .unwrap();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            t.retain(|_| panic!("a sweep that fails"));
        }));
        assert!(panicked.is_err());
        assert!(t.shards[0].0.is_poisoned());
        assert_eq!(t.len(), 1);
        assert!(t.get(&key(1), stored).unwrap().is_some());
        assert!(t.remove(&key(1), stored).unwrap().is_some());
        t.check().unwrap();
    }

    #[test]
    #[should_panic(expected = "the empty entry cannot be inserted")]
    fn the_empty_entry_is_refused() {
        let _ = Table::new().insert(b"k", CompactEntry::EMPTY, stored);
    }

    #[test]
    #[should_panic(expected = "a replacement keeps the fingerprint")]
    fn a_replacement_keeps_its_fingerprint() {
        Table::new().replace_entry(&entry_for(1, 1, 0), entry_for(2, 1, 0));
    }

    #[test]
    fn check_reports_a_broken_shard() {
        let broken = |slots: Vec<CompactEntry>, len| Shard { slots, len };
        let e = at_home(3, 1);
        let mut slots = vec![CompactEntry::EMPTY; 16];
        slots[5] = e;
        let err = broken(slots.clone(), 1).check().unwrap_err();
        assert!(err.contains("empty slot"), "{err}");
        slots[3] = at_home(3, 2);
        slots[4] = at_home(4, 3);
        let err = broken(slots.clone(), 3).check().unwrap_err();
        assert!(err.contains("Robin Hood"), "{err}");
        let mut ok = vec![CompactEntry::EMPTY; 16];
        ok[3] = e;
        let err = broken(ok.clone(), 2).check().unwrap_err();
        assert!(err.contains("counted"), "{err}");
        let err = broken(vec![CompactEntry::EMPTY; 12], 0)
            .check()
            .unwrap_err();
        assert!(err.contains("power of two"), "{err}");
        let full: Vec<_> = (0..16).map(|i| at_home(i, i as u32)).collect();
        let err = broken(full, 16).check().unwrap_err();
        assert!(err.contains("entries in"), "{err}");
        // A table whose entry sits in another shard.
        let t = Table::with_shards(2);
        t.write(0).insert(entry_for(u64::MAX, 1, 0));
        let err = t.check().unwrap_err();
        assert!(err.contains("shard 0 holds"), "{err}");
        let t = Table::with_shards(1);
        *t.write(0) = broken(vec![CompactEntry::EMPTY; 12], 0);
        assert!(t.check().unwrap_err().starts_with("shard 0:"));
    }

    #[test]
    fn concurrent_writers_and_readers_agree_with_a_serial_result() {
        let t = Arc::new(Table::with_shards(8));
        let threads = 8u32;
        let per = 4000u32;
        std::thread::scope(|s| {
            for th in 0..threads {
                let t = Arc::clone(&t);
                s.spawn(move || {
                    for i in 0..per {
                        let id = th * per + i;
                        let k = key(id);
                        t.insert(&k, entry_for(fingerprint(&k), id, 0), stored)
                            .unwrap();
                        // A key every thread fights over, at its own version.
                        let shared = key(1_000_000 + i % 64);
                        let fp = fingerprint(&shared);
                        t.insert(&shared, entry_for(fp, 1_000_000 + i % 64, th), stored)
                            .unwrap();
                        assert!(t.get(&k, stored).unwrap().is_some());
                        if i % 2 == 1 {
                            assert!(t.remove(&k, stored).unwrap().is_some());
                        }
                    }
                });
            }
        });
        t.check().unwrap();
        assert_eq!(t.len() as u32, threads * per / 2 + 64);
        for th in 0..threads {
            for i in 0..per {
                let id = th * per + i;
                assert_eq!(
                    t.get(&key(id), stored).unwrap().is_some(),
                    i % 2 == 0,
                    "key {id}"
                );
            }
        }
        for i in 0..64 {
            let shared = key(1_000_000 + i);
            assert_eq!(t.candidates(fingerprint(&shared)).len(), 1, "one copy");
        }
    }

    #[derive(Clone, Debug)]
    enum Op {
        Insert(u32),
        Remove(u32),
        Get(u32),
        RemoveEntry(u32),
        Touch(u32),
        Retain(u32),
        Reserve(u16),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            6 => (0..96u32).prop_map(Op::Insert),
            3 => (0..96u32).prop_map(Op::Remove),
            3 => (0..96u32).prop_map(Op::Get),
            1 => (0..96u32).prop_map(Op::RemoveEntry),
            1 => (0..96u32).prop_map(Op::Touch),
            1 => (2..5u32).prop_map(Op::Retain),
            1 => any::<u16>().prop_map(Op::Reserve),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// The table against a HashMap of key to entry, with fingerprints
        /// folded onto a few values so that keys collide.
        #[test]
        fn matches_a_hash_map(
            ops in prop::collection::vec(op(), 1..400),
            folds in 1..40u32,
            shards in 0..9usize,
        ) {
            let t = Table::with_shards(shards);
            let mut model: HashMap<u32, CompactEntry> = HashMap::new();
            // Fingerprints spread over every shard, folded to `folds`.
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
                        prop_assert_eq!(t.remove_entry(&e), model.remove(&id).is_some());
                    }
                    Op::Touch(id) => {
                        let old = model.get(&id).copied().unwrap_or(entry_for(fp(id), id, 0));
                        let new = old.with_expiry(Expiry::from_bits(version as u16));
                        let there = model.contains_key(&id);
                        prop_assert_eq!(t.replace_entry(&old, new), there);
                        if there {
                            model.insert(id, new);
                        }
                    }
                    Op::Retain(m) => {
                        let keep = |e: &CompactEntry| !(e.location().segment as u32).is_multiple_of(m);
                        let before = model.len();
                        model.retain(|_, e| keep(e));
                        prop_assert_eq!(t.retain(keep), before - model.len());
                    }
                    Op::Reserve(n) => t.reserve(usize::from(n % 512)),
                }
                prop_assert_eq!(t.len(), model.len());
                t.check().map_err(TestCaseError::fail)?;
            }
            let mut all = HashSet::new();
            t.for_each(|e| { all.insert(*e); });
            let want: HashSet<_> = model.values().copied().collect();
            prop_assert_eq!(all, want);
            for id in 0..96 {
                let got = t.get_fingerprint(fp(id), &key(id), stored).unwrap();
                prop_assert_eq!(got, model.get(&id).copied());
            }
        }

        /// Doubling in place keeps every entry, wherever the runs lie.
        #[test]
        fn doubling_keeps_every_entry(homes in prop::collection::vec(0..64usize, 1..56)) {
            let mut s = Shard::default();
            s.grow_to(64);
            let entries: Vec<_> = homes
                .iter()
                .enumerate()
                .map(|(id, &h)| at_home(h, id as u32))
                .collect();
            for e in &entries {
                s.insert(*e);
            }
            s.check().map_err(TestCaseError::fail)?;
            s.double();
            s.check().map_err(TestCaseError::fail)?;
            for e in &entries {
                prop_assert!(s.find_exact(e).is_some());
            }
        }

        /// The one-pass check a loaded shard gets agrees with the full
        /// check on valid arrays and on arrays broken by swapping, clearing
        /// or overwriting slots.
        #[test]
        fn from_slots_agrees_with_check(
            homes in prop::collection::vec(0..32usize, 0..29),
            breaks in prop::collection::vec((0..3u8, 0..32usize, 0..32usize), 0..3),
        ) {
            let mut s = Shard::default();
            s.grow_to(32);
            for (id, &h) in homes.iter().enumerate() {
                s.insert(at_home(h, id as u32));
            }
            let mut slots = s.slots.clone();
            for &(kind, a, b) in &breaks {
                match kind {
                    0 => slots.swap(a, b),
                    1 => slots[a] = CompactEntry::EMPTY,
                    _ => slots[a] = at_home(b, 1000 + a as u32),
                }
            }
            let len = slots.iter().filter(|e| !e.is_empty()).count();
            let full = Shard { slots: slots.clone(), len }.check();
            let one = Shard::from_slots(slots.clone(), |_| true);
            prop_assert_eq!(full.is_ok(), one.is_ok(), "{:?} against {:?}", full, one.as_ref().err());
            if let Ok(one) = one {
                prop_assert_eq!(one.len, len);
                prop_assert_eq!(one.slots, slots);
            }
        }
    }

    #[test]
    fn install_shard_puts_back_a_shard_and_refuses_a_broken_one() {
        let t = Table::with_shards(4);
        for id in 0..2_000 {
            let e = entry_for(fingerprint(&key(id)), id, 0);
            t.insert(&key(id), e, stored).unwrap();
        }
        let arrays: Vec<Vec<CompactEntry>> = (0..4)
            .map(|i| t.with_shard_slots(i, <[CompactEntry]>::to_vec))
            .collect();
        let copy = Table::with_shards(4);
        for (i, a) in arrays.iter().enumerate() {
            assert_eq!(copy.install_shard(i, a.clone()).unwrap(), t.shard_len(i));
        }
        copy.check().unwrap();
        assert_eq!(copy.len(), 2_000);
        assert_eq!(copy.slots(), t.slots());
        for id in 0..2_000 {
            let e = entry_for(fingerprint(&key(id)), id, 0);
            assert_eq!(copy.get(&key(id), stored).unwrap(), Some(e));
        }
        // Installing replaces what the shard held, and an empty array
        // empties it.
        assert_eq!(copy.install_shard(0, Vec::new()).unwrap(), 0);
        assert_eq!(copy.shard_len(0), 0);
        copy.check().unwrap();

        // An array in another shard's place, one not a power of two long,
        // one overfull and one out of order are all refused, and the shard
        // keeps what it had.
        let err = copy.install_shard(1, arrays[2].clone()).unwrap_err();
        assert!(err.contains("another shard"), "{err}");
        let mut short = arrays[1].clone();
        short.pop();
        assert!(
            copy.install_shard(1, short)
                .unwrap_err()
                .contains("power of two")
        );
        let mut over = vec![CompactEntry::EMPTY; 16];
        for (h, slot) in over.iter_mut().enumerate().take(15) {
            *slot = at_home(h, h as u32);
        }
        let err = Table::with_shards(1).install_shard(0, over).unwrap_err();
        assert!(err.contains("15 entries in 16 slots"), "{err}");
        let mut gap = vec![CompactEntry::EMPTY; 16];
        gap[5] = at_home(3, 1);
        let err = Table::with_shards(1).install_shard(0, gap).unwrap_err();
        assert!(err.contains("empty slot"), "{err}");
        assert_eq!(copy.shard_len(1), t.shard_len(1));
        copy.check().unwrap();
    }
}
