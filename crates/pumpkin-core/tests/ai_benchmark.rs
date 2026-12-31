//! Code-only world tick and ground path benchmark. Run the ignored test in a fresh
//! process for each `PUMPKIN_AI_BENCH_MOBS` value. The allocator wrapper belongs
//! only to this test binary.

#![allow(clippy::expect_used, clippy::too_many_lines)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use pumpkin_config::{AdvancedConfiguration, BasicConfiguration, TelemetryConfig};
use pumpkin_core::data::VanillaData;
use pumpkin_core::entity::ai::pathfinder::Navigator;
use pumpkin_core::entity::passive::cow::CowEntity;
use pumpkin_core::entity::{Entity, EntityBase};
use pumpkin_core::server::Server;
use pumpkin_data::game_rules::{GameRule, GameRuleValue};
use pumpkin_data::{Block, dimension::Dimension, entity::EntityType};
use pumpkin_util::math::{vector2::Vector2, vector3::Vector3};
use pumpkin_world::chunk::ChunkData;
use serde::Serialize;

const WARMUP_TICKS: usize = 20;
const MEASURED_TICKS: usize = 50;
const WARMUP_PATH_PASSES: usize = 1;
const MEASURED_PATH_PASSES: usize = 3;

struct CountingAllocator;
static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static REQUESTED_BYTES: AtomicU64 = AtomicU64::new(0);

fn record_allocation(size: usize) {
    if COUNTING.load(Ordering::Relaxed) {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        REQUESTED_BYTES.fetch_add(size as u64, Ordering::Relaxed);
    }
}

// SAFETY: all allocation operations are forwarded unchanged to System.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: the caller's layout is forwarded unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: the caller's layout is forwarded unchanged.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's pointer and layout are forwarded unchanged.
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record_allocation(size);
        // SAFETY: the caller's pointer, layout, and size are forwarded unchanged.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[derive(Clone, Copy, Serialize)]
#[expect(
    clippy::struct_field_names,
    reason = "the JSON fields include their units"
)]
struct Memory {
    working_set_bytes: Option<u64>,
    private_bytes: Option<u64>,
    peak_working_set_bytes: Option<u64>,
}

#[cfg(windows)]
mod process {
    use std::ffi::c_void;
    use std::mem::size_of;

    use super::Memory;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    struct MemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_nonpaged_pool_usage: usize,
        quota_nonpaged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(
            process: *mut c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut MemoryCounters,
            cb: u32,
        ) -> i32;
    }

    pub fn cpu_ms() -> Option<f64> {
        let mut creation = FileTime { low: 0, high: 0 };
        let mut exit = FileTime { low: 0, high: 0 };
        let mut kernel = FileTime { low: 0, high: 0 };
        let mut user = FileTime { low: 0, high: 0 };
        // SAFETY: all output pointers refer to valid, correctly sized structures.
        let ok = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &raw mut creation,
                &raw mut exit,
                &raw mut kernel,
                &raw mut user,
            )
        };
        let ticks = |time: FileTime| (u64::from(time.high) << 32) | u64::from(time.low);
        (ok != 0).then(|| (ticks(kernel) + ticks(user)) as f64 / 10_000.0)
    }

    pub fn memory() -> Memory {
        // SAFETY: zero is valid for every integer field in MemoryCounters.
        let mut counters: MemoryCounters = unsafe { std::mem::zeroed() };
        counters.cb = size_of::<MemoryCounters>() as u32;
        // SAFETY: the buffer and its length match PROCESS_MEMORY_COUNTERS_EX.
        let ok =
            unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, counters.cb) };
        Memory {
            working_set_bytes: (ok != 0).then_some(counters.working_set_size as u64),
            private_bytes: (ok != 0).then_some(counters.private_usage as u64),
            peak_working_set_bytes: (ok != 0).then_some(counters.peak_working_set_size as u64),
        }
    }
}

#[cfg(unix)]
mod process {
    use super::Memory;

