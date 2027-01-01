use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_util::text::click::ClickEvent;
use pumpkin_util::text::color::NamedColor;
use pumpkin_util::text::hover::HoverEvent;

use crate::command::argument_builder::{ArgumentBuilder, command};
use crate::command::context::command_context::CommandContext;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::plugin::PluginEntry;

const DESCRIPTION: &str = "Gets a list of plugins running on the server";
pub(super) const PERMISSION: &str = "pumpkin:command.plugins";
const PLUGINS_PER_LINE: usize = 10;

pub(super) struct PluginsExecutor;

impl CommandExecutor for PluginsExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let plugins = context.server().plugin_manager.command_plugins();
        context.source.send_message(
            TextComponent::text("ℹ ")
                .color_named(NamedColor::Aqua)
                .hover_event(HoverEvent::show_text(TextComponent::text(
                    "Server plugins can add new behavior to your server!",
                )))
                .add_child(
                    TextComponent::text(format!("Server Plugins ({}):", plugins.len()))
                        .color_named(NamedColor::White),
                ),
        );
        let can_inspect = context.source.has_permission(super::version::PERMISSION)
            && !context
                .server()
                .command_dispatcher
                .load()
                .is_disabled("version");
        let (wasm, native): (Vec<_>, Vec<_>) = plugins.into_iter().partition(|entry| {
            entry
                .path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("wasm"))
        });
        let show_counts = !wasm.is_empty() && !native.is_empty();
        for (kind, color, plugins) in [
            ("Native", NamedColor::Aqua, native),
            ("WASM", NamedColor::Gold, wasm),
        ] {
            if plugins.is_empty() {
                continue;
            }
            let size = if show_counts {
                format!(" ({})", plugins.len())
            } else {
                String::new()
            };
            context.source.send_message(
                TextComponent::text(format!("{kind} Plugins{size}:")).color_named(color),
            );
            send_plugins(context, &plugins, can_inspect);
        }
        Ok(1)
    }
}

fn send_plugins(context: &CommandContext, plugins: &[PluginEntry], can_inspect: bool) {
    for (index, group) in plugins.chunks(PLUGINS_PER_LINE).enumerate() {
        let names = group
            .iter()
            .map(|entry| {
                let color = if entry.status.is_active() {
                    NamedColor::Green
                } else {
                    NamedColor::Red
                };
                let mut name = TextComponent::text(entry.name().into_owned()).color_named(color);
                if can_inspect {
                    name = name.click_event(ClickEvent::RunCommand {
                        command: format!("/version {}", entry.name()).into(),
                    });
                }
                name
            })
            .collect();
        let prefix = if index == 0 { " - " } else { "   " };
        context.source.send_message(
            TextComponent::text(prefix)
                .color_named(NamedColor::DarkGray)
                .add_child(TextComponent::join_with_comma(names)),
        );
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Allow,
    ));

    dispatcher.register_with_aliases(
        command("plugins", DESCRIPTION)
            .requires(PERMISSION)
            .executes(PluginsExecutor),
        &["pl"],
    );
}
