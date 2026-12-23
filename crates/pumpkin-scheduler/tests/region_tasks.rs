use pumpkin_scheduler::{RegionDomainId, RegionTaskRegistry, RegionTaskTarget, WorldDomainId};

const fn target(world: u64, x: i32, z: i32) -> RegionTaskTarget {
    RegionTaskTarget::new(WorldDomainId::new(world), x, z)
}

fn schedule(
    registry: &RegionTaskRegistry,
    target: RegionTaskTarget,
    tick: u64,
    period: Option<u64>,
) -> Option<u64> {
    registry.schedule(target, tick, period, "test".into(), Vec::new())
}

#[test]
fn exact_chunks_do_not_share_a_fixed_region_or_world() {
    let registry = RegionTaskRegistry::new();
    let a = target(1, 0, 0);
    let b = target(1, 7, 7);
    let other_world = target(2, 0, 0);
    let negative = target(1, -1, -8);
    let a_id = schedule(&registry, a, 5, None);
    let b_id = schedule(&registry, b, 5, None);
    let world_id = schedule(&registry, other_world, 5, None);
    let negative_id = schedule(&registry, negative, 5, None);
    let first = RegionDomainId::new(10);
    let second = RegionDomainId::new(20);
    assert!(registry.begin_tick(
        5,
        [
            (a, first),
            (b, second),
            (other_world, first),
            (negative, second)
        ]
    ));
    let due = registry.drain_due(5, a.world, first);
    assert_eq!(
        due.iter().map(|task| Some(task.id)).collect::<Vec<_>>(),
        [a_id]
    );
    let due = registry.drain_due(5, b.world, second);
    assert_eq!(
        due.iter().map(|task| Some(task.id)).collect::<Vec<_>>(),
        [b_id, negative_id]
    );
    let due = registry.drain_due(5, other_world.world, first);
    assert_eq!(
        due.iter().map(|task| Some(task.id)).collect::<Vec<_>>(),
        [world_id]
    );
    assert_eq!(registry.pending_count(), 0);
}

#[test]
fn ambiguous_and_unclaimed_targets_defer_until_a_new_tick_resolves_the_split() {
    let registry = RegionTaskRegistry::new();
    let a = target(1, -1, 7);
    let b = target(1, 0, 0);
    let first = RegionDomainId::new(1);
    let second = RegionDomainId::new(2);
    let a_id = schedule(&registry, a, 1, None);
    let b_id = schedule(&registry, b, 1, None);
    assert!(registry.begin_tick(1, [(a, first), (a, second), (a, first)]));
    assert!(registry.drain_due(1, a.world, first).is_empty());
    assert!(registry.drain_due(1, a.world, second).is_empty());
    assert!(!registry.begin_tick(1, [(a, first), (b, first)]));
    assert!(!registry.begin_tick(0, [(a, first)]));
    assert!(registry.begin_tick(2, [(a, second), (a, second), (b, first)]));
    assert!(registry.drain_due(1, a.world, first).is_empty());
    assert!(
        registry
            .drain_due(2, a.world, first)
            .iter()
            .any(|task| Some(task.id) == b_id)
    );
    assert!(
        registry
            .drain_due(2, a.world, second)
            .iter()
            .any(|task| Some(task.id) == a_id)
    );
    assert_eq!(registry.pending_count(), 0);
}

#[test]
fn reassignment_and_repeated_drains_cannot_release_a_task_twice() {
    let registry = RegionTaskRegistry::new();
    let chunk = target(1, 7, 7);
    let old = RegionDomainId::new(1);
    let new = RegionDomainId::new(2);
    let id = schedule(&registry, chunk, 1, Some(1));
    assert!(registry.begin_tick(1, [(chunk, old)]));
    assert_eq!(
        registry.drain_due(1, chunk.world, old)[0].id,
        id.unwrap_or_default()
    );
    assert!(registry.drain_due(1, chunk.world, old).is_empty());
    assert!(!registry.begin_tick(1, [(chunk, new)]));
    assert!(registry.drain_due(1, chunk.world, new).is_empty());
    assert!(registry.begin_tick(2, [(chunk, new)]));
    assert!(registry.drain_due(2, chunk.world, old).is_empty());
    assert_eq!(registry.drain_due(2, chunk.world, new).len(), 1);
    assert!(registry.cancel(id.unwrap_or_default()));
    assert!(registry.begin_tick(3, [(chunk, new)]));
    assert!(registry.drain_due(3, chunk.world, new).is_empty());
}

