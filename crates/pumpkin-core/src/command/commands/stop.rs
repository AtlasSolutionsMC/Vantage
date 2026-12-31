use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_util::text::color::NamedColor;

use crate::command::argument_builder::{ArgumentBuilder, command};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::LiteralCommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::stop_server;

const DESCRIPTION: &str = "Stop the server.";

const PERMISSION: &str = "minecraft:command.stop";
const RESTART_PERMISSION: &str = "vantage:command.restart";
const RESTART_DESCRIPTION: &str = "Save the dedicated server and restart it.";

struct Restart;

impl CommandExecutor for Restart {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        const UNAVAILABLE: LiteralCommandErrorType =
            LiteralCommandErrorType::new("Restart is unavailable on this server");
        let server = context.server();
        let flag = server
            .restart_requested
            .get()
            .filter(|_| !server.stop_token.is_cancelled())
            .ok_or_else(|| UNAVAILABLE.create_without_context())?;
        flag.store(true, std::sync::atomic::Ordering::Release);
        context.source.send_feedback(
            TextComponent::text("Saving and restarting Vantage...").color_named(NamedColor::Red),
            true,
        );
        server.stop();
        Ok(1)
    }
}

struct StopCommandExecutor;

impl CommandExecutor for StopCommandExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_STOP_STOPPING,
                translation::bedrock::COMMANDS_STOP_START,
                [],
            )
            .color_named(NamedColor::Red),
            true,
        );
        // Stopping this server rather than the process lets an integrated server end its world
        // without taking the client down, a standalone server passes it on to the process.
        match &context.source.server {
            Some(server) => server.stop(),
            None => stop_server(),
        }
        Ok(1)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        RESTART_PERMISSION,
        RESTART_DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Four),
    ));
    dispatcher.register(
        command("restart", RESTART_DESCRIPTION)
            .requires(RESTART_PERMISSION)
            .executes(Restart),
    );
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Four),
    ));

    dispatcher.register(
        command("stop", DESCRIPTION)
            .requires(PERMISSION)
            .executes(StopCommandExecutor),
    );
}
