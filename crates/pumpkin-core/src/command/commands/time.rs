use pumpkin_data::translation::{self, java};
use pumpkin_nbt::{
    Nbt,
    compound::NbtCompound,
    deserializer::{NbtReadHelperJava, NbtStreamReader},
};
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use std::sync::Arc;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::core::float::FloatArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::argument_types::registry_id::RegistryIdArgumentType;
use crate::command::argument_types::time::TimeArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::{
    command_syntax_error::CommandSyntaxError,
    error_types::{CommandErrorType, LiteralCommandErrorType},
};
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::suggestion::{
    provider::{SuggestionProvider, SuggestionProviderResult},
    suggestions::SuggestionsBuilder,
};
use crate::world::World;
use pumpkin_util::identifier::Identifier;

const DESCRIPTION: &str = "Query or modify the world time and clocks.";
const PERMISSION: &str = "minecraft:command.time";

const TIMELINE: &str = "minecraft:timeline";
const UNKNOWN_CLOCK: LiteralCommandErrorType =
    LiteralCommandErrorType::new("Unknown or unloaded world clock");
const UNKNOWN_TIMELINE: LiteralCommandErrorType =
    LiteralCommandErrorType::new("Unknown or invalid timeline");

fn registry_nbt(bytes: &[u8]) -> Option<NbtCompound> {
    let mut cursor = std::io::Cursor::new(bytes);
    let mut reader = NbtReadHelperJava::new(NbtStreamReader(&mut cursor));
    Some(Nbt::read_unnamed(&mut reader).ok()?.root_tag)
}

fn default_clock(context: &CommandContext, world: &World) -> Option<Identifier> {
    let data = context
        .server()
        .datapack_manager
        .get_dynamic_registry_entry_data(
            "minecraft:dimension_type",
            world.dimension.minecraft_name,
        )?;
    Identifier::parse(registry_nbt(&data)?.get_string("default_clock")?).ok()
}

fn get_clock(context: &CommandContext) -> Result<(Identifier, Arc<World>), CommandSyntaxError> {
    let current = context.world();
    let default = default_clock(context, current);
    if !context.arguments.contains_key("clock") {
        const MISSING: CommandErrorType<1> = CommandErrorType::new(
            java::COMMANDS_TIME_NO_DEFAULT_CLOCK,
            java::COMMANDS_TIME_NO_DEFAULT_CLOCK,
        );
        return default.map(|id| (id, current.clone())).ok_or_else(|| {
            MISSING.create_without_context(TextComponent::text(current.dimension.minecraft_name))
        });
    }
    let id = IdentifierArgumentType::get(context, "clock")?;
    if default.as_ref() == Some(&id) {
        return Ok((id, current.clone()));
    }
    let world = context
        .server()
        .worlds
        .load()
        .iter()
        .find(|world| default_clock(context, world).as_ref() == Some(&id))
        .cloned()
        .ok_or_else(|| UNKNOWN_CLOCK.create_without_context())?;
    Ok((id, world))
}

struct Timeline {
    clock: Identifier,
    period: Option<i64>,
    markers: NbtCompound,
}

impl Timeline {
    fn read(bytes: &[u8]) -> Option<Self> {
        let mut data = registry_nbt(bytes)?;
        let clock = Identifier::parse(data.get_string("clock")?).ok()?;
        let period = match data.get("period_ticks") {
            None => None,
            Some(value) => Some(i64::from(value.as_numeric_int().filter(|v| *v > 0)?)),
        };
        let markers = data
            .child_tags
            .remove("time_markers")
            .and_then(|tag| tag.extract_compound().cloned())
            .unwrap_or_default();
        Some(Self {
            clock,
            period,
            markers,
        })
    }

