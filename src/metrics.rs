//! cachet's metric families: counters and a latency histogram on relaxed
//! atomics, rendered in the Prometheus text exposition format with the
//! helpers in `edgefront_core::metrics`.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub use edgefront_core::metrics::Histogram;
use edgefront_core::metrics::{Kind, counter, family, gauge};

use edgefront_cache::media::image::metrics::ImageMetrics;

use crate::origin::OriginPool;
use crate::policy::NotStorable;
use crate::store::Cache;

/// How a request was answered, for the requests counter: the cache layer
/// marks each response with one.
pub use crate::layer::Outcome;

const NOT_STORABLE: [NotStorable; 9] = [
    NotStorable::Method,
    NotStorable::RequestNoStore,
    NotStorable::Status,
    NotStorable::NoStore,
    NotStorable::Private,
    NotStorable::Authorization,
    NotStorable::VaryStar,
    NotStorable::SetCookie,
    NotStorable::NeverReusable,
];

#[derive(Debug, Default)]
pub struct Metrics {
    requests: [AtomicU64; Outcome::ALL.len()],
    not_stored: [AtomicU64; NOT_STORABLE.len()],
    pub collapsed: AtomicU64,
    pub background_refreshes: AtomicU64,
    pub early_hints: AtomicU64,
    pub streamed_uncached: AtomicU64,
    pub purges_local: AtomicU64,
    pub purges_peer: AtomicU64,
    pub purged_objects: AtomicU64,
    pub gossip_sent: AtomicU64,
    pub gossip_retries: AtomicU64,
    pub gossip_dropped: AtomicU64,
    pub gossip_rejected: AtomicU64,
    pub latency: Histogram,
    /// The image pipeline's transforms and refusals.
    pub images: Arc<ImageMetrics>,
}

/// The cache layer's events, counted.
impl crate::layer::Observer for Metrics {
    fn not_stored(&self, reason: NotStorable) {
        Metrics::not_stored(self, reason);
    }

    fn streamed_uncached(&self) {
        self.streamed_uncached.fetch_add(1, Ordering::Relaxed);
    }

    fn collapsed(&self) {
        self.collapsed.fetch_add(1, Ordering::Relaxed);
    }

    fn background_refresh(&self) {
        self.background_refreshes.fetch_add(1, Ordering::Relaxed);
    }

    fn early_hints(&self) {
        self.early_hints.fetch_add(1, Ordering::Relaxed);
    }
}

/// The tier families, for a node in a cluster.
pub fn render_tier(tier: &edgefront_cache::tier::Tier) -> String {
    use edgefront_cache::tier::TierStats;
    let mut out = String::new();
    let s = &tier.stats;
    let view = tier.view();
    for (name, help, value) in [
        (
            "cachet_tier_owner_fetches_total",
            "Misses sent to the key's owner among the edge nodes.",
            TierStats::get(&s.owner_fetches),
        ),
        (
            "cachet_tier_shield_fetches_total",
            "Misses sent to a shield.",
            TierStats::get(&s.shield_fetches),
        ),
        (
            "cachet_tier_fallbacks_total",
            "Owner or shield fetches that failed and went to the origin.",
            TierStats::get(&s.fallbacks),
        ),
        (
            "cachet_tier_hot_promoted_total",
            "Keys that became hot on this node.",
            TierStats::get(&s.hot_promoted),
        ),
        (
            "cachet_tier_hot_demoted_total",
            "Hot keys that cooled down on this node.",
            TierStats::get(&s.hot_demoted),
        ),
        (
            "cachet_tier_replicas_sent_total",
            "Hot keys this node owns pushed to a runner-up.",
            TierStats::get(&s.replicas_sent),
        ),
    ] {
        counter(&mut out, name, help, value);
    }
    gauge(
        &mut out,
        "cachet_tier_members",
        "Live members this node sees, itself included.",
        view.http.len() as u64,
    );
    out
}

