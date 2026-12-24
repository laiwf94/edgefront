//! Per-disk I/O queues: each disk of a [`DiskSet`] is read and written on
//! threads of its own, so a slow disk holds up only its own requests.
//!
//! Every disk has two bounded queues:
//!
//! - a **read queue** served by [`IoSettings::readers`] threads, since a
//!   drive answers several reads at once (an NVMe drive needs a few in
//!   flight to reach its throughput);
//! - a **write queue** served by one thread, in order, which compacts the
//!   disk's oldest segment whenever it has nothing to write.
//!
//! A request is queued without waiting: when its disk's queue is full the
//! request is refused at once, a read becomes a miss and a write is
//! skipped, as a cache may forget. A disk that stalls therefore fills its
//! own queues and then costs its requests a miss each, while the other
//! disks' threads keep serving theirs. Before, every disk read went to the
//! runtime's shared blocking pool, where reads stuck on one slow disk
//! could take every thread.
//!
//! A read is looked up in the set's front when it is queued, so it lands
//! on the queue of the disk that holds its key; one whose key is on no
//! disk in use is a miss without queueing. A read whose caller went away
//! while it waited is dropped unread.
//!
//! Each queue reports its depth, the jobs it ran, the requests it refused
//! and the time jobs waited in it ([`IoQueues::render_metrics`]).

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use edgefront_core::metrics::{Kind, family};
use tokio::sync::oneshot;

use super::DiskSet;
use super::health::escape_label;
use crate::object::{Entry, Key};

/// The most reader threads a disk may have.
pub const MAX_READERS: usize = 64;

/// Threads and queue sizes per disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoSettings {
    /// Threads reading each disk.
    pub readers: usize,
    /// Reads each disk's queue holds before it refuses more.
    pub read_queue: usize,
    /// Writes each disk's queue holds before it refuses more.
    pub write_queue: usize,
}

impl Default for IoSettings {
    fn default() -> Self {
        IoSettings {
            readers: 4,
            read_queue: 256,
            write_queue: 1024,
        }
    }
}

/// A write job: run on the disk's writer thread, with the set.
pub type Write = Box<dyn FnOnce(&DiskSet) + Send>;

/// What a queued read came to.
#[derive(Debug)]
pub enum Read {
    /// The front has the key on no disk in use; nothing was queued.
    Absent,
    /// The key's disk had a full read queue, or its queues are closed;
    /// the read was not made.
    Busy,
    /// The disk was read: the entry, or `None` if the record was gone,
    /// damaged or the read failed.
    Done(Option<Entry>),
}

struct ReadJob {
    key: Key,
    reply: oneshot::Sender<Option<Entry>>,
    /// Whether it was passed on from another disk's queue because its key
    /// moved; it is passed on once at most.
    moved: bool,
}

enum WriteJob {
    Run(Write),
    Flush(oneshot::Sender<()>),
}

/// A bounded queue many threads take from. Holding the items in a
/// `VecDeque` under a mutex gives an exact depth and a refusal without
/// waiting when it is full.
struct Queue<T> {
    state: Mutex<State<T>>,
    ready: Condvar,
    capacity: usize,
    /// The depth, kept beside the items so metrics read it without the lock.
    depth: AtomicU64,
    /// Jobs taken off the queue.
    jobs: AtomicU64,
    /// Requests refused because the queue was full.
    rejected: AtomicU64,
    /// Nanoseconds the taken jobs waited in the queue.
    wait_nanos: AtomicU64,
}

struct State<T> {
    items: VecDeque<(Instant, T)>,
    closed: bool,
}

