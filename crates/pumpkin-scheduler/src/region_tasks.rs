//! Tick-scoped region task queues. Execution and ownership discovery are external.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::Mutex,
};

use crate::{RegionDomainId, WorldDomainId};

/// An exact chunk in one world.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RegionTaskTarget {
    pub world: WorldDomainId,
    pub chunk_x: i32,
    pub chunk_z: i32,
}

impl RegionTaskTarget {
    #[must_use]
    pub const fn new(world: WorldDomainId, chunk_x: i32, chunk_z: i32) -> Self {
        Self {
            world,
            chunk_x,
            chunk_z,
        }
    }
}

/// A scheduled task whose payload is interpreted by its caller.
#[derive(Clone, Debug)]
pub struct RegionTask {
    pub id: u64,
    pub target: RegionTaskTarget,
    pub run_at_tick: u64,
    pub period_ticks: Option<u64>,
    pub plugin: String,
    pub payload: Vec<u8>,
}

#[derive(Default)]
struct TickOwnership {
    tick: u64,
    last_order: u128,
    targets: BTreeMap<(WorldDomainId, RegionDomainId), Vec<RegionTaskTarget>>,
}

#[derive(Default)]
struct RegistryInner {
    next_id: u64,
    next_order: u128,
    queues: BTreeMap<RegionTaskTarget, VecDeque<QueuedTask>>,
    ids: BTreeMap<u64, RegionTaskTarget>,
    ownership: Option<TickOwnership>,
}

struct QueuedTask {
    order: u128,
    task: RegionTask,
}

/// Queues tasks by exact target and releases them to a unique owner for a tick.
///
/// The caller must supply all ownership claims before draining any region.
/// Returned tasks are data only. A future execution hook must keep the tick's
/// ownership valid until all returned work has finished.
#[derive(Default)]
pub struct RegionTaskRegistry {
    inner: Mutex<RegistryInner>,
}

