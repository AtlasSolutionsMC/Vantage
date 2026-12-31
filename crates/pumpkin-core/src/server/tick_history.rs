use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use arc_swap::ArcSwap;
use pumpkin_scheduler::RegionRoute;
use pumpkin_world::region::{DeferredRegions, RegionDirectory};
use rustc_hash::FxHashMap;

// Fixed time buckets bound memory even during /tick sprint.
const BUCKET_NANOS: i64 = 100_000_000;
const SECOND: i64 = 1_000_000_000;
const RETENTION: i64 = 15 * 60 * SECOND;

/// A route includes its generation; a split or merge must not inherit another region's work.
#[derive(Default)]
pub struct RegionTimings {
    snapshot: ArcSwap<RegionSamples>,
}

#[derive(Default)]
struct RegionSamples {
    revision: Option<u64>,
    routes: FxHashMap<RegionRoute, Arc<RegionTimer>>,
}

#[derive(Default)]
struct RegionTimer {
    work_nanos: AtomicU64,
    history: Mutex<RegionHistory>,
}

#[derive(Default)]
struct RegionHistory {
    intervals: VecDeque<Interval>,
    totals: TickTotals,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct TickTotals {
    pub ticks: u64,
    pub busy: Duration,
}

struct Interval {
    start: Instant,
    ticks: u64,
    busy: Duration,
}

#[derive(Clone, Copy)]
pub struct RegionReport {
    pub tps: f64,
    pub mspt: f64,
    pub utilisation: f64,
}

impl RegionTimer {
    // Count a tick only when the region is eligible again. Late phases contribute
    // to their original tick and skipped deadlines lower the measured rate.
    fn advance(&self, now: Instant) {
        let mut history = self
            .history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let busy = Duration::from_nanos(self.work_nanos.swap(0, Ordering::Relaxed));
        let RegionHistory {
            intervals: samples,
            totals,
        } = &mut *history;
        if let Some(last) = samples.back_mut() {
            totals.ticks += 1;
            totals.busy += busy;
            last.ticks += 1;
            last.busy += busy;
            if now.duration_since(last.start) < Duration::from_secs(1) {
                return;
            }
        }
        while samples
            .front()
            .is_some_and(|s| now.duration_since(s.start) >= Duration::from_secs(60))
        {
            samples.pop_front();
        }
        samples.push_back(Interval {
            start: now,
            ticks: 0,
            busy: Duration::ZERO,
        });
    }

    fn reports(&self, now: Instant) -> [Option<RegionReport>; 2] {
        let history = self
            .history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        [15, 60].map(|seconds| {
            let mut ticks = 0;
            let mut busy = Duration::ZERO;
            let mut elapsed = Duration::ZERO;
            for sample in history.intervals.iter().rev() {
                let age = now.duration_since(sample.start);
                if age > Duration::from_secs(seconds) {
                    break;
                }
                elapsed = age;
                ticks += sample.ticks;
                busy += sample.busy;
            }
            if ticks == 0 || elapsed.is_zero() {
                return None;
            }
            Some(RegionReport {
                tps: ticks as f64 / elapsed.as_secs_f64(),
                mspt: busy.as_secs_f64() * 1000.0 / ticks as f64,
                utilisation: busy.as_secs_f64() / elapsed.as_secs_f64(),
            })
        })
    }
}

impl RegionTimings {
    pub(crate) fn begin(
        &self,
        regions: &RegionDirectory,
        deferred: &DeferredRegions,
        now: Instant,
    ) {
        let revision = regions.revision();
        let mut snapshot = self.snapshot.load();
        if snapshot.revision != Some(revision) {
            let routes = regions
                .routes()
                .into_iter()
                .map(|route| {
                    let timer = snapshot.routes.get(&route).cloned().unwrap_or_default();
                    (route, timer)
                })
                .collect();
            self.snapshot.store(Arc::new(RegionSamples {
                revision: Some(revision),
                routes,
            }));
            snapshot = self.snapshot.load();
        }
        for (route, timer) in &snapshot.routes {
            if !deferred.contains(*route) {
                timer.advance(now);
            }
        }
    }

    pub(crate) fn clear(&self) {
        if self.snapshot.load().revision.is_some() {
            self.snapshot.store(Arc::default());
        }
    }

    /// Record elapsed callback time, including any work shared by several regions.
    pub(crate) fn record(&self, routes: &[RegionRoute], elapsed: Duration) {
        let snapshot = self.snapshot.load();
        for route in routes {
            if let Some(timer) = snapshot.routes.get(route) {
                timer
                    .work_nanos
                    .fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);
            }
        }
    }

    pub(crate) fn reports(&self, route: RegionRoute, now: Instant) -> [Option<RegionReport>; 2] {
        self.snapshot
            .load()
            .routes
            .get(&route)
            .map_or([None; 2], |timer| timer.reports(now))
    }

