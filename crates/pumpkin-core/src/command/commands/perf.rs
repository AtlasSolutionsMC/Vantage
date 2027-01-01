use std::{
    fmt::Write as _,
    fs::File,
    io::{self, Write as _},
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use uuid::Uuid;
use zip::{ZipWriter, write::SimpleFileOptions};

use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::CommandSender;
use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::{
    client_parsed::WordArgumentType, coordinates::vec2::Vec2ArgumentType,
    core::double::DoubleArgumentType,
};
use crate::command::context::command_context::CommandContext;
use crate::command::context::command_source::CommandSource;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::errors::error_types::LiteralCommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::server::perf_profiler::{
    PERF_PROFILE_DURATION, PerfProfileResult, StartPerfError, StopPerfError,
};
use crate::server::tick_history::TickTotals;

const DESCRIPTION: &str = "Captures info and metrics about the game for 10 seconds.";
const PERMISSION: &str = "minecraft:command.perf";
const REGION_PERMISSION: &str = "vantage:command.profiler";
const REGION_DESCRIPTION: &str = "Profile loaded regions near a block position.";

pub(super) fn save_report(
    source: &Arc<CommandSource>,
    path: String,
    prepared: Option<File>,
    write: impl FnOnce(File) -> io::Result<()> + Send + 'static,
) {
    let output = source.clone();
    source.server().spawn_task(async move {
        let filename = path.clone();
        let result = tokio::task::spawn_blocking(move || {
            let file = Path::new(&filename);
            let handle = if let Some(handle) = prepared {
                handle
            } else {
                if let Some(dir) = file.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                File::create_new(file)?
            };
            if let Err(error) = write(handle) {
                let _ = std::fs::remove_file(file);
                return Err(error);
            }
            Ok::<_, io::Error>(())
        })
        .await;
        if matches!(result, Ok(Ok(()))) {
            output.send_feedback(TextComponent::text(format!("Saved report: {path}")), false);
        } else {
            tracing::warn!("Failed to save {path}: {result:?}");
            output.send_error(TextComponent::text(format!(
                "Failed to save report: {path}"
            )));
        }
    });
}

fn write_archive(file: File, result: &PerfProfileResult) -> io::Result<()> {
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default();
    writer.start_file("server/summary.txt", options)?;
    writeln!(
        writer,
        "Vantage {}\nduration_seconds={}\nticks={}\ntps={}\nsamples={}",
        env!("CARGO_PKG_VERSION"),
        result.duration.as_secs_f64(),
        result.ticks,
        result.ticks_per_second(),
        result.samples.len()
    )?;
    writer.start_file("server/metrics/ticks.csv", options)?;
    writeln!(writer, "sample,duration_ns")?;
    for (index, elapsed) in result.samples.iter().enumerate() {
        writeln!(writer, "{index},{elapsed}")?;
    }
    writer.finish()?.flush()
}

// Bedrock has no `/perf` command, so both editions use the Java keys.
const ALREADY_RUNNING_ERROR_TYPE: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_PERF_ALREADYRUNNING,
    translation::java::COMMANDS_PERF_ALREADYRUNNING,
);

const NOT_RUNNING_ERROR_TYPE: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_PERF_NOTRUNNING,
    translation::java::COMMANDS_PERF_NOTRUNNING,
);

fn send_stopped_feedback(source: &Arc<CommandSource>, result: PerfProfileResult) {
    let seconds = result.duration.as_secs_f64();
    let tps = result.ticks_per_second();
    let feedback = if matches!(source.output, CommandSender::Player(_)) {
        TextComponent::translate_cross(
            translation::java::COMMANDS_PERF_STOPPED,
            translation::java::COMMANDS_PERF_STOPPED,
            [
                TextComponent::text(format!("{seconds:.2}")),
                TextComponent::text(result.ticks.to_string()),
                TextComponent::text(format!("{tps:.2}")),
            ],
        )
    } else {
        // Non-player command sources cannot resolve translation placeholders
        // server-side, so they receive an already-rendered message.
        TextComponent::text(format!(
            "Stopped performance profiling after {seconds:.2} seconds and {} ticks ({tps:.2} ticks per second)",
            result.ticks
        ))
    };
    source.send_feedback(feedback, false);
    save_report(
        source,
        format!("debug/profiling/vantage-{}.zip", Uuid::new_v4()),
        None,
        move |file| write_archive(file, &result),
    );
}

fn sample_line(start: TickTotals, end: TickTotals, elapsed: Duration) -> String {
    let ticks = end.ticks.saturating_sub(start.ticks);
    if ticks == 0 {
        return "No completed ticks".to_owned();
    }
    let busy = end.busy.saturating_sub(start.busy).as_secs_f64();
    format!(
        "{ticks} ticks, {:.2} TPS, {:.3} MSPT, {:.1}% utilisation",
        ticks as f64 / elapsed.as_secs_f64(),
        busy * 1000.0 / ticks as f64,
        busy / elapsed.as_secs_f64() * 100.0
    )
}

struct RegionProfiler;