#[test]
fn fifo_repeats_and_cancellation_survive_multiple_targets() {
    let registry = RegionTaskRegistry::new();
    let a = target(1, 0, 0);
    let b = target(1, 7, 7);
    let region = RegionDomainId::new(1);
    let repeat = schedule(&registry, a, 5, Some(2));
    let first = schedule(&registry, b, 7, None);
    let cancelled = schedule(&registry, a, 6, None);
    let second = schedule(&registry, a, 7, None);
    assert!(registry.cancel(cancelled.unwrap_or_default()));
    assert!(!registry.cancel(cancelled.unwrap_or_default()));
    assert!(registry.begin_tick(5, [(a, region), (b, region)]));
    assert_eq!(
        registry
            .drain_due(5, a.world, region)
            .iter()
            .map(|task| Some(task.id))
            .collect::<Vec<_>>(),
        [repeat]
    );
    assert!(registry.begin_tick(7, [(a, region), (b, region)]));
    let due = registry.drain_due(7, a.world, region);
    assert_eq!(
        due.iter().map(|task| Some(task.id)).collect::<Vec<_>>(),
        [first, second, repeat]
    );
    assert!(registry.cancel(repeat.unwrap_or_default()));
    assert!(!registry.cancel(first.unwrap_or_default()));
    assert_eq!(registry.pending_count(), 0);
}

#[test]
fn repeating_tasks_keep_fifo_when_targets_sort_in_reverse_order() {
    let registry = RegionTaskRegistry::new();
    let a = target(1, 7, 7);
    let b = target(1, 0, 0);
    let region = RegionDomainId::new(1);
    let first = schedule(&registry, a, 5, Some(2));
    let second = schedule(&registry, b, 5, Some(2));
    assert!(registry.begin_tick(5, [(a, region), (b, region)]));
    let due = registry.drain_due(5, a.world, region);
    assert_eq!(
        due.iter().map(|task| Some(task.id)).collect::<Vec<_>>(),
        [first, second]
    );
    assert!(registry.begin_tick(7, [(a, region), (b, region)]));
    let due = registry.drain_due(7, a.world, region);
    assert_eq!(
        due.iter().map(|task| Some(task.id)).collect::<Vec<_>>(),
        [first, second]
    );
}

#[test]
fn tasks_submitted_after_a_drain_wait_for_the_next_tick() {
    let registry = RegionTaskRegistry::new();
    let chunk = target(1, 0, 0);
    let region = RegionDomainId::new(1);
    assert!(registry.begin_tick(5, [(chunk, region)]));
    assert!(registry.drain_due(5, chunk.world, region).is_empty());
    let id = schedule(&registry, chunk, 5, Some(0));
    assert!(registry.drain_due(5, chunk.world, region).is_empty());
    assert!(registry.begin_tick(6, [(chunk, region)]));
    assert_eq!(
        registry
            .drain_due(6, chunk.world, region)
            .iter()
            .map(|task| Some(task.id))
            .collect::<Vec<_>>(),
        [id]
    );
    assert_eq!(registry.pending_count(), 0);
}

#[test]
fn claim_collection_can_query_pending_tasks() {
    let registry = RegionTaskRegistry::new();
    let claims = std::iter::once_with(|| {
        assert_eq!(registry.pending_count(), 0);
        (target(1, 1, 1), RegionDomainId::new(2))
    });
    assert!(registry.begin_tick(1, claims));
}

#[test]
fn concurrent_drains_release_one_batch() {
    use std::sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    };
    let registry = RegionTaskRegistry::new();
    let chunk = target(1, 7, 7);
    let owner = RegionDomainId::new(2);
    assert!(schedule(&registry, chunk, 1, Some(1)).is_some());
    assert!(registry.begin_tick(1, [(chunk, owner)]));
    let barrier = Barrier::new(8);
    let count = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                barrier.wait();
                count.fetch_add(
                    registry.drain_due(1, chunk.world, owner).len(),
                    Ordering::Relaxed,
                );
            });
        }
    });
    assert_eq!(count.load(Ordering::Relaxed), 1);
    assert_eq!(registry.pending_count(), 1);
}

#[test]
fn deferred_tasks_keep_their_ids_and_remain_cancellable() {
    let registry = RegionTaskRegistry::new();
    let chunk = target(1, -3, 4);
    let owner = RegionDomainId::new(1);
    let once = schedule(&registry, chunk, 1, None);
    let repeat = schedule(&registry, chunk, 1, Some(10));
    assert!(registry.begin_tick(1, [(chunk, owner)]));
    let due = registry.drain_due(1, chunk.world, owner);
    assert_eq!(due.len(), 2);
    for task in &due {
        assert!(registry.defer(task, 2));
    }
    assert_eq!(registry.pending_count(), 2);
    assert!(registry.cancel(once.unwrap_or_default()));
    assert!(registry.begin_tick(2, [(chunk, owner)]));
    let due = registry.drain_due(2, chunk.world, owner);
    assert_eq!(
        due.iter().map(|task| Some(task.id)).collect::<Vec<_>>(),
        [repeat]
    );
    assert!(registry.cancel(repeat.unwrap_or_default()));
    assert!(registry.begin_tick(12, [(chunk, owner)]));
    assert!(registry.drain_due(12, chunk.world, owner).is_empty());
}
