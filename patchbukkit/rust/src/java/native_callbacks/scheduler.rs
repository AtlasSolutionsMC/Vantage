use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use tokio::{sync::Semaphore, task::AbortHandle, time::Instant};

use super::CALLBACK_CONTEXT;
use crate::{
    java::jvm::worker::run_folia_task,
    proto::patchbukkit::{
        common::Uuid,
        scheduler::{OwnershipQuery, TaskKey, TaskKind, TaskRequest},
    },
    wit::{
        WitUuid,
        pumpkin::plugin::scheduler::{self, OwnedTask, TaskTarget},
        to_wit_uuid,
    },
};

// The high bit selects retirement; dispatch IDs are never reused, even if a JNI caller reuses a key.
const RETIRE: u32 = 1 << 31;
const MAX_PENDING: usize = 65_536;
const MAX_ASYNC_WORKERS: u32 = 16;
static ASYNC_WORKERS: Semaphore = Semaphore::const_new(MAX_ASYNC_WORKERS as usize);
static TASKS: LazyLock<Mutex<Tasks>> = LazyLock::new(Mutex::default);

enum Binding {
    Submitting,
    Tick(u64),
    Async(AbortHandle),
}

struct Task {
    generation: u64,
    dispatch_id: u32,
    binding: Binding,
    running: bool,
}

#[derive(Default)]
struct Tasks {
    entries: HashMap<u32, Task>,
    handlers: HashMap<u32, u32>,
    next_dispatch: u32,
    stopping: bool,
}

impl Tasks {
    fn reserve(&mut self, key: &TaskKey) -> Option<u32> {
        if self.stopping
            || self.entries.len() >= MAX_PENDING
            || self.entries.contains_key(&key.handler)
            || self.next_dispatch == RETIRE - 1
        {
            return None;
        }
        self.next_dispatch += 1;
        let dispatch_id = self.next_dispatch;
        self.entries.insert(
            key.handler,
            Task {
                generation: key.generation,
                dispatch_id,
                binding: Binding::Submitting,
                running: false,
            },
        );
        self.handlers.insert(dispatch_id, key.handler);
        Some(dispatch_id)
    }

    fn begin(&mut self, dispatch_id: u32) -> Option<(u32, u64)> {
        if self.stopping {
            return None;
        }
        let handler = *self.handlers.get(&dispatch_id)?;
        let task = self.entries.get_mut(&handler)?;
        if task.running {
            return None;
        }
        task.running = true;
        Some((handler, task.generation))
    }

    fn remove(&mut self, handler: u32, dispatch_id: u32) -> Option<Task> {
        if !self
            .entries
            .get(&handler)
            .is_some_and(|task| task.dispatch_id == dispatch_id)
        {
            return None;
        }
        let task = self.entries.remove(&handler)?;
        self.handlers.remove(&dispatch_id);
        Some(task)
    }
}

fn tasks() -> MutexGuard<'static, Tasks> {
    TASKS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn target(uuid: Option<&Uuid>) -> Option<WitUuid> {
    uuid::Uuid::parse_str(&uuid?.value).ok().map(to_wit_uuid)
}

pub fn ffi_native_bridge_owns_folia_target_impl(query: OwnershipQuery) -> Option<bool> {
    let uuid = target(query.target.as_ref())?;
    Some(match query.entity_id {
        Some(id) => scheduler::owns_entity(uuid, id),
        None => scheduler::owns_chunks(uuid, query.min_x, query.min_z, query.max_x, query.max_z),
    })
}

pub fn ffi_native_bridge_refresh_chunk_impl(query: OwnershipQuery) -> Option<bool> {
    let uuid = uuid::Uuid::parse_str(&query.target?.value).ok()?;
    let world = super::world::find_world_exact(uuid)?;
    Some(world.refresh_chunk(query.min_x, query.min_z))
}

pub fn ffi_native_bridge_is_chunk_loaded_impl(query: OwnershipQuery) -> Option<bool> {
    let uuid = uuid::Uuid::parse_str(&query.target?.value).ok()?;
    let world = super::world::find_world_exact(uuid)?;
    Some(world.is_chunk_loaded(query.min_x, query.min_z))
}

pub fn ffi_native_bridge_schedule_folia_task_impl(request: TaskRequest) -> Option<bool> {
    let key = request.key?;
    let kind = TaskKind::try_from(request.kind).ok()?;
    let context = CALLBACK_CONTEXT.get()?;
    if key.handler == 0 || key.handler >= RETIRE || key.generation == 0 {
        return Some(false);
    }
    let async_deadline = if kind == TaskKind::Async {
        let Some(deadline) = Instant::now().checked_add(Duration::from_nanos(request.delay)) else {
            return Some(false);
        };
        Some(deadline)
    } else {
        None
    };
    let request_target = match kind {
        TaskKind::Global | TaskKind::Async => TaskTarget::Global,
        TaskKind::Region => TaskTarget::Chunk((
            target(request.target.as_ref())?,
            request.chunk_x,
            request.chunk_z,
        )),
        TaskKind::Entity => {
            TaskTarget::Entity((target(request.target.as_ref())?, request.entity_id))
        }
    };
    let Some(dispatch_id) = tasks().reserve(&key) else {
        return Some(false);
    };
    tracing::debug!(
        handler = key.handler,
        generation = key.generation,
        dispatch_id,
        ?kind,
        target = ?request_target,
        delay = request.delay,
        period = request.period,
        "Submitting native Folia task"
    );

    let binding = if let Some(deadline) = async_deadline {
        let handle = context
            .runtime
            .spawn(run_async(dispatch_id, deadline, request.period));
        Binding::Async(handle.abort_handle())
    } else {
        let Some(id) = scheduler::schedule_owned_task(OwnedTask {
            target: request_target,
            parallel_reads: kind == TaskKind::Region,
            handler_id: dispatch_id,
            retired_handler_id: dispatch_id | RETIRE,
            delay_ticks: request.delay,
            period_ticks: (request.period != 0).then_some(request.period),
        }) else {
            tasks().remove(key.handler, dispatch_id);
            return Some(false);
        };
        Binding::Tick(id)
    };
    let owner_task = match &binding {
        Binding::Tick(id) => Some(*id),
        _ => None,
    };
    tracing::debug!(
        handler = key.handler,
        generation = key.generation,
        dispatch_id,
        ?owner_task,
        "Bound native Folia task"
    );
    let mut state = tasks();
    if let Some(task) = state
        .entries
        .get_mut(&key.handler)
        .filter(|task| task.dispatch_id == dispatch_id)
    {
        task.binding = binding;
    } else {
        // Cancellation, disable or a fast one-shot may have won during the host call.
        drop(state);
        cancel(binding);
    }
    Some(true)
}