impl CommandExecutor for RegionProfiler {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        const NO_WORLD: LiteralCommandErrorType = LiteralCommandErrorType::new("Unknown world");
        const NO_REGIONS: LiteralCommandErrorType =
            LiteralCommandErrorType::new("No loaded regions in the requested area");
        const DEFAULT_RADIUS: f64 = 100.0;
        let server = context.server();
        let name = context.get_argument::<String>("world")?;
        let world = server
            .get_world_by_name(name)
            .ok_or_else(|| NO_WORLD.create_without_context())?;
        let pos = Vec2ArgumentType::get_vector2(context, "pos")?;
        let seconds = DoubleArgumentType::get(context, "seconds")?;
        let radius = if context.arguments.contains_key("radius") {
            DoubleArgumentType::get(context, "radius")?
        } else {
            DEFAULT_RADIUS
        };
        let duration = Duration::try_from_secs_f64(seconds)
            .map_err(|_| NO_REGIONS.create_without_context())?;
        let to_chunk = |value: f64| (value.floor() as i32) >> 4;
        let xs = to_chunk(pos.x - radius)..=to_chunk(pos.x + radius);
        let zs = to_chunk(pos.y - radius)..=to_chunk(pos.y + radius);
        let regions = world
            .regions()
            .snapshots()
            .into_iter()
            .filter_map(|r| {
                let center = r
                    .loaded_chunks
                    .iter()
                    .find(|p| xs.contains(&p.x) && zs.contains(&p.y))?;
                Some((r.route, *center, world.region_timings.totals(r.route)))
            })
            .collect::<Vec<_>>();
        if regions.is_empty() {
            return Err(NO_REGIONS.create_without_context());
        }
        let count = regions.len();
        let before = server
            .tick_history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .totals;
        let started = Instant::now();
        let source = context.source.clone();
        let id = Uuid::new_v4();
        source.send_feedback(
            TextComponent::text(format!("Profiling {count} regions for {seconds}s ({id})")),
            false,
        );
        server.spawn_task(async move {
            let server = source.server();
            tokio::select! {
                () = tokio::time::sleep(duration) => {},
                () = server.stop_token.cancelled() => return,
            }
            let elapsed = started.elapsed();
            let after = server
                .tick_history
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .totals;
            let mut report = format!(
                "World: {} ({})\nArea: {}, {} radius {radius}\nElapsed: {:.3}s\nServer: {}\n",
                world.get_world_name(),
                world.dimension.minecraft_name,
                pos.x,
                pos.y,
                elapsed.as_secs_f64(),
                sample_line(before, after, elapsed)
            );
            for (route, center, initial) in regions {
                let info = match (initial, world.region_timings.totals(route)) {
                    (Some(first), Some(last)) => sample_line(first, last, elapsed),
                    _ if !world.regions().is_current(route) => {
                        "Region unloaded, split or merged".to_owned()
                    }
                    _ => "No independent samples; see server timing above".to_owned(),
                };
                let _ = writeln!(
                    report,
                    "Region at chunk {},{} ({route:?}): {info}",
                    center.x, center.y
                );
            }
            save_report(
                &source,
                format!("profiler/{id}/results.txt"),
                None,
                move |mut file| file.write_all(report.as_bytes()),
            );
        });
        Ok(count as i32)
    }
}

struct PerfStartExecutor;

impl CommandExecutor for PerfStartExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let server = context.server();
        let current_tick = server.tick_count.load(Ordering::Relaxed);
        let generation = server.perf_profiler.start(current_tick).map_err(
            |StartPerfError::AlreadyRunning| ALREADY_RUNNING_ERROR_TYPE.create_without_context(),
        )?;

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_PERF_STARTED,
                translation::java::COMMANDS_PERF_STARTED,
                [],
            ),
            false,
        );

        // The command can run on the tick thread, outside a Tokio runtime context.
        let runtime = server.runtime.clone();
        let server = server.clone();
        let source = context.source.clone();
        runtime.spawn(async move {
            tokio::time::sleep(PERF_PROFILE_DURATION).await;
            let current_tick = server.tick_count.load(Ordering::Relaxed);
            if let Some(result) = server
                .perf_profiler
                .stop_if_generation(generation, current_tick)
            {
                send_stopped_feedback(&source, result);
            }
        });

        Ok(0)
    }
}

struct PerfStopExecutor;

impl CommandExecutor for PerfStopExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let server = context.server();
        let current_tick = server.tick_count.load(Ordering::Relaxed);
        let result = server
            .perf_profiler
            .stop(current_tick)
            .map_err(|StopPerfError::NotRunning| NOT_RUNNING_ERROR_TYPE.create_without_context())?;

        send_stopped_feedback(&context.source, result);

        Ok(0)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        REGION_PERMISSION,
        REGION_DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));
    dispatcher.register(
        command("profiler", REGION_DESCRIPTION)
            .requires(REGION_PERMISSION)
            .then(
                argument("world", WordArgumentType).then(
                    argument("pos", Vec2ArgumentType::Uncorrected).then(
                        argument("seconds", DoubleArgumentType::new(0.01, 300.0))
                            .executes(RegionProfiler)
                            .then(
                                argument("radius", DoubleArgumentType::new(0.0, 4096.0))
                                    .executes(RegionProfiler),
                            ),
                    ),
                ),
            ),
    );
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Four),
    ));

    dispatcher.register(
        command("perf", DESCRIPTION)
            .requires(PERMISSION)
            .then(literal("start").executes(PerfStartExecutor))
            .then(literal("stop").executes(PerfStopExecutor)),
    );
}
