//! Serial fallback for chunk-targeted plugin tasks.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    marker::PhantomData,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, MutexGuard, Weak},
};

use pumpkin_world::chunk::ChunkData;
use tokio::sync::Notify;

use crate::{entity::EntityBase, world::World};

use pumpkin_scheduler::{RegionDomainId, RegionTaskRegistry};
pub use pumpkin_scheduler::{RegionTask, RegionTaskTarget, WorldDomainId};

// There is no audited region partition yet. Each world has one serial owner.
const SERIAL_OWNER: RegionDomainId = RegionDomainId::new(0);

/// Identifies one registration. Re-registering a handler creates a new owner.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RegionTaskOwner(u64);

/// Runs an owned payload synchronously at the world's tick boundary.
/// Handlers must return without waiting for work that requires the current tick to finish.
pub trait RegionTaskHandler: Send + Sync {
    fn run(&self, world: &Arc<World>, task: &RegionTask);

    /// Returns false when the callback could not start and should be deferred.
    fn try_run(&self, world: &Arc<World>, task: &RegionTask) -> bool {
        self.run(world, task);
        true
    }

    /// Runs an entity task after its identity and current location are revalidated.
    fn try_run_entity(&self, entity: &Arc<dyn EntityBase>, task: &RegionTask) -> bool {
        self.try_run(&entity.get_entity().world.load_full(), task)
    }

    /// Reports that an entity task can no longer run.
    fn retire_entity(&self, _task: &RegionTask) {}
}

struct EntityTask {
    identity: Weak<dyn EntityBase>,
    task: RegionTask,
}

#[derive(Default)]
struct State {
    tick: u64,
    ticking: bool,
    next_owner: u64,
    handlers: BTreeMap<RegionTaskOwner, Arc<dyn RegionTaskHandler>>,
    tasks: BTreeMap<u64, (RegionTaskOwner, WorldDomainId)>,
    entity_tasks: BTreeMap<u64, EntityTask>,
    retirements: Vec<(RegionTaskOwner, RegionTask)>,
    migrations: Vec<Weak<dyn EntityBase>>,
    retired: BTreeSet<WorldDomainId>,
    paused: BTreeSet<WorldDomainId>,
    dispatching: BTreeSet<WorldDomainId>,
}

/// Shared by Java and native or Wasm plugin integrations.
#[derive(Default)]
pub struct RegionTaskService {
    registry: RegionTaskRegistry,
    state: Mutex<State>,
    finished: Notify,
}

impl RegionTaskService {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[must_use]
    pub fn current_tick(&self) -> u64 {
        self.state().tick
    }

    /// Registers a handler for the lifetime of one plugin instance.
    pub fn register_handler(&self, handler: Arc<dyn RegionTaskHandler>) -> Option<RegionTaskOwner> {
        let mut state = self.state();
        let owner = RegionTaskOwner(state.next_owner.checked_add(1)?);
        state.next_owner = owner.0;
        state.handlers.insert(owner, handler);
        Some(owner)
    }

    /// Schedules an opaque payload for an exact chunk. A retired world rejects new work.
    pub fn schedule(
        &self,
        owner: RegionTaskOwner,
        target: RegionTaskTarget,
        run_at_tick: u64,
        period_ticks: Option<u64>,
        payload: Vec<u8>,
    ) -> Option<u64> {
        let mut state = self.state();
        if !state.handlers.contains_key(&owner)
            || state.retired.contains(&target.world)
            || state.paused.contains(&target.world)
        {
            return None;
        }
        let id = self.registry.schedule(
            target,
            run_at_tick,
            period_ticks,
            owner.0.to_string(),
            payload,
        )?;
        state.tasks.insert(id, (owner, target.world));
        Some(id)
    }

