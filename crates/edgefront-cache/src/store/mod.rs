//! Cache storage: the memory tier, the optional disk tier, purges, and the
//! rules tying them together.
//!
//! The disk tier is write-through: every stored entry is queued for disk,
//! and memory holds the hot subset. A restart therefore comes back warm, and
//! a memory eviction costs nothing. The disk tier is a set of one or more
//! disks ([`multidisk`]), each read and written on threads of its own fed
//! by bounded queues ([`multidisk::io`]): a write is queued on the disk its
//! key is placed on, and when that queue is full the write is skipped,
//! because the entry is still in memory and a cache may forget. A read
//! whose disk's queue is full is a miss, so a slow disk never holds up a
//! request for long, nor the other disks' requests at all.
//! With `admission = "second-hit"` the disk tier writes an object on its
//! second request within a window instead of its first ([`admission`]):
//! the first stays in memory alone, held back, so one-hit objects cost no
//! disk write.
//! When the disks change (one added, or an excluded one included again),
//! a background pass moves the objects placement now puts on another disk
//! there, under a byte rate cap ([`multidisk::rebalance`]).
//! Each disk is a log-structured segment store ([`segment`]); a disk's
//! writer thread compacts it whenever its queue runs dry, and
//! [`Cache::shutdown`] writes its index snapshot ([`index`]) for a warm
//! restart.

pub mod admission;
pub mod codec;
pub mod evict;
pub mod fault;
pub mod index;
pub mod memory;
pub mod multidisk;
pub mod segment;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use http::HeaderMap;

use crate::object::{CachedObject, Entry, Key};
use crate::purge::{PurgeLog, PurgeTarget};
use admission::{AdmissionKind, Doorkeeper};
use evict::PolicyKind;
use memory::MemoryStore;
use multidisk::io::{IoQueues, IoSettings, Read};
use multidisk::rebalance::{RebalanceProgress, RebalanceSettings, Rebalancer};
use multidisk::{DiskSet, DiskSpec};

/// Sizing for a [`Cache`].
#[derive(Debug, Clone)]
pub struct CacheSettings {
    pub memory_bytes: usize,
    /// The memory tier's eviction policy.
    pub eviction: PolicyKind,
    pub shards: usize,
    pub max_object_bytes: usize,
    pub max_variants: usize,
    pub purge_log: usize,
    pub disk: Option<DiskSettings>,
}

#[derive(Debug, Clone)]
pub struct DiskSettings {
    /// The disks, each a directory with a capacity and an optional weight.
    pub disks: Vec<DiskSpec>,
    /// Writes each disk's queue holds before it skips more.
    pub queue: usize,
    /// Threads reading each disk.
    pub readers: usize,
    /// Reads each disk's queue holds before further reads are misses.
    pub read_queue: usize,
    /// Which stored objects are written to disk.
    pub admission: AdmissionKind,
    /// First sightings the admission filter remembers per window.
    pub admission_window: u64,
    /// The most bytes per second a rebalance moves between disks; 0 turns
    /// rebalancing off, and objects then move only when written again.
    pub rebalance_bytes_per_sec: u64,
}

impl DiskSettings {
    /// One disk at `path` holding `max_bytes`, with the default queues and
    /// every stored object written.
    pub fn single(path: impl Into<PathBuf>, max_bytes: u64) -> Self {
        let io = IoSettings::default();
        DiskSettings {
            disks: vec![DiskSpec::new(path, max_bytes)],
            queue: io.write_queue,
            readers: io.readers,
            read_queue: io.read_queue,
            admission: AdmissionKind::All,
            admission_window: admission::DEFAULT_WINDOW,
            rebalance_bytes_per_sec: RebalanceSettings::default().bytes_per_sec,
        }
    }
}

impl Default for CacheSettings {
    fn default() -> Self {
        CacheSettings {
            memory_bytes: 256 << 20,
            eviction: PolicyKind::default(),
            shards: 16,
            max_object_bytes: 8 << 20,
            max_variants: 8,
            purge_log: 4096,
            disk: None,
        }
    }
}

/// Counters the metrics endpoint reads.
#[derive(Debug, Default)]
pub struct CacheStats {
    pub memory_evictions: AtomicU64,
    pub disk_hits: AtomicU64,
    pub disk_writes: AtomicU64,
    pub disk_write_errors: AtomicU64,
    pub disk_queue_full: AtomicU64,
    /// Stores the admission filter kept off disk: first sightings.
    pub disk_held_back: AtomicU64,
    /// Held-back entries written once they were requested again.
    pub disk_admitted_late: AtomicU64,
}

pub struct Cache {
    memory: MemoryStore,
    disk: Option<Arc<DiskSet>>,
    io: Option<Arc<IoQueues>>,
    /// Moves objects to their placed disks, unless rebalancing is off.
    rebalancer: Option<Arc<Rebalancer>>,
    /// The disk tier's admission filter, when it has one.
    admission: Option<Doorkeeper>,
    log: Arc<PurgeLog>,
    max_variants: usize,
    pub stats: Arc<CacheStats>,
}