    pub fn cpu_ms() -> Option<f64> {
        // SAFETY: getrusage initializes the provided structure on success.
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        // SAFETY: usage points to a valid rusage structure.
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) } != 0 {
            return None;
        }
        let ms = |t: libc::timeval| t.tv_sec as f64 * 1000.0 + t.tv_usec as f64 / 1000.0;
        Some(ms(usage.ru_utime) + ms(usage.ru_stime))
    }

    pub fn memory() -> Memory {
        fn values(path: &str, names: &[&str]) -> Option<u64> {
            let data = std::fs::read_to_string(path).ok()?;
            let mut sum = 0;
            for name in names {
                let line = data.lines().find(|line| line.starts_with(name))?;
                sum += line.split_whitespace().nth(1)?.parse::<u64>().ok()? * 1024;
            }
            Some(sum)
        }
        Memory {
            working_set_bytes: values("/proc/self/status", &["VmRSS:"]),
            private_bytes: values(
                "/proc/self/smaps_rollup",
                &["Private_Clean:", "Private_Dirty:"],
            ),
            peak_working_set_bytes: values("/proc/self/status", &["VmHWM:"]),
        }
    }
}

#[cfg(not(any(windows, unix)))]
mod process {
    use super::Memory;
    pub fn cpu_ms() -> Option<f64> {
        None
    }
    pub fn memory() -> Memory {
        Memory {
            working_set_bytes: None,
            private_bytes: None,
            peak_working_set_bytes: None,
        }
    }
}

#[derive(Serialize)]
struct Measurement {
    wall_ms: f64,
    cpu_ms: Option<f64>,
    allocation_calls: u64,
    requested_bytes: u64,
    memory_after: Memory,
}

