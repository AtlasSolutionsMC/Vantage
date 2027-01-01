use std::{fmt::Write, time::Instant};

use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::{TextComponent, click::ClickEvent, color::NamedColor, hover::HoverEvent};
use pumpkin_world::region::RegionSnapshot;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::server::tick_history::RegionReport;
use crate::world::World;

const DESCRIPTION: &str = "Gets the current ticks per second for the server";
pub(super) const PERMISSION: &str = "pumpkin:command.tps";
const MEMORY_PERMISSION: &str = "pumpkin:command.tpsmemory";
const REGION_COUNT: &str = "count";
const DEFAULT_REGION_COUNT: usize = 3;
const MSPT_PERMISSION: &str = "pumpkin:command.mspt";
const MSPT_DESCRIPTION: &str = "View server tick times";

enum TpsExecutor {
    Global,
    Memory,
    Server,
    Region,
}
struct MsptExecutor;

fn process_memory() -> Option<u64> {
    let pid = sysinfo::get_current_pid().ok()?;
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing().with_memory(),
    );
    Some(system.process(pid)?.memory() / (1024 * 1024))
}

fn region_info(report: RegionReport) -> String {
    format!(
        "{:.1}% util at {:.2} MSPT at {:.2} TPS",
        report.utilisation * 100.0,
        report.mspt,
        report.tps
    )
}

fn region_line(
    world: &World,
    region: &RegionSnapshot,
    info: &str,
    teleport: bool,
) -> TextComponent {
    let dimension = &world.dimension.minecraft_name;
    let chunk = region.loaded_chunks.get(region.loaded_chunks.len() / 2);
    let location = chunk.map(|p| (p.x * 16 + 7, p.y * 16 + 7));
    let title = location.map_or_else(
        || format!("Region in {dimension}"),
        |(x, z)| format!("Region around block [w:'{dimension}',{x},80,{z}]"),
    );
    let counts = format!(
        "Chunks: {} Players: {} Entities: {}",
        region.loaded_chunks.len(),
        region.players.len(),
        region.entities.len()
    );
    let mut message = TextComponent::text(format!("{title}:\n"))
        .color_named(NamedColor::Aqua)
        .add_child(TextComponent::text(format!("{info}\n{counts}")).color_named(NamedColor::White));
    if teleport && let Some((x, z)) = location {
        message = message
            .hover_event(HoverEvent::show_text(TextComponent::text(
                "Click to teleport",
            )))
            .click_event(ClickEvent::RunCommand {
                command: format!("/execute in {dimension} run tp {x}.5 80 {z}.5").into(),
            });
    }
    message
}

fn shared_tick_info(context: &CommandContext) -> String {
    let server = context.server();
    let history = server
        .tick_history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let [tps, ..] = history.tps(f64::from(server.tick_rate_manager.tickrate()));
    let [_, _, [mspt, ..]] = history.mspt();
    format!("Server (1m): {mspt:.2} MSPT, {tps:.2} TPS. No independent region samples yet.")
}

fn current_region(context: &CommandContext) {
    let source = &context.source;
    let world = context.world();
    let directory = world.regions();
    let Some(region) = directory
        .region_at(
            pumpkin_util::math::position::BlockPos::floored_v(source.position).chunk_position(),
        )
        .and_then(|route| directory.snapshots().into_iter().find(|r| r.route == route))
    else {
        source.send_message(
            TextComponent::text(format!(
                "No loaded region at this position. {}",
                shared_tick_info(context)
            ))
            .color_named(NamedColor::Yellow),
        );
        return;
    };
    let info = match world.region_timings.reports(region.route, Instant::now()) {
        [Some(short), Some(long)] => {
            format!("15s: {}\n1m: {}", region_info(short), region_info(long))
        }
        _ => shared_tick_info(context),
    };
    source.send_message(region_line(world, &region, &info, false));
}

