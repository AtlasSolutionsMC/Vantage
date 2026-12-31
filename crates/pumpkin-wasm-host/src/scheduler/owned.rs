use std::{
    collections::BTreeMap,
    sync::{Arc, MutexGuard, PoisonError, Weak},
};

use pumpkin_core::{
    entity::{EntityBase, task_target::EntityTaskTarget},
    server::Server,
    world::World,
};
use pumpkin_plugin_host::scheduler::{OwnedTask, TaskTarget};
use pumpkin_plugin_runtime::block_on_with_region;
use pumpkin_util::math::{position::BlockPos, vector2::Vector2};
use pumpkin_world::{
    chunk::CHUNK_WIDTH,
    level::{ChunkArrival, FetchTicket},
};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use tokio::sync::oneshot::error::TryRecvError;

use super::{TaskScheduler, WasmPlugin, guest_exports};

const MAX_PENDING: usize = 65_536;

enum Target {
    Global,
    Chunk {
        world: Weak<World>,
        pos: Vector2<i32>,
        _ticket: FetchTicket,
    },
    Entity(EntityTaskTarget),
}

struct Task {
    plugin: Weak<WasmPlugin>,
    target: Target,
    request: OwnedTask,
}

struct Entry {
    due: u64,
    order: u64,
    task: Arc<Task>,
    loading: Option<ChunkArrival>,
    running: bool,
}

struct Turn {
    due: u64,
    order: u64,
    id: u64,
    task: Arc<Task>,
    retire: bool,
}

impl Entry {
    fn turn(&mut self, id: u64, tick: u64, worlds: &[Arc<World>]) -> Option<Turn> {
        if self.running {
            return None;
        }
        let retire = match &self.task.target {
            Target::Global => false,
            Target::Chunk { world, .. } => {
                let closed = world.upgrade().is_none_or(|world| {
                    world.regions().is_closed()
                        || !worlds.iter().any(|live| Arc::ptr_eq(live, &world))
                });
                if !closed && let Some(arrival) = &mut self.loading {
                    match arrival.try_recv() {
                        Ok(Ok(_)) => self.loading = None,
                        Err(TryRecvError::Empty) => {
                            // Folia queues the delay on the owner after the initial load.
                            self.due = self.due.saturating_add(1);
                            return None;
                        }
                        Ok(Err(_)) | Err(TryRecvError::Closed) => (),
                    }
                }
                closed || self.loading.is_some()
            }
            Target::Entity(target) => match target.current() {
                None => true,
                Some(entity) => {
                    let base = entity.get_entity();
                    let world = base.world.load();
                    if world.regions().is_closed()
                        || !worlds.iter().any(|live| Arc::ptr_eq(live, &world))
                    {
                        true
                    } else if base.is_removed()
                        || !world
                            .get_entity_by_uuid(base.entity_uuid)
                            .is_some_and(|live| Arc::ptr_eq(&live, &entity))
                    {
                        // End credits and a transfer pause the entity's own clock.
                        self.due = self.due.saturating_add(1);
                        return None;
                    } else {
                        false
                    }
                }
            },
        };
        (retire || self.due <= tick).then(|| Turn {
            due: self.due,
            order: self.order,
            id,
            task: self.task.clone(),
            retire,
        })
    }
}

#[derive(Default)]
pub(super) struct Queue {
    tick: u64,
    sequence: u64,
    tasks: BTreeMap<u64, Entry>,
}

impl Queue {
    fn begin(&mut self, id: u64, task: &Arc<Task>, order: u64) -> bool {
        let Some(entry) = self.tasks.get_mut(&id) else {
            return false;
        };
        if entry.running || entry.order != order || !Arc::ptr_eq(&entry.task, task) {
            return false;
        }
        entry.running = true;
        true
    }

    pub(super) fn disable(&mut self, plugin: &Arc<WasmPlugin>) {
        let owner = Arc::downgrade(plugin);
        self.tasks
            .retain(|_, entry| !entry.task.plugin.ptr_eq(&owner));
    }

    pub(super) fn cancel(&mut self, plugin: &WasmPlugin, id: u64) -> bool {
        if self
            .tasks
            .get(&id)
            .is_some_and(|entry| std::ptr::eq(entry.task.plugin.as_ptr(), plugin))
        {
            self.tasks.remove(&id);
            return true;
        }
        false
    }
}