    /// Schedules work for a live entity. The task does not keep the entity alive.
    pub fn schedule_entity(
        &self,
        owner: RegionTaskOwner,
        entity: &Arc<dyn EntityBase>,
        run_at_tick: u64,
        period_ticks: Option<u64>,
        payload: Vec<u8>,
    ) -> Option<u64> {
        let mut state = self.state();
        let target = entity_target(entity)?;
        let base = entity.get_entity();
        let world = base.world.load_full();
        let registered = world.get_entity_by_id(base.entity_id)?;
        if !Arc::ptr_eq(&registered, entity)
            || base.is_removed()
            || !state.handlers.contains_key(&owner)
            || state.retired.contains(&target.world)
            || state.paused.contains(&target.world)
        {
            return None;
        }
        let id = self.registry.schedule(
            target,
            run_at_tick,
            period_ticks,
            owner.0.to_string(),
            payload.clone(),
        )?;
        state.tasks.insert(id, (owner, target.world));
        state.entity_tasks.insert(
            id,
            EntityTask {
                identity: Arc::downgrade(entity),
                task: RegionTask {
                    id,
                    target,
                    run_at_tick,
                    period_ticks,
                    plugin: owner.0.to_string(),
                    payload,
                },
            },
        );
        Some(id)
    }

    /// Protects tasks while a dimension transfer replaces the entity instance.
    pub(crate) fn begin_entity_migration(
        &self,
        entity: &Arc<dyn EntityBase>,
    ) -> Option<EntityTaskMigration<'_>> {
        let identity = Arc::downgrade(entity);
        let mut state = self.state();
        if state
            .migrations
            .iter()
            .any(|other| Weak::ptr_eq(other, &identity))
        {
            return None;
        }
        state.migrations.push(identity.clone());
        Some(EntityTaskMigration {
            service: self,
            identity,
        })
    }

    /// Cancels work owned by this registration, including a released callback not yet started.
    pub fn cancel(&self, owner: RegionTaskOwner, id: u64) -> bool {
        let mut state = self.state();
        if state
            .tasks
            .get(&id)
            .is_none_or(|(task_owner, _)| *task_owner != owner)
        {
            return false;
        }
        state.tasks.remove(&id);
        state.entity_tasks.remove(&id);
        self.registry.cancel(id);
        true
    }

    /// Removes pending work and prevents further callbacks for this registration.
    pub fn unregister_handler(&self, owner: RegionTaskOwner) {
        let handler = {
            let mut state = self.state();
            let handler = state.handlers.remove(&owner);
            let ids: Vec<_> = state
                .tasks
                .iter()
                .filter_map(|(id, (task_owner, _))| (*task_owner == owner).then_some(*id))
                .collect();
            for id in ids {
                state.tasks.remove(&id);
                state.entity_tasks.remove(&id);
            }
            state
                .retirements
                .retain(|(task_owner, _)| *task_owner != owner);
            self.registry.cancel_plugin(&owner.0.to_string());
            handler
        };
        drop(handler);
    }

    /// Pauses dispatch before a world is saved for unloading.
    pub(crate) async fn pause_world(&self, world: WorldDomainId) -> Option<WorldTaskPause<'_>> {
        {
            let mut state = self.state();
            if state.retired.contains(&world) || !state.paused.insert(world) {
                return None;
            }
        }
        let pause = WorldTaskPause {
            service: self,
            world,
        };
        loop {
            let notified = self.finished.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if !self.state().dispatching.contains(&world) {
                return Some(pause);
            }
            notified.await;
        }
    }

    fn retire_world(&self, world: WorldDomainId) {
        let mut state = self.state();
        state.retired.insert(world);
        state.paused.remove(&world);
        let ids: Vec<_> = state
            .tasks
            .iter()
            .filter_map(|(id, (_, w))| (*w == world).then_some(*id))
            .collect();
        for id in ids {
            if let Some(task) = state.entity_tasks.get(&id) {
                match resolve_entity(&state, &task.identity) {
                    EntityResolution::Located(_, target)
                        if target.world != world && !state.retired.contains(&target.world) =>
                    {
                        if let Some((_, current_world)) = state.tasks.get_mut(&id) {
                            *current_world = target.world;
                        }
                        if let Some(task) = state.entity_tasks.get_mut(&id) {
                            task.task.target = target;
                        }
                        continue;
                    }
                    EntityResolution::Moving => continue,
                    _ => {}
                }
            }
            if let Some((owner, _)) = state.tasks.remove(&id)
                && let Some(entity_task) = state.entity_tasks.remove(&id)
            {
                state.retirements.push((owner, entity_task.task));
            }
            self.registry.cancel(id);
        }
    }

    fn start_world(&self, world: WorldDomainId) -> Option<DispatchingWorld<'_>> {
        let mut state = self.state();
        if state.paused.contains(&world)
            || state.retired.contains(&world)
            || !state.dispatching.insert(world)
        {
            return None;
        }
        Some(DispatchingWorld {
            service: self,
            world,
        })
    }

    /// Starts one server tick. The guard prevents a newer snapshot until all world ticks return.
    pub(crate) fn begin_tick<'a>(&'a self, worlds: &[Arc<World>]) -> Option<RegionTaskTick<'a>> {
        let tick = {
            let mut state = self.state();
            if state.ticking {
                return None;
            }
            state.tick = state.tick.checked_add(1)?;
            state.ticking = true;
            state.tick
        };
        let mut scope = RegionTaskTick {
            service: self,
            tick,
            chunks: BTreeMap::new(),
            _serial: PhantomData,
        };
        self.prepare_entity_tasks(worlds);
        let due = self.registry.due_targets(tick);
        let by_id: BTreeMap<_, _> = if due.is_empty() {
            BTreeMap::new()
        } else {
            worlds
                .iter()
                .filter_map(|world| world.region_domain_id().map(|id| (id, world)))
                .collect()
        };
        for target in due {
            if let Some(world) = by_id.get(&target.world) {
                let pos = pumpkin_util::math::vector2::Vector2::new(target.chunk_x, target.chunk_z);
                if let Some(chunk) = world.level.read_chunk_sync(&pos, Arc::clone) {
                    scope.chunks.insert(target, chunk);
                }
            }
        }
        if !self.registry.begin_tick(
            tick,
            scope.chunks.keys().map(|target| (*target, SERIAL_OWNER)),
        ) {
            return None;
        }
        Some(scope)
    }

    fn prepare_entity_tasks(&self, worlds: &[Arc<World>]) {
        let mut state = self.state();
        let mut retired: Vec<_> = std::mem::take(&mut state.retirements)
            .into_iter()
            .filter_map(|(owner, task)| {
                state
                    .handlers
                    .get(&owner)
                    .cloned()
                    .map(|handler| (handler, task))
            })
            .collect();
        let ids: Vec<_> = state.entity_tasks.keys().copied().collect();
        for id in ids {
            let Some(entity_task) = state.entity_tasks.get(&id) else {
                continue;
            };
            match resolve_entity(&state, &entity_task.identity) {
                EntityResolution::Moving => {}
                EntityResolution::Located(_, target) => {
                    if state.retired.contains(&target.world)
                        || !worlds
                            .iter()
                            .any(|world| world.region_domain_id() == Some(target.world))
                    {
                        self.take_retired_entity(&mut state, id, &mut retired);
                        continue;
                    }
                    if state.paused.contains(&target.world) {
                        continue;
                    }
                    self.registry.retarget(id, target);
                    if let Some(entity_task) = state.entity_tasks.get_mut(&id) {
                        entity_task.task.target = target;
                    }
                    if let Some((_, world)) = state.tasks.get_mut(&id) {
                        *world = target.world;
                    }
                }
                EntityResolution::Retired => self.take_retired_entity(&mut state, id, &mut retired),
            }
        }
        drop(state);
        for (handler, task) in retired {
            retire_entity_task(&handler, &task);
        }
    }

    fn take_retired_entity(
        &self,
        state: &mut State,
        id: u64,
        retired: &mut Vec<(Arc<dyn RegionTaskHandler>, RegionTask)>,
    ) {
        let Some(entity_task) = state.entity_tasks.remove(&id) else {
            return;
        };
        if let Some((owner, _)) = state.tasks.remove(&id)
            && let Some(handler) = state.handlers.get(&owner).cloned()
        {
            retired.push((handler, entity_task.task));
        }
        self.registry.cancel(id);
    }

    fn execute(&self, tick: u64, world: &Arc<World>, task: &RegionTask) {
        let (owner, handler, entity) = {
            let mut state = self.state();
            let Some((owner, target_world)) = state.tasks.get(&task.id).copied() else {
                return;
            };
            if state.retired.contains(&target_world) {
                return;
            }
            let Some(handler) = state.handlers.get(&owner).cloned() else {
                return;
            };
            let entity = if let Some(entity_task) = state.entity_tasks.get(&task.id) {
                match resolve_entity(&state, &entity_task.identity) {
                    EntityResolution::Located(entity, target)
                        if target == task.target && target.world == target_world =>
                    {
                        Some(entity)
                    }
                    EntityResolution::Retired => {
                        let mut retired = Vec::new();
                        self.take_retired_entity(&mut state, task.id, &mut retired);
                        drop(state);
                        for (handler, task) in retired {
                            retire_entity_task(&handler, &task);
                        }
                        return;
                    }
                    _ => {
                        if tick
                            .checked_add(1)
                            .is_none_or(|next| !self.registry.defer(task, next))
                        {
                            self.registry.cancel(task.id);
                            state.tasks.remove(&task.id);
                            state.entity_tasks.remove(&task.id);
                        }
                        return;
                    }
                }
            } else {
                if target_world != task.target.world {
                    return;
                }
                None
            };
            (owner, handler, entity)
        };
        let ran = catch_unwind(AssertUnwindSafe(|| {
            entity.as_ref().map_or_else(
                || handler.try_run(world, task),
                |entity| handler.try_run_entity(entity, task),
            )
        }))
        .unwrap_or_else(|_| {
            tracing::error!(task_id = task.id, "Region task handler panicked");
            true
        });
        let mut state = self.state();
        if state
            .tasks
            .get(&task.id)
            .is_none_or(|(current, _)| *current != owner)
        {
            return;
        }
        if !ran {
            if tick
                .checked_add(1)
                .is_some_and(|next| self.registry.defer(task, next))
            {
                return;
            }
            self.registry.cancel(task.id);
            state.tasks.remove(&task.id);
            state.entity_tasks.remove(&task.id);
        } else if let Some(next) = task
            .period_ticks
            .filter(|period| *period > 0)
            .and_then(|period| tick.checked_add(period))
        {
            if let Some(entity_task) = state.entity_tasks.get_mut(&task.id) {
                entity_task.task.run_at_tick = next;
            }
        } else {
            state.tasks.remove(&task.id);
            state.entity_tasks.remove(&task.id);
        }
    }
}

