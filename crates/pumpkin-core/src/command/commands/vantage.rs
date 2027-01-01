use std::collections::BTreeMap;

use pumpkin_util::{
    PermissionLvl,
    permission::{Permission, PermissionDefault, PermissionRegistry},
    text::TextComponent,
};

use super::{plugins, tps, version};
use crate::command::{
    CommandSource,
    argument_builder::{ArgumentBuilder, command, literal},
    context::command_context::CommandContext,
    node::{CommandExecutor, CommandExecutorResult, dispatcher::CommandDispatcher},
};

const PERMISSION: &str = "vantage:command.vantage";
const DESCRIPTION: &str = "Inspect Vantage worlds, regions, chunks and entities.";

enum Inspect {
    About,
    Health,
    Worlds,
    Entities,
    Item,
}

impl CommandExecutor for Inspect {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let source = &context.source;
        match self {
            Self::About => {
                source.send_message(TextComponent::text(format!(
                    "Vantage {} (MC: {})\nVantage — based on Pumpkin\nProject: https://github.com/AtlasSolutionsMC/Vantage\nUpstream credits: /pumpkin contributors",
                    crate::BUILD_INFO,
                    pumpkin_data::packet::CURRENT_MC_VERSION
                )));
                Ok(1)
            }
            Self::Health => {
                tps::server_health(context, 3);
                Ok(1)
            }
            Self::Worlds => {
                let worlds = context.server().worlds.load_full();
                source.send_message(TextComponent::text(format!(
                    "{} scheduled function IDs across the server",
                    context.server().scheduled_functions.get_event_ids().len()
                )));
                for world in worlds.iter() {
                    source.send_message(TextComponent::text(format!(
                        "{} ({}): {} chunks, {} regions, {} entities, {} players, {} legacy scheduled function IDs",
                        world.get_world_name(),
                        world.dimension.minecraft_name,
                        world.level.loaded_chunk_count(),
                        world.regions().routes().len(),
                        world.entities.load().len(),
                        world.players.load().len(),
                        world.scheduled_functions.get_event_ids().len(),
                    )));
                }
                Ok(worlds.len() as i32)
            }
            Self::Entities => {
                let entities = context.world().entities.load_full();
                let mut counts = BTreeMap::new();
                for entity in entities.iter() {
                    *counts
                        .entry(entity.get_entity().entity_type.resource_name)
                        .or_insert(0usize) += 1;
                }
                let summary = counts
                    .into_iter()
                    .map(|(name, count)| format!("{name}: {count}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                source.send_message(TextComponent::text(format!(
                    "{} entities in {}: {summary}",
                    entities.len(),
                    context.world().get_world_name()
                )));
                Ok(entities.len() as i32)
            }
            Self::Item => {
                let stack = source.player_or_err()?.inventory().held_item();
                let value = pumpkin_util::text::nbt_tag_to_json(&stack.write_item_stack_template());
                source.send_message(TextComponent::text(value.to_string()));
                Ok(i32::from(stack.item_count))
            }
        }
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    let available = |name: &'static str, permission: &'static str| {
        move |source: &CommandSource| {
            source.has_permission(permission)
                && source
                    .server
                    .as_ref()
                    .is_some_and(|server| !server.command_dispatcher.load().is_disabled(name))
        }
    };
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));
    dispatcher.register(
        command("vantage", DESCRIPTION)
            .requires(PERMISSION)
            .executes(Inspect::Worlds)
            .then(literal("about").executes(Inspect::About))
            .then(literal("worlds").executes(Inspect::Worlds))
            .then(literal("chunkinfo").executes(Inspect::Worlds))
            .then(literal("entity").executes(Inspect::Entities))
            .then(literal("dumpitem").executes(Inspect::Item))
            .then(
                literal("health")
                    .requires(available("tps", tps::PERMISSION))
                    .executes(Inspect::Health),
            )
            .then(
                literal("version")
                    .requires(available("version", version::PERMISSION))
                    .executes(version::Version),
            )
            .then(
                literal("plugins")
                    .requires(available("plugins", plugins::PERMISSION))
                    .executes(plugins::PluginsExecutor),
            ),
    );
}
