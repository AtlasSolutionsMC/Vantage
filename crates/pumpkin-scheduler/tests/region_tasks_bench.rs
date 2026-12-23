//! Release benchmark and concurrent regression coverage for region task queues.
//!
//! Run with `cargo test -p pumpkin-scheduler --release --test region_tasks_bench -- --ignored --nocapture`.
//! Set `VANTAGE_REGION_BENCH_SAMPLES` to change the default of 21 samples.

#![allow(clippy::panic)]

use std::{
    collections::BTreeSet,
    sync::{Arc, Barrier},
    thread,
    time::Instant,
};

use pumpkin_scheduler::{
    RegionDomainId, RegionTask, RegionTaskRegistry, RegionTaskTarget, WorldDomainId,
};

const WORKERS: usize = 8;
const OWNERS: usize = 64;
const WORLD: WorldDomainId = WorldDomainId::new(1);
const HOT: RegionTaskTarget = RegionTaskTarget::new(WORLD, 0, 0);

fn workload(
    count: usize,
    dispersed: bool,
) -> (
    Vec<RegionTaskTarget>,
    Vec<(RegionTaskTarget, RegionDomainId)>,
    Vec<RegionDomainId>,
) {
    if count == 0 {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    if !dispersed {
        let owner = RegionDomainId::new(0);
        return (vec![HOT; count], vec![(HOT, owner)], vec![owner]);
    }
    let targets: Vec<_> = (0..count)
        .map(|i| RegionTaskTarget::new(WORLD, (i as i32) * 17, (i % 71) as i32))
        .collect();
    let claims = targets
        .iter()
        .enumerate()
        .map(|(i, &target)| (target, RegionDomainId::new((i % OWNERS) as u64)))
        .collect();
    let owners = (0..count.min(OWNERS))
        .map(|i| RegionDomainId::new(i as u64))
        .collect();
    (targets, claims, owners)
}

struct Outcome {
    scheduled: Vec<u64>,
    first: Vec<RegionTask>,
    second: Vec<RegionTask>,
    pending: usize,
}

fn validate(outcome: &Outcome, count: usize) {
    assert_eq!(outcome.scheduled.len(), count);
    let expected: BTreeSet<_> = outcome
        .scheduled
        .iter()
        .enumerate()
        .filter_map(|(i, &id)| (i % 4 != 0).then_some(id))
        .collect();
    assert_eq!(expected.len(), count - count.div_ceil(4));
    for batch in [&outcome.first, &outcome.second] {
        let actual: BTreeSet<_> = batch.iter().map(|task| task.id).collect();
        assert_eq!(batch.len(), expected.len(), "duplicate or missing release");
        assert_eq!(actual, expected, "incorrect release");
    }
    assert_eq!(outcome.pending, 0);
}

fn serial(
    targets: &[RegionTaskTarget],
    claims: &[(RegionTaskTarget, RegionDomainId)],
    owners: &[RegionDomainId],
) -> Outcome {
    let registry = RegionTaskRegistry::new();
    let mut scheduled = Vec::with_capacity(targets.len());
    for (i, &target) in targets.iter().enumerate() {
        let id = registry
            .schedule(target, 10, Some(2), "bench".into(), Vec::new())
            .unwrap_or_else(|| panic!("task ID exhausted"));
        scheduled.push(id);
        if i % 4 == 0 {
            assert!(registry.cancel(id));
        }
    }
    assert!(registry.begin_tick(10, claims.iter().copied()));
    let mut first = Vec::new();
    for &owner in owners {
        first.extend(registry.drain_due(10, WORLD, owner));
    }
    assert!(registry.begin_tick(12, claims.iter().copied()));
    let mut second = Vec::new();
    for &owner in owners {
        second.extend(registry.drain_due(12, WORLD, owner));
    }
    registry.cancel_plugin("bench");
    Outcome {
        scheduled,
        first,
        second,
        pending: registry.pending_count(),
    }
}

fn concurrent_drain(registry: &RegionTaskRegistry, tick: u64) -> Vec<RegionTask> {
    let barrier = Barrier::new(WORKERS);
    thread::scope(|scope| {
        let handles: Vec<_> = (0..WORKERS)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    registry.drain_due(tick, WORLD, RegionDomainId::new(0))
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_else(|_| panic!("worker panicked")))
            .collect()
    })
}

fn contended(count: usize) -> Outcome {
    let registry = Arc::new(RegionTaskRegistry::new());
    let barrier = Arc::new(Barrier::new(WORKERS));
    // Return the original index with each ID so cancellation expectations remain deterministic.
    let pairs = thread::scope(|scope| {
        // Spawn every worker before joining any of them.
        #[allow(clippy::needless_collect)]
        let handles: Vec<_> = (0..WORKERS)
            .map(|worker| {
                let registry = Arc::clone(&registry);
                let barrier = Arc::clone(&barrier);
                scope.spawn(move || {
                    barrier.wait();
                    let mut ids = Vec::new();
                    for i in (worker..count).step_by(WORKERS) {
                        let id = registry
                            .schedule(HOT, 10, Some(2), "bench".into(), Vec::new())
                            .unwrap_or_else(|| panic!("task ID exhausted"));
                        if i % 4 == 0 {
                            assert!(registry.cancel(id));
                        }
                        ids.push((i, id));
                    }
                    ids
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_else(|_| panic!("worker panicked")))
            .collect::<Vec<_>>()
    });
    let mut scheduled = vec![0; count];
    for (i, id) in pairs {
        scheduled[i] = id;
    }
    let claims = [(HOT, RegionDomainId::new(0))];
    assert!(registry.begin_tick(10, claims));
    let first = concurrent_drain(&registry, 10);
    assert!(registry.begin_tick(12, claims));
    let second = concurrent_drain(&registry, 12);
    registry.cancel_plugin("bench");
    Outcome {
        scheduled,
        first,
        second,
        pending: registry.pending_count(),
    }
}

#[test]
fn concurrent_same_owner_releases_each_repeat_once() {
    for _ in 0..3 {
        validate(&contended(2_000), 2_000);
    }
}

#[test]
#[ignore = "release-mode performance measurement"]
#[allow(clippy::print_stdout)]
fn region_task_release_benchmark() {
    let samples = std::env::var("VANTAGE_REGION_BENCH_SAMPLES")
        .ok()
        .map_or(21, |value| {
            value
                .parse::<usize>()
                .unwrap_or_else(|_| panic!("invalid sample count"))
        });
    assert!(samples > 0);
    println!(
        "samples={samples} workers={WORKERS}; times include scheduling, 25% cancellation, two tick drains, and plugin cleanup"
    );
    println!(
        "contended times include worker creation and joins; input generation and correctness checks are excluded"
    );
    for count in [0, 100, 1_000, 10_000] {
        for scenario in ["dispersed", "hot", "contended-hot"] {
            let (targets, claims, owners) = workload(count, scenario == "dispersed");
            let mut elapsed = Vec::with_capacity(samples);
            for _ in 0..samples {
                let start = Instant::now();
                let result = if scenario == "contended-hot" {
                    contended(count)
                } else {
                    serial(&targets, &claims, &owners)
                };
                elapsed.push(start.elapsed().as_secs_f64() * 1_000.0);
                validate(&result, count);
            }
            elapsed.sort_by(f64::total_cmp);
            let percentile = |p: usize| elapsed[(samples * p).div_ceil(100).saturating_sub(1)];
            println!(
                "tasks={count:5} scenario={scenario:13} p50_ms={:.3} p95_ms={:.3}",
                percentile(50),
                percentile(95)
            );
        }
    }
}
