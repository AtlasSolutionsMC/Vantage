//! Task scheduling
//!
//! Registering and cancelling are synchronous host calls, so you can do them anywhere; the task
//! body is an async callback that the host starts when the task fires, and it can await host
//! imports like any other handler
//!
//! # Where to look
//!
//! * [`schedule_delayed_task`] runs a task once
//! * [`schedule_repeating_task`] runs it on a period
//! * [`cancel_task`] stops future runs

use std::{
    collections::BTreeMap,
    future::Future,
    sync::{Arc, Mutex},
};

use crate::{
    Server,
    host::scheduler,
    registry::{LocalBoxFuture, Registry},
};

pub use crate::host::scheduler::{TaskTarget, owns_chunks, owns_entity};

type DelayedHandler = Box<dyn FnOnce(Server) -> LocalBoxFuture<'static, ()> + Send>;
type RepeatingHandler = Box<dyn Fn(Server) -> LocalBoxFuture<'static, ()> + Send + Sync>;

enum TaskHandler {
    Delayed(Mutex<Option<DelayedHandler>>),
    Repeating(RepeatingHandler),
    Owned(Arc<OwnedCallback>, bool),
}

struct OwnedCallback {
    handler: Box<dyn Fn(Server, bool) + Send + Sync>,
    repeating: bool,
    ids: std::sync::OnceLock<(u32, u32)>,
}

/// An owner-bound task. Cancellation removes both the normal and retirement handlers.
pub struct OwnedTask {
    task_id: u64,
    handlers: (u32, u32),
}

impl OwnedTask {
    pub fn cancel(&self) -> bool {
        let cancelled = scheduler::cancel_owned_task(self.task_id);
        TASK_HANDLERS.take(self.handlers.0);
        TASK_HANDLERS.take(self.handlers.1);
        cancelled
    }
}

/// Schedules a synchronous tick callback. The second argument is true on terminal retirement.
pub fn schedule_owned_task(
    target: TaskTarget,
    delay_ticks: u64,
    period_ticks: Option<u64>,
    handler: impl Fn(Server, bool) + Send + Sync + 'static,
) -> Option<OwnedTask> {
    let callback = Arc::new(OwnedCallback {
        handler: Box::new(handler),
        repeating: period_ticks.is_some(),
        ids: std::sync::OnceLock::new(),
    });
    let register =
        |retired| TASK_HANDLERS.register(Arc::new(TaskHandler::Owned(callback.clone(), retired)));
    let handlers = (register(false), register(true));
    let _ = callback.ids.set(handlers);
    let task_id = scheduler::schedule_owned_task(scheduler::OwnedTask {
        target,
        parallel_reads: false,
        handler_id: handlers.0,
        retired_handler_id: handlers.1,
        delay_ticks,
        period_ticks,
    });
    if task_id.is_none() {
        TASK_HANDLERS.take(handlers.0);
        TASK_HANDLERS.take(handlers.1);
    }
    task_id.map(|task_id| OwnedTask { task_id, handlers })
}

static TASK_HANDLERS: Registry<TaskHandler> = Registry::new();
struct TaskIds {
    by_task: BTreeMap<u32, u32>,
    by_handler: BTreeMap<u32, u32>,
}

impl TaskIds {
    const fn new() -> Self {
        Self {
            by_task: BTreeMap::new(),
            by_handler: BTreeMap::new(),
        }
    }

    fn insert(&mut self, task_id: u32, handler_id: u32) {
        self.by_task.insert(task_id, handler_id);
        self.by_handler.insert(handler_id, task_id);
    }

    fn remove_task(&mut self, task_id: u32) -> Option<u32> {
        let handler_id = self.by_task.remove(&task_id)?;
        self.by_handler.remove(&handler_id);
        Some(handler_id)
    }

    fn remove_handler(&mut self, handler_id: u32) {
        if let Some(task_id) = self.by_handler.remove(&handler_id) {
            self.by_task.remove(&task_id);
        }
    }
}

static TASK_IDS: Mutex<TaskIds> = Mutex::new(TaskIds::new());

