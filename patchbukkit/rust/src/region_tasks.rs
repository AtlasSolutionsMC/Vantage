//! Region-scoped task queues for Folia-native plugin scheduling.
//!
//! Plugins schedule work through the Folia `RegionScheduler` /
//! `EntityScheduler` APIs. Instead of letting headless Paper run those
//! tasks on its single main-thread heartbeat, PatchBukkit records them
//! here keyed by world region. Vantage's island tick then drains the
//! queues that intersect each island, so region-confined plugin code
//! executes on the island's rayon worker thread — the native equivalent
//! of Folia's region threads.
//!
//! This module is intentionally free of JNI/WIT dependencies: it is the
//! pure data structure. The FFI surface and the island-tick drain hook
//! are layered on top in later phases.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::Mutex,
};

/// Folia-compatible region edge length in chunks. Folia groups chunks
/// into regions of roughly this radius; 8 keeps region count reasonable
/// while staying small enough for island AABBs to cover few regions.
pub const REGION_CHUNKS: i32 = 8;

/// A task submitted by a plugin through a region scheduler.
#[derive(Debug, Clone)]
pub struct RegionTask {
    /// Monotonic id assigned at schedule time; used for cancellation.
    pub id: u64,
    /// First tick (absolute server tick) at which the task may run.
    pub run_at_tick: u64,
    /// Repeating period in ticks; `None`/`0` means one-shot.
    pub period_ticks: Option<u64>,
    /// Owning plugin name (for logging / confinement checks).
    pub plugin: String,
    /// Region the task is confined to.
    pub region: RegionKey,
    /// Opaque payload interpreted by the Java bridge (e.g. serialized
    /// task handle). The Rust side never executes it directly.
    pub payload: Vec<u8>,
}

/// Identifies one region of one world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionKey {
    /// Stable hash of the world/dimension identifier.
    pub world: u64,
    pub rx: i32,
    pub rz: i32,
}

impl RegionKey {
    /// Maps a block position (chunk coordinates) to its region.
    #[must_use]
    pub fn from_chunk(world: u64, chunk_x: i32, chunk_z: i32) -> Self {
        Self {
            world,
            rx: chunk_x.div_euclid(REGION_CHUNKS),
            rz: chunk_z.div_euclid(REGION_CHUNKS),
        }
    }

    /// All regions intersecting an axis-aligned box of chunk coords
    /// `(min_x, min_z)..=(max_x, max_z)`.
    #[must_use]
    pub fn regions_in_aabb(world: u64, min_x: i32, min_z: i32, max_x: i32, max_z: i32) -> Vec<Self> {
        let (rx0, rz0) = (min_x.div_euclid(REGION_CHUNKS), min_z.div_euclid(REGION_CHUNKS));
        let (rx1, rz1) = (max_x.div_euclid(REGION_CHUNKS), max_z.div_euclid(REGION_CHUNKS));
        let mut out = Vec::with_capacity(((rx1 - rx0 + 1) * (rz1 - rz0 + 1)) as usize);
        for rx in rx0..=rx1 {
            for rz in rz0..=rz1 {
                out.push(Self { world, rx, rz });
            }
        }
        out
    }
}

/// Per-region FIFO of pending tasks, ordered by `run_at_tick`.
#[derive(Default)]
struct RegionQueue {
    tasks: VecDeque<RegionTask>,
}

/// Global registry of region task queues.
///
/// A single mutex is sufficient: scheduling is rare relative to ticks,
/// and the drain path takes the lock once per island to swap out due
/// batches.
#[derive(Default)]
pub struct RegionTaskRegistry {
    inner: Mutex<RegistryInner>,
    next_id: Mutex<u64>,
}

#[derive(Default)]
struct RegistryInner {
    /// region -> pending tasks (sorted by run_at_tick via insertion order
    /// maintained by `schedule`; VecDeque front is earliest).
    queues: BTreeMap<RegionKey, RegionQueue>,
    /// task id -> region, for cancellation.
    ids: BTreeMap<u64, RegionKey>,
}

