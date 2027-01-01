use pumpkin_data::translation::java;
use pumpkin_nbt::{NbtCompound, tag::NbtTag};
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use super::data::{TARGET_KINDS, TargetKind, get_single_tag, make_target_arg};
use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::function::FunctionArgumentType;
use crate::command::argument_types::nbt::NbtCompoundArgumentType;
use crate::command::argument_types::nbt_path::{NbtPath, NbtPathArgumentType};
use crate::command::context::command_context::CommandContext;
use crate::command::context::command_source::ReturnValue;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::{CommandErrorType, LiteralCommandErrorType};
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::suggestion::provider::{SuggestionProvider, SuggestionProviderResult};
use crate::command::suggestion::suggestions::SuggestionsBuilder;
use crate::data::datapack::{DatapackManager, FunctionBody, FunctionRunError, MacroError};

const DESCRIPTION: &str = "Runs commands found in the corresponding function files.";
const PERMISSION: &str = "minecraft:command.function";

static ERROR_UNKNOWN_FUNCTION: CommandErrorType<1> = CommandErrorType::new(
    java::ARGUMENTS_FUNCTION_UNKNOWN,
    java::ARGUMENTS_FUNCTION_UNKNOWN,
);

static ERROR_UNKNOWN_TAG: CommandErrorType<1> = CommandErrorType::new(
    java::ARGUMENTS_FUNCTION_TAG_UNKNOWN,
    java::ARGUMENTS_FUNCTION_TAG_UNKNOWN,
);
static ERROR_EMPTY_TAG: CommandErrorType<1> = CommandErrorType::new(
    java::COMMANDS_FUNCTION_SCHEDULED_NO_FUNCTIONS,
    java::COMMANDS_FUNCTION_SCHEDULED_NO_FUNCTIONS,
);
static ERROR_NOT_COMPOUND: CommandErrorType<1> = CommandErrorType::new(
    java::COMMANDS_FUNCTION_ERROR_ARGUMENT_NOT_COMPOUND,
    java::COMMANDS_FUNCTION_ERROR_ARGUMENT_NOT_COMPOUND,
);
static ERROR_INSTANTIATION: CommandErrorType<2> = CommandErrorType::new(
    java::COMMANDS_FUNCTION_INSTANTIATIONFAILURE,
    java::COMMANDS_FUNCTION_INSTANTIATIONFAILURE,
);

static ERROR_CHAIN_LIMIT_EXCEEDED: LiteralCommandErrorType =
    LiteralCommandErrorType::new("Maximum number of nested function calls reached");

static ERROR_COMMAND_CHAIN_LIMIT_EXCEEDED: LiteralCommandErrorType =
    LiteralCommandErrorType::new("Maximum number of commands in a function chain reached");

pub(super) struct FunctionSuggestionProvider;

impl SuggestionProvider for FunctionSuggestionProvider {
    fn suggest(
        &self,
        context: &CommandContext,
        builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        let names = context.server().datapack_manager.get_function_names();
        builder
            .filter_and_suggest_tags(names.iter().filter_map(|name| name.strip_prefix('#')))
            .filter_and_suggest_iter(names.into_iter().filter(|name| !name.starts_with('#')))
            .build()
    }
}

pub(super) fn function_error(name: &str, error: FunctionRunError) -> CommandSyntaxError {
    match error {
        FunctionRunError::ChainLimitExceeded => ERROR_CHAIN_LIMIT_EXCEEDED.create_without_context(),
        FunctionRunError::CommandChainLimitExceeded => {
            ERROR_COMMAND_CHAIN_LIMIT_EXCEEDED.create_without_context()
        }
        FunctionRunError::Unknown(_) => name.strip_prefix('#').map_or_else(
            || ERROR_UNKNOWN_FUNCTION.create_without_context(TextComponent::text(name.to_owned())),
            |tag| ERROR_UNKNOWN_TAG.create_without_context(TextComponent::text(tag.to_owned())),
        ),
        FunctionRunError::Instantiation(id, reason) => {
            let id = TextComponent::text(id);
            let detail = match reason {
                MacroError::MissingArguments => TextComponent::translate(
                    java::COMMANDS_FUNCTION_ERROR_MISSING_ARGUMENTS,
                    [id.clone()],
                ),
                MacroError::Missing(arg) => TextComponent::translate(
                    java::COMMANDS_FUNCTION_ERROR_MISSING_ARGUMENT,
                    [id.clone(), TextComponent::text(arg)],
                ),
                MacroError::Invalid(message) => TextComponent::translate(
                    java::COMMANDS_FUNCTION_ERROR_VALIDATION,
                    [id.clone(), TextComponent::text(message)],
                ),
                MacroError::Parse(line, reason) => TextComponent::translate(
                    java::COMMANDS_FUNCTION_ERROR_PARSE,
                    [
                        id.clone(),
                        TextComponent::text(line),
                        TextComponent::text(reason),
                    ],
                ),
            };
            ERROR_INSTANTIATION.create_without_context(id, detail)
        }
    }
}