impl Cache {
    /// Builds the cache, opening and indexing the disk tier if configured.
    pub fn new(settings: &CacheSettings) -> io::Result<Self> {
        let log = Arc::new(PurgeLog::new(settings.purge_log));
        let stats = Arc::new(CacheStats::default());
        let (disk, io, rebalancer) = match &settings.disk {
            None => (None, None, None),
            Some(d) => {
                let disk = Arc::new(DiskSet::open(&d.disks)?);
                let io = IoQueues::start(
                    disk.clone(),
                    IoSettings {
                        readers: d.readers,
                        read_queue: d.read_queue,
                        write_queue: d.queue,
                    },
                )?;
                let io = Arc::new(io);
                // The first pass moves what a disk added since the last
                // start now takes; with no disk added it finds nothing.
                let rebalancer = match d.rebalance_bytes_per_sec {
                    0 => None,
                    rate => {
                        let r = Rebalancer::start(
                            disk.clone(),
                            Some(io.clone()),
                            RebalanceSettings {
                                bytes_per_sec: rate,
                            },
                        )?;
                        r.request();
                        Some(Arc::new(r))
                    }
                };
                (Some(disk), Some(io), rebalancer)
            }
        };
        let admission = settings
            .disk
            .as_ref()
            .filter(|d| d.admission == AdmissionKind::SecondHit)
            .map(|d| Doorkeeper::new(d.admission_window));
        Ok(Cache {
            memory: MemoryStore::with_policy(
                settings.memory_bytes,
                settings.shards,
                settings.max_object_bytes,
                settings.eviction,
            ),
            disk,
            io,
            rebalancer,
            admission,
            log,
            max_variants: settings.max_variants,
            stats,
        })
    }

    pub fn memory(&self) -> &MemoryStore {
        &self.memory
    }

    /// Switches the memory tier to another eviction policy while it serves
    /// ([`MemoryStore::set_policy`]), keeping every object. Returns the
    /// policy it replaced.
    pub fn set_eviction(&self, policy: PolicyKind) -> PolicyKind {
        let previous = self.memory.policy();
        let dropped = self.memory.set_policy(policy);
        self.count_evictions(dropped.len());
        previous
    }

    /// The disk tier's set of disks, when there is one.
    pub fn disk(&self) -> Option<&DiskSet> {
        self.disk.as_deref()
    }

    /// The disk tier's per-disk I/O queues, when there is a disk tier.
    pub fn io(&self) -> Option<&IoQueues> {
        self.io.as_deref()
    }

    /// The disk tier's rebalancer, unless there is no disk tier or
    /// rebalancing is off.
    pub fn rebalancer(&self) -> Option<&Rebalancer> {
        self.rebalancer.as_deref()
    }

    /// Asks for a rebalance pass, after the disks in use changed (an
    /// excluded disk was included again). Returns false when rebalancing
    /// is off or there is no disk tier.
    pub fn rebalance(&self) -> bool {
        self.rebalancer.as_ref().is_some_and(|r| {
            r.request();
            true
        })
    }

    /// The current or last rebalance pass, when rebalancing is on.
    pub fn rebalance_progress(&self) -> Option<RebalanceProgress> {
        self.rebalancer.as_ref().map(|r| r.progress())
    }

    /// Writes the disk tier's per-disk families: each disk's state, errors
    /// and contents ([`DiskSet::render_metrics`]), its queues
    /// ([`IoQueues::render_metrics`]) and the rebalancer's progress
    /// ([`Rebalancer::render_metrics`]). Nothing without a disk tier.
    pub fn render_disk_metrics(&self, out: &mut String, prefix: &str) {
        if let (Some(disk), Some(io)) = (&self.disk, &self.io) {
            disk.render_metrics(out, prefix);
            io.render_metrics(out, prefix);
        }
        if let Some(r) = &self.rebalancer {
            r.render_metrics(out, prefix);
        }
    }

    /// The disk tier's admission filter, when it has one.
    pub fn admission(&self) -> Option<&Doorkeeper> {
        self.admission.as_ref()
    }

    /// The stored variant matching this request, from memory or disk. A disk
    /// hit is copied back into memory. A memory hit on an entry the
    /// admission filter held back is its second sighting: once the filter
    /// confirms it, the entry is queued for disk.
    pub async fn lookup(&self, key: &Key, req: &HeaderMap) -> Option<Arc<CachedObject>> {
        if let Some(entry) = self.memory.get(key) {
            if entry.held_back.is_held() {
                self.sighted_again(key, &entry);
            }
            return entry.find(req).cloned();
        }
        let io = self.io.as_ref()?;
        let epoch = self.epoch();
        // A key on no disk, or on a disk whose read queue is full, is a miss.
        let Read::Done(Some(entry)) = io.get(key).await else {
            return None;
        };
        let entry = Arc::new(entry);
        let found = entry.find(req).cloned();
        let out = self.memory.insert(key.clone(), entry.clone());
        self.count_evictions(out.evicted.len());
        if out.stored && self.log.purged_since(epoch, key, &entry.tags()) {
            self.memory.remove(key);
            return None;
        }
        self.stats.disk_hits.fetch_add(1, Ordering::Relaxed);
        found
    }

    /// A request for a held-back entry. The filter forgets a key after one
    /// to two windows of other first sightings; one it has forgotten is
    /// remembered again and waits for its next request.
    fn sighted_again(&self, key: &Key, entry: &Arc<Entry>) {
        let Some(filter) = &self.admission else {
            return;
        };
        if filter.admit(&**key)
            && let Some(epoch) = entry.held_back.release()
        {
            self.stats
                .disk_admitted_late
                .fetch_add(1, Ordering::Relaxed);
            self.write_behind(key.clone(), entry.clone(), epoch);
        }
    }