fn entity_target(entity: &Arc<dyn EntityBase>) -> Option<RegionTaskTarget> {
    let base = entity.get_entity();
    let world = base.world.load_full();
    let id = world.region_domain_id()?;
    let chunk = base.chunk_pos.load();
    Arc::ptr_eq(&world, &base.world.load_full())
        .then_some(RegionTaskTarget::new(id, chunk.x, chunk.y))
}

enum EntityResolution {
    Located(Arc<dyn EntityBase>, RegionTaskTarget),
    Moving,
    Retired,
}

fn resolve_entity(state: &State, identity: &Weak<dyn EntityBase>) -> EntityResolution {
    if state
        .migrations
        .iter()
        .any(|other| Weak::ptr_eq(other, identity))
    {
        return EntityResolution::Moving;
    }
    let Some(entity) = identity.upgrade() else {
        return EntityResolution::Retired;
    };
    let base = entity.get_entity();
    if base.is_removed() {
        return EntityResolution::Retired;
    }
    let world = base.world.load_full();
    if world.region_domain_id().is_none() {
        return EntityResolution::Retired;
    }
    let Some(target) = entity_target(&entity) else {
        return EntityResolution::Moving;
    };
    let registered = world.get_entity_by_id(base.entity_id);
    if registered
        .as_ref()
        .is_some_and(|other| !Arc::ptr_eq(other, &entity))
    {
        return EntityResolution::Retired;
    }
    if registered.is_none() || !Arc::ptr_eq(&world, &base.world.load_full()) || base.is_removed() {
        // Players can be detached from one world before being attached to the next.
        return EntityResolution::Moving;
    }
    EntityResolution::Located(entity, target)
}