impl RegionTaskRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a task to run at `run_at_tick` in `region`.
    /// Returns the assigned task id.
    pub fn schedule(&self, mut task: RegionTask) -> u64 {
        let id = {
            let mut next = self.next_id.lock().unwrap_or_else(|e| e.into_inner());
            *next += 1;
            *next
        };
        task.id = id;
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.ids.insert(id, task.region);
        let queue = inner.queues.entry(task.region).or_default();
        // Keep the deque sorted by run_at_tick (schedules are roughly
        // tick-ordered already; insert position keeps drain correct).
        let pos = queue
            .tasks
            .iter()
            .position(|t| t.run_at_tick > task.run_at_tick)
            .unwrap_or(queue.tasks.len());
        queue.tasks.insert(pos, task);
        id
    }

    /// Cancels a scheduled task. Returns `true` if it was pending.
    pub fn cancel(&self, task_id: u64) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(region) = inner.ids.remove(&task_id) else {
            return false;
        };
        if let Some(queue) = inner.queues.get_mut(&region) {
            let before = queue.tasks.len();
            queue.tasks.retain(|t| t.id != task_id);
            if queue.tasks.len() != before {
                if queue.tasks.is_empty() {
                    inner.queues.remove(&region);
                }
                return true;
            }
        }
        false
    }

    /// Removes and returns all tasks in `regions` that are due at
    /// `tick`, rescheduling repeating tasks one period ahead.
    ///
    /// Called once per island per tick with the island's covered regions.
    pub fn drain_due(&self, tick: u64, regions: &[RegionKey]) -> Vec<RegionTask> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut due = Vec::new();
        for region in regions {
            // Take the queue out so `inner.ids` can be mutated freely while
            // we drain; it is put back below if tasks remain.
            let Some(mut queue) = inner.queues.remove(region) else {
                continue;
            };
            while queue.tasks.front().is_some_and(|t| t.run_at_tick <= tick) {
                let task = queue.tasks.pop_front().expect("front checked");
                inner.ids.remove(&task.id);
                if let Some(period) = task.period_ticks {
                    if period > 0 {
                        // Execute now AND queue the next occurrence.
                        let mut next = task.clone();
                        next.run_at_tick = tick + period;
                        inner.ids.insert(next.id, next.region);
                        let pos = queue
                            .tasks
                            .iter()
                            .position(|t| t.run_at_tick > next.run_at_tick)
                            .unwrap_or(queue.tasks.len());
                        queue.tasks.insert(pos, next);
                    }
                }
                due.push(task);
            }
            if !queue.tasks.is_empty() {
                inner.queues.insert(*region, queue);
            }
        }
        due
    }

    /// Number of pending tasks (diagnostics/tests).
    pub fn pending_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .queues
            .values()
            .map(|q| q.tasks.len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(region: RegionKey, run_at: u64) -> RegionTask {
        RegionTask {
            id: 0,
            run_at_tick: run_at,
            period_ticks: None,
            plugin: "test".into(),
            region,
            payload: vec![],
        }
    }

    #[test]
    fn region_from_chunk_uses_euclid() {
        let r = RegionKey::from_chunk(1, -1, -1);
        assert_eq!((r.rx, r.rz), (-1, -1));
        let r2 = RegionKey::from_chunk(1, 8, 8);
        assert_eq!((r2.rx, r2.rz), (1, 1));
    }

    #[test]
    fn aabb_covers_expected_regions() {
        let regs = RegionKey::regions_in_aabb(0, 0, 0, 15, 15);
        assert_eq!(regs.len(), 4);
    }

    #[test]
    fn schedule_drain_cancel() {
        let reg = RegionTaskRegistry::new();
        let region = RegionKey::from_chunk(0, 0, 0);
        let id = reg.schedule(task(region, 10));
        assert_eq!(reg.pending_count(), 1);
        // Not due yet.
        assert!(reg.drain_due(9, &[region]).is_empty());
        // Due.
        let due = reg.drain_due(10, &[region]);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, id);
        assert_eq!(reg.pending_count(), 0);
        // Cancel unknown id is a no-op.
        assert!(!reg.cancel(999));
    }

    #[test]
    fn drain_only_touches_listed_regions() {
        let reg = RegionTaskRegistry::new();
        let a = RegionKey::from_chunk(0, 0, 0);
        let b = RegionKey::from_chunk(0, 100, 100);
        reg.schedule(task(a, 1));
        reg.schedule(task(b, 1));
        let due = reg.drain_due(5, &[a]);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].region, a);
        assert_eq!(reg.pending_count(), 1);
    }

    #[test]
    fn repeating_task_reschedules() {
        let reg = RegionTaskRegistry::new();
        let region = RegionKey::from_chunk(0, 0, 0);
        let mut t = task(region, 5);
        t.period_ticks = Some(10);
        reg.schedule(t);
        let due = reg.drain_due(5, &[region]);
        assert_eq!(due.len(), 1);
        // Still pending for tick 15.
        assert!(reg.drain_due(14, &[region]).is_empty());
        assert_eq!(reg.drain_due(15, &[region]).len(), 1);
    }
}