async fn measure<T>(work: impl Future<Output = T>) -> (T, Measurement) {
    let cpu_start = process::cpu_ms();
    ALLOCATIONS.store(0, Ordering::Relaxed);
    REQUESTED_BYTES.store(0, Ordering::Relaxed);
    COUNTING.store(true, Ordering::SeqCst);
    let start = Instant::now();
    let result = work.await;
    let wall_ms = start.elapsed().as_secs_f64() * 1000.0;
    COUNTING.store(false, Ordering::SeqCst);
    let cpu_ms = cpu_start.zip(process::cpu_ms()).map(|(a, b)| b - a);
    let allocation_calls = ALLOCATIONS.load(Ordering::Relaxed);
    let requested_bytes = REQUESTED_BYTES.load(Ordering::Relaxed);
    (
        result,
        Measurement {
            wall_ms,
            cpu_ms,
            allocation_calls,
            requested_bytes,
            memory_after: process::memory(),
        },
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "run explicitly through the Phase 4 benchmark runner"]
#[expect(clippy::print_stdout, reason = "the runner consumes the result line")]
async fn ai_collision_and_navigation_benchmark() {
    let count: usize = std::env::var("PUMPKIN_AI_BENCH_MOBS")
        .expect("set PUMPKIN_AI_BENCH_MOBS to 100, 500, 1000, or 5000")
        .parse()
        .expect("invalid mob count");
    assert!([100, 500, 1000, 5000].contains(&count));
    let folder = tempfile::tempdir().expect("temporary world");
    let basic = BasicConfiguration {
        default_level_name: folder.path().to_string_lossy().into_owned(),
        allow_nether: false,
        allow_end: false,
        allow_chat_reports: false,
        ..Default::default()
    };
    let mut advanced = AdvancedConfiguration::default();
    advanced.update_checker.enabled = false;
    advanced.networking.java.online_mode = false;
    advanced.networking.bedrock.enabled = false;
    advanced.networking.bedrock.authentication.enabled = false;
    let server = Server::new(
        basic,
        advanced,
        TelemetryConfig::default(),
        VanillaData::default(),
        Vec::new(),
    )
    .await
    .expect("create server without listeners");
    let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
    assert!(world.set_game_rule(&GameRule::RandomTickSpeed, GameRuleValue::Int(0)));
    assert!(world.set_game_rule(&GameRule::SpawnMobs, GameRuleValue::Bool(false)));
    assert!(world.set_game_rule(&GameRule::AdvanceWeather, GameRuleValue::Bool(false)));

    // One cow per 4x4 cell, with a two-block obstacle between the start and
    // its eastward path target. Pad the arena by one loaded chunk on each side.
    let width = (count as f64).sqrt().ceil() as i32;
    let last_chunk = (4 + 4 * width + 15) / 16;
    let stone = Block::STONE.default_state.id;
    for cx in -1..=last_chunk {
        for cz in -1..=last_chunk {
            let chunk = ChunkData::empty_sync(cx, cz);
            for x in 0..16 {
                for z in 0..16 {
                    chunk.set_block_absolute_y(x, 63, z, stone);
                    if x % 4 == 2 && z % 4 == 0 {
                        chunk.set_block_absolute_y(x, 64, z, stone);
                        chunk.set_block_absolute_y(x, 65, z, stone);
                    }
                }
            }
            let pos = Vector2::new(cx, cz);
            world.level.loaded_chunks.insert(pos, chunk);
            world
                .forced_chunks
                .lock()
                .expect("forced chunks")
                .insert(pos);
        }
    }
    let mut cows = Vec::with_capacity(count);
    for i in 0..count {
        let x = 4.5 + 4.0 * (i as i32 % width) as f64;
        let z = 4.5 + 4.0 * (i as i32 / width) as f64;
        let cow = CowEntity::new(Entity::new(
            world.clone(),
            Vector3::new(x, 64.0, z),
            &EntityType::COW,
        ));
        cow.get_entity().on_ground.store(true, Ordering::Relaxed);
        cow.mob_entity.set_persistence_required();
        assert!(world.add_entity_silent(cow.clone()));
        cows.push(cow);
    }
    for _ in 0..WARMUP_TICKS {
        world.tick(&server).await.expect("warmup world tick");
    }
    let memory_before = process::memory();
    let mut tick_ms = Vec::with_capacity(MEASURED_TICKS);
    let ((), ticks) = measure(async {
        for _ in 0..MEASURED_TICKS {
            let start = Instant::now();
            world.tick(&server).await.expect("measured world tick");
            tick_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    })
    .await;
    for cow in &cows {
        assert_eq!(
            cow.get_entity().tick_count.load(Ordering::Relaxed),
            (WARMUP_TICKS + MEASURED_TICKS) as i32
        );
    }
    let path_pass = || {
        let mut found = 0;
        let mut reachable = 0;
        for cow in &cows {
            let living = cow.get_living_entity().expect("cow living entity");
            let pos = cow.get_entity().pos.load();
            let mut navigation = Navigator::ground();
            if let Some(path) =
                navigation.create_path(living, Vector3::new(pos.x + 4.0, pos.y, pos.z), 0)
            {
                found += 1;
                reachable += usize::from(path.can_reach());
            }
        }
        (found, reachable)
    };
    for _ in 0..WARMUP_PATH_PASSES {
        assert!(path_pass().0 > 0, "path warmup did not search");
    }
    let ((found, reachable), paths) = measure(async {
        let mut totals = (0, 0);
        for _ in 0..MEASURED_PATH_PASSES {
            let (f, r) = path_pass();
            totals.0 += f;
            totals.1 += r;
        }
        totals
    })
    .await;
    assert!(reachable > 0, "no reachable paths");
    let mean_tick_ms = tick_ms.iter().sum::<f64>() / MEASURED_TICKS as f64;
    let result = serde_json::json!({
        "profile": if cfg!(debug_assertions) { "debug" } else { "optimized" },
        "mobs": count, "arena_width_cells": width, "loaded_chunks": (last_chunk + 2).pow(2),
        "warmup_ticks": WARMUP_TICKS, "measured_ticks": MEASURED_TICKS,
        "warmup_path_passes": WARMUP_PATH_PASSES, "measured_path_passes": MEASURED_PATH_PASSES,
        "path_queries": count * MEASURED_PATH_PASSES, "paths_found": found, "paths_reachable": reachable,
        "mean_tick_ms": mean_tick_ms, "path_ms_per_pass": paths.wall_ms / MEASURED_PATH_PASSES as f64,
        "tick_samples_ms": tick_ms,
        "memory_before": memory_before, "ticks": ticks, "paths": paths,
    });
    println!("AI_BENCH_RESULT {result}");
    server.shutdown().await;
}
