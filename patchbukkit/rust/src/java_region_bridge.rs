use crate::wit::pumpkin::plugin::scheduler;

/// Schedules an exact chunk through the host's region task service.
///
/// # Safety
/// `world_ptr` must point to `world_len` readable bytes for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ffi_region_schedule(
    handler: u32,
    world_ptr: *const u8,
    world_len: u64,
    x: i32,
    z: i32,
    delay: u64,
    period: u64,
) -> u64 {
    if world_ptr.is_null() || world_len == 0 || world_len > 65536 {
        return 0;
    }
    // The Java downcall keeps the confined arena alive for the duration of this call.
    let bytes = unsafe { std::slice::from_raw_parts(world_ptr, world_len as usize) };
    let Ok(world) = std::str::from_utf8(bytes) else {
        return 0;
    };
    scheduler::schedule_region_task(handler, world, x, z, delay, (period != 0).then_some(period))
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn ffi_region_cancel(id: u64) -> i32 {
    i32::from(scheduler::cancel_region_task(id))
}