fn retire_entity_task(handler: &Arc<dyn RegionTaskHandler>, task: &RegionTask) {
    if catch_unwind(AssertUnwindSafe(|| handler.retire_entity(task))).is_err() {
        tracing::error!(task_id = task.id, "Entity task retirement handler panicked");
    }
}

pub(crate) struct EntityTaskMigration<'a> {
    service: &'a RegionTaskService,
    identity: Weak<dyn EntityBase>,
}

impl EntityTaskMigration<'_> {
    pub(crate) fn handoff(&self, entity: &Arc<dyn EntityBase>) {
        let Some(previous) = self.identity.upgrade() else {
            return;
        };
        if previous.get_entity().entity_uuid != entity.get_entity().entity_uuid {
            return;
        }
        let Some(target) = entity_target(entity) else {
            return;
        };
        let mut state = self.service.state();
        let next = Arc::downgrade(entity);
        let ids: Vec<_> = state
            .entity_tasks
            .iter()
            .filter_map(|(id, task)| Weak::ptr_eq(&task.identity, &self.identity).then_some(*id))
            .collect();
        for id in ids {
            if let Some(task) = state.entity_tasks.get_mut(&id) {
                task.identity = next.clone();
                task.task.target = target;
            }
            if let Some((_, world)) = state.tasks.get_mut(&id) {
                *world = target.world;
            }
        }
    }

    pub(crate) fn rollback(&self, entity: &Arc<dyn EntityBase>) {
        let identity = Arc::downgrade(entity);
        let mut state = self.service.state();
        let Some(previous) = self.identity.upgrade() else {
            return;
        };
        let Some(target) = entity_target(&previous) else {
            return;
        };
        let ids: Vec<_> = state
            .entity_tasks
            .iter()
            .filter_map(|(id, task)| Weak::ptr_eq(&task.identity, &identity).then_some(*id))
            .collect();
        for id in ids {
            if let Some(task) = state.entity_tasks.get_mut(&id) {
                task.identity = self.identity.clone();
                task.task.target = target;
            }
            if let Some((_, world)) = state.tasks.get_mut(&id) {
                *world = target.world;
            }
        }
    }
}

