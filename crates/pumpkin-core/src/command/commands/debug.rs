use std::{
    io::Write,
    sync::{Arc, atomic::Ordering},
};

use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use super::{
    function::{FunctionSuggestionProvider, function_error, resolve_functions},
    perf::save_report,
};
use crate::command::CommandSender;
use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::function::FunctionArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::context::command_source::FunctionTrace;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::data::datapack::DatapackManager;
use crate::server::debug_profiler::{StartDebugProfileError, StopDebugProfileError};

const DESCRIPTION: &str = "Profile ticks or trace a function.";
const PERMISSION: &str = "minecraft:command.debug";

const ALREADY_RUNNING_ERROR_TYPE: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_DEBUG_ALREADYRUNNING,
    translation::java::COMMANDS_DEBUG_ALREADYRUNNING,
);

const NOT_RUNNING_ERROR_TYPE: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_DEBUG_NOTRUNNING,
    translation::bedrock::COMMANDS_DEBUG_NOTSTARTED,
);

struct DebugStartExecutor;

struct TraceFunction;

impl CommandExecutor for TraceFunction {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        use pumpkin_data::translation::java;
        const RECURSIVE: CommandErrorType<0> = CommandErrorType::new(
            java::COMMANDS_DEBUG_FUNCTION_NORECURSION,
            java::COMMANDS_DEBUG_FUNCTION_NORECURSION,
        );
        const RETURN: CommandErrorType<0> = CommandErrorType::new(
            java::COMMANDS_DEBUG_FUNCTION_NORETURNRUN,
            java::COMMANDS_DEBUG_FUNCTION_NORETURNRUN,
        );
        const FAILED: CommandErrorType<0> = CommandErrorType::new(
            java::COMMANDS_DEBUG_FUNCTION_TRACEFAILED,
            java::COMMANDS_DEBUG_FUNCTION_TRACEFAILED,
        );
        if context.returning {
            return Err(RETURN.create_without_context());
        }
        if context.source.trace.is_some() {
            return Err(RECURSIVE.create_without_context());
        }
        let name = FunctionArgumentType::get(context, "name")?;
        let bodies = resolve_functions(context, name)?;
        let filename = format!("debug/debug-trace-{}.txt", uuid::Uuid::new_v4());
        // A trace must have a writable destination before any command changes the world.
        let create = || {
            std::fs::create_dir_all("debug")?;
            std::fs::File::create_new(&filename)
        };
        let file = if tokio::runtime::Handle::try_current().is_ok_and(|handle| {
            handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
        }) {
            tokio::task::block_in_place(create)
        } else {
            create()
        }
        .map_err(|error| {
            tracing::warn!("Failed to create {filename}: {error}");
            FAILED.create_without_context()
        })?;
        let trace = Arc::new(FunctionTrace::default());
        let mut source = context.source.as_ref().clone();
        source.trace = Some(trace.clone());
        let executed =
            DatapackManager::run_functions(context.server(), &source, &bodies, None, |_, _| false);
        if let Err(error) = &executed {
            trace.line("[E]", &error.to_string());
        }
        let text = trace.take();
        save_report(&context.source, filename, Some(file), move |mut file| {
            file.write_all(text.as_bytes())
        });
        let executed = executed.map_err(|err| function_error(name, err))?;
        context.source.send_feedback(
            TextComponent::text(format!("Traced {executed} commands in {name}")),
            true,
        );
        Ok(executed as i32)
    }
}

impl CommandExecutor for DebugStartExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let server = context.server();
        let current_tick = server.tick_count.load(Ordering::Relaxed);
        server.debug_profiler.start(current_tick).map_err(
            |StartDebugProfileError::AlreadyRunning| {
                ALREADY_RUNNING_ERROR_TYPE.create_without_context()
            },
        )?;

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_DEBUG_STARTED,
                translation::bedrock::COMMANDS_DEBUG_START,
                [],
            ),
            true,
        );

        Ok(1)
    }
}

struct DebugStopExecutor;

impl CommandExecutor for DebugStopExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let server = context.server();
        let current_tick = server.tick_count.load(Ordering::Relaxed);
        let result = server.debug_profiler.stop(current_tick).map_err(
            |StopDebugProfileError::NotRunning| NOT_RUNNING_ERROR_TYPE.create_without_context(),
        )?;

        let seconds = result.duration.as_secs_f64();
        let tps = result.ticks_per_second();
        let arguments = [
            TextComponent::text(format!("{seconds:.2}")),
            TextComponent::text(result.ticks.to_string()),
            TextComponent::text(format!("{tps:.2}")),
        ];
        let feedback = if matches!(context.source.output, CommandSender::Player(_)) {
            TextComponent::translate_cross(
                translation::java::COMMANDS_DEBUG_STOPPED,
                translation::bedrock::COMMANDS_DEBUG_STOP,
                arguments,
            )
        } else {
            // Bedrock's debug-stop translation uses printf-style placeholders that the
            // server-side console renderer cannot resolve. Non-player command sources need
            // an already-rendered message; players still receive their native translation.
            TextComponent::text(format!(
                "Stopped tick profiling after {seconds:.2} second(s) and {} tick(s) ({tps:.2} tick(s) per second)",
                result.ticks
            ))
        };
        context.source.send_feedback(feedback, true);

        Ok(result.command_result())
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Three),
    ));

    dispatcher.register(
        command("debug", DESCRIPTION)
            .requires(PERMISSION)
            .then(
                literal("function").then(
                    argument("name", FunctionArgumentType)
                        .suggests(FunctionSuggestionProvider)
                        .executes(TraceFunction),
                ),
            )
            .then(literal("start").executes(DebugStartExecutor))
            .then(literal("stop").executes(DebugStopExecutor)),
    );
}
