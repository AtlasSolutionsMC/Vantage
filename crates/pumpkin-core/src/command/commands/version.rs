use pumpkin_data::{game_version, packet::CURRENT_MC_VERSION, translation::java};
use pumpkin_util::{
    permission::{Permission, PermissionDefault, PermissionRegistry},
    text::{TextComponent, click::ClickEvent, color::NamedColor, hover::HoverEvent},
};

use super::plugins;
use crate::{
    GIT_HASH,
    command::{
        argument_builder::{ArgumentBuilder, argument, command},
        argument_types::core::string::StringArgumentType,
        context::command_context::CommandContext,
        node::{CommandExecutor, CommandExecutorResult, dispatcher::CommandDispatcher},
        suggestion::{
            provider::{SuggestionProvider, SuggestionProviderResult},
            suggestions::SuggestionsBuilder,
        },
    },
    plugin::PluginMetadata,
};

const DESCRIPTION: &str = "Gets the version of this server including any plugins in use";
pub(super) const PERMISSION: &str = "pumpkin:command.version";
const VANILLA_PERMISSION: &str = "minecraft:command.version";
const PLUGIN: &str = "plugin";

pub(super) struct Version;
struct VanillaVersion;

impl CommandExecutor for VanillaVersion {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let source = &context.source;
        source.send_message(TextComponent::translate(java::COMMANDS_VERSION_HEADER, []));
        for (key, value) in [
            (java::COMMANDS_VERSION_ID, game_version::ID.to_owned()),
            (java::COMMANDS_VERSION_NAME, game_version::NAME.to_owned()),
            (
                java::COMMANDS_VERSION_DATA,
                game_version::WORLD_VERSION.to_string(),
            ),
            (
                java::COMMANDS_VERSION_SERIES,
                game_version::SERIES.to_owned(),
            ),
        ] {
            source.send_message(TextComponent::translate(key, [TextComponent::text(value)]));
        }
        let protocol = game_version::PROTOCOL_VERSION;
        source.send_message(TextComponent::translate(
            java::COMMANDS_VERSION_PROTOCOL,
            [
                TextComponent::text(protocol.to_string()),
                TextComponent::text(format!("0x{protocol:x}")),
            ],
        ));
        for (key, major, minor) in [
            (
                java::COMMANDS_VERSION_PACK_RESOURCE,
                game_version::RESOURCE_PACK_FORMAT_MAJOR,
                game_version::RESOURCE_PACK_FORMAT_MINOR,
            ),
            (
                java::COMMANDS_VERSION_PACK_DATA,
                game_version::DATA_PACK_FORMAT_MAJOR,
                game_version::DATA_PACK_FORMAT_MINOR,
            ),
        ] {
            source.send_message(TextComponent::translate(
                key,
                [TextComponent::text(format!("{major}.{minor}"))],
            ));
        }
        let stable = if game_version::STABLE {
            java::COMMANDS_VERSION_STABLE_YES
        } else {
            java::COMMANDS_VERSION_STABLE_NO
        };
        source.send_message(TextComponent::translate(stable, []));
        Ok(1)
    }
}

fn copyable(text: String) -> TextComponent {
    TextComponent::text(text.clone())
        .click_event(ClickEvent::CopyToClipboard { value: text.into() })
        .hover_event(HoverEvent::show_text(TextComponent::translate(
            java::CHAT_COPY_CLICK,
            [],
        )))
}

fn plugin_info(plugin: &PluginMetadata) -> TextComponent {
    let mut message = TextComponent::text(format!("{} version ", plugin.name))
        .add_child(copyable(plugin.version.clone()).color_named(NamedColor::Green));
    if !plugin.description.is_empty() {
        message = message.add_text(format!("\n{}", plugin.description));
    }
    if !plugin.authors.is_empty() {
        let label = if plugin.authors.len() == 1 {
            "Author"
        } else {
            "Authors"
        };
        message = message.add_text(format!("\n{label}: "));
        for (i, author) in plugin.authors.iter().enumerate() {
            if i != 0 {
                let separator = if i + 1 == plugin.authors.len() {
                    ", and "
                } else {
                    ", "
                };
                message = message.add_text(separator);
            }
            message = message
                .add_child(TextComponent::text(author.clone()).color_named(NamedColor::Green));
        }
    }
    message
}

fn can_list_plugins(source: &crate::command::CommandSource) -> bool {
    source.has_permission(plugins::PERMISSION)
        && source
            .server
            .as_ref()
            .is_some_and(|server| !server.command_dispatcher.load().is_disabled("plugins"))
}

impl CommandExecutor for Version {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let message = if context.arguments.contains_key(PLUGIN) {
            let name = StringArgumentType::get(context, PLUGIN)?.to_ascii_lowercase();
            let plugins = context.server().plugin_manager.command_plugins();
            let plugin = plugins
                .iter()
                .find(|p| p.name().eq_ignore_ascii_case(&name))
                .or_else(|| {
                    plugins
                        .iter()
                        .find(|p| p.name().to_ascii_lowercase().contains(&name))
                })
                .and_then(|entry| entry.metadata.as_ref());
            plugin.map_or_else(
                || {
                    TextComponent::text("This server is not running any plugin by that name.\n")
                        .add_child(
                            TextComponent::text("Use /plugins to get a list of plugins.")
                                .click_event(ClickEvent::SuggestCommand {
                                    command: "/plugins".into(),
                                }),
                        )
                },
                plugin_info,
            )
        } else {
            copyable(format!(
                "This server is running Vantage version {} ({GIT_HASH}) (MC: {CURRENT_MC_VERSION})",
                env!("CARGO_PKG_VERSION")
            ))
        };
        context.source.send_message(message);
        Ok(1)
    }
}

impl SuggestionProvider for Version {
    fn suggest(
        &self,
        context: &CommandContext,
        mut builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        for plugin in context.server().plugin_manager.command_plugins() {
            if plugin
                .name()
                .to_ascii_lowercase()
                .starts_with(builder.remaining_lowercase())
            {
                builder = builder.suggest(plugin.name().into_owned());
            }
        }
        builder.build()
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        VANILLA_PERMISSION,
        "Shows Minecraft version information",
        PermissionDefault::Op(pumpkin_util::PermissionLvl::Two),
    ));
    dispatcher.register(
        command("minecraft:version", "Shows Minecraft version information")
            .requires(VANILLA_PERMISSION)
            .executes(VanillaVersion),
    );
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Allow,
    ));
    dispatcher.register_with_aliases(
        command("version", DESCRIPTION)
            .requires(PERMISSION)
            .executes(Version)
            .then(
                argument(PLUGIN, StringArgumentType::SingleWord)
                    .requires(can_list_plugins)
                    .suggests(Version)
                    .executes(Version),
            ),
        &["ver", "about"],
    );
}