impl<T> Queue<T> {
    fn new(capacity: usize) -> Self {
        Queue {
            state: Mutex::new(State {
                items: VecDeque::new(),
                closed: false,
            }),
            ready: Condvar::new(),
            capacity: capacity.max(1),
            depth: AtomicU64::new(0),
            jobs: AtomicU64::new(0),
            rejected: AtomicU64::new(0),
            wait_nanos: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues `item` unless the queue is full or closed.
    fn try_push(&self, item: T) -> Result<(), T> {
        let state = self.lock();
        if state.closed || state.items.len() >= self.capacity {
            drop(state);
            self.rejected.fetch_add(1, Ordering::Relaxed);
            return Err(item);
        }
        self.enqueue(state, item);
        Ok(())
    }

    /// Queues `item` whatever the depth, unless the queue is closed: for
    /// a flush, which must not be lost and holds no data.
    fn force_push(&self, item: T) -> Result<(), T> {
        let state = self.lock();
        if state.closed {
            return Err(item);
        }
        self.enqueue(state, item);
        Ok(())
    }

    fn enqueue(&self, mut state: MutexGuard<'_, State<T>>, item: T) {
        state.items.push_back((Instant::now(), item));
        self.depth
            .store(state.items.len() as u64, Ordering::Relaxed);
        drop(state);
        self.ready.notify_one();
    }

    fn take(&self, state: &mut State<T>) -> Option<T> {
        let (queued, item) = state.items.pop_front()?;
        self.depth
            .store(state.items.len() as u64, Ordering::Relaxed);
        self.jobs.fetch_add(1, Ordering::Relaxed);
        let waited = u64::try_from(queued.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.wait_nanos.fetch_add(waited, Ordering::Relaxed);
        Some(item)
    }

    /// The next item, without waiting.
    fn try_pop(&self) -> Option<T> {
        self.take(&mut self.lock())
    }

    /// The next item, waiting for one; `None` once the queue is closed and
    /// empty, so what was queued before the close is still taken.
    fn pop(&self) -> Option<T> {
        let mut state = self.lock();
        loop {
            if let Some(item) = self.take(&mut state) {
                return Some(item);
            }
            if state.closed {
                return None;
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn close(&self) {
        self.lock().closed = true;
        self.ready.notify_all();
    }
}

struct DiskQueues {
    reads: Arc<Queue<ReadJob>>,
    writes: Arc<Queue<WriteJob>>,
}

/// The read and write queues of every disk of a set, and their threads.
pub struct IoQueues {
    set: Arc<DiskSet>,
    disks: Vec<DiskQueues>,
    settings: IoSettings,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl IoQueues {
    /// Starts each disk's reader threads and writer thread.
    pub fn start(set: Arc<DiskSet>, settings: IoSettings) -> std::io::Result<Self> {
        let settings = IoSettings {
            readers: settings.readers.clamp(1, MAX_READERS),
            ..settings
        };
        let mut queues = IoQueues {
            disks: Vec::with_capacity(set.disks().len()),
            set: set.clone(),
            settings,
            threads: Mutex::new(Vec::new()),
        };
        let mut threads = Vec::new();
        // Every disk's read queue, which each reader holds so that it can
        // pass a read on to the disk its key moved to.
        let all_reads: Arc<[Arc<Queue<ReadJob>>]> = (0..set.disks().len())
            .map(|_| Arc::new(Queue::new(settings.read_queue)))
            .collect();
        for d in 0..set.disks().len() {
            let writes = Arc::new(Queue::new(settings.write_queue));
            queues.disks.push(DiskQueues {
                reads: all_reads[d].clone(),
                writes: writes.clone(),
            });
            for r in 0..settings.readers {
                let (set, reads) = (set.clone(), all_reads.clone());
                let spawned = std::thread::Builder::new()
                    .name(format!("cachet-disk{d}-r{r}"))
                    .spawn(move || read_loop(&set, d, &reads));
                threads.push(spawned);
            }
            let (set, writes) = (set.clone(), writes.clone());
            threads.push(
                std::thread::Builder::new()
                    .name(format!("cachet-disk{d}-w"))
                    .spawn(move || write_loop(&set, d, &writes)),
            );
        }
        // Threads that started are kept, so a failed start still closes
        // and joins them when the queues are dropped.
        let mut first_error = None;
        let started = queues
            .threads
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        for t in threads {
            match t {
                Ok(handle) => started.push(handle),
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        match first_error {
            Some(e) => {
                queues.close();
                Err(e)
            }
            None => Ok(queues),
        }
    }

    /// The set the queues serve.
    pub fn set(&self) -> &Arc<DiskSet> {
        &self.set
    }

    /// The threads and queue sizes in use.
    pub fn settings(&self) -> IoSettings {
        self.settings
    }

    /// Reads `key` on its disk's reader threads. Never waits for room in a
    /// queue: a full queue is [`Read::Busy`].
    pub async fn get(&self, key: &Key) -> Read {
        let Some(d) = self.set.disk_of(key) else {
            return Read::Absent;
        };
        let (reply, answer) = oneshot::channel();
        let job = ReadJob {
            key: key.clone(),
            reply,
            moved: false,
        };
        if self.disks[d].reads.try_push(job).is_err() {
            return Read::Busy;
        }
        match answer.await {
            Ok(entry) => Read::Done(entry),
            // The queue was closed under it.
            Err(_) => Read::Busy,
        }
    }

    /// Queues `write` on disk `d`'s writer thread. Returns false, without
    /// running it, if that queue is full or closed or there is no disk `d`.
    pub fn try_write(&self, d: usize, write: Write) -> bool {
        self.disks
            .get(d)
            .is_some_and(|q| q.writes.try_push(WriteJob::Run(write)).is_ok())
    }

    /// Whether the queues were closed ([`IoQueues::close`]), so that every
    /// request is refused from now on.
    pub fn closed(&self) -> bool {
        self.disks.iter().any(|q| q.writes.lock().closed)
    }

    /// Waits until every write queued so far, on every disk, has run.
    pub async fn flush(&self) {
        let mut waits = Vec::with_capacity(self.disks.len());
        for q in &self.disks {
            let (done, wait) = oneshot::channel();
            if q.writes.force_push(WriteJob::Flush(done)).is_ok() {
                waits.push(wait);
            }
        }
        for wait in waits {
            let _ = wait.await;
        }
    }

    /// Jobs waiting in disk `d`'s read and write queues.
    pub fn depth(&self, d: usize) -> (u64, u64) {
        let q = &self.disks[d];
        (
            q.reads.depth.load(Ordering::Relaxed),
            q.writes.depth.load(Ordering::Relaxed),
        )
    }

    /// Closes every queue and waits for the threads to finish what was
    /// queued. Reads and writes after this are refused. Blocks; the cache
    /// calls it on the blocking pool when the node stops, before the
    /// stores write their snapshots.
    pub fn close(&self) {
        for q in &self.disks {
            q.reads.close();
            q.writes.close();
        }
        let threads =
            std::mem::take(&mut *self.threads.lock().unwrap_or_else(PoisonError::into_inner));
        for t in threads {
            let _ = t.join();
        }
    }

    /// Writes the queue families, each name starting `<prefix>_disk_queue`
    /// and labelled by disk position, path and queue (`read` or `write`).
    pub fn render_metrics(&self, out: &mut String, prefix: &str) {
        let labels: Vec<String> = self
            .set
            .disks()
            .iter()
            .enumerate()
            .map(|(d, disk)| {
                format!(
                    "disk=\"{d}\",path=\"{}\"",
                    escape_label(&disk.path().display().to_string())
                )
            })
            .collect();
        let families: [(&str, &str, Kind, QueueStat); 5] = [
            (
                "depth",
                "Jobs waiting in a disk's I/O queue.",
                Kind::Gauge,
                |q| q.depth,
            ),
            (
                "capacity",
                "Jobs a disk's I/O queue holds before it refuses more.",
                Kind::Gauge,
                |q| q.capacity,
            ),
            (
                "jobs_total",
                "Jobs a disk's I/O threads took from its queue.",
                Kind::Counter,
                |q| q.jobs,
            ),
            (
                "rejected_total",
                "Requests refused because a disk's I/O queue was full: reads became misses, writes were skipped.",
                Kind::Counter,
                |q| q.rejected,
            ),
            (
                "wait_seconds_total",
                "Seconds the jobs taken from a disk's I/O queue had waited in it.",
                Kind::Counter,
                |q| q.wait_nanos,
            ),
        ];
        for (suffix, help, kind, read) in families {
            let name = format!("{prefix}_disk_queue_{suffix}");
            family(out, &name, help, kind);
            for (l, q) in labels.iter().zip(&self.disks) {
                for (queue, stats) in [("read", q.reads.stats()), ("write", q.writes.stats())] {
                    let v = read(stats);
                    if suffix == "wait_seconds_total" {
                        let _ = writeln!(out, "{name}{{{l},queue=\"{queue}\"}} {}", v as f64 / 1e9);
                    } else {
                        let _ = writeln!(out, "{name}{{{l},queue=\"{queue}\"}} {v}");
                    }
                }
            }
        }
    }
}

impl Drop for IoQueues {
    /// Closes the queues without waiting: the threads finish what was
    /// queued and exit. [`IoQueues::close`] waits for them.
    fn drop(&mut self) {
        for q in &self.disks {
            q.reads.close();
            q.writes.close();
        }
    }
}

/// A queue's numbers at one moment, for metrics.
#[derive(Clone, Copy)]
struct Stats {
    depth: u64,
    capacity: u64,
    jobs: u64,
    rejected: u64,
    wait_nanos: u64,
}

type QueueStat = fn(Stats) -> u64;

impl<T> Queue<T> {
    fn stats(&self) -> Stats {
        Stats {
            depth: self.depth.load(Ordering::Relaxed),
            capacity: self.capacity as u64,
            jobs: self.jobs.load(Ordering::Relaxed),
            rejected: self.rejected.load(Ordering::Relaxed),
            wait_nanos: self.wait_nanos.load(Ordering::Relaxed),
        }
    }
}

fn read_loop(set: &DiskSet, d: usize, queues: &[Arc<Queue<ReadJob>>]) {
    while let Some(job) = queues[d].pop() {
        // Its caller gave up (a cancelled request); the read would be lost.
        if job.reply.is_closed() {
            continue;
        }
        let found = set.get_on(d, &job.key);
        // Moved to another disk while it waited ([`super::rebalance`]):
        // read it there, on that disk's own threads, once.
        if found.is_none()
            && !job.moved
            && let Some(to) = set.moved_from(d, &job.key)
        {
            let job = ReadJob { moved: true, ..job };
            if let Err(job) = queues[to].try_push(job) {
                let _ = job.reply.send(None);
            }
            continue;
        }
        let _ = job.reply.send(found);
    }
}

fn write_loop(set: &DiskSet, d: usize, writes: &Queue<WriteJob>) {
    loop {
        // Compact while there is nothing to write, one segment at a time.
        let job = match writes.try_pop() {
            Some(job) => job,
            None => {
                if set.compact_disk(d).unwrap_or(false) {
                    continue;
                }
                match writes.pop() {
                    Some(job) => job,
                    None => return,
                }
            }
        };
        match job {
            WriteJob::Run(write) => write(set),
            WriteJob::Flush(done) => {
                let _ = done.send(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use super::super::DiskSpec;
    use super::*;
    use crate::store::segment::tests::{TempDir, entry};

    fn set(n: usize, name: &str) -> (Vec<TempDir>, Arc<DiskSet>) {
        let dirs: Vec<TempDir> = (0..n)
            .map(|i| TempDir::new(&format!("{name}-{i}")))
            .collect();
        let specs: Vec<DiskSpec> = dirs
            .iter()
            .map(|d| DiskSpec::new(d.0.clone(), 1 << 20))
            .collect();
        let set = Arc::new(DiskSet::open(&specs).unwrap());
        (dirs, set)
    }

    /// A key placed on disk `d`, found by trying names.
    fn key_on(set: &DiskSet, d: usize, n: &mut usize) -> Key {
        loop {
            *n += 1;
            let key = format!("h/{n}");
            if set.place(&key) == d {
                return key.into();
            }
        }
    }

    fn put(set: &DiskSet, key: &Key, body: &'static str) {
        assert!(set.put(key, &entry("t", body)).unwrap());
    }

    fn body(read: Read) -> Option<String> {
        match read {
            Read::Done(Some(e)) => Some(String::from_utf8(e.variants[0].body.to_vec()).unwrap()),
            Read::Done(None) => None,
            other => panic!("not read: {other:?}"),
        }
    }

    fn sample(io: &IoQueues, series: &str) -> String {
        let mut out = String::new();
        io.render_metrics(&mut out, "cachet");
        let prefix = format!("{series} ");
        out.lines()
            .find_map(|l| l.strip_prefix(&prefix))
            .unwrap_or_else(|| panic!("no {series} in\n{out}"))
            .to_string()
    }

    fn label(io: &IoQueues, d: usize, queue: &str) -> String {
        format!(
            "disk=\"{d}\",path=\"{}\",queue=\"{queue}\"",
            io.set().disks()[d].path().display()
        )
    }

    #[test]
    fn queue_refuses_when_full_and_drains_after_close() {
        let q = Queue::new(2);
        assert!(q.try_push(1).is_ok() && q.try_push(2).is_ok());
        assert_eq!(q.try_push(3), Err(3));
        assert_eq!(q.stats().rejected, 1);
        assert_eq!(q.stats().depth, 2);
        // A flush goes in whatever the depth.
        assert!(q.force_push(4).is_ok());
        assert_eq!(q.try_pop(), Some(1));
        q.close();
        assert_eq!(q.try_push(5), Err(5));
        assert_eq!(q.force_push(6), Err(6));
        // What was queued before the close is still taken.
        assert_eq!(q.pop(), Some(2));
        assert_eq!(q.pop(), Some(4));
        assert_eq!(q.pop(), None);
        let s = q.stats();
        // A flush refused by a closed queue is not counted: it held no request.
        assert_eq!((s.depth, s.jobs, s.rejected, s.capacity), (0, 3, 2, 2));
        assert_eq!(Queue::<u8>::new(0).capacity, 1);
    }

    #[test]
    fn pop_waits_for_a_push() {
        let q = Arc::new(Queue::new(4));
        let q2 = q.clone();
        let t = std::thread::spawn(move || q2.pop());
        std::thread::sleep(Duration::from_millis(20));
        q.try_push(7u32).unwrap();
        assert_eq!(t.join().unwrap(), Some(7));
        assert!(q.stats().wait_nanos > 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn reads_and_writes_go_to_the_keys_disk() {
        let (_dirs, set) = set(3, "io-basic");
        let io = IoQueues::start(set.clone(), IoSettings::default()).unwrap();
        assert_eq!(io.settings(), IoSettings::default());
        let mut n = 0;
        let keys: Vec<Key> = (0..3).map(|d| key_on(&set, d, &mut n)).collect();
        for (d, key) in keys.iter().enumerate() {
            let k = key.clone();
            assert!(io.try_write(d, Box::new(move |s: &DiskSet| put(s, &k, "v")),));
        }
        io.flush().await;
        for (d, key) in keys.iter().enumerate() {
            assert_eq!(set.disk_of(key), Some(d));
            assert_eq!(body(io.get(key).await).as_deref(), Some("v"));
        }
        assert!(matches!(io.get(&"h/none".into()).await, Read::Absent));
        assert!(!io.try_write(3, Box::new(|_: &DiskSet| {})));
        // A read whose record went missing under it is a miss.
        set.with_store(0, |s| s.remove(&keys[0]));
        assert_eq!(body(io.get(&keys[0]).await), None);
        for d in 0..3 {
            assert_eq!(
                sample(
                    &io,
                    &format!("cachet_disk_queue_jobs_total{{{}}}", label(&io, d, "write"))
                ),
                "2",
                "a write and a flush on disk {d}"
            );
        }
        assert_eq!(
            sample(
                &io,
                &format!("cachet_disk_queue_jobs_total{{{}}}", label(&io, 0, "read"))
            ),
            "2"
        );
        assert_eq!(
            sample(
                &io,
                &format!("cachet_disk_queue_capacity{{{}}}", label(&io, 1, "read"))
            ),
            "256"
        );
        io.close();
        // Closed: reads are refused and writes are not run.
        assert!(matches!(io.get(&keys[1]).await, Read::Busy));
        assert!(!io.try_write(1, Box::new(|_: &DiskSet| panic!("ran"))));
        io.flush().await;
    }

    /// A disk whose reads stall fills its own queue and then refuses, while
    /// the other disks' reads finish at once.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_stalled_disk_does_not_hold_up_the_others() {
        let (_dirs, set) = set(4, "io-stall");
        let settings = IoSettings {
            readers: 2,
            read_queue: 3,
            write_queue: 8,
        };
        let io = Arc::new(IoQueues::start(set.clone(), settings).unwrap());
        let mut n = 0;
        let keys: Vec<Vec<Key>> = (0..4)
            .map(|d| (0..8).map(|_| key_on(&set, d, &mut n)).collect())
            .collect();
        for k in keys.iter().flatten() {
            put(&set, k, "v");
        }
        // Disk 0 stalls: its store's lock is held, as a read stuck in the
        // kernel would hold the thread.
        let (held, holding) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let staller = {
            let set = set.clone();
            std::thread::spawn(move || {
                let mut store = set.disks()[0].store.write().unwrap();
                held.send(()).unwrap();
                let _ = released.recv();
                // Still the store disk 0 had: the stall changed nothing.
                assert!(store.as_mut().is_some());
            })
        };
        holding.recv().unwrap();
        // Two reads take disk 0's two threads, then three more fill its
        // queue.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut stuck = Vec::new();
        for (i, k) in keys[0][..5].iter().enumerate() {
            let (io2, k) = (io.clone(), k.clone());
            stuck.push(tokio::spawn(async move { io2.get(&k).await }));
            let (taken, depth) = if i < 2 {
                (i as u64 + 1, 0)
            } else {
                (2, i as u64 - 1)
            };
            while io.disks[0].reads.stats().jobs < taken || io.depth(0).0 < depth {
                assert!(Instant::now() < deadline, "read {i} of disk 0 not queued");
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
        assert_eq!(io.depth(0).0, 3);
        // The next read of disk 0 is refused without waiting.
        assert!(matches!(io.get(&keys[0][5]).await, Read::Busy));
        // Every read of the other disks is served meanwhile.
        let started = Instant::now();
        for disk_keys in &keys[1..] {
            for k in disk_keys {
                assert_eq!(body(io.get(k).await).as_deref(), Some("v"));
            }
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        // Writes to disk 0 wait in its own queue; others' still land.
        let k = keys[1][0].clone();
        assert!(io.try_write(1, Box::new(move |s: &DiskSet| put(s, &k, "w"))));
        let k0 = keys[0][7].clone();
        assert!(io.try_write(0, Box::new(move |s: &DiskSet| put(s, &k0, "w"))));
        let flushed = {
            let io = io.clone();
            tokio::spawn(async move { io.flush().await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!flushed.is_finished(), "a flush waits for the stalled disk");
        assert_eq!(body(io.get(&keys[1][0]).await).as_deref(), Some("w"));
        let depth = sample(
            &io,
            &format!("cachet_disk_queue_depth{{{}}}", label(&io, 0, "read")),
        );
        assert_eq!(depth, "3");
        assert_eq!(
            sample(
                &io,
                &format!(
                    "cachet_disk_queue_rejected_total{{{}}}",
                    label(&io, 0, "read")
                )
            ),
            "1"
        );
        assert_eq!(
            sample(
                &io,
                &format!(
                    "cachet_disk_queue_rejected_total{{{}}}",
                    label(&io, 1, "read")
                )
            ),
            "0"
        );
        // Disk 0 recovers: everything queued is served.
        release.send(()).unwrap();
        staller.join().unwrap();
        for t in stuck {
            assert_eq!(body(t.await.unwrap()).as_deref(), Some("v"));
        }
        flushed.await.unwrap();
        assert_eq!(body(io.get(&keys[0][7]).await).as_deref(), Some("w"));
        let waited: f64 = sample(
            &io,
            &format!(
                "cachet_disk_queue_wait_seconds_total{{{}}}",
                label(&io, 0, "read")
            ),
        )
        .parse()
        .unwrap();
        assert!(waited > 0.0);
    }

    #[test]
    fn reads_whose_callers_left_are_dropped_unread() {
        let (_dirs, set) = set(1, "io-cancel");
        let mut n = 0;
        let key = key_on(&set, 0, &mut n);
        put(&set, &key, "v");
        let reads = [Arc::new(Queue::new(4))];
        let (reply, answer) = oneshot::channel();
        drop(answer);
        assert!(
            reads[0]
                .try_push(ReadJob {
                    key: key.clone(),
                    reply,
                    moved: false,
                })
                .is_ok()
        );
        let (reply, mut answer) = oneshot::channel();
        assert!(
            reads[0]
                .try_push(ReadJob {
                    key,
                    reply,
                    moved: false
                })
                .is_ok()
        );
        reads[0].close();
        read_loop(&set, 0, &reads);
        assert!(answer.try_recv().unwrap().is_some());
        assert_eq!(reads[0].stats().jobs, 2);
    }

    #[test]
    fn a_read_of_a_key_moved_meanwhile_is_passed_to_its_new_disk() {
        let dirs: Vec<TempDir> = (0..2)
            .map(|i| TempDir::new(&format!("io-moved-{i}")))
            .collect();
        let specs: Vec<DiskSpec> = dirs
            .iter()
            .map(|d| DiskSpec::new(d.0.clone(), 1 << 20))
            .collect();
        // Written with one disk, so the keys placed on disk 1 are on 0.
        let keys: Vec<Key> = (0..40).map(|i| Key::from(format!("h/{i}"))).collect();
        {
            let one = DiskSet::open(&specs[..1]).unwrap();
            for key in &keys {
                put(&one, key, "v");
            }
        }
        let set = DiskSet::open(&specs).unwrap();
        let mut moving = keys.iter().filter(|k| set.place(k) == 1).cloned();
        let (a, b) = (moving.next().unwrap(), moving.next().unwrap());
        let reads = [Arc::new(Queue::new(4)), Arc::new(Queue::new(1))];
        let queue = |key: &Key| {
            let (reply, answer) = oneshot::channel();
            let job = ReadJob {
                key: key.clone(),
                reply,
                moved: false,
            };
            assert!(reads[0].try_push(job).is_ok());
            answer
        };
        // Queued for disk 0, then moved to disk 1 before it was read.
        let (mut first, mut second) = (queue(&a), queue(&b));
        for key in [&a, &b] {
            assert!(matches!(
                set.relocate(key, 0, 1),
                super::super::rebalance::Relocation::Moved { .. }
            ));
        }
        // Disk 1's queue takes one: the other read is a miss.
        reads[0].close();
        read_loop(&set, 0, &reads);
        assert_eq!(reads[1].stats().depth, 1);
        assert!(second.try_recv().unwrap().is_none());
        reads[1].close();
        read_loop(&set, 1, &reads);
        let entry = first.try_recv().unwrap().unwrap();
        assert_eq!(entry.variants[0].body, "v");
        // A read passed on once is not passed on again.
        let (reply, mut answer) = oneshot::channel();
        let job = ReadJob {
            key: "h/none".into(),
            reply,
            moved: true,
        };
        let reads = [Arc::new(Queue::new(1))];
        assert!(reads[0].try_push(job).is_ok());
        reads[0].close();
        read_loop(&set, 0, &reads);
        assert!(answer.try_recv().unwrap().is_none());
    }

    #[test]
    fn the_writer_runs_jobs_in_order_and_compacts_when_idle() {
        let dirs: Vec<TempDir> = vec![TempDir::new("io-compact")];
        let set = Arc::new(
            DiskSet::open_with(&[DiskSpec::new(dirs[0].0.clone(), 1 << 20)], 4096).unwrap(),
        );
        let order = Arc::new(Mutex::new(Vec::new()));
        let writes = Queue::new(128);
        // Fill several segments, then overwrite every key so the old
        // segments are dead and due for compaction.
        for round in 0..2 {
            for i in 0..40 {
                let order = order.clone();
                let job = WriteJob::Run(Box::new(move |s: &DiskSet| {
                    let key: Key = format!("h/{i}").into();
                    put(s, &key, if round == 0 { "old-old-old" } else { "new" });
                    order.lock().unwrap().push((round, i));
                }));
                assert!(writes.try_push(job).is_ok());
            }
        }
        writes.close();
        // With the queue closed the writer drains it, compacts until nothing
        // is due, then exits.
        let compactions = Arc::new(AtomicUsize::new(0));
        let c2 = compactions.clone();
        let set2 = set.clone();
        std::thread::spawn(move || {
            write_loop(&set2, 0, &writes);
            c2.fetch_add(1, Ordering::Relaxed);
        })
        .join()
        .unwrap();
        assert_eq!(compactions.load(Ordering::Relaxed), 1);
        let order = order.lock().unwrap();
        assert_eq!(order.len(), 80);
        assert!(order.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(set.len(), 40);
        assert!(set.get("h/3").is_some());
        // The writer compacted until nothing was due; the same writes
        // without it leave compaction due.
        assert!(!set.compact().unwrap());
        let other = TempDir::new("io-compact-ref");
        let reference =
            DiskSet::open_with(&[DiskSpec::new(other.0.clone(), 1 << 20)], 4096).unwrap();
        for body in ["old-old-old", "new"] {
            for i in 0..40 {
                put(&reference, &format!("h/{i}").into(), body);
            }
        }
        assert!(reference.compact().unwrap());
        assert!(set.segments() < reference.segments());
    }

    #[test]
    fn close_joins_every_thread() {
        let (_dirs, set) = set(2, "io-close");
        let io = IoQueues::start(
            set.clone(),
            IoSettings {
                readers: 0,
                ..IoSettings::default()
            },
        )
        .unwrap();
        // At least one reader per disk.
        assert_eq!(io.settings().readers, 1);
        assert_eq!(io.threads.lock().unwrap().len(), 4);
        let barrier = Arc::new(Barrier::new(2));
        let b2 = barrier.clone();
        assert!(io.try_write(
            1,
            Box::new(move |_: &DiskSet| {
                b2.wait();
            })
        ));
        barrier.wait();
        io.close();
        assert!(io.threads.lock().unwrap().is_empty());
        assert_eq!(io.depth(1), (0, 0));
    }
}
