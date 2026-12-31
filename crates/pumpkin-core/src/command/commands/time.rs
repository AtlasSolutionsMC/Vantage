use crate::command::errors::{
    command_syntax_error::CommandSyntaxError, error_types::CommandErrorType,
};
use crate::world::World;
use pumpkin_data::translation;
use pumpkin_nbt::{Nbt, compound::NbtCompound, deserializer::NbtReadHelperJava};
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use std::sync::Arc;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::core::float::FloatArgumentType;
use crate::command::argument_types::registry_id::RegistryIdArgumentType;
use crate::command::argument_types::time::TimeArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use pumpkin_util::identifier::Identifier;

const DESCRIPTION: &str = "Query or modify the world time and clocks.";
const PERMISSION: &str = "minecraft:command.time";

fn entry(context: &CommandContext, registry: &str, name: &str) -> Option<NbtCompound> {
    let bytes = context
        .server()
        .datapack_manager
        .get_dynamic_registry_entry_data(registry, name)?;
    let mut cursor = std::io::Cursor::new(bytes.as_ref());
    let mut reader = NbtReadHelperJava::new(&mut cursor);
    Some(Nbt::read_unnamed(&mut reader).ok()?.root_tag)
}

fn unknown_resource(id: &str, registry: &'static str) -> CommandSyntaxError {
    const KEY: &str = translation::java::ARGUMENT_RESOURCE_NOT_FOUND;
    const { CommandErrorType::<2>::new(KEY, KEY) }.create_without_context(
        TextComponent::text(id.to_owned()),
        TextComponent::text(registry),
    )
}

fn resolve_clock(
    context: &CommandContext,
    explicit: bool,
) -> Result<(String, Arc<World>), CommandSyntaxError> {
    let current = context.source.world();
    let default = |world: &World| {
        let data = entry(
            context,
            "minecraft:dimension_type",
            world.dimension.minecraft_name,
        )?;
        Identifier::parse(data.get_string("default_clock")?)
            .ok()
            .map(|id| id.to_string())
    };
    if !explicit {
        const KEY: &str = translation::java::COMMANDS_TIME_NO_DEFAULT_CLOCK;
        let name = default(current).ok_or_else(|| {
            const { CommandErrorType::<1>::new(KEY, KEY) }
                .create_without_context(TextComponent::text(current.dimension.minecraft_name))
        })?;
        return Ok((name, current.clone()));
    }
    let id = RegistryIdArgumentType::get(context, "clock")?.to_string();
    if default(current).as_ref() == Some(&id) {
        return Ok((id, current.clone()));
    }
    let owner = context
        .server()
        .worlds
        .load()
        .iter()
        .find(|world| default(world).as_ref() == Some(&id))
        .cloned()
        .ok_or_else(|| unknown_resource(&id, "minecraft:world_clock"))?;
    Ok((id, owner))
}

#[derive(Clone, Copy)]
enum PresetTime {
    Day,
    Noon,
    Night,
    Midnight,
}

