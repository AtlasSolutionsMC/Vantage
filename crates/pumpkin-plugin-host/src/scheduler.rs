use crate::{HostContext, HostResult, uuid::Uuid};
use pumpkin_core::server::Server;
use pumpkin_macros::api;
use std::sync::{Arc, Weak, atomic::Ordering};

pub const API_SINCE: &str = "0.1.0";

/// An exact world and chunk, or a live entity identified by UUID and runtime ID.
#[api(since = "0.2.1")]
#[derive(Clone, Copy)]
pub enum TaskTarget {
    Global,
    Chunk((Uuid, i32, i32)),
    Entity((Uuid, i32)),
}

/// Tick callbacks complete before the next simulation phase. Retirement is terminal.
#[api(since = "0.2.1")]
#[derive(Clone, Copy)]
pub struct OwnedTask {
    pub target: TaskTarget,
    /// Native bridges that enforce read-only callbacks may opt into concurrent chunk dispatch.
    pub parallel_reads: bool,
    pub handler_id: u32,
    pub retired_handler_id: u32,
    pub delay_ticks: u64,
    pub period_ticks: Option<u64>,
}

/// Plugin instance that owns scheduled tasks.
pub trait TaskOwner: Send + Sync {
    fn schedule_delayed_task(
        self: Arc<Self>,
        handler_id: u32,
        delay_ticks: u64,
        current_tick: u64,
    ) -> u32;

    fn schedule_repeating_task(
        self: Arc<Self>,
        handler_id: u32,
        delay_ticks: u64,
        period_ticks: u64,
        current_tick: u64,
    ) -> u32;

    fn cancel_task(&self, task_id: u32);

    fn schedule_owned_task(self: Arc<Self>, server: &Arc<Server>, task: OwnedTask) -> Option<u64>;

    fn cancel_owned_task(&self, task_id: u64) -> bool;
}

fn require_task_owner(ctx: &HostContext<'_>) -> HostResult<Arc<dyn TaskOwner>> {
    ctx.task_owner
        .as_ref()
        .and_then(Weak::upgrade)
        .ok_or("Plugin not found")
}

/// Schedules a task to be executed once after the specified number of ticks.
///
/// * `handler-id`: The unique ID of the handler to call when the task executes.
/// * `delay-ticks`: The number of game ticks to wait before execution (20 ticks = 1 second).
///
/// Returns a unique task ID that can be used to cancel the task.
#[api]
pub fn schedule_delayed_task(
    ctx: &HostContext<'_>,
    handler_id: u32,
    delay_ticks: u64,
) -> HostResult<u32> {
    let plugin = require_task_owner(ctx)?;
    let server = ctx.require_server()?;
    let tick_count = server.tick_count.load(Ordering::Relaxed) as u64;
    Ok(plugin.schedule_delayed_task(handler_id, delay_ticks, tick_count))
}

/// Schedules a task to be executed repeatedly.
///
/// * `handler-id`: The unique ID of the handler to call when the task executes.
/// * `delay-ticks`: The number of game ticks to wait before the first execution.
/// * `period-ticks`: The number of game ticks between subsequent executions.
///
/// Returns a unique task ID that can be used to cancel the task.
#[api]
pub fn schedule_repeating_task(
    ctx: &HostContext<'_>,
    handler_id: u32,
    delay_ticks: u64,
    period_ticks: u64,
) -> HostResult<u32> {
    let plugin = require_task_owner(ctx)?;
    let server = ctx.require_server()?;
    let tick_count = server.tick_count.load(Ordering::Relaxed) as u64;
    Ok(plugin.schedule_repeating_task(handler_id, delay_ticks, period_ticks, tick_count))
}

/// Cancels a scheduled task if it hasn't finished yet.
///
/// * `task-id`: The ID of the task to cancel.
#[api]
pub fn cancel_task(ctx: &HostContext<'_>, task_id: u32) -> HostResult<()> {
    let plugin = require_task_owner(ctx)?;
    plugin.cancel_task(task_id);
    Ok(())
}

/// Resolves the target now and revalidates its owner at each dispatch.
#[api(since = "0.2.1")]
pub fn schedule_owned_task(ctx: &HostContext<'_>, task: OwnedTask) -> HostResult<Option<u64>> {
    Ok(require_task_owner(ctx)?.schedule_owned_task(ctx.require_server()?, task))
}

/// Cancels pending occurrences belonging to the calling plugin.
#[api(since = "0.2.1")]
pub fn cancel_owned_task(ctx: &HostContext<'_>, task_id: u64) -> HostResult<bool> {
    Ok(require_task_owner(ctx)?.cancel_owned_task(task_id))
}

/// Checks every chunk of an inclusive rectangle against the active invocation.
#[api(since = "0.2.1")]
pub fn owns_chunks(
    ctx: &HostContext<'_>,
    world_id: Uuid,
    min_x: i32,
    min_z: i32,
    max_x: i32,
    max_z: i32,
) -> HostResult<bool> {
    let id = uuid::Uuid::from(world_id);
    Ok(ctx
        .require_server()?
        .worlds
        .load()
        .iter()
        .find(|w| w.uuid == id)
        .is_some_and(|world| world.owns_chunks(min_x, min_z, max_x, max_z)))
}

/// Checks the live entity and its current position, including a pending owner change.
#[api(since = "0.2.1")]
pub fn owns_entity(ctx: &HostContext<'_>, entity_uuid: Uuid, entity_id: i32) -> HostResult<bool> {
    let id = uuid::Uuid::from(entity_uuid);
    Ok(ctx.require_server()?.worlds.load().iter().any(|world| {
        world.get_entity_by_uuid(id).is_some_and(|entity| {
            entity.get_entity().entity_id == entity_id && world.owns_entity(entity.get_entity())
        })
    }))
}
