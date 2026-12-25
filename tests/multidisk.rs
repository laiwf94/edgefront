//! The disk tier over four disks, each a directory of its own, with I/O
//! errors injected through the segment store's file wrapper
//! (`edgefront_cache::store::fault`).
//!
//! The directories sit at fixed paths under Cargo's temporary directory
//! for integration tests, so a checkout places every key the same way on
//! every run; the tolerances still hold for any placement seeds, with the
//! object counts chosen so that a miss is many standard deviations away.
mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use cachet::node;
use common::{TestOrigin, handler, http_on, node_config, reply, secrets};
use edgefront_cache::object::{CachedObject, Entry, Key};
use edgefront_cache::policy::Freshness;
use edgefront_cache::store::fault;
use edgefront_cache::store::multidisk::health::{HealthPolicy, Op};
use edgefront_cache::store::multidisk::rebalance::{RebalanceSettings, Rebalancer};
use edgefront_cache::store::multidisk::{DiskSet, DiskSpec};
use http::{HeaderMap, HeaderValue, StatusCode};

/// `n` disk directories at fixed paths, emptied first and removed on drop.
/// Their injected faults are released on drop too.
struct Disks {
    root: PathBuf,
    paths: Vec<PathBuf>,
}

impl Disks {
    fn new(name: &str, n: usize) -> Disks {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("multidisk")
            .join(name);
        let _ = std::fs::remove_dir_all(&root);
        let paths = (0..n).map(|i| root.join(format!("disk{i}"))).collect();
        Disks { root, paths }
    }

    fn specs(&self, max_bytes: u64) -> Vec<DiskSpec> {
        self.paths
            .iter()
            .map(|p| DiskSpec::new(p, max_bytes))
            .collect()
    }
}