    fn marker(&self, id: &Identifier) -> Option<i64> {
        let tag = self
            .markers
            .child_tags
            .iter()
            .find(|(key, _)| Identifier::parse(key).as_ref().ok() == Some(id))?
            .1;
        let ticks = i64::from(
            tag.as_numeric_int()
                .or_else(|| tag.extract_compound()?.get_numeric_int("ticks"))?,
        );
        (ticks >= 0 && self.period.is_none_or(|p| ticks < p)).then_some(ticks)
    }
}

fn timelines(
    context: &CommandContext,
    clock: &Identifier,
) -> impl Iterator<Item = (String, Timeline)> {
    context
        .server()
        .datapack_manager
        .get_dynamic_registry_entries(TIMELINE)
        .into_iter()
        .filter_map(move |entry| {
            let timeline = Timeline::read(entry.data.as_deref()?)?;
            (timeline.clock == *clock).then_some((entry.entry_id, timeline))
        })
}

enum TimeSuggestions {
    Timeline,
    Marker,
}

impl SuggestionProvider for TimeSuggestions {
    fn suggest(
        &self,
        context: &CommandContext,
        builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        let Ok((clock, _)) = get_clock(context) else {
            return builder.build();
        };
        let mut names = Vec::new();
        for (id, timeline) in timelines(context, &clock) {
            match self {
                Self::Timeline => names.push(id),
                Self::Marker => {
                    names.extend(timeline.markers.into_iter().filter_map(|(name, tag)| {
                        tag.extract_compound()?
                            .get_bool("show_in_commands")?
                            .then(|| name.to_string())
                    }));
                }
            }
        }
        builder.filter_and_suggest_iter(names).build()
    }
}

fn set_marker(
    context: &CommandContext,
    clock: &Identifier,
    world: &World,
) -> CommandExecutorResult {
    const MISSING: CommandErrorType<2> = CommandErrorType::new(
        java::COMMANDS_TIME_NO_TIME_MARKER_FOUND,
        java::COMMANDS_TIME_NO_TIME_MARKER_FOUND,
    );
    const ALREADY: CommandErrorType<2> = CommandErrorType::new(
        java::COMMANDS_TIME_SET_ALREADY_AT_TIME_MARKER,
        java::COMMANDS_TIME_SET_ALREADY_AT_TIME_MARKER,
    );
    let id = IdentifierArgumentType::get(context, "timemarker")?;
    let (marker, period) = timelines(context, clock)
        .find_map(|(_, timeline)| Some((timeline.marker(&id)?, timeline.period)))
        .ok_or_else(|| {
            MISSING.create_without_context(
                TextComponent::text(id.to_string()),
                TextComponent::text(clock.to_string()),
            )
        })?;
    let total = world
        .update_clock(|time| {
            let now = time.time_of_day;
            let target = period.map_or(Some(marker), |p| {
                now.checked_add((marker - now % p).rem_euclid(p))
            })?;
            if now == target {
                return None;
            }
            time.set_time(target);
            Some(target)
        })
        .map_err(|_| super::WORLD_UNLOADING.create_without_context())?
        .ok_or_else(|| {
            ALREADY.create_without_context(
                TextComponent::text(clock.to_string()),
                TextComponent::text(id.to_string()),
            )
        })?;
    context.source.send_feedback(
        TextComponent::translate_cross(
            java::COMMANDS_TIME_SET_TIME_MARKER,
            translation::bedrock::COMMANDS_TIME_SET,
            [
                TextComponent::text(clock.to_string()),
                TextComponent::text(id.to_string()),
            ],
        ),
        true,
    );
    Ok(wrap_time(total))
}

#[derive(Clone, Copy)]
enum Action {
    Set,
    Marker,
    Add,
    Pause,
    Resume,
    Rate,
}

#[derive(Clone, Copy)]
enum QueryMode {
    Time,
    GameTime,
    Timeline(bool),
}

const fn wrap_time(ticks: i64) -> i32 {
    (ticks % 2_147_483_647) as i32
}