pub(super) fn resolve_functions(
    context: &CommandContext,
    name: &str,
) -> Result<Vec<FunctionBody>, CommandSyntaxError> {
    context
        .server()
        .datapack_manager
        .resolve_functions(name)
        .map_err(|err| function_error(name, err))
}

struct FunctionExecutor(Option<TargetKind>);

impl FunctionExecutor {
    fn arguments(
        &self,
        context: &CommandContext,
    ) -> Result<Option<NbtCompound>, CommandSyntaxError> {
        if let Some(kind) = self.0 {
            const NAMES: [&str; 13] = [
                "END", "BYTE", "SHORT", "INT", "LONG", "FLOAT", "DOUBLE", "BYTE[]", "STRING",
                "LIST", "COMPOUND", "INT[]", "LONG[]",
            ];
            let source = kind.access(context, "source")?;
            if !context.arguments.contains_key("path") {
                return source.get_data().map(Some);
            }
            let path = context.get_argument::<NbtPath>("path")?;
            let tag = get_single_tag(path, source.as_ref())?;
            if let NbtTag::Compound(compound) = tag {
                return Ok(Some(compound));
            }
            return Err(
                ERROR_NOT_COMPOUND.create_without_context(TextComponent::text(
                    NAMES[usize::from(tag.get_type_id())],
                )),
            );
        }
        if context.arguments.contains_key("arguments") {
            return NbtCompoundArgumentType::get(context, "arguments")
                .cloned()
                .map(Some);
        }
        Ok(None)
    }
}

impl CommandExecutor for FunctionExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let name = FunctionArgumentType::get(context, "name")?;
        let functions = resolve_functions(context, name)?;
        if functions.is_empty() {
            return Err(ERROR_EMPTY_TAG.create_without_context(TextComponent::text(
                name.trim_start_matches('#').to_owned(),
            )));
        }
        let arguments = self.arguments(context)?;
        let source = &context.source;
        if !source.silent {
            let (key, names) = match functions.as_slice() {
                [one] => (
                    java::COMMANDS_FUNCTION_SCHEDULED_SINGLE,
                    TextComponent::text(one.id.clone()),
                ),
                many => (
                    java::COMMANDS_FUNCTION_SCHEDULED_MULTIPLE,
                    TextComponent::join_with_comma(
                        many.iter()
                            .map(|body| TextComponent::text(body.id.clone()))
                            .collect(),
                    ),
                ),
            };
            source.send_feedback(TextComponent::translate(key, [names]), true);
        }
        let mut completion = None;
        DatapackManager::run_functions(
            context.server(),
            source,
            &functions,
            arguments.as_ref(),
            |id, result| {
                let value = result.result_value();
                // A tag sums explicit returns, including failures as zero. A single
                // function or `return run` forwards the exact result instead.
                completion = Some(if functions.len() == 1 || context.returning {
                    result
                } else {
                    let sum = completion.map_or(0, ReturnValue::result_value);
                    ReturnValue::Success(sum.wrapping_add(value))
                });
                if !source.silent {
                    source.send_feedback(
                        TextComponent::translate(
                            java::COMMANDS_FUNCTION_RESULT,
                            [
                                TextComponent::text(id.to_owned()),
                                TextComponent::text(value.to_string()),
                            ],
                        ),
                        true,
                    );
                }
                context.returning
            },
        )
        .map_err(|error| function_error(name, error))?;
        context.set_completion(completion);
        Ok(completion.map_or(0, ReturnValue::result_value))
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let mut with = literal("with");
    for (kind, name) in TARGET_KINDS {
        with = with.then(
            literal(name).then(
                make_target_arg(kind, "source")
                    .executes(FunctionExecutor(Some(kind)))
                    .then(
                        argument("path", NbtPathArgumentType)
                            .executes(FunctionExecutor(Some(kind))),
                    ),
            ),
        );
    }
    dispatcher.register(
        command("function", DESCRIPTION).requires(PERMISSION).then(
            argument("name", FunctionArgumentType)
                .suggests(FunctionSuggestionProvider)
                .executes(FunctionExecutor(None))
                .then(
                    argument("arguments", NbtCompoundArgumentType).executes(FunctionExecutor(None)),
                )
                .then(with),
        ),
    );
}