impl Drop for Disks {
    fn drop(&mut self) {
        for p in &self.paths {
            fault::release(p);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// An object with a body of `len` bytes, each its index's low byte.
fn entry(len: usize, tag: &'static str) -> Entry {
    let mut headers = HeaderMap::new();
    headers.insert("surrogate-key", HeaderValue::from_static(tag));
    let freshness = Freshness {
        lifetime: Duration::from_secs(3600),
        corrected_initial_age: Duration::ZERO,
        response_time: SystemTime::now(),
    };
    let body: Vec<u8> = (0..len).map(|i| i as u8).collect();
    Entry::single(Arc::new(CachedObject::new(
        StatusCode::OK,
        headers,
        Bytes::from(body),
        freshness,
        &HeaderMap::new(),
    )))
}

/// `count` keys with bodies from 256 to 1,280 bytes, spread by a fixed
/// stride so neighbouring keys differ in size.
fn objects(count: usize, prefix: &str) -> Vec<(Key, Entry)> {
    (0..count)
        .map(|i| {
            let key: Key = format!("{prefix}/obj/{i:06}").into();
            (key, entry(256 + (i * 7919) % 1025, "bulk"))
        })
        .collect()
}

fn fill(set: &DiskSet, objects: &[(Key, Entry)]) {
    for chunk in objects.chunks(2_000) {
        let kept = set
            .put_many(chunk.iter().map(|(k, e)| (k.clone(), e)))
            .unwrap();
        assert_eq!(kept, chunk.len());
    }
}

/// Live record bytes on each disk.
fn bytes_per_disk(set: &DiskSet) -> Vec<u64> {
    set.disks()
        .iter()
        .map(|d| d.store().as_ref().map_or(0, |s| s.bytes()))
        .collect()
}

/// The largest distance from the mean, as a fraction of it.
fn spread(values: &[u64]) -> f64 {
    let mean = values.iter().sum::<u64>() as f64 / values.len() as f64;
    values
        .iter()
        .map(|&v| (v as f64 - mean).abs() / mean)
        .fold(0.0, f64::max)
}

fn body_of(e: &Entry) -> &Bytes {
    &e.variants[0].body
}

#[test]
fn four_disks_spread_objects_within_five_percent_of_even_by_bytes() {
    let disks = Disks::new("balance", 4);
    let set = DiskSet::open(&disks.specs(64 << 20)).unwrap();
    // About 31 MB in all. A disk's share of 40,000 keys has a standard
    // deviation of 0.9% with these sizes, so 5% is more than five away.
    let objects = objects(40_000, "balance");
    fill(&set, &objects);
    let bytes = bytes_per_disk(&set);
    let spread = spread(&bytes);
    println!(
        "bytes per disk {bytes:?}, largest distance from even {:.2}%",
        spread * 100.0
    );
    assert!(
        spread <= 0.05,
        "{bytes:?}: {:.2}% from even",
        spread * 100.0
    );
    assert_eq!(set.len(), objects.len());
    assert_eq!(set.front_len(), objects.len());
    assert_eq!(set.bytes(), bytes.iter().sum::<u64>());
    // Each object is on the disk placement names, and reads back whole.
    for (key, e) in objects.iter().step_by(97) {
        assert_eq!(set.disk_of(key), Some(set.place(key)));
        assert_eq!(body_of(&set.get(key).unwrap()), body_of(e));
    }
    // The statuses the admin API lists agree.
    let statuses = set.statuses();
    let listed: Vec<u64> = statuses.iter().map(|s| s.bytes).collect();
    assert_eq!(listed, bytes);
    assert!(statuses.iter().all(|s| s.state == "ok"));
}

#[test]
fn adding_a_disk_moves_its_share_and_serving_continues_during_the_move() {
    let disks = Disks::new("add", 5);
    let objects = objects(8_000, "add");
    let before = {
        let set = DiskSet::open(&disks.specs(64 << 20)[..4]).unwrap();
        fill(&set, &objects);
        set.shutdown().unwrap();
        objects
            .iter()
            .map(|(k, _)| set.disk_of(k).unwrap())
            .collect::<Vec<_>>()
    };
    let set = Arc::new(DiskSet::open(&disks.specs(64 << 20)).unwrap());
    // The four disks loaded their snapshots; the new one starts empty.
    for disk in &set.disks()[..4] {
        assert!(disk.store().as_ref().unwrap().warm);
    }
    assert!(set.disks()[4].store().as_ref().unwrap().is_empty());
    // Nothing moved by itself: every object is still where it was.
    for ((key, _), &d) in objects.iter().zip(&before) {
        assert_eq!(set.disk_of(key), Some(d));
    }
    // The keys to move are exactly those the new disk takes.
    let taken = objects.iter().filter(|(k, _)| set.place(k) == 4).count();
    let plan = set.plan(set.eligible());
    assert_eq!(plan.keys, taken as u64);
    for ((key, _), &d) in objects.iter().zip(&before) {
        let placed = set.place(key);
        assert!(
            placed == d || placed == 4,
            "{key} would move from disk {d} to disk {placed}"
        );
    }
    // A fifth of the keys, to within 10%: five standard deviations.
    let share = taken as f64 / objects.len() as f64;
    println!(
        "adding a fifth disk moves {taken} of {} keys ({:.2}%, {} bytes)",
        objects.len(),
        share * 100.0,
        plan.bytes
    );
    assert!((0.2 * 0.9..=0.2 * 1.1).contains(&share), "{share}");
    let total: u64 = bytes_per_disk(&set).iter().sum();
    assert!(plan.bytes as f64 <= total as f64 * 0.2 * 1.1, "{plan:?}");

    // Readers go over every key while the move runs, at 4 MiB/s so the
    // pass takes about half a second; every read is a hit.
    let stop = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(AtomicU64::new(0));
    let objects = Arc::new(objects);
    let readers: Vec<_> = (0..4)
        .map(|r| {
            let (set, stop, reads, objects) =
                (set.clone(), stop.clone(), reads.clone(), objects.clone());
            std::thread::spawn(move || {
                let mut i = r * 1_999;
                while !stop.load(Ordering::Relaxed) {
                    let (key, e) = &objects[i % objects.len()];
                    let got = set
                        .get(key)
                        .unwrap_or_else(|| panic!("{key} missed during the move"));
                    assert_eq!(body_of(&got), body_of(e), "{key}");
                    reads.fetch_add(1, Ordering::Relaxed);
                    i += 7;
                }
            })
        })
        .collect();
    let rebalancer = Rebalancer::start(
        set.clone(),
        None,
        RebalanceSettings {
            bytes_per_sec: 4 << 20,
        },
    )
    .unwrap();
    rebalancer.request();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut seen_running = false;
    let progress = loop {
        let p = rebalancer.progress();
        seen_running |= p.state == "running" && p.moved_keys > 0;
        if p.state == "done" {
            break p;
        }
        assert!(Instant::now() < deadline, "{p:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    stop.store(true, Ordering::Relaxed);
    for r in readers {
        r.join().unwrap();
    }
    rebalancer.stop();
    assert!(seen_running, "the pass was not seen running");
    assert!(reads.load(Ordering::Relaxed) > 1_000);
    assert_eq!(progress.planned_keys, taken as u64);
    assert_eq!(progress.moved_keys, taken as u64);
    assert_eq!(progress.moved_bytes, plan.bytes);
    assert_eq!((progress.failed_keys, progress.skipped_keys), (0, 0));
    // Every key is on its placed disk, once, and the old disks lost only
    // what the new one took.
    for (key, e) in objects.iter() {
        let d = set.place(key);
        assert_eq!(set.disk_of(key), Some(d));
        for (other, disk) in set.disks().iter().enumerate() {
            let held = disk.store().as_ref().unwrap().contains(key);
            assert_eq!(held, other == d, "{key} on disk {other}");
        }
        assert_eq!(body_of(&set.get(key).unwrap()), body_of(e));
    }
    assert_eq!(set.len(), objects.len());
    assert_eq!(set.plan(set.eligible()).keys, 0);
    println!("bytes per disk after the move {:?}", bytes_per_disk(&set));
}

/// Readers on every key while disk `faulty`'s reads start failing through
/// `faults`: returns how long the disk took to be excluded, and checks
/// that every read was the right object or, for the failing disk's keys
/// only, a miss.
fn exclude_under_load(
    set: &Arc<DiskSet>,
    objects: &Arc<Vec<(Key, Entry)>>,
    faulty: usize,
    faults: &fault::Faults,
) -> Duration {
    let stop = Arc::new(AtomicBool::new(false));
    let misses = Arc::new(AtomicU64::new(0));
    let readers: Vec<_> = (0..4)
        .map(|r| {
            let (set, stop, misses, objects) =
                (set.clone(), stop.clone(), misses.clone(), objects.clone());
            std::thread::spawn(move || {
                let mut i = r * 1_013;
                while !stop.load(Ordering::Relaxed) {
                    let (key, e) = &objects[i % objects.len()];
                    match set.get(key) {
                        Some(got) => assert_eq!(body_of(&got), body_of(e), "{key}"),
                        None => {
                            assert_eq!(set.place(key), faulty, "{key} missed");
                            misses.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    i += 3;
                }
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    faults.fail_reads(true);
    while set.health().is_eligible(faulty) {
        assert!(start.elapsed() < Duration::from_secs(5), "not excluded");
        std::thread::sleep(Duration::from_micros(200));
    }
    let took = start.elapsed();
    std::thread::sleep(Duration::from_millis(50));
    stop.store(true, Ordering::Relaxed);
    for r in readers {
        r.join().unwrap();
    }
    assert!(misses.load(Ordering::Relaxed) > 0);
    assert!(faults.injected() >= u64::from(set.health().policy().max_errors));
    took
}

#[test]
fn a_disk_failing_reads_under_load_is_excluded_within_a_second() {
    let disks = Disks::new("fail-reads", 4);
    // Registered before the open: a store holds its directory's faults
    // from when it opens.
    let faults = fault::inject(&disks.paths[2]);
    let set = Arc::new(DiskSet::open(&disks.specs(64 << 20)).unwrap());
    let objects = Arc::new(objects(4_000, "fail-reads"));
    fill(&set, &objects);
    let took = exclude_under_load(&set, &objects, 2, &faults);
    println!("disk 2 excluded {took:?} after its reads started failing");
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert_eq!(set.eligible(), 0b1011);
    let errors = set.health().disk(2).errors(Op::Read);
    assert!(
        errors >= u64::from(set.health().policy().max_errors),
        "{errors}"
    );
    let reason = set.health().reason(2).unwrap();
    assert!(reason.contains("injected I/O error on read"), "{reason}");
    // Its objects are misses without a read; the others all hit.
    let injected = faults.injected();
    for (key, e) in objects.iter() {
        match set.place(key) {
            2 => assert!(set.get(key).is_none() && set.disk_of(key).is_none()),
            _ => assert_eq!(body_of(&set.get(key).unwrap()), body_of(e)),
        }
    }
    assert_eq!(faults.injected(), injected);
    // Written again, its objects go to the other disks, each where a set
    // without disk 2 puts it, and nothing else moves.
    let lost: Vec<(Key, Entry)> = objects
        .iter()
        .filter(|(k, _)| set.place(k) == 2)
        .cloned()
        .collect();
    fill(&set, &lost);
    for (key, e) in objects.iter() {
        let d = set.disk_of(key).unwrap();
        assert_eq!(Some(d), set.place_among(key, 0b1011));
        assert_eq!(body_of(&set.get(key).unwrap()), body_of(e));
    }
    assert_eq!(set.len(), objects.len());
}

#[test]
fn a_disk_failing_writes_is_excluded_and_writes_go_to_the_others() {
    let disks = Disks::new("fail-writes", 4);
    let policy = HealthPolicy {
        max_errors: 3,
        window: Duration::from_secs(60),
    };
    let faults = fault::inject(&disks.paths[1]);
    let set = DiskSet::open_with_policy(&disks.specs(64 << 20), policy).unwrap();
    let objects = objects(2_000, "fail-writes");
    fill(&set, &objects[..1_000]);
    faults.fail_writes(true);
    // A write placed on disk 1 fails and is not kept; the third excludes
    // the disk.
    let on_1: Vec<&(Key, Entry)> = objects[1_000..]
        .iter()
        .filter(|(k, _)| set.place(k) == 1)
        .collect();
    for (key, e) in &on_1[..3] {
        assert!(set.health().is_eligible(1));
        assert!(set.put(key, e).is_err());
        assert!(set.get(key).is_none());
    }
    assert!(!set.health().is_eligible(1));
    assert_eq!(set.health().disk(1).errors(Op::Write), 3);
    assert_eq!(faults.injected(), 3);
    // From now on writes succeed, among the other disks.
    fill(&set, &objects[1_000..]);
    for (key, e) in &objects[1_000..] {
        assert_ne!(set.disk_of(key), Some(1));
        assert_eq!(body_of(&set.get(key).unwrap()), body_of(e));
    }
    // What disk 1 held is gone; the rest of the first thousand is served.
    for (key, e) in &objects[..1_000] {
        match set.place(key) {
            1 => assert!(set.get(key).is_none()),
            _ => assert_eq!(body_of(&set.get(key).unwrap()), body_of(e)),
        }
    }
    assert_eq!(faults.injected(), 3);
    // Removals and purges skip the excluded disk; compaction too.
    assert!(set.compact().is_ok());
    let held = set.len();
    assert_eq!(set.purge_tag("bulk"), held);
    assert!(set.is_empty());
    assert_eq!(faults.injected(), 3);
}

#[test]
fn a_disk_that_cannot_be_read_at_startup_starts_excluded_and_comes_back_empty() {
    let disks = Disks::new("fail-open", 4);
    let objects = objects(2_000, "fail-open");
    {
        let set = DiskSet::open(&disks.specs(64 << 20)).unwrap();
        fill(&set, &objects);
        // No snapshot, so the next start scans every segment.
    }
    let faults = fault::inject(&disks.paths[3]);
    faults.fail_reads(true);
    let set = DiskSet::open(&disks.specs(64 << 20)).unwrap();
    assert_eq!(set.eligible(), 0b0111);
    assert_eq!(set.health().disk(3).errors(Op::Open), 1);
    assert!(set.disks()[3].store().is_none());
    let on_3 = objects.iter().filter(|(k, _)| set.place(k) == 3).count();
    assert_eq!(set.len(), objects.len() - on_3);
    for (key, e) in &objects {
        match set.place(key) {
            3 => assert!(set.get(key).is_none()),
            _ => assert_eq!(body_of(&set.get(key).unwrap()), body_of(e)),
        }
    }
    // Including it while it still fails keeps it out.
    assert!(set.include(3).is_err());
    assert_eq!(set.eligible(), 0b0111);
    // Repaired, it comes back empty and takes its keys again.
    faults.fail_reads(false);
    assert!(set.include(3).unwrap());
    assert_eq!(set.eligible(), 0b1111);
    assert_eq!(set.disks()[3].store().as_ref().unwrap().len(), 0);
    let lost: Vec<(Key, Entry)> = objects
        .iter()
        .filter(|(k, _)| set.place(k) == 3)
        .cloned()
        .collect();
    fill(&set, &lost);
    for (key, e) in &objects {
        assert_eq!(set.disk_of(key), Some(set.place(key)));
        assert_eq!(body_of(&set.get(key).unwrap()), body_of(e));
    }
}

/// A node on four disks under load: one disk's reads and writes start
/// failing. The node excludes it within a second, its objects become
/// misses fetched from the origin, and no request is answered 5xx.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_excludes_a_failing_disk_under_load_without_5xx() {
    let o = TestOrigin::start(handler(|parts, _| {
        let body = format!("{:>2048}", parts.uri.path());
        reply(200, &[("cache-control", "max-age=600")], body)
    }))
    .await;
    let disks = Disks::new("node", 4);
    let mut extra = String::from(
        "[cache]\nmemory_bytes = 1048576\nmax_object_bytes = 65536\nshards = 4\n\
         [cache.disk]\nreaders = 2\n",
    );
    for p in &disks.paths {
        extra.push_str(&format!(
            "[[cache.disk.devices]]\npath = \"{}\"\nmax_bytes = 100000000\n",
            p.display()
        ));
    }
    let config = node_config("edge-a", &[o.addr], &extra);
    const OBJECTS: usize = 1_200;
    let client = cachet::origin::client(Duration::from_secs(5));
    {
        let n = node::start(&config, &secrets()).await.unwrap();
        for i in 0..OBJECTS {
            let got = http_on(&client, "GET", n.proxy_addr, &format!("/o/{i}"), &[], "").await;
            assert_eq!(got.status, 200);
        }
        n.proxy.cache.flush().await;
        n.shutdown().await;
    }
    // Registered before the start, so the stores hold the faults; off
    // until the load runs. Memory starts empty: every first read of an
    // object goes to its disk.
    let faults = fault::inject(&disks.paths[2]);
    let n = node::start(&config, &secrets()).await.unwrap();
    let (p, a) = (n.proxy_addr, n.admin_addr);
    let fetched = o.hits();
    let failures = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let load: Vec<_> = (0..8)
        .map(|w| {
            let (client, failures, stop) = (client.clone(), failures.clone(), stop.clone());
            tokio::spawn(async move {
                let mut i = w * 151;
                let mut sent = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let path = format!("/o/{}", i % OBJECTS);
                    let got = http_on(&client, "GET", p, &path, &[], "").await;
                    if got.status != 200 || !got.body.ends_with(path.as_bytes()) {
                        failures.fetch_add(1, Ordering::Relaxed);
                        eprintln!("{path}: {} {:?}", got.status, got.body);
                    }
                    sent += 1;
                    i += 8;
                }
                sent
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let start = Instant::now();
    faults.fail_all(true);
    let took = loop {
        let got = http_on(&client, "GET", a, "/disks", &[], "").await;
        let listed: serde_json::Value = serde_json::from_slice(&got.body).unwrap();
        if listed["eligible"] == 3 {
            assert_eq!(listed["disks"][2]["state"], "excluded");
            break start.elapsed();
        }
        assert!(start.elapsed() < Duration::from_secs(5), "{listed}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    println!("the node excluded disk 2 {took:?} after it started failing");
    // Keep the load on a while after the exclusion.
    tokio::time::sleep(Duration::from_millis(300)).await;
    stop.store(true, Ordering::Relaxed);
    let mut sent = 0;
    for l in load {
        sent += l.await.unwrap();
    }
    assert_eq!(failures.load(Ordering::Relaxed), 0, "of {sent} requests");
    assert!(sent > OBJECTS as u64 / 2, "{sent}");
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert!(faults.injected() > 0);
    // Disk 2's objects were fetched again; the others' came off their
    // disks.
    assert!(o.hits() > fetched, "nothing fetched again");
    let m = http_on(&client, "GET", a, "/metrics", &[], "").await;
    let text = String::from_utf8_lossy(&m.body);
    let line = format!(
        "cachet_disk_excluded{{disk=\"2\",path=\"{}\"}} 1",
        disks.paths[2].display()
    );
    assert!(text.contains(&line), "{line} missing from:\n{text}");
    // Every object is still served, by the three disks left.
    for i in 0..OBJECTS {
        let path = format!("/o/{i}");
        let got = http_on(&client, "GET", p, &path, &[], "").await;
        assert_eq!(got.status, 200, "{path}");
    }
    n.shutdown().await;
}