/// The Java 26.3 client no longer has `commands.time.query`, so Java gets the text vanilla
/// prints for `/time query minecraft:day` (and `... repetitions`). Bedrock keeps its own
/// one-argument keys.
fn timeline_feedback(
    context: &CommandContext,
    timeline: &str,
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
            [TextComponent::text(timeline.to_owned()), value],
        )
    }
}

struct QueryExecutor {
    mode: QueryMode,
}

impl CommandExecutor for QueryExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let (clock_name, world) = if matches!(self.mode, QueryMode::GameTime) {
            (String::new(), context.world().clone())
        } else {
            let (id, world) = get_clock(context)?;
            (id.to_string(), world)
        };
        let level_time = world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();

        match self.mode {
            QueryMode::GameTime => {
                let game_time = level_time.query_gametime();
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_QUERY_GAMETIME,
                        translation::bedrock::COMMANDS_TIME_QUERY_GAMETIME,
                        TextComponent::text(game_time.to_string())
                    ),
                    false,
                );
                Ok(wrap_time(game_time))
            }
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
            QueryMode::Timeline(_) => {
                const WRONG: CommandErrorType<2> = CommandErrorType::new(
                    java::COMMANDS_TIME_WRONG_TIMELINE_FOR_CLOCK,
                    java::COMMANDS_TIME_WRONG_TIMELINE_FOR_CLOCK,
                );
                let name = IdentifierArgumentType::get(context, "timeline")?.to_string();
                let timeline = context
                    .server()
                    .datapack_manager
                    .get_dynamic_registry_entry_data(TIMELINE, &name)
                    .as_deref()
                    .and_then(Timeline::read)
                    .ok_or_else(|| UNKNOWN_TIMELINE.create_without_context())?;
                if timeline.clock.to_string() != clock_name {
                    return Err(WRONG.create_without_context(
                        TextComponent::text(name),
                        TextComponent::text(clock_name),
                    ));
                }
                let ticks = level_time.time_of_day;
                let (value, key, bedrock) = if matches!(self.mode, QueryMode::Timeline(true)) {
                    (
                        timeline.period.map_or(0, |p| ticks / p),
                        java::COMMANDS_TIME_QUERY_TIMELINE_REPETITIONS,
                        translation::bedrock::COMMANDS_TIME_QUERY_DAY,
                    )
                } else {
                    (
                        timeline.period.map_or(ticks, |p| ticks % p),
                        java::COMMANDS_TIME_QUERY_TIMELINE,
                        translation::bedrock::COMMANDS_TIME_QUERY_DAYTIME,
                    )
                };
                context.source.send_feedback(
                    timeline_feedback(context, &name, key, bedrock, value),
                    false,
                );
                Ok(wrap_time(value))
            }
        }
    }
}

struct ActionExecutor {
    action: Action,
}

impl CommandExecutor for ActionExecutor {
    #[allow(clippy::too_many_lines)]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let (clock, world) = get_clock(context)?;
        let clock_name = clock.to_string();