impl Drop for EntityTaskMigration<'_> {
    fn drop(&mut self) {
        self.service
            .state()
            .migrations
            .retain(|identity| !Weak::ptr_eq(identity, &self.identity));
    }
}

pub(crate) struct WorldTaskPause<'a> {
    service: &'a RegionTaskService,
    world: WorldDomainId,
}

impl WorldTaskPause<'_> {
    pub(crate) fn retire(self) {
        self.service.retire_world(self.world);
    }
}

impl Drop for WorldTaskPause<'_> {
    fn drop(&mut self) {
        self.service.state().paused.remove(&self.world);
    }
}

struct DispatchingWorld<'a> {
    service: &'a RegionTaskService,
    world: WorldDomainId,
}

impl Drop for DispatchingWorld<'_> {
    fn drop(&mut self) {
        self.service.state().dispatching.remove(&self.world);
        self.service.finished.notify_waiters();
    }
}

pub(crate) struct RegionTaskTick<'a> {
    service: &'a RegionTaskService,
    tick: u64,
    chunks: BTreeMap<RegionTaskTarget, Arc<ChunkData>>,
    // A tick's callbacks must stay on the serial server tick path.
    _serial: PhantomData<Cell<()>>,
}

impl RegionTaskTick<'_> {
    pub(crate) fn run_world(&self, world: &Arc<World>) {
        if self.chunks.is_empty() {
            return;
        }
        let Some(id) = world.region_domain_id() else {
            return;
        };
        let Some(_dispatching) = self.service.start_world(id) else {
            return;
        };
        let mut pins = Vec::new();
        let mut targets = BTreeSet::new();
        for (target, chunk) in self.chunks.range(
            RegionTaskTarget::new(id, i32::MIN, i32::MIN)
                ..=RegionTaskTarget::new(id, i32::MAX, i32::MAX),
        ) {
            let pos = pumpkin_util::math::vector2::Vector2::new(target.chunk_x, target.chunk_z);
            if let Some(pin) = world.level.pin_task_chunk(pos, chunk) {
                pins.push(pin);
                targets.insert(*target);
            }
        }
        if targets.is_empty() {
            return;
        }
        let tasks = self.service.registry.drain_due_for_targets(
            self.tick,
            id,
            SERIAL_OWNER,
            Some(&targets),
        );
        for task in tasks {
            self.service.execute(self.tick, world, &task);
        }
        drop(pins);
    }
}

impl Drop for RegionTaskTick<'_> {
    fn drop(&mut self) {
        self.service.state().ticking = false;
    }
}
#[cfg(test)]
mod tests {
    use std::{
        error::Error,
        sync::{
            Arc, Mutex, OnceLock, Weak,
            atomic::{AtomicU64, Ordering},
        },
    };

    use pumpkin_util::math::vector2::Vector2;
    use pumpkin_world::chunk::ChunkData;

    use super::{RegionTask, RegionTaskHandler, RegionTaskOwner, RegionTaskTarget};
    use crate::{entity::ai::test_support, server::Server, world::World};

    struct Recorder {
        server: Weak<Server>,
        owner: OnceLock<RegionTaskOwner>,
        cancel: AtomicU64,
        seen: Mutex<Vec<u64>>,
    }