fn queue(scheduler: &TaskScheduler) -> MutexGuard<'_, Queue> {
    scheduler
        .owned
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn schedule(
    server: &Arc<Server>,
    plugin: &Arc<WasmPlugin>,
    request: OwnedTask,
) -> Option<u64> {
    if request.delay_ticks == 0 || request.period_ticks == Some(0) {
        return None;
    }
    let scheduler = &plugin.task_scheduler;
    let mut disabled = scheduler
        .disabled_plugins
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if TaskScheduler::is_plugin_disabled(&mut disabled, plugin) {
        return None;
    }
    let mut state = queue(scheduler);
    if state.tasks.len() >= MAX_PENDING {
        return None;
    }
    let due = state.tick.checked_add(request.delay_ticks)?;
    let id = state.sequence.checked_add(1)?;
    // Rejected submissions must not leave chunk listeners or fetch work behind.
    let mut loading = None;
    let target = match request.target {
        TaskTarget::Global => Target::Global,
        TaskTarget::Chunk((uuid, x, z)) => {
            let origin = BlockPos::new(
                x.checked_mul(CHUNK_WIDTH as i32)?,
                0,
                z.checked_mul(CHUNK_WIDTH as i32)?,
            );
            if !World::is_valid_horizontally(origin) {
                return None;
            }
            let uuid = uuid::Uuid::from(uuid);
            let worlds = server.worlds.load();
            let world = worlds
                .iter()
                .find(|world| world.uuid == uuid && !world.regions().is_closed())?;
            let pos = Vector2::new(x, z);
            // Scheduling releases guest admission before a future tick needs the chunk.
            let (arrival, ticket) = world.level.begin_chunk_fetch(pos, false)?;
            loading = Some(arrival);
            Target::Chunk {
                world: Arc::downgrade(world),
                pos,
                _ticket: ticket,
            }
        }
        TaskTarget::Entity((uuid, id)) => {
            let entity = server.worlds.load().iter().find_map(|world| {
                world
                    .get_entity_by_uuid(uuid.into())
                    .or_else(|| {
                        world
                            .get_online_player_by_uuid(uuid.into())
                            .map(|p| p as Arc<dyn EntityBase>)
                    })
                    .filter(|entity| entity.get_entity().entity_id == id)
            })?;
            let target = EntityTaskTarget::track(&entity);
            if target.current()?.get_entity().is_removed() {
                return None;
            }
            Target::Entity(target)
        }
    };
    state.sequence = id;
    state.tasks.insert(
        id,
        Entry {
            due,
            order: id,
            loading,
            running: false,
            task: Arc::new(Task {
                plugin: Arc::downgrade(plugin),
                target,
                request,
            }),
        },
    );
    tracing::debug!(
        id,
        handler = request.handler_id,
        retired_handler = request.retired_handler_id,
        due,
        "Scheduled owned plugin task"
    );
    Some(id)
}

enum Dispatch {
    Deferred,
    Finished,
    Repeating,
}

impl Task {
    fn owns_target(&self, server: &Server) -> bool {
        match &self.target {
            Target::Global => true,
            Target::Chunk { world, pos, .. } => world.upgrade().is_some_and(|world| {
                server.worlds.load().iter().any(|w| Arc::ptr_eq(w, &world))
                    && world.level.is_chunk_loaded(pos)
                    && world.owns_chunks(pos.x, pos.y, pos.x, pos.y)
            }),
            Target::Entity(target) => target.current().is_some_and(|entity| {
                let base = entity.get_entity();
                let world = base.world.load_full();
                server.worlds.load().iter().any(|w| Arc::ptr_eq(w, &world))
                    && world.level.is_chunk_loaded(&base.chunk_pos.load())
                    && world.owns_entity(base)
            }),
        }
    }