impl RegionTaskRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a strictly newer tick using a complete snapshot of chunk claims.
    ///
    /// Multiple distinct owners of the same target make it ambiguous. Such
    /// targets, and targets without claims, remain queued until a later tick.
    /// Returns false for a repeated or older tick, leaving ownership unchanged.
    pub fn begin_tick(
        &self,
        tick: u64,
        claims: impl IntoIterator<Item = (RegionTaskTarget, RegionDomainId)>,
    ) -> bool {
        // Caller-provided iterators can access the registry. Lock only to publish.
        let mut owners = BTreeMap::new();
        for (target, region) in claims {
            owners
                .entry(target)
                .and_modify(|owner| {
                    if *owner != Some(region) {
                        *owner = None;
                    }
                })
                .or_insert(Some(region));
        }
        let mut ownership = TickOwnership {
            tick,
            ..TickOwnership::default()
        };
        for (target, owner) in owners {
            if let Some(region) = owner {
                ownership
                    .targets
                    .entry((target.world, region))
                    .or_default()
                    .push(target);
            }
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.ownership.as_ref().is_some_and(|old| tick <= old.tick) {
            return false;
        }

        ownership.last_order = inner.next_order;
        inner.ownership = Some(ownership);
        true
    }

    /// Queues a task and returns its ID, or None if the ID space is exhausted.
    pub fn schedule(
        &self,
        target: RegionTaskTarget,
        run_at_tick: u64,
        period_ticks: Option<u64>,
        plugin: String,
        payload: Vec<u8>,
    ) -> Option<u64> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let id = inner.next_id.checked_add(1)?;
        let order = inner.next_order.checked_add(1)?;
        inner.next_id = id;
        inner.next_order = order;
        inner.ids.insert(id, target);
        insert_task(
            inner.queues.entry(target).or_default(),
            QueuedTask {
                order,
                task: RegionTask {
                    id,
                    target,
                    run_at_tick,
                    period_ticks,
                    plugin,
                    payload,
                },
            },
        );
        Some(id)
    }

    /// Returns only targets with work due by this tick.
    #[must_use]
    pub fn due_targets(&self, tick: u64) -> Vec<RegionTaskTarget> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner
            .queues
            .iter()
            .filter_map(|(target, queue)| {
                queue
                    .front()
                    .is_some_and(|task| task.task.run_at_tick <= tick)
                    .then_some(*target)
            })
            .collect()
    }

    /// Cancels every pending task belonging to a plugin.
    pub fn cancel_plugin(&self, plugin: &str) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut removed = Vec::new();
        inner.queues.retain(|_, queue| {
            queue.retain(|queued| {
                if queued.task.plugin == plugin {
                    removed.push(queued.task.id);
                    false
                } else {
                    true
                }
            });
            !queue.is_empty()
        });
        for id in removed {
            inner.ids.remove(&id);
        }
    }

    /// Cancels the pending occurrence, including the next occurrence of a repeat.
    pub fn cancel(&self, id: u64) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(target) = inner.ids.remove(&id) else {
            return false;
        };
        if let Some(queue) = inner.queues.get_mut(&target) {
            queue.retain(|queued| queued.task.id != id);
            if queue.is_empty() {
                inner.queues.remove(&target);
            }
        }
        true
    }

    /// Releases due tasks for this owner at most once in the current tick.
    ///
    /// Due tasks are ordered by scheduled tick and then submission order.
    /// Repeats are next due one period after the release tick. Zero periods
    /// and periods that overflow the tick counter are treated as one-shot.
    pub fn drain_due(
        &self,
        tick: u64,
        world: WorldDomainId,
        region: RegionDomainId,
    ) -> Vec<RegionTask> {
        self.drain_due_for_targets(tick, world, region, None)
    }

    /// Releases due work for the subset of claimed chunks that are still valid.
    pub fn drain_due_for_targets(
        &self,
        tick: u64,
        world: WorldDomainId,
        region: RegionDomainId,
        targets: Option<&std::collections::BTreeSet<RegionTaskTarget>>,
    ) -> Vec<RegionTask> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(ownership) = inner.ownership.as_mut() else {
            return Vec::new();
        };
        let key = (world, region);
        if ownership.tick != tick {
            return Vec::new();
        }
        let Some(claimed) = ownership.targets.remove(&key) else {
            return Vec::new();
        };
        let last_order = ownership.last_order;
        let mut due = Vec::new();
        for target in claimed {
            if targets.is_some_and(|valid| !valid.contains(&target)) {
                continue;
            }
            let Some(mut queue) = inner.queues.remove(&target) else {
                continue;
            };
            let mut newer = Vec::new();
            while queue
                .front()
                .is_some_and(|queued| queued.task.run_at_tick <= tick)
            {
                let Some(queued) = queue.pop_front() else {
                    break;
                };
                if queued.order <= last_order {
                    due.push(queued);
                } else {
                    newer.push(queued);
                }
            }
            for queued in newer {
                insert_task(&mut queue, queued);
            }
            if !queue.is_empty() {
                inner.queues.insert(target, queue);
            }
        }
        due.sort_unstable_by_key(|queued| (queued.task.run_at_tick, queued.order));
        due.into_iter()
            .map(|queued| {
                let task = queued.task;
                let next_tick = task
                    .period_ticks
                    .filter(|period| *period > 0)
                    .and_then(|period| tick.checked_add(period));
                if let Some((next_tick, order)) = next_tick.zip(inner.next_order.checked_add(1)) {
                    inner.next_order = order;
                    let mut next = task.clone();
                    next.run_at_tick = next_tick;
                    insert_task(
                        inner.queues.entry(task.target).or_default(),
                        QueuedTask { order, task: next },
                    );
                } else {
                    inner.ids.remove(&task.id);
                }
                task
            })
            .collect()
    }

    /// Moves a queued task to another target without changing its ID or order.
    pub fn retarget(&self, id: u64, target: RegionTaskTarget) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(old) = inner.ids.get(&id).copied() else {
            return false;
        };
        if old == target {
            return true;
        }
        let Some(queue) = inner.queues.get_mut(&old) else {
            return false;
        };
        let Some(index) = queue.iter().position(|queued| queued.task.id == id) else {
            return false;
        };
        let Some(mut queued) = queue.remove(index) else {
            return false;
        };
        if queue.is_empty() {
            inner.queues.remove(&old);
        }
        queued.task.target = target;
        inner.ids.insert(id, target);
        insert_task(inner.queues.entry(target).or_default(), queued);
        true
    }

    /// Defers a released task while retaining its ID and replacing any queued repeat.
    ///
    /// The caller must serialize this with cancellation of the released task.
    pub fn defer(&self, task: &RegionTask, run_at_tick: u64) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if task.id == 0
            || task.id > inner.next_id
            || inner
                .ids
                .get(&task.id)
                .is_some_and(|target| *target != task.target)
        {
            return false;
        }
        let Some(order) = inner.next_order.checked_add(1) else {
            return false;
        };
        if let Some(target) = inner.ids.remove(&task.id)
            && let Some(queue) = inner.queues.get_mut(&target)
        {
            queue.retain(|queued| queued.task.id != task.id);
            if queue.is_empty() {
                inner.queues.remove(&target);
            }
        }
        inner.next_order = order;
        inner.ids.insert(task.id, task.target);
        let mut task = task.clone();
        task.run_at_tick = run_at_tick;
        insert_task(
            inner.queues.entry(task.target).or_default(),
            QueuedTask { order, task },
        );
        true
    }

    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ids
            .len()
    }
}

fn insert_task(queue: &mut VecDeque<QueuedTask>, task: QueuedTask) {
    let pos = queue.partition_point(|other| {
        (other.task.run_at_tick, other.order) <= (task.task.run_at_tick, task.order)
    });
    queue.insert(pos, task);
}