    impl RegionTaskHandler for Recorder {
        fn run(&self, _world: &Arc<World>, task: &RegionTask) {
            self.seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(task.id);
            if task.payload == [1]
                && let (Some(server), Some(owner)) = (self.server.upgrade(), self.owner.get())
            {
                server
                    .region_tasks
                    .cancel(*owner, self.cancel.load(Ordering::Relaxed));
                server
                    .region_tasks
                    .schedule(*owner, task.target, 0, None, vec![2]);
            }
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn world_tick_revalidates_chunks_and_cancels_released_work() -> Result<(), Box<dyn Error>>
    {
        let folder = tempfile::tempdir()?;
        let server = test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&pumpkin_data::dimension::Dimension::OVERWORLD);
        let id = world.region_domain_id().ok_or("missing world ID")?;
        let pos = Vector2::new(0, 0);
        world
            .level
            .loaded_chunks
            .insert(pos, ChunkData::empty_sync(0, 0));
        let target = RegionTaskTarget::new(id, 0, 0);
        let recorder = Arc::new(Recorder {
            server: Arc::downgrade(&server),
            owner: OnceLock::new(),
            cancel: AtomicU64::new(0),
            seen: Mutex::new(Vec::new()),
        });
        let owner = server
            .region_tasks
            .register_handler(recorder.clone())
            .ok_or("owner exhausted")?;
        recorder.owner.set(owner).map_err(|_| "owner already set")?;
        let first = server
            .region_tasks
            .schedule(owner, target, 0, None, vec![1])
            .ok_or("schedule failed")?;
        let cancelled = server
            .region_tasks
            .schedule(owner, target, 0, None, vec![])
            .ok_or("schedule failed")?;
        recorder.cancel.store(cancelled, Ordering::Relaxed);
        let unloaded = server
            .region_tasks
            .schedule(owner, RegionTaskTarget::new(id, 1, 0), 0, None, vec![])
            .ok_or("schedule failed")?;
        let other = server
            .region_tasks
            .register_handler(recorder.clone())
            .ok_or("owner exhausted")?;
        assert!(!server.region_tasks.cancel(other, first));

        server.tick_worlds();
        assert_eq!(
            *recorder
                .seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            [first]
        );
        server.tick_worlds();
        assert_eq!(
            recorder
                .seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .len(),
            2
        );

        let stale = server
            .region_tasks
            .schedule(owner, target, 0, None, vec![])
            .ok_or("schedule failed")?;
        let worlds = server.worlds.load_full();
        let tick = server
            .region_tasks
            .begin_tick(&worlds)
            .ok_or("tick already active")?;
        assert!(server.region_tasks.begin_tick(&worlds).is_none());
        world
            .level
            .loaded_chunks
            .insert(pos, ChunkData::empty_sync(0, 0));
        tick.run_world(&world);
        drop(tick);
        assert_eq!(
            recorder
                .seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .len(),
            2
        );
        server.tick_worlds();
        assert_eq!(
            recorder
                .seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .last(),
            Some(&stale)
        );
        assert!(server.region_tasks.cancel(owner, unloaded));
        server.region_tasks.unregister_handler(owner);
        assert!(
            server
                .region_tasks
                .schedule(owner, target, 0, None, vec![])
                .is_none()
        );
        server.shutdown().await;
        Ok(())
    }
}

#[cfg(test)]
mod entity_tests {
    use std::{
        error::Error,
        sync::{Arc, Mutex},
    };

    use pumpkin_data::{dimension::Dimension, entity::EntityType};
    use pumpkin_util::math::{vector2::Vector2, vector3::Vector3};
    use pumpkin_world::chunk::ChunkData;
    use uuid::Uuid;