    fn invoke(
        self: &Arc<Self>,
        server: &Arc<Server>,
        id: u64,
        order: u64,
        retired: bool,
    ) -> Dispatch {
        let Some(plugin) = self.plugin.upgrade() else {
            return Dispatch::Finished;
        };
        let handler = if retired {
            self.request.retired_handler_id
        } else {
            self.request.handler_id
        };
        let instance = plugin.plugin_instance.clone();
        let resource = server.clone();
        let task = self.clone();
        let scheduler = plugin.task_scheduler.clone();
        let result = block_on_with_region(
            &server.runtime,
            plugin.store.call_guest(move |mut guest| {
                Box::pin(async move {
                    // Admission can suspend while a prior import moves the target or cancels us.
                    if (!retired && !task.owns_target(&resource))
                        || !queue(&scheduler).begin(id, &task, order)
                    {
                        return Ok(false);
                    }
                    if tracing::enabled!(tracing::Level::DEBUG) {
                        let (kind, location, entity) = match &task.target {
                            Target::Global => ("global", None, None),
                            Target::Chunk { world, pos, .. } => (
                                "chunk",
                                world.upgrade().map(|world| (world, *pos)),
                                None,
                            ),
                            Target::Entity(target) => {
                                let current = target.current();
                                (
                                    "entity",
                                    current.as_ref().map(|entity| {
                                        let base = entity.get_entity();
                                        (base.world.load_full(), base.chunk_pos.load())
                                    }),
                                    current.map(|entity| {
                                        let base = entity.get_entity();
                                        (base.entity_uuid, base.entity_id)
                                    }),
                                )
                            }
                        };
                        let route = location
                            .as_ref()
                            .and_then(|(world, pos)| world.regions().region_at(*pos));
                        let pos = location.as_ref().map(|(_, pos)| *pos);
                        let world = location.as_ref().map(|(world, _)| world.uuid);
                        tracing::debug!(id, handler, order, retired, kind, ?route, ?pos, ?world, ?entity, "Dispatching owned plugin task");
                    }
                    let exports = guest_exports::<crate::Plugin>(&instance)?;
                    let server = guest.with(|mut store| store.data_mut().add(resource))?;
                    exports
                        .call_handle_task(&mut guest, handler, server)
                        .await?;
                    Ok(true)
                })
            }),
        );
        match result {
            Ok(false) => Dispatch::Deferred,
            Ok(true) if !retired && self.request.period_ticks.is_some() => Dispatch::Repeating,
            Ok(true) => Dispatch::Finished,
            Err(error) => {
                tracing::error!(id, handler, %error, "Owned plugin task failed");
                Dispatch::Finished
            }
        }
    }

    fn dispatch(self: &Arc<Self>, server: &Arc<Server>, id: u64, order: u64) -> Dispatch {
        let (world, pos, entity) = match &self.target {
            Target::Global => return self.invoke(server, id, order, false),
            Target::Chunk { world, pos, .. } => {
                let Some(world) = world.upgrade() else {
                    return self.invoke(server, id, order, true);
                };
                (world, *pos, None)
            }
            Target::Entity(target) => {
                let Some(entity) = target.current() else {
                    return self.invoke(server, id, order, true);
                };
                let base = entity.get_entity();
                let world = base.world.load_full();
                // World transfer and End credits can both detach a still-live entity.
                if base.is_removed()
                    || !world
                        .get_entity_by_uuid(base.entity_uuid)
                        .is_some_and(|live| Arc::ptr_eq(&live, &entity))
                {
                    return Dispatch::Deferred;
                }
                (world, base.chunk_pos.load(), Some(entity))
            }
        };
        if world.regions().is_closed()
            || !server.worlds.load().iter().any(|w| Arc::ptr_eq(w, &world))
        {
            return self.invoke(server, id, order, true);
        }
        let Some(route) = world.regions().region_at(pos) else {
            return Dispatch::Deferred;
        };
        let Ok(owner) = world.regions().owner(route) else {
            return Dispatch::Deferred;
        };
        owner
            .try_run(|_| {
                let _hold = world.level.hold_unloads();
                if !world.level.is_chunk_loaded(&pos)
                    || !world.owns_chunks(pos.x, pos.y, pos.x, pos.y)
                    || entity
                        .as_ref()
                        .is_some_and(|entity| !world.owns_entity(entity.get_entity()))
                {
                    return Dispatch::Deferred;
                }
                self.invoke(server, id, order, false)
            })
            .ok()
            .flatten()
            .unwrap_or(Dispatch::Deferred)
    }
}

