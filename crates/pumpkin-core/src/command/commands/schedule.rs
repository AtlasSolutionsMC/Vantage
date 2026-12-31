use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use super::function::{FunctionSuggestionProvider, resolve_functions};
use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::function::FunctionArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::argument_types::time::TimeArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::suggestion::provider::{SuggestionProvider, SuggestionProviderResult};
use crate::command::suggestion::suggestions::SuggestionsBuilder;

const DESCRIPTION: &str = "Schedules an action or function to execute after a given duration.";
const PERMISSION: &str = "minecraft:command.schedule";

pub const ERROR_SAME_TICK: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_SCHEDULE_SAME_TICK,
    translation::java::COMMANDS_SCHEDULE_SAME_TICK,
);

pub const ERROR_CANT_REMOVE: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_SCHEDULE_CLEARED_FAILURE,
    translation::java::COMMANDS_SCHEDULE_CLEARED_FAILURE,
);

pub const ERROR_MACRO: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_SCHEDULE_MACRO,
    translation::java::COMMANDS_SCHEDULE_MACRO,
);

struct ScheduleSuggestionProvider;

impl SuggestionProvider for ScheduleSuggestionProvider {
    fn suggest(
        &self,
        context: &CommandContext,
        mut builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        let server = context.server();
        let mut ids = server.scheduled_functions.get_event_ids();
        for world in server.worlds.load().iter() {
            ids.extend(world.scheduled_functions.get_event_ids());
        }
        ids.sort_unstable();
        ids.dedup();
        for id in ids.into_iter().filter(|id| !id.starts_with('#')) {
            builder = builder.filter_and_suggest_one(id);
        }
        builder.build()
    }
}

fn execute_schedule(context: &CommandContext, replace: bool) -> Result<i32, CommandSyntaxError> {
    let function_name = FunctionArgumentType::get(context, "function")?;
    let functions = resolve_functions(context, function_name)?;
    let time = TimeArgumentType::get(context, "time")?;

    if time <= 0 {
        return Err(ERROR_SAME_TICK.create_without_context());
    }

    let tick_time = context
        .world()
        .get_world_age()
        .checked_add(i64::from(time))
        .ok_or_else(|| ERROR_SAME_TICK.create_without_context())?;
    let is_tag = function_name.starts_with('#');
    if !is_tag
        && functions
            .iter()
            .any(crate::data::datapack::FunctionBody::is_macro)
    {
        return Err(ERROR_MACRO.create_without_context());
    }

    if replace {
        remove_legacy(context, function_name);
    }
    context.server().scheduled_functions.schedule(
        function_name.to_owned(),
        tick_time,
        function_name.to_owned(),
        is_tag,
        replace,
    );

    if is_tag {
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCHEDULE_CREATED_TAG,
                translation::java::COMMANDS_SCHEDULE_CREATED_TAG,
                [
                    TextComponent::text(function_name.trim_start_matches('#').to_owned()),
                    TextComponent::text(time.to_string()),
                    TextComponent::text(tick_time.to_string()),
                ],
            ),
            true,
        );
    } else {
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCHEDULE_CREATED_FUNCTION,
                translation::java::COMMANDS_SCHEDULE_CREATED_FUNCTION,
                [
                    TextComponent::text(function_name.to_owned()),
                    TextComponent::text(time.to_string()),
                    TextComponent::text(tick_time.to_string()),
                ],
            ),
            true,
        );
    }

    Ok(tick_time.rem_euclid(i64::from(i32::MAX)) as i32)
}

struct ScheduleExecutor {
    replace: bool,
}

impl CommandExecutor for ScheduleExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        execute_schedule(context, self.replace)
    }
}

fn remove_legacy(context: &CommandContext, id: &str) -> usize {
    context
        .server()
        .worlds
        .load()
        .iter()
        .map(|world| world.scheduled_functions.remove(id))
        .sum()
}

struct ClearExecutor;

impl CommandExecutor for ClearExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let function_name = IdentifierArgumentType::get(context, "function")?.to_string();
        let count = context.server().scheduled_functions.remove(&function_name)
            + remove_legacy(context, &function_name);

        if count == 0 {
            return Err(ERROR_CANT_REMOVE
                .create_without_context(TextComponent::text(function_name.to_string())));
        }

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCHEDULE_CLEARED_SUCCESS,
                translation::java::COMMANDS_SCHEDULE_CLEARED_SUCCESS,
                [
                    TextComponent::text(count.to_string()),
                    TextComponent::text(function_name.to_string()),
                ],
            ),
            true,
        );

        Ok(count as i32)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("schedule", DESCRIPTION)
            .requires(PERMISSION)
            .then(
                literal("function").then(
                    argument("function", FunctionArgumentType)
                        .suggests(FunctionSuggestionProvider)
                        .then(
                            argument("time", TimeArgumentType::new(0))
                                .executes(ScheduleExecutor { replace: true })
                                .then(
                                    literal("append").executes(ScheduleExecutor { replace: false }),
                                )
                                .then(
                                    literal("replace").executes(ScheduleExecutor { replace: true }),
                                ),
                        ),
                ),
            )
            .then(
                literal("clear").then(
                    argument("function", IdentifierArgumentType)
                        .suggests(ScheduleSuggestionProvider)
                        .executes(ClearExecutor),
                ),
            ),
    );
}