    use super::{RegionTask, RegionTaskHandler};
    use crate::{
        entity::{Entity, EntityBase, ai::test_support, r#type::from_type},
        world::World,
    };

    #[derive(Default)]
    struct Recorder {
        runs: Mutex<Vec<(u64, i32)>>,
        retired: Mutex<Vec<u64>>,
    }

    impl RegionTaskHandler for Recorder {
        fn run(&self, _world: &Arc<World>, _task: &RegionTask) {}

        fn try_run_entity(&self, entity: &Arc<dyn EntityBase>, task: &RegionTask) -> bool {
            self.runs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((task.id, entity.get_entity().entity_id));
            true
        }

        fn retire_entity(&self, task: &RegionTask) {
            self.retired
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(task.id);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[expect(
        clippy::too_many_lines,
        reason = "Exercises one entity lifecycle across worlds"
    )]
    async fn entity_tasks_follow_moves_and_retire_without_rebinding_reused_ids()
    -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let server = test_support::server(&folder).await?;
        let source = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let dest = server.try_create_world_with_seed(
            "entity-task-test".into(),
            Dimension::THE_END,
            None,
        )?;
        for (world, x) in [(&source, 0), (&source, 2), (&dest, 0)] {
            world
                .level
                .loaded_chunks
                .insert(Vector2::new(x, 0), ChunkData::empty_sync(x, 0));
        }
        let uuid = Uuid::new_v4();
        let cow = from_type(
            &EntityType::COW,
            Vector3::new(0.5, 64.0, 0.5),
            &source,
            uuid,
        );
        assert!(source.add_entity_silent(cow.clone()));
        let recorder = Arc::new(Recorder::default());
        let owner = server
            .region_tasks
            .register_handler(recorder.clone())
            .ok_or("owner exhausted")?;
        let other = server
            .region_tasks
            .register_handler(recorder.clone())
            .ok_or("owner exhausted")?;
        let id = server
            .region_tasks
            .schedule_entity(owner, &cow, 0, Some(1), vec![])
            .ok_or("schedule failed")?;
        assert!(!server.region_tasks.cancel(other, id));

        let worlds = server.worlds.load_full();
        let tick = server
            .region_tasks
            .begin_tick(&worlds)
            .ok_or("tick active")?;
        cow.get_entity().set_pos(Vector3::new(32.5, 64.0, 0.5));
        tick.run_world(&source);
        drop(tick);
        assert!(
            recorder
                .runs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty()
        );

        let tick = server
            .region_tasks
            .begin_tick(&worlds)
            .ok_or("tick active")?;
        tick.run_world(&source);
        tick.run_world(&source);
        drop(tick);
        cow.get_entity()
            .teleport(Vector3::new(0.5, 64.0, 0.5), None, None, &dest);
        let moved = dest
            .get_entity_by_uuid(uuid)
            .ok_or("entity transfer failed")?;
        let moved_id = moved.get_entity().entity_id;
        assert_ne!(moved_id, cow.get_entity().entity_id);
        let tick = server
            .region_tasks
            .begin_tick(&worlds)
            .ok_or("tick active")?;
        tick.run_world(&source);
        tick.run_world(&dest);
        tick.run_world(&dest);
        drop(tick);
        assert_eq!(
            *recorder
                .runs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            [(id, cow.get_entity().entity_id), (id, moved_id)]
        );

        dest.remove_entity(moved.as_ref());
        let replacement: Arc<dyn EntityBase> = Arc::new(Entity::from_uuid_with_id(
            moved_id,
            uuid,
            dest.clone(),
            Vector3::new(0.5, 64.0, 0.5),
            &EntityType::COW,
        ));
        assert!(dest.add_entity_silent(replacement));
        let tick = server
            .region_tasks
            .begin_tick(&worlds)
            .ok_or("tick active")?;
        tick.run_world(&dest);
        drop(tick);
        drop(
            server
                .region_tasks
                .begin_tick(&worlds)
                .ok_or("tick active")?,
        );
        assert_eq!(
            *recorder
                .retired
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            [id]
        );
        assert!(!server.region_tasks.cancel(owner, id));

        let replacement = dest
            .get_entity_by_id(moved_id)
            .ok_or("replacement missing")?;
        let cancelled = server
            .region_tasks
            .schedule_entity(owner, &replacement, 0, None, vec![])
            .ok_or("schedule failed")?;
        assert!(server.region_tasks.cancel(owner, cancelled));
        server
            .region_tasks
            .schedule_entity(other, &replacement, 0, None, vec![])
            .ok_or("schedule failed")?;
        server.region_tasks.unregister_handler(other);
        drop(
            server
                .region_tasks
                .begin_tick(&worlds)
                .ok_or("tick active")?,
        );
        assert_eq!(
            recorder
                .runs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .len(),
            2
        );
        assert_eq!(
            *recorder
                .retired
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            [id]
        );
        server.region_tasks.unregister_handler(owner);
        server.shutdown().await;
        Ok(())
    }
}