impl PresetTime {
    const fn to_ticks(self) -> i32 {
        match self {
            Self::Day => 1000,
            Self::Noon => 6000,
            Self::Night => 13000,
            Self::Midnight => 18000,
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Set(Option<PresetTime>),
    Add,
    Pause,
    Resume,
    Rate,
}

#[derive(Clone, Copy)]
enum QueryMode {
    Time,
    GameTime,
    Timeline { repetition: bool },
}

const fn wrap_time(ticks: i64) -> i32 {
    (ticks % 2_147_483_647) as i32
}

/// The Java 26.3 client no longer has `commands.time.query`, so Java gets the text vanilla
/// prints for `/time query minecraft:day` (and `... repetitions`). Bedrock keeps its own
/// one-argument keys.
fn timeline_feedback(
    context: &CommandContext,
    timeline: String,
    java_key: &'static str,
    bedrock_key: &'static str,
    value: i64,
) -> TextComponent {
    let value = TextComponent::text(value.to_string());
    let is_bedrock = context.source.output.as_player().is_some_and(|player| {
        matches!(
            player.client.as_ref(),
            crate::net::ClientPlatform::Bedrock(_)
        )
    });
    if is_bedrock {
        TextComponent::translate_cross(java_key, bedrock_key, [value])
    } else {
        TextComponent::translate_cross(
            java_key,
            bedrock_key,
            [TextComponent::text(timeline), value],
        )
    }
}

struct QueryExecutor {
    mode: QueryMode,
    has_clock: bool,
}

impl CommandExecutor for QueryExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        if matches!(self.mode, QueryMode::GameTime) {
            let game_time = context.source.world().get_world_age();
            context.source.send_feedback(
                pumpkin_macros::translate_cross!(
                    translation::java::COMMANDS_TIME_QUERY_GAMETIME,
                    translation::bedrock::COMMANDS_TIME_QUERY_GAMETIME,
                    TextComponent::text(game_time.to_string())
                ),
                false,
            );
            return Ok(wrap_time(game_time));
        }
        let (clock_name, world) = resolve_clock(context, self.has_clock)?;
        let level_time = world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();

        match self.mode {
            QueryMode::GameTime => unreachable!(),
            QueryMode::Time => {
                let total_ticks = level_time.time_of_day;
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_QUERY_ABSOLUTE,
                        translation::bedrock::COMMANDS_TIME_QUERY_DAYTIME,
                        TextComponent::text(clock_name),
                        TextComponent::text(total_ticks.to_string())
                    ),
                    false,
                );
                Ok(wrap_time(total_ticks))
            }
            QueryMode::Timeline { repetition } => {
                let name = RegistryIdArgumentType::get(context, "timeline")?.to_string();
                let data = entry(context, "minecraft:timeline", &name)
                    .ok_or_else(|| unknown_resource(&name, "minecraft:timeline"))?;
                if data
                    .get_string("clock")
                    .and_then(|s| Identifier::parse(s).ok())
                    .is_none_or(|clock| clock.to_string() != clock_name)
                {
                    const KEY: &str = translation::java::COMMANDS_TIME_WRONG_TIMELINE_FOR_CLOCK;
                    return Err(const { CommandErrorType::<2>::new(KEY, KEY) }
                        .create_without_context(
                            TextComponent::text(name),
                            TextComponent::text(clock_name),
                        ));
                }
                let ticks = level_time.time_of_day;
                let period = data.get_numeric_long("period_ticks").filter(|p| *p > 0);
                let (value, java, bedrock) = if repetition {
                    (
                        period.map_or(0, |p| i64::from((ticks / p) as i32)),
                        translation::java::COMMANDS_TIME_QUERY_TIMELINE_REPETITIONS,
                        translation::bedrock::COMMANDS_TIME_QUERY_DAY,
                    )
                } else {
                    (
                        period.map_or(ticks, |p| ticks % p),
                        translation::java::COMMANDS_TIME_QUERY_TIMELINE,
                        translation::bedrock::COMMANDS_TIME_QUERY_DAYTIME,
                    )
                };
                context.source.send_feedback(
                    timeline_feedback(context, name, java, bedrock, value),
                    false,
                );
                Ok(wrap_time(value))
            }
        }
    }
}

struct ActionExecutor {
    action: Action,
    has_clock: bool,
}

impl CommandExecutor for ActionExecutor {
    #[allow(clippy::too_many_lines)]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let (clock_name, world) = resolve_clock(context, self.has_clock)?;

        match self.action {
            Action::Set(preset) => {
                let time_count = if let Some(p) = preset {
                    p.to_ticks()
                } else {
                    TimeArgumentType::get(context, "time")?
                };
                world
                    .set_time_of_day(time_count.into())
                    .map_err(|_| super::WORLD_UNLOADING.create_without_context())?;
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_SET_ABSOLUTE,
                        translation::bedrock::COMMANDS_TIME_SET,
                        TextComponent::text(clock_name),
                        TextComponent::text(time_count.to_string())
                    ),
                    true,
                );
                Ok(time_count)
            }
            Action::Add => {
                let time_count = TimeArgumentType::get(context, "time")?;
                let total_ticks = world
                    .update_clock(|clock| {
                        clock.add_time(time_count.into());
                        clock.time_of_day
                    })
                    .map_err(|_| super::WORLD_UNLOADING.create_without_context())?;
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_SET_ABSOLUTE,
                        translation::bedrock::COMMANDS_TIME_ADDED,
                        TextComponent::text(clock_name),
                        TextComponent::text(total_ticks.to_string())
                    ),
                    true,
                );
                Ok(wrap_time(total_ticks))
            }
            Action::Pause => {
                world
                    .update_clock(|clock| clock.set_paused(true))
                    .map_err(|_| super::WORLD_UNLOADING.create_without_context())?;
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_PAUSE,
                        translation::bedrock::COMMANDS_TIME_STOP,
                        TextComponent::text(clock_name)
                    ),
                    true,
                );
                Ok(1)
            }
            Action::Resume => {
                world
                    .update_clock(|clock| clock.set_paused(false))
                    .map_err(|_| super::WORLD_UNLOADING.create_without_context())?;
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_RESUME,
                        translation::bedrock::COMMANDS_TIME_SET,
                        TextComponent::text(clock_name)
                    ),
                    true,
                );
                Ok(1)
            }
            Action::Rate => {
                let rate = FloatArgumentType::get(context, "rate")?;
                world
                    .update_clock(|clock| clock.set_rate(rate))
                    .map_err(|_| super::WORLD_UNLOADING.create_without_context())?;
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_RATE,
                        translation::bedrock::COMMANDS_TIME_SET,
                        TextComponent::text(clock_name),
                        TextComponent::text(rate.to_string())
                    ),
                    true,
                );
                Ok(1)
            }
        }
    }
}