fn cancel(binding: Binding) {
    match binding {
        Binding::Submitting => {}
        Binding::Tick(id) => {
            scheduler::cancel_owned_task(id);
        }
        Binding::Async(handle) => handle.abort(),
    }
}

/// Aborting a timer cannot stop an already running JNI call. Its worker owns the permit
/// until the Java callback has returned, including its final cleanup.
pub(crate) async fn drain_async_tasks() {
    let pending = {
        let mut state = tasks();
        state.stopping = true;
        state.handlers.clear();
        std::mem::take(&mut state.entries)
    };
    for task in pending.into_values() {
        cancel(task.binding);
    }
    if let Ok(permits) = ASYNC_WORKERS.acquire_many(MAX_ASYNC_WORKERS).await {
        ASYNC_WORKERS.close();
        drop(permits);
        tracing::debug!("Native Folia timers and JNI workers drained");
    }
}

pub fn ffi_native_bridge_cancel_folia_task_impl(key: TaskKey) -> Option<bool> {
    let mut state = tasks();
    let Some(dispatch_id) = state
        .entries
        .get(&key.handler)
        .filter(|task| task.generation == key.generation)
        .map(|task| task.dispatch_id)
    else {
        return Some(false);
    };
    let task = state.remove(key.handler, dispatch_id)?;
    drop(state);
    cancel(task.binding);
    tracing::debug!(
        handler = key.handler,
        generation = key.generation,
        dispatch_id,
        "Cancelled native Folia task"
    );
    Some(true)
}

pub fn dispatch(handler: u32) -> bool {
    let retired = handler & RETIRE != 0;
    let dispatch_id = handler & !RETIRE;
    let Some((handler, generation)) = tasks().begin(dispatch_id) else {
        return false;
    };
    tracing::debug!(
        handler,
        generation,
        dispatch_id,
        retired,
        "Entering Folia JNI dispatch"
    );
    let repeat = run_folia_task(handler, generation, retired);
    tracing::debug!(
        handler,
        generation,
        dispatch_id,
        retired,
        repeat,
        "Returned from Folia JNI dispatch"
    );
    let mut state = tasks();
    if !repeat || retired {
        let removed = state.remove(handler, dispatch_id);
        drop(state);
        if let Some(task) = removed {
            cancel(task.binding);
        }
        return false;
    }
    let Some(task) = state
        .entries
        .get_mut(&handler)
        .filter(|task| task.dispatch_id == dispatch_id)
    else {
        return false;
    };
    task.running = false;
    true
}

async fn run_async(handler: u32, mut deadline: Instant, period: u64) {
    let mut retired = false;
    loop {
        tokio::time::sleep_until(deadline).await;
        let Ok(permit) = ASYNC_WORKERS.acquire().await else {
            return;
        };
        let repeat = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            dispatch(if retired { handler | RETIRE } else { handler })
        })
        .await;
        if retired || period == 0 || !matches!(repeat, Ok(true)) {
            return;
        }
        deadline = match deadline.checked_add(Duration::from_nanos(period)) {
            Some(next) => next.max(Instant::now()),
            None => {
                // Terminal cleanup still runs on a bounded JNI worker.
                retired = true;
                Instant::now()
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_callbacks_cannot_touch_reused_handlers() {
        let mut tasks = Tasks::default();
        let mut key = TaskKey {
            handler: 7,
            generation: 1,
        };
        let old = tasks.reserve(&key).unwrap();
        assert!(tasks.reserve(&key).is_none());
        assert_eq!(tasks.begin(old), Some((7, 1)));
        assert!(tasks.begin(old).is_none());
        assert!(tasks.remove(7, old).is_some());
        key.generation = 2;
        let new = tasks.reserve(&key).unwrap();
        assert_ne!(old, new);
        assert!(tasks.begin(old).is_none());
        assert!(tasks.remove(7, old).is_none());
        assert_eq!(tasks.begin(new), Some((7, 2)));
    }

    #[test]
    fn shutdown_blocks_pending_and_new_callbacks() {
        let mut tasks = Tasks::default();
        let id = tasks
            .reserve(&TaskKey {
                handler: 1,
                generation: 1,
            })
            .unwrap();
        tasks.stopping = true;
        assert!(tasks.begin(id).is_none());
        assert!(
            tasks
                .reserve(&TaskKey {
                    handler: 2,
                    generation: 1
                })
                .is_none()
        );
        assert!(tasks.remove(1, id).is_some());
        assert!(tasks.handlers.is_empty());
    }
}
