use std::sync::{
    LazyLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use jni::{Env, objects::JValue};
use uuid::Uuid;

use crate::region_tasks::{RegionKey, RegionTask, RegionTaskRegistry};

static TASKS: LazyLock<RegionTaskRegistry> = LazyLock::new(RegionTaskRegistry::new);
static ENABLED: AtomicBool = AtomicBool::new(false);
static TICK: AtomicU64 = AtomicU64::new(0);

extern "C" fn schedule(handler: i32, msb: i64, lsb: i64, x: i32, z: i32, delay: i64) -> i64 {
    if handler <= 0 || delay <= 0 || !ENABLED.load(Ordering::Acquire) {
        return 0;
    }
    let Some(run_at_tick) = TICK.load(Ordering::Acquire).checked_add(delay as u64) else {
        return 0;
    };
    let world = Uuid::from_u64_pair(msb as u64, lsb as u64);
    TASKS.schedule(RegionTask {
        id: 0,
        handler,
        region: RegionKey::from_chunk(world.as_u128(), x, z),
        chunk: (x, z),
        run_at_tick,
        // Java re-arms a repeat only after the previous callback returns.
        period_ticks: None,
    }) as i64
}

extern "C" fn cancel(id: i64) {
    TASKS.cancel(id as u64);
}

pub(super) fn init(env: &mut Env) -> anyhow::Result<()> {
    let enabled = env
        .call_static_method(
            jni::jni_str!("org/patchbukkit/bootstrap/RegionTaskBridge"),
            jni::jni_str!("init"),
            jni::jni_sig!("(JJ)Z"),
            &[
                JValue::Long(schedule as *const () as i64),
                JValue::Long(cancel as *const () as i64),
            ],
        )?
        .z()?;
    ENABLED.store(enabled, Ordering::Release);
    if enabled {
        tracing::info!("Native serial region scheduling enabled");
    }
    Ok(())
}

/// Called under the JVM primary lock on actual host ticks only.
pub(crate) fn tick(env: &mut Env) {
    if !ENABLED.load(Ordering::Acquire) {
        return;
    }
    let tick = TICK.fetch_add(1, Ordering::AcqRel) + 1;
    let regions = TASKS.due_regions(tick);
    let mut due = TASKS.drain_due(tick, &regions);
    due.sort_unstable_by_key(|task| (task.run_at_tick, task.id));
    for task in due {
        let world = super::world::find_world_exact(Uuid::from_u128(task.region.world));
        let loaded = world
            .as_ref()
            .is_some_and(|world| world.is_chunk_loaded(task.chunk.0, task.chunk.1));
        if let Err(error) = env.call_static_method(
            jni::jni_str!("org/patchbukkit/bootstrap/RegionTaskBridge"),
            jni::jni_str!("dispatch"),
            jni::jni_sig!("(IJZZ)V"),
            &[
                JValue::Int(task.handler),
                JValue::Long(task.id as i64),
                JValue::Bool(world.is_some()),
                JValue::Bool(loaded),
            ],
        ) {
            env.exception_describe();
            env.exception_clear();
            tracing::error!("Failed to dispatch region task {}: {error}", task.id);
        }
    }
}

pub(crate) fn shutdown() {
    if ENABLED.swap(false, Ordering::AcqRel) {
        tracing::info!(
            "Native region tasks after shutdown: {}",
            TASKS.pending_count()
        );
    }
}