        match self.action {
            Action::Marker => set_marker(context, &clock, &world),
            Action::Set => {
                let time_count = TimeArgumentType::get(context, "time")?;
                if !world
                    .change_clock_if(|clock| {
                        if clock.time_of_day == i64::from(time_count) {
                            return false;
                        }
                        clock.set_time(time_count.into());
                        true
                    })
                    .map_err(|_| super::WORLD_UNLOADING.create_without_context())?
                {
                    const ALREADY: CommandErrorType<2> = CommandErrorType::new(
                        java::COMMANDS_TIME_SET_ALREADY_AT_TIME,
                        java::COMMANDS_TIME_SET_ALREADY_AT_TIME,
                    );
                    return Err(ALREADY.create_without_context(
                        TextComponent::text(clock_name),
                        TextComponent::text(time_count.to_string()),
                    ));
                }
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
            Action::Pause | Action::Resume => {
                let paused = matches!(self.action, Action::Pause);
                if !world
                    .change_clock_if(|clock| {
                        if clock.paused == paused {
                            return false;
                        }
                        clock.set_paused(paused);
                        true
                    })
                    .map_err(|_| super::WORLD_UNLOADING.create_without_context())?
                {
                    const PAUSED: CommandErrorType<1> = CommandErrorType::new(
                        java::COMMANDS_TIME_PAUSE_ALREADY_PAUSED,
                        java::COMMANDS_TIME_PAUSE_ALREADY_PAUSED,
                    );
                    const RUNNING: CommandErrorType<1> = CommandErrorType::new(
                        java::COMMANDS_TIME_PAUSE_ALREADY_RUNNING,
                        java::COMMANDS_TIME_PAUSE_ALREADY_RUNNING,
                    );
                    let error = if paused { &PAUSED } else { &RUNNING };
                    return Err(error.create_without_context(TextComponent::text(clock_name)));
                }
                let (key, bedrock) = if paused {
                    (
                        java::COMMANDS_TIME_PAUSE,
                        translation::bedrock::COMMANDS_TIME_STOP,
                    )
                } else {
                    (
                        java::COMMANDS_TIME_RESUME,
                        translation::bedrock::COMMANDS_TIME_SET,
                    )
                };
                context.source.send_feedback(
                    TextComponent::translate_cross(key, bedrock, [TextComponent::text(clock_name)]),
                    true,
                );
                Ok(1)
            }
            Action::Rate => {
                let rate = FloatArgumentType::get(context, "rate")?;
                if !world
                    .change_clock_if(|clock| {
                        if clock.rate == rate {
                            return false;
                        }
                        clock.set_rate(rate);
                        true
                    })
                    .map_err(|_| super::WORLD_UNLOADING.create_without_context())?
                {
                    const SAME: CommandErrorType<2> = CommandErrorType::new(
                        java::COMMANDS_TIME_RATE_ALREADY_SAME,
                        java::COMMANDS_TIME_RATE_ALREADY_SAME,
                    );
                    return Err(SAME.create_without_context(
                        TextComponent::text(clock_name),
                        TextComponent::text(rate.to_string()),
                    ));
                }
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
    ($builder:expr, $query:expr) => {{
        let set_node = literal("set")
            .then(
                argument("time", TimeArgumentType::new(0)).executes(ActionExecutor {
                    action: Action::Set,
                }),
            )
            .then(
                argument("timemarker", IdentifierArgumentType)
                    .suggests(TimeSuggestions::Marker)
                    .executes(ActionExecutor {
                        action: Action::Marker,
                    }),
            );

        let add_node = literal("add").then(
            argument("time", TimeArgumentType::new(i32::MIN)).executes(ActionExecutor {
                action: Action::Add,
            }),
        );

        let pause_node = literal("pause").executes(ActionExecutor {
            action: Action::Pause,
        });
        let resume_node = literal("resume").executes(ActionExecutor {
            action: Action::Resume,
        });

        let rate_node = literal("rate").then(
            argument("rate", FloatArgumentType::new(1.0e-5, 1000.0)).executes(ActionExecutor {
                action: Action::Rate,
            }),
        );

        let query_node = $query
            .then(literal("time").executes(QueryExecutor {
                mode: QueryMode::Time,
            }))
            .then(
                argument(
                    "timeline",
                    RegistryIdArgumentType::resource(Identifier::vanilla_static("timeline")),
                )
                .suggests(TimeSuggestions::Timeline)
                .executes(QueryExecutor {
                    mode: QueryMode::Timeline(false),
                })
                .then(literal("repetition").executes(QueryExecutor {
                    mode: QueryMode::Timeline(true),
                })),
            );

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
        literal("query")
    ));

    let root_query = literal("query").then(literal("gametime").executes(QueryExecutor {
        mode: QueryMode::GameTime,
    }));
    let time_cmd = build_branches!(
        command("time", DESCRIPTION).requires(PERMISSION),
        root_query
    )
    .then(of_clock_node);

    dispatcher.register(time_cmd);
}