    /// Whether a store of `key` goes to disk now. A key already in memory
    /// was requested before, so only a key new to the cache asks the filter.
    fn admits(&self, key: &Key, in_memory: bool) -> bool {
        in_memory || self.admission.as_ref().is_none_or(|f| f.admit(&**key))
    }

    /// The purge epoch; a fetch takes it before going to the origin.
    pub fn epoch(&self) -> u64 {
        self.log.epoch()
    }

    fn count_evictions(&self, n: usize) {
        self.stats
            .memory_evictions
            .fetch_add(n as u64, Ordering::Relaxed);
    }

    /// Stores a response fetched since `epoch`. Returns false when it was not
    /// kept: too large, or purged while the fetch was in flight.
    ///
    /// The object is inserted first and the log checked second. A purge
    /// records itself before removing, so either the purge removes this
    /// insert or this check sees the purge.
    pub fn store(&self, key: Key, obj: Arc<CachedObject>, req: &HeaderMap, epoch: u64) -> bool {
        self.store_limited(key, obj, req, epoch, self.max_variants)
    }

    /// [`Cache::store`] keeping at most `max_variants` variants of the URL,
    /// never more than the cache's own limit: a route's tighter setting.
    pub fn store_limited(
        &self,
        key: Key,
        obj: Arc<CachedObject>,
        req: &HeaderMap,
        epoch: u64,
        max_variants: usize,
    ) -> bool {
        self.store_with(key, obj, req, epoch, max_variants, false)
    }

    /// [`Cache::store_limited`] for a slice, or the manifest, of a large
    /// object being streamed from the origin: it bypasses the disk tier's
    /// admission filter, since the transfer is already paid for and memory
    /// cannot hold many slices for long ([`admission`]).
    pub fn store_streamed(
        &self,
        key: Key,
        obj: Arc<CachedObject>,
        req: &HeaderMap,
        epoch: u64,
        max_variants: usize,
    ) -> bool {
        self.store_with(key, obj, req, epoch, max_variants, true)
    }

    fn store_with(
        &self,
        key: Key,
        obj: Arc<CachedObject>,
        req: &HeaderMap,
        epoch: u64,
        max_variants: usize,
        streamed: bool,
    ) -> bool {
        let max_variants = max_variants.min(self.max_variants);
        let tags = obj.tags.clone();
        let existing = self.memory.peek(&key);
        let in_memory = existing.is_some();
        let entry = Arc::new(match existing {
            Some(existing) => existing.with_variant(obj, req, max_variants),
            None => Entry::single(obj),
        });
        let out = self.memory.insert(key.clone(), entry.clone());
        self.count_evictions(out.evicted.len());
        if !out.stored {
            return false;
        }
        if self.log.purged_since(epoch, &key, &tags) {
            self.memory.remove(&key);
            return false;
        }
        if self.disk.is_none() {
            return true;
        }
        if streamed || self.admits(&key, in_memory) {
            self.write_behind(key, entry, epoch);
        } else {
            entry.held_back.hold(epoch);
            self.stats.disk_held_back.fetch_add(1, Ordering::Relaxed);
        }
        true
    }

    /// Adds variants compressed from `source` to `key`'s entry. Returns
    /// false when they were not kept: the entry no longer holds `source`
    /// (a newer response replaced it, or it was evicted), or a purge since
    /// `epoch` named it.
    pub fn store_derived(
        &self,
        key: Key,
        source: &Arc<CachedObject>,
        derived: &[Arc<CachedObject>],
        epoch: u64,
    ) -> bool {
        let Some(existing) = self.memory.peek(&key) else {
            return false;
        };
        let Some(entry) = existing.with_derived(source, derived) else {
            return false;
        };
        let entry = Arc::new(entry);
        // An entry held back stays held, with its own fetch's epoch: adding
        // compressed copies is not a request for it.
        let held = existing.held_back.epoch();
        if let Some(e) = held {
            entry.held_back.hold(e);
        }
        let out = self.memory.insert(key.clone(), entry.clone());
        self.count_evictions(out.evicted.len());
        if !out.stored {
            return false;
        }
        if self.log.purged_since(epoch, &key, &source.tags) {
            self.memory.remove(&key);
            return false;
        }
        if held.is_none() {
            self.write_behind(key, entry, epoch);
        }
        true
    }

