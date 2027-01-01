use std::{
    io::Write,
    process::exit,
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

use pumpkin::DedicatedServerOptions;
use pumpkin_config::{load_configuration_bundle, migrate_config};
use pumpkin_core::{
    PumpkinServer, SERVER_EXIT_CODE, data::VanillaData, plugin::loader::PluginLoader,
};
use pumpkin_data::packet::CURRENT_MC_VERSION;
use pumpkin_util::text::{TextComponent, color::NamedColor};
use pumpkin_wasm_host::WasmPluginLoader;
use pumpkin_world::{CURRENT_BEDROCK_MC_PROTOCOL, CURRENT_BEDROCK_MC_VERSION};
use tracing::{debug, info, warn};

use crate::banner;

pub const DEVELOPMENT_NOTICE: &str = "Vantage is under active development.";
pub const ISSUES_URL: &str = "https://github.com/AtlasSolutionsMC/Vantage/issues";
pub const DISCORD_URL: &str = "https://discord.gg/wT8XjrjKkf";
pub const DONATE_URL: &str = "https://pumpkinmc.org/donate/";

// Logging is initialized only after configuration validation.
fn startup_error(message: &str, error: &dyn std::fmt::Display) -> ! {
    let _ = writeln!(std::io::stderr().lock(), "{message}: {error}");
    exit(1);
}

#[allow(clippy::too_many_lines)]
pub async fn run(options: DedicatedServerOptions) {
    let time = Instant::now();

    let exec_dir = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));

    if options.migrate_config {
        if let Err(error) = migrate_config(&exec_dir) {
            startup_error("Configuration migration failed", &error);
        }
        return;
    }
    let config_lock = pumpkin_config::acquire_config_lock(&exec_dir).unwrap_or_else(|error| {
        startup_error("Failed to lock configuration", &error);
    });

    let new_install = [
        "pumpkin.toml",
        "server.properties",
        "vantage.yaml",
        "config/pumpkin.yml",
        "config/pumpkin-world-defaults.yml",
    ]
    .iter()
    .all(|path| !exec_dir.join(path).exists());
    let (config, vantage_settings) = load_configuration_bundle(&exec_dir).unwrap_or_else(|error| {
        startup_error("Failed to load configuration", &error);
    });

    let world_defaults = pumpkin_config::world_files::load_world_defaults(
        &exec_dir,
        &config.advanced.world,
        new_install,
    )
    .unwrap_or_else(|error| {
        startup_error("Failed to load world defaults", &error);
    });

    if options.init_settings {
        exit(0);
    }

    if let Err(error) = pumpkin_core::data::check_runtime_paths() {
        startup_error("Runtime data", &error);
    }

    let vanilla_data = VanillaData::load();

    pumpkin_core::init_logger(&config.advanced);

    if let Some(target_arg) = options.convert_world {
        let anvil_default = match &config.advanced.world.chunk {
            pumpkin_config::chunk::ChunkConfig::Anvil(cfg) => cfg.clone(),
            _ => pumpkin_config::chunk::AnvilChunkConfig::default(),
        };
        let Some(target_config) =
            pumpkin_world::chunk::io::converter::parse_chunk_config(&target_arg, anvil_default)
        else {
            tracing::error!(
                "Unknown chunk format '{target_arg}'. Expected 'pump', 'anvil', or 'linear'."
            );
            exit(1);
        };
        let target_format =
            pumpkin_world::chunk::io::converter::RegionFormat::from_config(&target_config);
        let world_dir = exec_dir.join(config.basic.get_world_path());
        info!(
            "Converting world at {} to {} format...",
            world_dir.display(),
            target_format.name()
        );
        match pumpkin_world::chunk::io::converter::convert_world(&world_dir, &target_config, true) {
            Ok(stats) => {
                info!(
                    "Converted {} region(s) ({} chunk(s)) to {} format in {}ms",
                    stats.regions_converted,
                    stats.chunks_converted,
                    target_format.name(),
                    time.elapsed().as_millis()
                );
                exit(0);
            }
            Err(err) => {
                tracing::error!("World conversion failed: {err}");
                exit(1);
            }
        }
    }

    let banner_shown = banner::try_print(&config.advanced.logging);

    info!(
        "{}",
        TextComponent::text(format!(
            "Starting {} {} for Minecraft {} (Protocol {}) | {} Bedrock (Protocol {})",
            TextComponent::text("Vantage")
                .color_named(NamedColor::Gold)
                .to_pretty_console(),
            TextComponent::text(pumpkin_core::BUILD_LABEL.to_string())
                .color_named(NamedColor::Green)
                .to_pretty_console(),
            CURRENT_MC_VERSION,
            TextComponent::text(CURRENT_MC_VERSION.protocol_version().to_string())
                .color_named(NamedColor::DarkBlue)
                .to_pretty_console(),
            TextComponent::text(CURRENT_BEDROCK_MC_VERSION)
                .color_named(NamedColor::Gold)
                .to_pretty_console(),
            TextComponent::text(CURRENT_BEDROCK_MC_PROTOCOL.to_string())
                .color_named(NamedColor::DarkBlue)
                .to_pretty_console()
        ))
        .to_pretty_console(),
    );

    debug!(
        "Build info: FAMILY: \"{}\", OS: \"{}\", ARCH: \"{}\", BUILD: \"{}\"",
        std::env::consts::FAMILY,
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(debug_assertions) {
            "Debug"
        } else {
            "Release"
        }
    );
    if cfg!(debug_assertions) {
        warn!(
            "Vantage is running an unoptimized debug build. Do not use this build for performance testing; run `cargo run --release` or use a release binary."
        );
    }
    if !banner_shown {
        print_support_links_and_warning();
    }

    let world_dir = exec_dir.join(config.basic.get_world_path());
    if options.force_upgrade {
        let anvil_cfg = match &config.advanced.world.chunk {
            pumpkin_config::chunk::ChunkConfig::Anvil(cfg) => cfg.clone(),
            _ => pumpkin_config::chunk::AnvilChunkConfig::default(),
        };
        let upgrade_dir = world_dir.clone();
        info!("Forcing world upgrade for {}...", upgrade_dir.display());
        let upgrade_started = Instant::now();
        match tokio::task::spawn_blocking(move || {
            pumpkin_world::chunk::io::converter::force_upgrade_world(&upgrade_dir, &anvil_cfg)
        })
        .await
        {
            Ok(Ok(stats)) => {
                info!(
                    "Force-upgraded {} chunk(s) across {} region(s) in {}ms",
                    stats.chunks_converted,
                    stats.regions_converted,
                    upgrade_started.elapsed().as_millis()
                );
            }
            Ok(Err(err)) => {
                tracing::error!("World force-upgrade failed: {err}");
                exit(1);
            }
            Err(err) => {
                tracing::error!("World force-upgrade task panicked: {err}");
                exit(1);
            }
        }
    } else {
        match tokio::task::spawn_blocking(move || {
            pumpkin_world::chunk::io::converter::upgrade_pump_world(&world_dir)
        })
        .await
        {
            Ok(Ok(stats)) if stats.chunks_converted > 0 => {
                info!(
                    "Upgraded {} legacy .pump chunk(s) across {} region(s) to PUMP 1.1",
                    stats.chunks_converted, stats.regions_converted
                );
            }
            Ok(Ok(_)) => {}
            Ok(Err(err)) => {
                tracing::error!("Failed to upgrade legacy .pump chunks: {err}");
                exit(1);
            }
            Err(err) => {
                tracing::error!("Legacy .pump upgrade task panicked: {err}");
                exit(1);
            }
        }
    }

    let wasm_loader = Arc::new(WasmPluginLoader::new(
        config.advanced.plugins.verify_signatures,
    ));
    let native_wit_loader = Arc::new(wasm_loader.native_wit_loader());
    let plugin_loaders: Vec<Arc<dyn PluginLoader>> = vec![wasm_loader, native_wit_loader];

    let pumpkin_server = PumpkinServer::new_with_vantage(
        config,
        vanilla_data,
        plugin_loaders,
        true,
        vantage_settings,
        world_defaults,
    )
    .await
    .unwrap_or_else(|error| {
        tracing::error!("{error}");
        exit(1);
    });
    let executable = std::env::current_exe().ok();
    if executable.is_some() {
        pumpkin_server
            .server
            .restart_requested
            .get_or_init(Default::default);
    }
    let plugin_wait_time = pumpkin_server.init_plugins().await;

    let time_elapsed = time.elapsed().saturating_sub(plugin_wait_time);

    let advanced_config = &pumpkin_server.server.advanced_config;
    info!(
        "Server is now running. Connect using port: {}{}{}",
        if advanced_config.networking.java.enabled {
            format!(
                "{} {}",
                TextComponent::text("Java Edition:")
                    .color_named(NamedColor::Yellow)
                    .to_pretty_console(),
                TextComponent::text(format!("{}", advanced_config.networking.java.address))
                    .color_named(NamedColor::DarkBlue)
                    .to_pretty_console()
            )
        } else {
            TextComponent::text(String::new()).to_pretty_console()
        },
        if advanced_config.networking.java.enabled && advanced_config.networking.bedrock.enabled {
            " | " // Separator if both are enabled
        } else {
            ""
        },
        if advanced_config.networking.bedrock.enabled {
            format!(
                "{} {}",
                TextComponent::text("Bedrock Edition:")
                    .color_named(NamedColor::Gold)
                    .to_pretty_console(),
                TextComponent::text(format!(
                    "{}",
                    advanced_config.networking.bedrock.nethernet.address
                ))
                .color_named(NamedColor::DarkBlue)
                .to_pretty_console()
            )
        } else {
            TextComponent::text(String::new()).to_pretty_console()
        }
    );

    info!(
        "Done ({:.3}s)! For help, type \"help\"",
        time_elapsed.as_secs_f64()
    );
    pumpkin_server.start().await;

    info!(
        "{}",
        TextComponent::text("The server has stopped.")
            .color_named(NamedColor::Red)
            .to_pretty_console()
    );

    let code = SERVER_EXIT_CODE.load(Ordering::Acquire);
    if code == 0
        && pumpkin_server
            .server
            .restart_requested
            .get()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        && let Some(executable) = executable
    {
        // Release listener sockets and world handles before starting the replacement.
        drop(pumpkin_server);
        drop(config_lock);
        let mut command = std::process::Command::new(executable);
        command.args(std::env::args_os().skip(1));
        #[cfg(unix)]
        let error = std::os::unix::process::CommandExt::exec(&mut command);
        #[cfg(not(unix))]
        let Err(error) = command.spawn() else { exit(0) };
        tracing::error!("Failed to restart Vantage: {error}");
        exit(1);
    }
    exit(code);
}

fn print_support_links_and_warning() {
    warn!(
        "{}",
        TextComponent::text(DEVELOPMENT_NOTICE)
            .color_named(NamedColor::DarkRed)
            .to_pretty_console(),
    );
    info!(
        "Report issues on {}",
        TextComponent::text(ISSUES_URL)
            .color_named(NamedColor::DarkAqua)
            .to_pretty_console()
    );
    info!(
        "Upstream Pumpkin community {}: {}",
        TextComponent::text("Discord")
            .color_named(NamedColor::DarkBlue)
            .to_pretty_console(),
        TextComponent::text(DISCORD_URL)
            .color_named(NamedColor::Aqua)
            .to_pretty_console()
    );
    info!(
        "Consider {} to upstream Pumpkin at {}",
        TextComponent::text("Donating")
            .color_named(NamedColor::DarkPurple)
            .to_pretty_console(),
        TextComponent::text(DONATE_URL)
            .color_named(NamedColor::Gold)
            .to_pretty_console()
    );
}