pub(super) fn server_health(context: &CommandContext, count: usize) {
    let server = context.server();
    let worlds = server.worlds.load_full();
    let now = Instant::now();
    let mut total = 0;
    let mut reports = Vec::new();
    for world in worlds.iter() {
        for region in world.regions().snapshots() {
            total += 1;
            if let Some(report) = world.region_timings.reports(region.route, now)[0] {
                reports.push((world, region, report));
            }
        }
    }
    let mut header = format!(
        "Server Health Report\n - Online Players: {}\n - Total regions: {total}",
        server.get_all_players().len()
    );
    if reports.is_empty() {
        header.push('\n');
        header.push_str(&shared_tick_info(context));
    } else {
        let mut rates: Vec<_> = reports.iter().map(|(_, _, report)| report.tps).collect();
        rates.sort_unstable_by(f64::total_cmp);
        let median = f64::midpoint(rates[(rates.len() - 1) / 2], rates[rates.len() / 2]);
        let utilisation: f64 = reports
            .iter()
            .map(|(_, _, report)| report.utilisation * 100.0)
            .sum();
        let _ = write!(
            header,
            "\n - Utilisation: {utilisation:.1}%\n - Lowest Region TPS: {:.2}\n - Median Region TPS: {median:.2}\n - Highest Region TPS: {:.2}\nHighest {count} utilisation regions",
            rates[0],
            rates[rates.len() - 1]
        );
    }
    context
        .source
        .send_message(TextComponent::text(header).color_named(NamedColor::Aqua));
    reports.sort_by(|a, b| b.2.utilisation.total_cmp(&a.2.utilisation));
    let teleport = context.source.output.is_player()
        && context.source.has_permission("minecraft:command.teleport")
        && context.source.has_permission("minecraft:command.execute");
    for (world, region, report) in reports.into_iter().take(count) {
        context
            .source
            .send_message(region_line(world, &region, &region_info(report), teleport));
    }
}

impl CommandExecutor for TpsExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        match self {
            Self::Region => {
                current_region(context);
                return Ok(1);
            }
            Self::Server => {
                let count = if context.arguments.contains_key(REGION_COUNT) {
                    IntegerArgumentType::get(context, REGION_COUNT)? as usize
                } else {
                    DEFAULT_REGION_COUNT
                };
                server_health(context, count);
                return Ok(1);
            }
            Self::Memory | Self::Global => {}
        }
        let server = context.source.server();
        let rates = server
            .tick_history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tps(f64::from(server.tick_rate_manager.tickrate()));
        let values = rates.map(|rate| {
            let color = if rate > 18.0 {
                NamedColor::Green
            } else if rate > 16.0 {
                NamedColor::Yellow
            } else {
                NamedColor::Red
            };
            TextComponent::text(format!("{rate:.1}")).color_named(color)
        });
        context.source.send_message(
            TextComponent::text("TPS from last 1m, 5m, 15m: ")
                .color_named(NamedColor::Gold)
                .add_child(TextComponent::join_with_comma(values.into())),
        );
        if matches!(self, Self::Memory) {
            let memory = process_memory().map_or_else(
                || "unavailable".to_owned(),
                |mb| format!("{mb} MiB (resident)"),
            );
            context.source.send_message(
                TextComponent::text("Current Memory Usage: ")
                    .color_named(NamedColor::Gold)
                    .add_child(TextComponent::text(memory).color_named(NamedColor::Green)),
            );
        }
        Ok(1)
    }
}

impl CommandExecutor for MsptExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let times = context
            .server()
            .tick_history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .mspt();
        let groups = times.map(|window| {
            let values = window.map(|ms| {
                let color = if ms >= 50.0 {
                    NamedColor::Red
                } else if ms >= 40.0 {
                    NamedColor::Yellow
                } else {
                    NamedColor::Green
                };
                TextComponent::text(format!("{ms:.1}")).color_named(color)
            });
            TextComponent::join(
                values.into(),
                &TextComponent::text("/").color_named(NamedColor::Gray),
            )
        });
        context.source.send_message(
            TextComponent::text("Server tick times ")
                .color_named(NamedColor::Gold)
                .add_child(TextComponent::text("(avg/min/max)").color_named(NamedColor::Gray))
                .add_text(" from last 5s, 10s, 1m:"),
        );
        context.source.send_message(
            TextComponent::text("◴ ")
                .color_named(NamedColor::Gold)
                .add_child(TextComponent::join(
                    groups.into(),
                    &TextComponent::text(", ").color_named(NamedColor::Yellow),
                )),
        );
        Ok(1)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    registry.register_permission_or_panic(Permission::new(
        MEMORY_PERMISSION,
        "View server memory usage",
        PermissionDefault::Op(PermissionLvl::Two),
    ));
    dispatcher.register(
        command("tps", DESCRIPTION)
            .requires(PERMISSION)
            .executes(TpsExecutor::Global)
            .then(
                literal("mem")
                    .requires(MEMORY_PERMISSION)
                    .executes(TpsExecutor::Memory),
            )
            .then(literal("region").executes(TpsExecutor::Region))
            .then(
                literal("server").executes(TpsExecutor::Server).then(
                    argument(REGION_COUNT, IntegerArgumentType::with_min(0))
                        .executes(TpsExecutor::Server),
                ),
            ),
    );
    registry.register_permission_or_panic(Permission::new(
        MSPT_PERMISSION,
        MSPT_DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));
    dispatcher.register(
        command("mspt", MSPT_DESCRIPTION)
            .requires(MSPT_PERMISSION)
            .executes(MsptExecutor),
    );
}