impl Metrics {
    pub fn request(&self, outcome: Outcome, elapsed: Duration) {
        let i = Outcome::ALL
            .iter()
            .position(|o| *o == outcome)
            .expect("listed");
        self.requests[i].fetch_add(1, Ordering::Relaxed);
        self.latency.observe(elapsed);
    }

    pub fn requests(&self, outcome: Outcome) -> u64 {
        let i = Outcome::ALL
            .iter()
            .position(|o| *o == outcome)
            .expect("listed");
        self.requests[i].load(Ordering::Relaxed)
    }

    pub fn not_stored(&self, reason: NotStorable) {
        let i = NOT_STORABLE
            .iter()
            .position(|r| *r == reason)
            .expect("listed");
        self.not_stored[i].fetch_add(1, Ordering::Relaxed);
    }

    /// Renders every family in the text exposition format.
    pub fn render(&self, cache: &Cache, pool: &OriginPool, in_flight: usize) -> String {
        let mut out = String::with_capacity(4096);
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);

        family(
            &mut out,
            "cachet_requests_total",
            "Client requests by how they were answered.",
            Kind::Counter,
        );
        for (o, n) in Outcome::ALL.iter().zip(&self.requests) {
            let _ = writeln!(
                out,
                "cachet_requests_total{{outcome=\"{}\"}} {}",
                o.as_str(),
                get(n)
            );
        }
        family(
            &mut out,
            "cachet_not_stored_total",
            "Origin responses not stored, by reason.",
            Kind::Counter,
        );
        for (r, n) in NOT_STORABLE.iter().zip(&self.not_stored) {
            let _ = writeln!(
                out,
                "cachet_not_stored_total{{reason=\"{}\"}} {}",
                r.as_str(),
                get(n)
            );
        }
        family(
            &mut out,
            "cachet_request_duration_seconds",
            "Time to answer client requests.",
            Kind::Histogram,
        );
        self.latency
            .render(&mut out, "cachet_request_duration_seconds");

        counter(
            &mut out,
            "cachet_collapsed_requests_total",
            "Requests that waited on another request's origin fetch.",
            get(&self.collapsed),
        );
        counter(
            &mut out,
            "cachet_background_refreshes_total",
            "Stale-while-revalidate refreshes started.",
            get(&self.background_refreshes),
        );
        counter(
            &mut out,
            "cachet_early_hints_total",
            "103 Early Hints sent before an origin fetch.",
            get(&self.early_hints),
        );
        counter(
            &mut out,
            "cachet_streamed_uncached_total",
            "Responses too large to buffer, streamed without caching.",
            get(&self.streamed_uncached),
        );
        counter(
            &mut out,
            "cachet_purges_local_total",
            "Purge requests received through the admin API.",
            get(&self.purges_local),
        );
        counter(
            &mut out,
            "cachet_purges_peer_total",
            "Purge messages applied from peers.",
            get(&self.purges_peer),
        );
        counter(
            &mut out,
            "cachet_purged_objects_total",
            "URLs removed by purges.",
            get(&self.purged_objects),
        );
        counter(
            &mut out,
            "cachet_gossip_sent_total",
            "Purge messages delivered to peers.",
            get(&self.gossip_sent),
        );
        counter(
            &mut out,
            "cachet_gossip_retries_total",
            "Purge deliveries retried after a failure.",
            get(&self.gossip_retries),
        );
        counter(
            &mut out,
            "cachet_gossip_dropped_total",
            "Purge deliveries abandoned after the retry window or a full queue.",
            get(&self.gossip_dropped),
        );
        counter(
            &mut out,
            "cachet_gossip_rejected_total",
            "Peer purge messages rejected: bad signature, stale or replayed.",
            get(&self.gossip_rejected),
        );