impl Turn {
    fn run(&self, scheduler: &TaskScheduler, server: &Arc<Server>, tick: u64) -> bool {
        let id = self.id;
        let outcome = if self.retire {
            self.task.invoke(server, id, self.order, true)
        } else {
            self.task.dispatch(server, id, self.order)
        };
        if matches!(outcome, Dispatch::Deferred) {
            return false;
        }
        let mut state = queue(scheduler);
        if state
            .tasks
            .get(&id)
            .is_none_or(|entry| entry.order != self.order || !Arc::ptr_eq(&entry.task, &self.task))
        {
            return true;
        }
        // A repeat is appended behind callbacks already queued for the same deadline.
        if matches!(outcome, Dispatch::Repeating)
            && let Some(next) = self
                .task
                .request
                .period_ticks
                .and_then(|period| tick.checked_add(period))
            && let Some(order) = state.sequence.checked_add(1)
            && let Some(entry) = state.tasks.get_mut(&id)
        {
            entry.due = next;
            entry.order = order;
            entry.running = false;
            state.sequence = order;
        } else {
            state.tasks.remove(&id);
        }
        true
    }
}

pub(super) fn tick(scheduler: &TaskScheduler, server: &Arc<Server>) {
    let (tick, mut tasks) = {
        let mut state = queue(scheduler);
        state.tick = state.tick.saturating_add(1);
        let tick = state.tick;
        let worlds = server.worlds.load();
        let tasks: Vec<_> = state
            .tasks
            .iter_mut()
            .filter_map(|(&id, entry)| entry.turn(id, tick, &worlds))
            .collect();
        (tick, tasks)
    };
    tasks.sort_unstable_by_key(|task| (task.due, task.order));
    let mut busy = Vec::new();
    let mut deferred_regions = FxHashSet::default();
    let mut deferred_entities = FxHashSet::default();
    for batch in tasks.chunk_by(|a, b| {
        a.task.plugin.ptr_eq(&b.task.plugin)
            && a.task.request.parallel_reads
            && b.task.request.parallel_reads
            && matches!(a.task.target, Target::Chunk { .. })
            && matches!(b.task.target, Target::Chunk { .. })
    }) {
        let owner = &batch[0].task.plugin;
        if busy.iter().any(|plugin| owner.ptr_eq(plugin)) {
            continue;
        }
        let Some(plugin) = owner.upgrade() else {
            let mut state = queue(scheduler);
            for turn in batch {
                state.tasks.remove(&turn.id);
            }
            continue;
        };
        let admission = match plugin.store.try_guest_batch() {
            Ok(Some(admission)) => admission,
            Ok(None) => {
                busy.push(owner.clone());
                continue;
            }
            Err(error) => {
                tracing::error!(%error, "Cannot run owned plugin tasks");
                queue(scheduler).disable(&plugin);
                continue;
            }
        };
        let run = |turn: &Turn| admission.run(|| turn.run(scheduler, server, tick));
        if let TaskTarget::Entity((uuid, _)) = batch[0].task.request.target {
            let uuid = uuid::Uuid::from(uuid);
            if !deferred_entities.contains(&uuid) && !run(&batch[0]) {
                deferred_entities.insert(uuid);
            }
            continue;
        }
        let parallel = batch.len() > 1
            && server.advanced_config.world.region_tick_scheduler
            && guest_exports::<crate::Plugin>(&plugin.plugin_instance)
                .is_ok_and(crate::Plugin::is_native);
        // Keep deadline/registration order within an owner. A route is only a batching hint:
        // dispatch reacquires and revalidates it, including after a split, transfer or unload.
        let mut regions = FxHashMap::default();
        for item in batch {
            if let Target::Chunk { world, pos, .. } = &item.task.target
                && let Some(route) = world.upgrade().and_then(|w| w.regions().region_at(*pos))
            {
                if deferred_regions.contains(&route) {
                    continue;
                }
                if parallel {
                    regions.entry(route).or_insert_with(Vec::new).push(item);
                } else if !run(item) {
                    deferred_regions.insert(route);
                }
            } else {
                run(item);
            }
        }
        if parallel {
            let deferred: Vec<_> = regions
                .into_par_iter()
                .filter_map(|(route, group)| (!group.into_iter().all(run)).then_some(route))
                .collect();
            deferred_regions.extend(deferred);
        }
    }
}

#[cfg(test)]
mod tests;