    pub(crate) fn totals(&self, route: RegionRoute) -> Option<TickTotals> {
        let snapshot = self.snapshot.load();
        let timer = snapshot.routes.get(&route)?;
        Some(
            timer
                .history
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .totals,
        )
    }
}

#[derive(Default)]
pub struct TickHistory {
    buckets: VecDeque<Sample>,
    pub(crate) totals: TickTotals,
}

#[derive(Clone, Copy)]
struct Sample {
    first: i64,
    last: i64,
    count: u64,
    total: i64,
    min: i64,
    max: i64,
}

impl TickHistory {
    pub(super) fn record(&mut self, start: i64, duration: i64) {
        self.totals.ticks += 1;
        self.totals.busy += Duration::from_nanos(duration.max(0) as u64);
        if self
            .buckets
            .back()
            .is_some_and(|sample| start < sample.last)
        {
            self.buckets.clear();
        }
        if let Some(last) = self.buckets.back_mut()
            && last.first / BUCKET_NANOS == start / BUCKET_NANOS
        {
            last.last = start;
            last.count += 1;
            last.total += duration;
            last.min = last.min.min(duration);
            last.max = last.max.max(duration);
            return;
        }
        while self
            .buckets
            .front()
            .is_some_and(|sample| sample.first <= start - RETENTION)
        {
            self.buckets.pop_front();
        }
        self.buckets.push_back(Sample {
            first: start,
            last: start,
            count: 1,
            total: duration,
            min: duration,
            max: duration,
        });
    }

    fn recent(&self, seconds: i64) -> impl Iterator<Item = &Sample> {
        let cutoff = self.buckets.back().map_or(0, |s| s.last) - seconds * SECOND;
        self.buckets
            .iter()
            .rev()
            // A bucket straddling the cutoff also contains work outside the window.
            .take_while(move |s| s.first > cutoff)
    }

    pub(crate) fn tps(&self, target: f64) -> [f64; 3] {
        [60, 300, 900].map(|seconds| {
            let mut samples = self.recent(seconds);
            let Some(latest) = samples.next() else {
                return target;
            };
            let mut first = latest.first;
            let mut count = latest.count;
            for sample in samples {
                first = sample.first;
                count += sample.count;
            }
            // N completed tick starts span N - 1 intervals, including idle time.
            if first == latest.last {
                target
            } else {
                (count - 1) as f64 * SECOND as f64 / (latest.last - first) as f64
            }
        })
    }

    pub(crate) fn mspt(&self) -> [[f64; 3]; 3] {
        [5, 10, 60].map(|seconds| {
            let mut samples = self.recent(seconds).copied();
            let Some(mut stats) = samples.next() else {
                return [0.0; 3];
            };
            for sample in samples {
                stats.count += sample.count;
                stats.total += sample.total;
                stats.min = stats.min.min(sample.min);
                stats.max = stats.max.max(sample.max);
            }
            [
                stats.total as f64 / stats.count as f64,
                stats.min as f64,
                stats.max as f64,
            ]
            .map(|nanos| nanos / 1_000_000.0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_intervals_and_busy_time_have_different_windows() {
        let mut ticks = TickHistory::default();
        for i in 0..1_200 {
            ticks.record(i * SECOND / 20, 12_000_000);
        }
        for i in 0..600 {
            let duration = if i < 550 { 6_000_000 } else { 2_000_000 };
            ticks.record(60 * SECOND + i * SECOND / 10, duration);
        }
        let [minute, five, fifteen] = ticks.tps(20.0);
        assert!((minute - 10.0).abs() < 0.01);
        assert!((14.9..15.1).contains(&five) && (14.9..15.1).contains(&fifteen));
        let [short, medium, long] = ticks.mspt();
        assert_eq!(short, [2.0, 2.0, 2.0]);
        assert_eq!(medium, [4.0, 2.0, 6.0]);
        assert_eq!(long[2], 6.0);
    }

    #[test]
    fn delayed_region_counts_completed_intervals_and_expires_old_work() {
        let timer = RegionTimer::default();
        let start = Instant::now();
        timer.advance(start);
        timer.work_nanos.store(70_000_000, Ordering::Relaxed);
        let resumed = start + Duration::from_millis(100);
        timer.advance(resumed);
        let report = timer.reports(resumed)[0].expect("region has ticked once");
        assert!((report.tps - 10.0).abs() < 0.01);
        assert!((report.mspt - 70.0).abs() < 0.01);
        assert!((report.utilisation - 0.7).abs() < 0.01);
        let [short, long] = timer.reports(start + Duration::from_secs(16));
        assert!(short.is_none() && long.is_some());
    }
}