        let s = &cache.stats;
        counter(
            &mut out,
            "cachet_memory_evictions_total",
            "Entries evicted from the memory tier.",
            get(&s.memory_evictions),
        );
        counter(
            &mut out,
            "cachet_disk_hits_total",
            "Lookups answered by the disk tier.",
            get(&s.disk_hits),
        );
        counter(
            &mut out,
            "cachet_disk_writes_total",
            "Entries written to the disk tier.",
            get(&s.disk_writes),
        );
        counter(
            &mut out,
            "cachet_disk_write_errors_total",
            "Disk tier writes that failed.",
            get(&s.disk_write_errors),
        );
        counter(
            &mut out,
            "cachet_disk_queue_full_total",
            "Disk tier writes skipped because the queue was full.",
            get(&s.disk_queue_full),
        );
        counter(
            &mut out,
            "cachet_disk_held_back_total",
            "Stored objects the admission filter kept off disk on their first request.",
            get(&s.disk_held_back),
        );
        counter(
            &mut out,
            "cachet_disk_admitted_late_total",
            "Held-back objects written to disk once they were requested again.",
            get(&s.disk_admitted_late),
        );
        gauge(
            &mut out,
            "cachet_memory_bytes",
            "Bytes held by the memory tier.",
            cache.memory().bytes() as u64,
        );
        gauge(
            &mut out,
            "cachet_memory_capacity_bytes",
            "Byte budget of the memory tier.",
            cache.memory().capacity() as u64,
        );
        gauge(
            &mut out,
            "cachet_memory_objects",
            "URLs held by the memory tier.",
            cache.memory().len() as u64,
        );
        if let Some(disk) = cache.disk() {
            gauge(
                &mut out,
                "cachet_disk_bytes",
                "Bytes held by the disk tier.",
                disk.bytes(),
            );
            gauge(
                &mut out,
                "cachet_disk_objects",
                "URLs held by the disk tier.",
                disk.len() as u64,
            );
            gauge(
                &mut out,
                "cachet_disk_segment_bytes",
                "Bytes of the disk tier's segment files, dead records included.",
                disk.disk_bytes(),
            );
            gauge(
                &mut out,
                "cachet_disk_segments",
                "Segment files of the disk tier.",
                disk.segments(),
            );
            counter(
                &mut out,
                "cachet_disk_user_bytes_total",
                "Record bytes the cache asked the disk tier to write.",
                disk.counter(|s| &s.user_bytes),
            );
            counter(
                &mut out,
                "cachet_disk_written_bytes_total",
                "Bytes the disk tier wrote: records, tombstones and compaction's copies. Over cachet_disk_user_bytes_total, the write amplification.",
                disk.counter(|s| &s.written_bytes),
            );
            counter(
                &mut out,
                "cachet_disk_compacted_bytes_total",
                "Bytes compaction copied to the head of the log.",
                disk.counter(|s| &s.compacted_bytes),
            );
            // Per disk: state, errors, contents and I/O queues.
            cache.render_disk_metrics(&mut out, "cachet");
        }
        gauge(
            &mut out,
            "cachet_origin_fetches_in_flight",
            "Origin fetches shared through request collapsing.",
            in_flight as u64,
        );

        family(
            &mut out,
            "cachet_origin_up",
            "Whether the origin is currently considered healthy.",
            Kind::Gauge,
        );
        for o in pool.origins() {
            let _ = writeln!(
                out,
                "cachet_origin_up{{origin=\"{}\"}} {}",
                o.name,
                u8::from(o.is_healthy())
            );
        }
        family(
            &mut out,
            "cachet_origin_requests_total",
            "Requests sent to each origin.",
            Kind::Counter,
        );
        for o in pool.origins() {
            let _ = writeln!(
                out,
                "cachet_origin_requests_total{{origin=\"{}\"}} {}",
                o.name,
                get(&o.requests)
            );
        }
        family(
            &mut out,
            "cachet_origin_errors_total",
            "Requests to each origin that failed without a response.",
            Kind::Counter,
        );
        for o in pool.origins() {
            let _ = writeln!(
                out,
                "cachet_origin_errors_total{{origin=\"{}\"}} {}",
                o.name,
                get(&o.errors)
            );
        }
        self.images.render(&mut out, "cachet");
        out
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::origin::{HealthSettings, Origin, client};
    use crate::store::{CacheSettings, DiskSettings};