pub(crate) async fn dispatch(handler_id: u32, server: Server) {
    let Some(handler) = TASK_HANDLERS.get(handler_id) else {
        return;
    };
    let future = match &*handler {
        TaskHandler::Delayed(callback) => {
            TASK_HANDLERS.take(handler_id);
            TASK_IDS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove_handler(handler_id);
            // Another dispatch may already have cloned the entry. Only one may consume it.
            let callback = callback
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            callback.map(|callback| callback(server))
        }
        TaskHandler::Repeating(callback) => Some(callback(server)),
        TaskHandler::Owned(callback, retired) => {
            if (*retired || !callback.repeating)
                && let Some(&(run, retire)) = callback.ids.get()
            {
                TASK_HANDLERS.take(run);
                TASK_HANDLERS.take(retire);
            }
            (callback.handler)(server, *retired);
            None
        }
    };
    if let Some(future) = future {
        future.await;
    }
}

/// Schedules a task to run once after `delay_ticks` and returns the host's task id
///
/// The closure is consumed when the task runs, so it may move captured values into its future.
///
/// There are two unrelated ids in play: the handler id is the key into this crate's table and only
/// the host's callback uses it, while the returned task id is the host's name for this scheduled
/// run and is what [`cancel_task`] takes
///
/// # Examples
///
/// ```rust,ignore
/// scheduler::schedule_delayed_task(20, |server| async move {
///     server
///         .broadcast_message(
///             TextComponent::text("one second later"),
///             TextComponent::text("Server"),
///         )
///         .await;
/// });
/// ```
pub fn schedule_delayed_task<F, Fut>(delay_ticks: u64, handler: F) -> u32
where
    F: FnOnce(Server) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + 'static,
{
    let handler: DelayedHandler = Box::new(move |server| Box::pin(handler(server)));
    let id = TASK_HANDLERS.register(Arc::new(TaskHandler::Delayed(Mutex::new(Some(handler)))));
    let task_id = scheduler::schedule_delayed_task(id, delay_ticks);
    TASK_IDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(task_id, id);
    task_id
}

/// Schedules a task to run after `delay_ticks` and then every `period_ticks`
///
/// Returns the host's task id, which [`cancel_task`] takes
///
/// A run can start while an earlier one is still suspended, so runs may overlap; the closure must
/// not assume exclusive access to state it shares between runs
///
/// # Examples
///
/// ```rust,ignore
/// let task = scheduler::schedule_repeating_task(20, 20 * 60, |server| async move {
///     server
///         .broadcast_message(
///             TextComponent::text("another minute"),
///             TextComponent::text("Server"),
///         )
///         .await;
/// });
/// ```
pub fn schedule_repeating_task<F, Fut>(delay_ticks: u64, period_ticks: u64, handler: F) -> u32
where
    F: Fn(Server) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + 'static,
{
    let handler: RepeatingHandler = Box::new(move |server| Box::pin(handler(server)));
    let id = TASK_HANDLERS.register(Arc::new(TaskHandler::Repeating(handler)));
    let task_id = scheduler::schedule_repeating_task(id, delay_ticks, period_ticks);
    TASK_IDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(task_id, id);
    task_id
}

/// Cancels a scheduled task by the task id that scheduling returned
///
/// This stops future runs only; a run that is already suspended keeps going until it finishes or
/// the host cancels it
pub fn cancel_task(task_id: u32) {
    scheduler::cancel_task(task_id);
    let handler_id = TASK_IDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove_task(task_id);
    if let Some(handler_id) = handler_id {
        TASK_HANDLERS.take(handler_id);
    }
}

#[cfg(test)]
mod tests {
    use super::TaskIds;

    #[test]
    fn completed_and_cancelled_tasks_remove_both_ids() {
        let mut ids = TaskIds::new();
        ids.insert(400, 0);
        ids.insert(401, 1);
        ids.insert(402, 2);

        ids.remove_handler(1);
        assert_eq!(ids.remove_task(401), None);
        assert_eq!(ids.remove_task(400), Some(0));
        ids.remove_handler(0);
        assert_eq!(ids.by_handler.get(&2), Some(&402));
        assert_eq!(ids.remove_task(402), Some(2));
        assert!(ids.by_task.is_empty());
        assert!(ids.by_handler.is_empty());
    }
}