    /// Queues `entry` for the disk tier, when there is one, on the queue of
    /// the disk its key is placed on among the disks in use. With every
    /// disk excluded there is nowhere to write it.
    fn write_behind(&self, key: Key, entry: Arc<Entry>, epoch: u64) {
        let Some(io) = &self.io else {
            return;
        };
        let set = io.set();
        let Some(d) = set.place_among(&key, set.eligible()) else {
            return;
        };
        let (log, stats) = (self.log.clone(), self.stats.clone());
        let write =
            Box::new(move |set: &DiskSet| write_one(set, &log, &stats, &key, &entry, epoch));
        if !io.try_write(d, write) {
            self.stats.disk_queue_full.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Whether either tier holds `key`, without reading it.
    pub fn contains(&self, key: &str) -> bool {
        self.memory.peek(key).is_some() || self.disk.as_ref().is_some_and(|d| d.contains(key))
    }

    /// Removes everything the targets name from both tiers and returns how
    /// many URLs went. Purging a URL also purges the slices of a large
    /// object stored under it ([`crate::slice`]) and every image variant
    /// made from it ([`crate::media::image::key`]); those are not counted.
    pub async fn purge(&self, targets: &[PurgeTarget]) -> usize {
        let mut expanded = targets.to_vec();
        for target in targets {
            if let PurgeTarget::Key(key) = target {
                expanded.push(PurgeTarget::Tag(crate::slice::slice_tag(key).into()));
                expanded.push(PurgeTarget::Tag(
                    crate::media::image::key::variant_tag(key).into(),
                ));
            }
        }
        let derived = expanded.split_off(targets.len());
        let removed = self.purge_targets(targets).await;
        if !derived.is_empty() {
            self.purge_targets(&derived).await;
        }
        removed
    }

    async fn purge_targets(&self, targets: &[PurgeTarget]) -> usize {
        self.log.record(targets);
        let mut removed = 0;
        for target in targets {
            removed += match target {
                PurgeTarget::Tag(tag) => self.memory.purge_tag(tag).len(),
                PurgeTarget::Key(key) => usize::from(self.memory.remove(key).is_some()),
            };
        }
        if let Some(disk) = self.disk.clone() {
            let targets = targets.to_vec();
            let on_disk = tokio::task::spawn_blocking(move || {
                targets
                    .iter()
                    .map(|t| match t {
                        PurgeTarget::Tag(tag) => disk.purge_tag(tag),
                        PurgeTarget::Key(key) => usize::from(disk.remove(key)),
                    })
                    .sum::<usize>()
            })
            .await
            .unwrap_or(0);
            removed = removed.max(on_disk);
        }
        removed
    }

    /// Flushes the disk queue and writes the disk tier's index snapshot, so
    /// the next start is warm. Call once, when the node stops.
    /// A rebalance pass in progress stops first, then the disks' I/O
    /// threads, so no move or compaction runs while the snapshots are
    /// written; reads and writes after this are refused. The next start
    /// takes up the rebalance where it stopped.
    pub async fn shutdown(&self) {
        self.flush().await;
        if let (Some(disk), Some(io)) = (self.disk.clone(), self.io.clone()) {
            let rebalancer = self.rebalancer.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(r) = rebalancer {
                    r.stop();
                }
                io.close();
                disk.shutdown()
            })
            .await;
        }
    }

    /// Waits until every disk write queued so far has finished.
    pub async fn flush(&self) {
        if let Some(io) = &self.io {
            io.flush().await;
        }
    }
}