    /// A fresh directory under the system temp dir, removed on drop.
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("cachet-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            TempDir(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn every_rendered_line_parses() {
        let m = Metrics::default();
        m.request(Outcome::Hit, Duration::from_micros(50));
        m.request(Outcome::Miss, Duration::from_millis(30));
        m.request(Outcome::Error, Duration::from_secs(60));
        m.not_stored(NotStorable::Private);
        m.images.transformed(
            edgefront_cache::media::image::options::Format::Webp,
            9_000,
            3_000,
            Duration::from_millis(20),
        );
        m.images.refused_for("pixels");
        let dir = TempDir::new("metrics");
        let cache = Cache::new(&CacheSettings {
            disk: Some(DiskSettings {
                queue: 4,
                admission: crate::store::admission::AdmissionKind::SecondHit,
                admission_window: 1_000,
                ..DiskSettings::single(dir.0.clone(), 1 << 20)
            }),
            ..CacheSettings::default()
        })
        .unwrap();
        let pool = OriginPool::new(
            vec![Arc::new(Origin::new(
                "primary",
                "127.0.0.1:1".parse().unwrap(),
            ))],
            client(Duration::from_secs(1)),
            Duration::from_secs(1),
            HealthSettings::default(),
        );
        let text = m.render(&cache, &pool, 2);
        let mut families = std::collections::HashSet::new();
        for line in text.lines() {
            if let Some(help) = line.strip_prefix("# HELP ") {
                let name = help.split(' ').next().unwrap();
                assert!(families.insert(name.to_string()), "{name} twice");
            }
            if line.starts_with('#') {
                assert!(
                    line.starts_with("# HELP cachet_") || line.starts_with("# TYPE cachet_"),
                    "{line}"
                );
                continue;
            }
            let (series, value) = line.rsplit_once(' ').unwrap();
            assert!(series.starts_with("cachet_"), "{line}");
            assert!(value.parse::<f64>().is_ok(), "{line}");
        }
        assert!(text.contains("cachet_requests_total{outcome=\"hit\"} 1"));
        assert!(text.contains("cachet_not_stored_total{reason=\"private\"} 1"));
        assert!(text.contains("cachet_request_duration_seconds_bucket{le=\"0.0001\"} 1"));
        assert!(text.contains("cachet_request_duration_seconds_bucket{le=\"+Inf\"} 3"));
        assert!(text.contains("cachet_request_duration_seconds_count 3"));
        assert!(text.contains("cachet_origin_up{origin=\"primary\"} 1"));
        assert!(text.contains("cachet_disk_objects 0"));
        let path = dir.0.display();
        assert!(text.contains("cachet_disks_eligible 1"));
        assert!(text.contains(&format!(
            "cachet_disk_store_objects{{disk=\"0\",path=\"{path}\"}} 0"
        )));
        assert!(text.contains(&format!(
            "cachet_disk_queue_depth{{disk=\"0\",path=\"{path}\",queue=\"read\"}} 0"
        )));
        assert!(text.contains(&format!(
            "cachet_disk_queue_capacity{{disk=\"0\",path=\"{path}\",queue=\"write\"}} 4"
        )));
        assert!(text.contains("cachet_disk_held_back_total 0"));
        assert!(text.contains("cachet_origin_fetches_in_flight 2"));
        assert!(text.contains("cachet_image_transforms_total{format=\"webp\"} 1"));
        assert!(text.contains("cachet_image_saved_bytes_total 6000"));
        assert!(text.contains("cachet_image_transform_cpu_seconds_count 1"));
        assert!(text.contains("cachet_image_refused_total{reason=\"pixels\"} 1"));
        assert_eq!(m.requests(Outcome::Hit), 1);
    }
}
