use pumpkin_data::command_registry::context_key_set;
use pumpkin_util::{identifier::Identifier, text::nbt_tag_to_json};
use serde_json::Value;

use crate::command::{
    CommandSource,
    argument_types::{
        FromStringReader,
        argument_type::{ArgumentType, JavaClientArgumentType},
    },
    context::command_context::CommandContext,
    errors::{command_syntax_error::CommandSyntaxError, error_types::LiteralCommandErrorType},
    snbt::SnbtParser,
    string_reader::StringReader,
    suggestion::suggestions::{Suggestions, SuggestionsBuilder},
};
use crate::world::loot::{self, DynamicLootFunction, LootContextParameters};

pub(super) enum LootArgument {
    Predicate,
    Modifier,
    Slots,
}

const INVALID_PREDICATE: LiteralCommandErrorType =
    LiteralCommandErrorType::new("Unknown or invalid loot predicate");
const INVALID_MODIFIER: LiteralCommandErrorType =
    LiteralCommandErrorType::new("Unknown or invalid item modifier");

fn normalize(value: &mut Value) {
    match value {
        Value::Array(values) => values.iter_mut().for_each(normalize),
        Value::Object(map) => {
            for (key, child) in map {
                if matches!(
                    key.as_str(),
                    "add"
                        | "raining"
                        | "thundering"
                        | "on_fire"
                        | "is_on_fire"
                        | "is_on_ground"
                        | "is_in_water"
                        | "is_fall_flying"
                        | "is_sneaking"
                        | "is_sprinting"
                        | "is_swimming"
                        | "is_flying"
                        | "is_baby"
                ) && let Some(n @ (0 | 1)) = child.as_i64()
                {
                    *child = Value::Bool(n == 1);
                } else {
                    normalize(child);
                }
            }
        }
        _ => {}
    }
}

impl ArgumentType<CommandSource> for LootArgument {
    type Item = Value;

    fn parse(&self, reader: &mut StringReader) -> Result<Value, CommandSyntaxError> {
        if matches!(reader.peek(), Some('{' | '[')) {
            let mut data = nbt_tag_to_json(&SnbtParser::parse_for_commands(reader)?);
            normalize(&mut data);
            Ok(data)
        } else if matches!(self, Self::Slots) {
            let start = reader.cursor();
            reader.read_until_space();
            let name = &reader.string()[start..reader.cursor()];
            if pumpkin_data::slot_ranges::get_slot_range(name).is_some() {
                return Ok(Value::String(name.to_owned()));
            }
            reader.set_cursor(start);
            Ok(Value::String(Identifier::from_reader(reader)?.to_string()))
        } else {
            Ok(Value::String(Identifier::from_reader(reader)?.to_string()))
        }
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        match self {
            Self::Predicate => JavaClientArgumentType::LootPredicate {
                context: context_key_set::COMMAND_PREDICATE,
            },
            Self::Modifier => JavaClientArgumentType::LootModifier {
                context: context_key_set::COMMAND_MODIFIER,
            },
            Self::Slots => JavaClientArgumentType::SlotSource {
                context: context_key_set::COMMAND_SLOT_SOURCE,
            },
        }
    }

    fn list_suggestions(
        &self,
        context: &CommandContext,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        let Some(server) = context.source.server.as_ref() else {
            return builder.build();
        };
        let names = match self {
            Self::Predicate => server.datapack_manager.get_predicate_ids(),
            Self::Modifier => server.datapack_manager.get_item_modifier_ids(),
            Self::Slots => {
                return builder
                    .filter_and_suggest(&pumpkin_data::slot_ranges::SLOT_RANGE_ALL_NAMES)
                    .filter_and_suggest_iter(server.datapack_manager.get_slot_source_ids())
                    .build();
            }
        };
        builder.filter_and_suggest_iter(names).build()
    }
}

fn predicate(context: &CommandContext, id: &str) -> Option<Value> {
    context
        .server()
        .datapack_manager
        .get_predicate(id)
        .or_else(|| pumpkin_data::loot_table::get_loot_predicate(id).cloned())
}

pub(super) fn params(source: &CommandSource) -> LootContextParameters<'_> {
    let world = source.world();
    LootContextParameters {
        world: Some(world),
        this_entity: source.entity.as_deref(),
        position: Some(source.position),
        world_time: world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .time_of_day as u64,
        is_raining: Some(world.is_raining()),
        is_thundering: Some(world.is_thundering()),
        ..Default::default()
    }
}

pub(super) fn test(context: &CommandContext) -> Result<bool, CommandSyntaxError> {
    let input = context.get_argument::<Value>("predicate")?;
    let condition =
        pumpkin_util::loot_table::parser::parse_condition_with_predicates(input, &|name| {
            predicate(context, name)
        })
        .ok_or_else(|| INVALID_PREDICATE.create_without_context())?;
    let params = params(&context.source);
    let mut rng = context
        .source
        .world()
        .random
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(loot::check_dynamic_condition(
        &condition, false, false, &params, &mut *rng,
    ))
}

pub(super) fn modifier(
    context: &CommandContext,
) -> Result<Vec<DynamicLootFunction>, CommandSyntaxError> {
    let input = context.get_argument::<Value>("modifier")?;
    let data = if let Some(id) = input.as_str() {
        context
            .server()
            .datapack_manager
            .get_item_modifier(id)
            .ok_or_else(|| INVALID_MODIFIER.create_without_context())?
    } else {
        input.clone()
    };
    pumpkin_util::loot_table::parser::parse_item_modifier(&data, &|name| predicate(context, name))
        .ok_or_else(|| INVALID_MODIFIER.create_without_context())
}