/// A queued write, on its disk's writer thread. Skipped when a purge
/// since the fetch named the key or one of its tags, and removed again
/// when one arrived while it was being written: the memory tier's
/// insert-then-check rule.
fn write_one(
    set: &DiskSet,
    log: &PurgeLog,
    stats: &CacheStats,
    key: &Key,
    entry: &Entry,
    epoch: u64,
) {
    let tags = entry.tags();
    if log.purged_since(epoch, key, &tags) {
        return;
    }
    match set.put(key, entry) {
        Ok(true) => {
            stats.disk_writes.fetch_add(1, Ordering::Relaxed);
        }
        Ok(false) => {}
        Err(_) => {
            stats.disk_write_errors.fetch_add(1, Ordering::Relaxed);
        }
    }
    if log.purged_since(epoch, key, &tags) {
        set.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use http::StatusCode;

    use super::*;
    use crate::object::tests::map;
    use crate::policy::Freshness;
    use segment::tests::TempDir;

    fn obj(tags: &str, body: &'static str) -> Arc<CachedObject> {
        let f = Freshness {
            lifetime: Duration::from_secs(60),
            corrected_initial_age: Duration::ZERO,
            response_time: SystemTime::UNIX_EPOCH,
        };
        let headers = map(&[("surrogate-key", tags)]);
        Arc::new(CachedObject::new(
            StatusCode::OK,
            headers,
            Bytes::from_static(body.as_bytes()),
            f,
            &HeaderMap::new(),
        ))
    }

    fn cache() -> Cache {
        Cache::new(&CacheSettings {
            memory_bytes: 1 << 20,
            shards: 4,
            ..CacheSettings::default()
        })
        .unwrap()
    }

    fn with_disk(dir: &TempDir, memory_bytes: usize) -> Cache {
        Cache::new(&CacheSettings {
            memory_bytes,
            shards: 1,
            max_object_bytes: memory_bytes,
            disk: Some(DiskSettings {
                queue: 64,
                ..DiskSettings::single(dir.0.clone(), 1 << 20)
            }),
            ..CacheSettings::default()
        })
        .unwrap()
    }

    fn k(s: &str) -> Key {
        s.into()
    }

    #[tokio::test]
    async fn store_and_lookup() {
        let c = cache();
        let req = HeaderMap::new();
        assert!(c.store(k("h/a"), obj("t1", "a"), &req, c.epoch()));
        assert_eq!(c.lookup(&k("h/a"), &req).await.unwrap().body, "a");
        assert!(c.lookup(&k("h/b"), &req).await.is_none());
        assert_eq!(c.memory().len(), 1);
        assert!(c.disk().is_none());
        c.flush().await;
    }

    #[tokio::test]
    async fn variants_accumulate_under_one_key() {
        let c = cache();
        let headers = map(&[("vary", "accept-language")]);
        let f = obj("", "").freshness;
        for lang in ["en", "fr"] {
            let req = map(&[("accept-language", lang)]);
            let body = Bytes::from(lang.to_string());
            let o = Arc::new(CachedObject::new(
                StatusCode::OK,
                headers.clone(),
                body,
                f,
                &req,
            ));
            assert!(c.store(k("h/a"), o, &req, c.epoch()));
        }
        let fr = c
            .lookup(&k("h/a"), &map(&[("accept-language", "fr")]))
            .await;
        assert_eq!(fr.unwrap().body, "fr");
        let en = c
            .lookup(&k("h/a"), &map(&[("accept-language", "en")]))
            .await;
        assert_eq!(en.unwrap().body, "en");
        assert!(
            c.lookup(&k("h/a"), &map(&[("accept-language", "de")]))
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn purge_by_tag_and_key() {
        let c = cache();
        let req = HeaderMap::new();
        c.store(k("h/a"), obj("product home", "a"), &req, c.epoch());
        c.store(k("h/b"), obj("product", "b"), &req, c.epoch());
        c.store(k("h/c"), obj("news", "c"), &req, c.epoch());
        assert_eq!(c.memory().tag_count(), 3);
        assert_eq!(c.purge(&[PurgeTarget::Tag("product".into())]).await, 2);
        assert!(c.lookup(&k("h/a"), &req).await.is_none());
        assert!(c.lookup(&k("h/b"), &req).await.is_none());
        assert!(c.lookup(&k("h/c"), &req).await.is_some());
        // "home" pointed only at h/a, which is gone, so the index forgot it.
        assert_eq!(c.memory().tag_count(), 1);
        assert_eq!(c.purge(&[PurgeTarget::Key(k("h/c"))]).await, 1);
        assert_eq!(c.memory().tag_count(), 0);
        let none = [PurgeTarget::Key(k("h/c")), PurgeTarget::Tag("none".into())];
        assert_eq!(c.purge(&none).await, 0);
    }

    /// A variant of `source` stored the way the image pipeline stores one.
    fn image_variant(source: &str, query: &str) -> (Key, Arc<CachedObject>) {
        use crate::media::image::key::VariantKey;
        use crate::media::image::options::{Format, ImageOptions, Limits};
        let opts = ImageOptions::parse(query, &HeaderMap::new(), &Limits::default())
            .unwrap()
            .unwrap();
        let v = VariantKey::new(source, &opts, Format::Webp, 80);
        let headers = v.headers(&map(&[("surrogate-key", "product")]), 1);
        let o = CachedObject::new(
            StatusCode::OK,
            headers,
            Bytes::from_static(b"v"),
            obj("", "").freshness,
            &HeaderMap::new(),
        );
        (v.key().clone(), Arc::new(o))
    }

    #[tokio::test]
    async fn purging_a_source_purges_its_image_variants_in_both_tiers() {
        let dir = TempDir::new("tier-images");
        let c = with_disk(&dir, 1 << 20);
        let req = HeaderMap::new();
        c.store(k("h/a.jpg"), obj("product", "a"), &req, c.epoch());
        c.store(k("h/b.jpg"), obj("", "b"), &req, c.epoch());
        let variants: Vec<_> = ["width=100", "width=200", "width=200&height=50"]
            .iter()
            .map(|q| image_variant("h/a.jpg", q))
            .collect();
        for (key, o) in &variants {
            assert!(c.store(key.clone(), o.clone(), &req, c.epoch()));
        }
        let (other, o) = image_variant("h/b.jpg", "width=100");
        c.store(other.clone(), o, &req, c.epoch());
        c.flush().await;
        assert_eq!(c.disk().unwrap().len(), 6);

        // A transform of h/a.jpg that started before the purge.
        let started = c.epoch();
        let (late, late_obj) = image_variant("h/a.jpg", "width=300");

        // The source counts; its variants go with it and are not counted.
        assert_eq!(c.purge(&[PurgeTarget::Key(k("h/a.jpg"))]).await, 1);
        for (key, _) in &variants {
            assert!(!c.contains(key), "{key:?}");
        }
        assert!(!c.contains("h/a.jpg"));
        assert!(c.contains("h/b.jpg") && c.contains(&other));
        assert!(!c.store(late.clone(), late_obj.clone(), &req, started));
        assert!(!c.contains(&late));
        // Started after the purge, it is kept.
        assert!(c.store(late.clone(), late_obj, &req, c.epoch()));
        c.flush().await;
        assert_eq!(c.disk().unwrap().len(), 3);

        // Variants carry the source's surrogate keys too.
        c.purge(&[PurgeTarget::Tag("product".into())]).await;
        assert!(!c.contains(&late) && !c.contains(&other));
        assert!(c.contains("h/b.jpg"));
    }

    #[tokio::test]
    async fn purge_during_fetch_keeps_old_response_out() {
        let c = cache();
        let req = HeaderMap::new();
        let started = c.epoch();
        c.purge(&[PurgeTarget::Tag("product".into())]).await;
        assert!(!c.store(k("h/a"), obj("product", "old"), &req, started));
        assert!(c.lookup(&k("h/a"), &req).await.is_none());
        // An unrelated purge does not block the store.
        let started = c.epoch();
        c.purge(&[PurgeTarget::Tag("other".into())]).await;
        assert!(c.store(k("h/a"), obj("product", "new"), &req, started));
    }

    #[tokio::test]
    async fn oversized_store_is_refused() {
        let c = Cache::new(&CacheSettings {
            memory_bytes: 1 << 20,
            shards: 1,
            max_object_bytes: 300,
            ..CacheSettings::default()
        })
        .unwrap();
        let big = Arc::new(CachedObject::new(
            StatusCode::OK,
            HeaderMap::new(),
            Bytes::from(vec![0; 1_000]),
            obj("", "").freshness,
            &HeaderMap::new(),
        ));
        assert!(!c.store(k("h/a"), big, &HeaderMap::new(), c.epoch()));
    }

    #[tokio::test]
    async fn eviction_keeps_tag_index_in_step() {
        let c = Cache::new(&CacheSettings {
            memory_bytes: 4_000,
            shards: 1,
            max_object_bytes: 4_000,
            ..CacheSettings::default()
        })
        .unwrap();
        for i in 0..50 {
            c.store(
                format!("h/{i}").into(),
                obj(&format!("t{i} all"), "x"),
                &HeaderMap::new(),
                c.epoch(),
            );
        }
        let live = c.memory().len();
        assert!(live < 50);
        assert!(c.stats.memory_evictions.load(Ordering::Relaxed) > 0);
        // One tag per live object plus the shared "all".
        assert_eq!(c.memory().tag_count(), live + 1);
        assert_eq!(c.purge(&[PurgeTarget::Tag("all".into())]).await, live);
        assert_eq!(c.memory().tag_count(), 0);
    }

    #[tokio::test]
    async fn disk_keeps_what_memory_evicts() {
        let dir = TempDir::new("tier-evict");
        let c = with_disk(&dir, 3_000);
        let req = HeaderMap::new();
        for i in 0..30 {
            assert!(c.store(format!("h/{i}").into(), obj("all", "x"), &req, c.epoch()));
        }
        c.flush().await;
        assert!(c.memory().len() < 30);
        assert_eq!(c.disk().unwrap().len(), 30);
        // h/0 was evicted from memory long ago; the disk tier brings it back.
        assert!(c.memory().peek("h/0").is_none());
        assert_eq!(c.lookup(&k("h/0"), &req).await.unwrap().body, "x");
        assert!(c.memory().peek("h/0").is_some());
        assert_eq!(c.stats.disk_hits.load(Ordering::Relaxed), 1);
        assert_eq!(c.stats.disk_writes.load(Ordering::Relaxed), 30);
        assert_eq!(c.purge(&[PurgeTarget::Tag("all".into())]).await, 30);
        assert!(c.disk().unwrap().is_empty());
    }

    #[tokio::test]
    async fn restart_comes_back_warm() {
        let dir = TempDir::new("tier-restart");
        {
            let c = with_disk(&dir, 1 << 20);
            c.store(k("h/a"), obj("", "kept"), &HeaderMap::new(), c.epoch());
            c.flush().await;
        }
        let c = with_disk(&dir, 1 << 20);
        assert!(!c.disk().unwrap().warm());
        assert_eq!(
            c.lookup(&k("h/a"), &HeaderMap::new()).await.unwrap().body,
            "kept"
        );
        c.shutdown().await;
        drop(c);
        // After a clean shutdown the index comes from the snapshot.
        let c = with_disk(&dir, 1 << 20);
        assert!(c.disk().unwrap().warm());
        assert_eq!(c.disk().unwrap().len(), 1);
        // Without a disk tier, shutdown only flushes.
        Cache::new(&CacheSettings::default())
            .unwrap()
            .shutdown()
            .await;
    }

    #[tokio::test]
    async fn queued_write_purged_before_it_lands_is_skipped() {
        let dir = TempDir::new("tier-race");
        let c = with_disk(&dir, 1 << 20);
        let started = c.epoch();
        assert!(c.store(k("h/a"), obj("t", "old"), &HeaderMap::new(), started));
        // Purge the memory copy only, as if it raced with the queued write.
        c.log.record(&[PurgeTarget::Tag("t".into())]);
        c.memory().remove("h/a");
        c.flush().await;
        assert!(c.disk().unwrap().is_empty());
        assert!(c.lookup(&k("h/a"), &HeaderMap::new()).await.is_none());
    }

    #[tokio::test]
    async fn full_queue_skips_the_disk_write() {
        let dir = TempDir::new("tier-full");
        let mut settings = CacheSettings {
            memory_bytes: 1 << 20,
            shards: 1,
            ..CacheSettings::default()
        };
        settings.disk = Some(DiskSettings {
            queue: 1,
            ..DiskSettings::single(dir.0.clone(), 1 << 20)
        });
        let c = Cache::new(&settings).unwrap();
        for i in 0..200 {
            c.store(
                format!("h/{i}").into(),
                obj("", "x"),
                &HeaderMap::new(),
                c.epoch(),
            );
        }
        c.flush().await;
        let written = c.stats.disk_writes.load(Ordering::Relaxed);
        let skipped = c.stats.disk_queue_full.load(Ordering::Relaxed);
        assert_eq!(written + skipped, 200);
        assert_eq!(c.memory().len(), 200);
    }

    fn on_disks(dirs: &[TempDir], rate: u64) -> Cache {
        Cache::new(&CacheSettings {
            memory_bytes: 1 << 20,
            shards: 1,
            disk: Some(DiskSettings {
                disks: dirs
                    .iter()
                    .map(|d| DiskSpec::new(d.0.clone(), 8 << 20))
                    .collect(),
                rebalance_bytes_per_sec: rate,
                ..DiskSettings::single("", 1)
            }),
            ..CacheSettings::default()
        })
        .unwrap()
    }

    async fn rebalanced(c: &Cache) -> RebalanceProgress {
        let r = c.rebalancer().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while r.busy() {
            assert!(std::time::Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        r.progress()
    }

    #[tokio::test]
    async fn a_disk_added_between_starts_gets_its_share_moved_to_it() {
        let dirs: Vec<TempDir> = (0..4)
            .map(|i| TempDir::new(&format!("tier-grow-{i}")))
            .collect();
        let keys: Vec<Key> = (0..200).map(|i| k(&format!("h/{i}"))).collect();
        {
            let c = on_disks(&dirs[..3], 0);
            assert!(c.rebalancer().is_none() && !c.rebalance());
            assert!(c.rebalance_progress().is_none());
            for key in &keys {
                c.store(key.clone(), obj("", "v"), &HeaderMap::new(), c.epoch());
            }
            c.shutdown().await;
        }
        let c = on_disks(&dirs, 1 << 30);
        let p = rebalanced(&c).await;
        let set = c.disk().unwrap();
        let share = keys.iter().filter(|key| set.place(key) == 3).count() as u64;
        assert!(share > 0);
        assert_eq!(
            (p.state, p.planned_keys, p.moved_keys),
            ("done", share, share)
        );
        assert_eq!(set.disks()[3].store().as_ref().unwrap().len() as u64, share);
        for key in &keys {
            assert_eq!(set.disk_of(key), Some(set.place(key)));
            assert_eq!(c.lookup(key, &HeaderMap::new()).await.unwrap().body, "v");
        }
        let mut out = String::new();
        c.render_disk_metrics(&mut out, "cachet");
        assert!(
            out.contains(&format!("cachet_disk_rebalance_moved_keys_total {share}")),
            "{out}"
        );
        // An excluded disk included again gets its objects back on request.
        assert!(set.exclude(3, "maintenance".into()));
        assert!(set.include(3).unwrap());
        assert!(set.disks()[3].store().as_ref().unwrap().is_empty());
        assert!(c.rebalance());
        let p = rebalanced(&c).await;
        assert_eq!(p.passes, 2);
        // Its objects were forgotten when it went out, so none come back
        // from the other disks; new ones go to it.
        assert_eq!(p.planned_keys, 0);
        c.shutdown().await;
        assert_eq!(c.rebalance_progress().unwrap().state, "done");
    }

    fn second_hit(dir: &TempDir, memory_bytes: usize, window: u64) -> Cache {
        Cache::new(&CacheSettings {
            memory_bytes,
            shards: 1,
            max_object_bytes: memory_bytes,
            disk: Some(DiskSettings {
                queue: 64,
                admission: AdmissionKind::SecondHit,
                admission_window: window,
                ..DiskSettings::single(dir.0.clone(), 1 << 20)
            }),
            ..CacheSettings::default()
        })
        .unwrap()
    }

    fn counted(c: &Cache) -> (u64, u64, u64) {
        let s = &c.stats;
        (
            s.disk_writes.load(Ordering::Relaxed),
            s.disk_held_back.load(Ordering::Relaxed),
            s.disk_admitted_late.load(Ordering::Relaxed),
        )
    }

    #[tokio::test]
    async fn one_hit_objects_stay_off_disk() {
        let dir = TempDir::new("admit-once");
        let c = second_hit(&dir, 1 << 20, 1_000);
        assert!(c.admission().is_some());
        let req = HeaderMap::new();
        for i in 0..20 {
            assert!(c.store(format!("h/{i}").into(), obj("", "x"), &req, c.epoch()));
        }
        c.flush().await;
        // Every object is served from memory, none was written.
        assert_eq!(c.memory().len(), 20);
        assert!(c.disk().unwrap().is_empty());
        assert_eq!(counted(&c), (0, 20, 0));
        assert!(c.memory().peek("h/3").unwrap().held_back.is_held());
    }

    #[tokio::test]
    async fn a_memory_hit_on_a_held_back_entry_writes_it() {
        let dir = TempDir::new("admit-hit");
        let c = second_hit(&dir, 1 << 20, 1_000);
        let req = HeaderMap::new();
        assert!(c.store(k("h/a"), obj("", "a"), &req, c.epoch()));
        assert_eq!(c.lookup(&k("h/a"), &req).await.unwrap().body, "a");
        // Only the first hit queues the write.
        assert_eq!(c.lookup(&k("h/a"), &req).await.unwrap().body, "a");
        c.flush().await;
        assert!(c.disk().unwrap().contains("h/a"));
        assert!(!c.memory().peek("h/a").unwrap().held_back.is_held());
        assert_eq!(counted(&c), (1, 1, 1));
    }

    #[tokio::test]
    async fn a_second_miss_within_the_window_writes_it() {
        let dir = TempDir::new("admit-miss");
        // Memory for one object, so the second store is a fresh miss.
        let c = second_hit(&dir, 600, 1_000);
        let req = HeaderMap::new();
        assert!(c.store(k("h/a"), obj("", "a"), &req, c.epoch()));
        assert!(c.store(k("h/b"), obj("", "b"), &req, c.epoch()));
        assert!(c.memory().peek("h/a").is_none(), "h/a was evicted");
        assert!(c.store(k("h/a"), obj("", "a"), &req, c.epoch()));
        c.flush().await;
        assert!(c.disk().unwrap().contains("h/a"));
        assert!(!c.disk().unwrap().contains("h/b"));
        assert_eq!(counted(&c), (1, 2, 0));
        // Once on disk, a memory eviction costs nothing.
        c.memory().remove("h/a");
        assert_eq!(c.lookup(&k("h/a"), &req).await.unwrap().body, "a");
        assert_eq!(c.stats.disk_hits.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn a_store_over_a_held_entry_is_a_second_sighting() {
        let dir = TempDir::new("admit-replace");
        let c = second_hit(&dir, 1 << 20, 1);
        let req = HeaderMap::new();
        assert!(c.store(k("h/a"), obj("", "old"), &req, c.epoch()));
        // A window of one: the next first sighting forgets h/a, yet the
        // revalidated copy goes to disk, since h/a is still in memory.
        assert!(c.store(k("h/b"), obj("", "b"), &req, c.epoch()));
        assert!(c.store(k("h/c"), obj("", "c"), &req, c.epoch()));
        assert!(!c.admission().unwrap().contains("h/a"));
        assert!(c.store(k("h/a"), obj("", "new"), &req, c.epoch()));
        c.flush().await;
        assert_eq!(c.disk().unwrap().len(), 1);
        assert_eq!(
            c.disk().unwrap().get("h/a").unwrap().variants[0].body,
            "new"
        );
    }

    #[tokio::test]
    async fn a_forgotten_entry_waits_for_its_next_request() {
        let dir = TempDir::new("admit-forgot");
        let c = second_hit(&dir, 1 << 20, 1);
        let req = HeaderMap::new();
        assert!(c.store(k("h/a"), obj("", "a"), &req, c.epoch()));
        assert!(c.store(k("h/b"), obj("", "b"), &req, c.epoch()));
        assert!(c.store(k("h/c"), obj("", "c"), &req, c.epoch()));
        // h/a is forgotten: its next hit is a first sighting again...
        assert!(c.lookup(&k("h/a"), &req).await.is_some());
        assert!(c.memory().peek("h/a").unwrap().held_back.is_held());
        // ...and the one after it writes.
        assert!(c.lookup(&k("h/a"), &req).await.is_some());
        c.flush().await;
        assert!(c.disk().unwrap().contains("h/a"));
        assert_eq!(counted(&c), (1, 3, 1));
    }

    #[tokio::test]
    async fn streamed_slices_bypass_the_filter() {
        let dir = TempDir::new("admit-stream");
        let c = second_hit(&dir, 1 << 20, 1_000);
        let req = HeaderMap::new();
        for i in 0..3 {
            let key = crate::slice::slice_key("h/big", i);
            assert!(c.store_streamed(key, obj("", "slice"), &req, c.epoch(), 1));
        }
        assert!(c.store_streamed(k("h/big"), obj("", ""), &req, c.epoch(), 8));
        c.flush().await;
        assert_eq!(c.disk().unwrap().len(), 4);
        assert_eq!(counted(&c), (4, 0, 0));
    }

    #[tokio::test]
    async fn derived_variants_keep_the_hold() {
        let dir = TempDir::new("admit-derived");
        let c = second_hit(&dir, 1 << 20, 1_000);
        let req = HeaderMap::new();
        let source = obj("", "source");
        assert!(c.store(k("h/a"), source.clone(), &req, c.epoch()));
        let started = c.epoch();
        assert!(c.store_derived(k("h/a"), &source, &[obj("", "copy")], started));
        c.flush().await;
        assert!(c.disk().unwrap().is_empty());
        let entry = c.memory().peek("h/a").unwrap();
        assert_eq!(entry.variants.len(), 2);
        assert!(entry.held_back.is_held());
        // Its next request writes both variants.
        assert!(c.lookup(&k("h/a"), &req).await.is_some());
        c.flush().await;
        assert_eq!(c.disk().unwrap().get("h/a").unwrap().variants.len(), 2);
        // Once written, derived copies are written too.
        let entry = c.memory().peek("h/a").unwrap();
        let held = entry.variants[0].clone();
        assert!(c.store_derived(k("h/a"), &held, &[obj("", "again")], c.epoch()));
        c.flush().await;
        assert_eq!(counted(&c), (2, 1, 1));
    }

    #[tokio::test]
    async fn a_purge_before_the_second_sighting_keeps_it_off_disk() {
        let dir = TempDir::new("admit-purge");
        let c = second_hit(&dir, 1 << 20, 1_000);
        let req = HeaderMap::new();
        let started = c.epoch();
        assert!(c.store(k("h/a"), obj("t", "old"), &req, started));
        // A purge recorded but not yet applied to memory, as if it raced
        // with the hit: the late write is checked from the fetch's epoch.
        c.log.record(&[PurgeTarget::Tag("t".into())]);
        assert!(c.lookup(&k("h/a"), &req).await.is_some());
        c.flush().await;
        assert!(c.disk().unwrap().is_empty());
        assert_eq!(counted(&c), (0, 1, 1));
    }

    #[tokio::test]
    async fn admission_all_writes_every_store() {
        let dir = TempDir::new("admit-all");
        let c = with_disk(&dir, 1 << 20);
        assert!(c.admission().is_none());
        c.store(k("h/a"), obj("", "a"), &HeaderMap::new(), c.epoch());
        c.flush().await;
        assert_eq!(counted(&c), (1, 0, 0));
        // Without a disk tier nothing is held back.
        let c = cache();
        c.store(k("h/a"), obj("", "a"), &HeaderMap::new(), c.epoch());
        assert!(!c.memory().peek("h/a").unwrap().held_back.is_held());
    }

    #[test]
    fn unusable_disk_path_fails_at_startup() {
        let dir = TempDir::new("tier-bad");
        std::fs::write(&dir.0, b"file").unwrap();
        let settings = CacheSettings {
            disk: Some(DiskSettings::single(dir.0.clone(), 1)),
            ..CacheSettings::default()
        };
        assert!(Cache::new(&settings).is_err());
        std::fs::remove_file(&dir.0).unwrap();
    }
}