macro_rules! build_branches {
    ($builder:expr, $has_clock:expr) => {{
        let set_node = literal("set")
            .then(literal("day").executes(ActionExecutor {
                action: Action::Set(Some(PresetTime::Day)),
                has_clock: $has_clock,
            }))
            .then(literal("noon").executes(ActionExecutor {
                action: Action::Set(Some(PresetTime::Noon)),
                has_clock: $has_clock,
            }))
            .then(literal("night").executes(ActionExecutor {
                action: Action::Set(Some(PresetTime::Night)),
                has_clock: $has_clock,
            }))
            .then(literal("midnight").executes(ActionExecutor {
                action: Action::Set(Some(PresetTime::Midnight)),
                has_clock: $has_clock,
            }))
            .then(
                argument("time", TimeArgumentType::new(0)).executes(ActionExecutor {
                    action: Action::Set(None),
                    has_clock: $has_clock,
                }),
            );

        let add_node = literal("add").then(
            argument("time", TimeArgumentType::new(i32::MIN)).executes(ActionExecutor {
                action: Action::Add,
                has_clock: $has_clock,
            }),
        );

        let pause_node = literal("pause").executes(ActionExecutor {
            action: Action::Pause,
            has_clock: $has_clock,
        });
        let resume_node = literal("resume").executes(ActionExecutor {
            action: Action::Resume,
            has_clock: $has_clock,
        });

        let rate_node = literal("rate").then(
            argument("rate", FloatArgumentType::new(1.0e-5, 1000.0)).executes(ActionExecutor {
                action: Action::Rate,
                has_clock: $has_clock,
            }),
        );

        let query_node = literal("query")
            .then(literal("time").executes(QueryExecutor {
                mode: QueryMode::Time,
                has_clock: $has_clock,
            }))
            .then(
                argument(
                    "timeline",
                    RegistryIdArgumentType::resource(Identifier::vanilla_static("timeline")),
                )
                .executes(QueryExecutor {
                    mode: QueryMode::Timeline { repetition: false },
                    has_clock: $has_clock,
                })
                .then(literal("repetition").executes(QueryExecutor {
                    mode: QueryMode::Timeline { repetition: true },
                    has_clock: $has_clock,
                })),
            );
        let query_node = if $has_clock {
            query_node
        } else {
            query_node.then(literal("gametime").executes(QueryExecutor {
                mode: QueryMode::GameTime,
                has_clock: false,
            }))
        };

        $builder
            .then(set_node)
            .then(add_node)
            .then(pause_node)
            .then(resume_node)
            .then(rate_node)
            .then(query_node)
    }};
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let of_clock_node = literal("of").then(build_branches!(
        argument(
            "clock",
            RegistryIdArgumentType::resource(Identifier::vanilla_static("world_clock"))
        ),
        true
    ));

    let time_cmd = build_branches!(command("time", DESCRIPTION).requires(PERMISSION), false)
        .then(of_clock_node);

    dispatcher.register(time_cmd);
}

#[cfg(test)]
mod tests {
    use crate::command::CommandSender;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn timeline_queries_return_ticks_or_completed_periods()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = crate::entity::ai::test_support::server(&folder).await?;
        let source = CommandSender::Console.into_source(&server).with_silent();
        let dispatcher = server.command_dispatcher.load();
        for (command, expected) in [
            ("time set 49000", 49000),
            ("time query day", 1000),
            ("time query day repetition", 2),
            ("time of minecraft:overworld query minecraft:day", 1000),
            ("time query moon", 49000),
            ("time query early_game repetition", 0),
            ("time query villager_schedule repetition", 2),
        ] {
            assert_eq!(
                dispatcher.execute_input(command, &source).unwrap(),
                expected,
                "{command}"
            );
        }
        assert!(
            dispatcher
                .execute_input("time query missing", &source)
                .is_err()
        );
        assert!(
            dispatcher
                .execute_input("time of missing set 1", &source)
                .is_err()
        );
        server.shutdown().await;
        Ok(())
    }
}
