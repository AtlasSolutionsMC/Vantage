use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{LoadConfiguration, PumpkinConfig, VantageSettings, properties, vantage::merge_tables};
use toml::Value;

const PROPERTIES: &str = "server.properties";
const VANTAGE: &str = "vantage.yaml";
const ADVANCED: &str = "config/pumpkin.yml";
const LEGACY: &str = "pumpkin.toml";
const JOURNAL: &str = ".vantage-config-migration";
const OUTPUTS: [&str; 3] = [PROPERTIES, VANTAGE, ADVANCED];
/// Exclusive guard shared by the dedicated server and configuration migration.
pub struct ConfigLock {
    _file: fs::File,
}

/// Acquire the configuration lock for the lifetime of the returned guard.
pub fn acquire_config_lock(root: &Path) -> Result<ConfigLock, String> {
    let path = root.join(".vantage-config.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.try_lock().map_err(|e| {
        format!(
            "{}: server or migration is already running ({e})",
            path.display()
        )
    })?;
    Ok(ConfigLock { _file: file })
}

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if exists(path)? {
                Err(format!("{}: file cannot be read", path.display()))
            } else {
                Ok(None)
            }
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
fn exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| format!("{}: {e}", path.display()))
}
fn empty() -> Value {
    Value::Table(toml::Table::new())
}

fn yaml(path: &Path, source: &str) -> Result<Value, String> {
    let value: Value = serde_yaml::from_str(source).map_err(|e| {
        let loc = e.location().map_or_else(String::new, |l| {
            format!(" at line {}, column {}", l.line(), l.column())
        });
        format!("{}: invalid YAML{loc}", path.display())
    })?;
    if !value.is_table() {
        return Err(format!("{}: expected a mapping", path.display()));
    }
    Ok(value)
}
fn version(table: &mut Value, path: &Path) -> Result<(), String> {
    if let Some(v) = table
        .as_table_mut()
        .and_then(|t| t.remove("config-version"))
        && v.as_integer() != Some(1)
    {
        return Err(format!("{}: unsupported config-version", path.display()));
    }
    Ok(())
}
fn canonicalize(value: &mut Value, prefix: &str) {
    let Some(table) = value.as_table_mut() else {
        return;
    };
    let old = std::mem::take(table);
    // Canonical spellings take priority when both spellings occur in one file.
    for (key, value) in &old {
        let canonical = match (prefix, key.as_str()) {
            ("", "accepts-transfers") => "accepts_transfers",
            ("", "allow-flight") => "allow_flight",
            ("world", "region_tick_preparation") => "region_tick_scheduler",
            (
                "networking.java",
                "keep-alive-time" | "keep_alive_interval" | "keep-alive-interval",
            ) => "keep_alive_time",
            (
                "networking.java.authentication" | "networking.bedrock.authentication",
                "fallback_urls",
            ) => "fallbacks",
            ("networking.java.authentication", "profile_by_name_fallback_urls") => {
                "profile_by_name_fallbacks"
            }
            ("networking.java.authentication", "profile_by_uuid_fallback_urls") => {
                "profile_by_uuid_fallbacks"
            }
            ("networking.java.book_size", "page-max") => "page_max",
            ("networking.java.book_size", "total-multiplier") => "total_multiplier",
            (_, "max-packet-rate") if prefix.ends_with(".packet_limiter") => "max_packet_rate",
            (_, "burst-capacity") if prefix.ends_with(".packet_limiter") => "burst_capacity",
            (_, "kick-message") if prefix.ends_with(".packet_limiter") => "kick_message",
            ("chat.anti_spam", "chat-spam-threshold-seconds") => "chat_spam_threshold_seconds",
            ("chat.anti_spam", "command-spam-threshold-seconds") => {
                "command_spam_threshold_seconds"
            }
            _ => key.as_str(),
        };
        if canonical != key && old.contains_key(canonical) {
            continue;
        }
        let mut value = value.clone();
        let path = if prefix.is_empty() {
            canonical.to_string()
        } else {
            format!("{prefix}.{canonical}")
        };
        // Plugin names and other map keys remain unchanged.
        canonicalize(&mut value, &path);
        table.insert(canonical.to_string(), value);
    }
}
fn leaf_paths(value: &Value, prefix: &str, out: &mut Vec<String>) {
    if let Some(table) = value.as_table() {
        for (k, v) in table {
            let p = if prefix.is_empty() {
                k.clone()
            } else {
                format!("{prefix}.{k}")
            };
            leaf_paths(v, &p, out);
        }
    } else {
        out.push(prefix.to_string());
    }
}
fn has_path(value: &Value, path: &str) -> bool {
    path.split('.').try_fold(value, |v, k| v.get(k)).is_some()
}
fn overlay(base: &mut Value, high: Value, label: &str) {
    let mut paths = Vec::new();
    leaf_paths(&high, "", &mut paths);
    for p in paths {
        if has_path(base, &p) {
            tracing::warn!("{label} overrides setting {p}");
        }
    }
    merge_tables(base, high);
}
fn setting_location(source: &str, key: &str) -> Option<usize> {
    let hyphen = key.replace('_', "-");
    source.lines().enumerate().find_map(|(i, line)| {
        let line = line.trim_start();
        let matches = [key, hyphen.as_str()].iter().any(|key| {
            line.strip_prefix(key).is_some_and(|rest| {
                let rest = rest.trim_start();
                rest.starts_with([':', '='])
            })
        });
        matches.then_some(i + 1)
    })
}

fn describe_error(
    error: String,
    legacy: Option<&str>,
    advanced: Option<&str>,
    vantage: Option<&str>,
    props: Option<&str>,
) -> String {
    let Some((_, path)) = error.rsplit_once("invalid setting ") else {
        return error;
    };
    let path = path.split_whitespace().next().unwrap_or(path);
    let key = path.rsplit('.').next().unwrap_or(path);
    if let Some(source) = props
        && let Some(property) = properties::property_for(path)
        && let Some(line) = setting_location(source, property)
    {
        return format!("{PROPERTIES} line {line}: invalid setting {property}");
    }
    for (name, source) in [(VANTAGE, vantage), (ADVANCED, advanced), (LEGACY, legacy)] {
        if let Some(source) = source
            && let Some(line) = setting_location(source, key)
        {
            return format!("{name} line {line}: invalid setting {path}");
        }
    }
    error
}
fn parse_config(raw: &Value, origin: &str) -> Result<PumpkinConfig, String> {
    let source =
        toml::to_string(raw).map_err(|_| format!("{origin}: cannot encode configuration"))?;
    let arena = toml_spanner::Arena::new();
    let mut doc = toml_spanner::parse_recoverable(&source, &arena);
    let (config, errors) = doc.to_allowing_errors::<PumpkinConfig>().map_err(|errs| {
        let path = errs.errors.first().and_then(|e| e.path()).map_or_else(
            || "configuration".to_string(),
            std::string::ToString::to_string,
        );
        format!("{origin}: invalid setting {path}")
    })?;
    if let Some(error) = errors.errors.first() {
        let path = error.path().map_or_else(
            || "configuration".to_string(),
            std::string::ToString::to_string,
        );
        return Err(format!("{origin}: invalid setting {path}"));
    }
    let java = &config.advanced.networking.java;
    let bedrock = &config.advanced.networking.bedrock;
    if java.keep_alive_time == 0 {
        return Err(format!("{origin}: invalid networking.java.keep_alive_time"));
    }
    if !(2..=crate::MAX_VIEW_DISTANCE).contains(&java.view_distance.get()) {
        return Err(format!("{origin}: invalid networking.java.view_distance"));
    }
    if !(2..=crate::MAX_VIEW_DISTANCE).contains(&bedrock.view_distance.get()) {
        return Err(format!(
            "{origin}: invalid networking.bedrock.view_distance"
        ));
    }
    if java.online_mode && !java.encryption {
        return Err(format!(
            "{origin}: networking.java.encryption must be enabled in online mode"
        ));
    }
    if config.basic.allow_chat_reports && !java.online_mode {
        return Err(format!(
            "{origin}: allow_chat_reports requires networking.java.online_mode"
        ));
    }
    config.validate();
    Ok(config)
}
fn mob_id(id: &str) -> Result<String, String> {
    let id = if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    };
    let Some((namespace, path)) = id.split_once(':') else {
        return Err("invalid mob identifier".into());
    };
    if namespace.is_empty()
        || path.is_empty()
        || !namespace
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.-".contains(&c))
        || !path
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_./-".contains(&c))
    {
        return Err("vantage.yaml: invalid mob identifier".into());
    }
    Ok(id)
}

fn normalize_mobs(settings: &mut VantageSettings) -> Result<(), String> {
    let mut normalized = std::collections::BTreeMap::new();
    for (key, value) in std::mem::take(&mut settings.world_settings.default.mobs) {
        if normalized.insert(mob_id(&key)?, value).is_some() {
            return Err(
                "vantage.yaml: duplicate mob identifier in world-settings.default.mobs".into(),
            );
        }
    }
    settings.world_settings.default.mobs = normalized;
    for (world, overrides) in &mut settings.world_settings.worlds {
        if let Some(mobs) = overrides.get_mut("mobs").and_then(Value::as_table_mut) {
            let mut normalized = toml::Table::new();
            for (key, value) in std::mem::take(mobs) {
                if normalized.insert(mob_id(&key)?, value).is_some() {
                    return Err(format!(
                        "vantage.yaml: duplicate mob identifier in world-settings.worlds.{world}.mobs"
                    ));
                }
            }
            *mobs = normalized;
        }
    }
    Ok(())
}
fn validate_worlds(settings: &VantageSettings) -> Result<(), String> {
    fn validate(world: &crate::WorldGameplayConfig, name: &str) -> Result<(), String> {
        for (id, mob) in &world.mobs {
            if mob.max_health.is_some_and(|v| !v.is_finite() || v <= 0.0)
                || mob.attack_damage.is_some_and(|v| !v.is_finite() || v < 0.0)
                || mob
                    .movement_speed
                    .is_some_and(|v| !v.is_finite() || v < 0.0)
            {
                return Err(format!(
                    "vantage.yaml: invalid world-settings.{name}.mobs.{id} attributes"
                ));
            }
        }
        if !(1..=1024).contains(&world.blocks.piston.block_push_limit) {
            return Err(format!(
                "vantage.yaml: world-settings.{name}.blocks.piston.block-push-limit must be 1..=1024"
            ));
        }
        if world.blocks.redstone.powered_rail_powered_distance > 64 {
            return Err(format!(
                "vantage.yaml: world-settings.{name}.blocks.redstone.powered-rail-powered-distance must be at most 64"
            ));
        }
        Ok(())
    }
    validate(&settings.world_settings.default, "default")?;
    for (name, overrides) in &settings.world_settings.worlds {
        let mut value = Value::try_from(&settings.world_settings.default)
            .map_err(|_| "cannot encode world settings")?;
        merge_tables(&mut value, Value::Table(overrides.clone()));
        let world: crate::WorldGameplayConfig = value
            .try_into()
            .map_err(|_| format!("vantage.yaml: invalid world-settings.worlds.{name}"))?;
        validate(&world, name)?;
    }
    Ok(())
}

fn load_bundle(root: &Path, create: bool) -> Result<(PumpkinConfig, VantageSettings), String> {
    recover(root)?;
    let legacy = read_optional(&root.join(LEGACY))?;
    let advanced = read_optional(&root.join(ADVANCED))?;
    let vantage = read_optional(&root.join(VANTAGE))?;
    let props = read_optional(&root.join(PROPERTIES))?;
    let mut raw = if let Some(source) = &legacy {
        toml::from_str::<Value>(source).map_err(|e| {
            let offset = e.span().map_or(0, |s| s.start.min(source.len()));
            let offset = source.floor_char_boundary(offset);
            let line = source[..offset].bytes().filter(|b| *b == b'\n').count() + 1;
            format!("{LEGACY}: invalid TOML at line {line}")
        })?
    } else {
        empty()
    };
    canonicalize(&mut raw, "");
    if let Some(source) = &advanced {
        let path = root.join(ADVANCED);
        let mut layer = yaml(&path, source)?;
        version(&mut layer, &path)?;
        canonicalize(&mut layer, "");
        overlay(&mut raw, layer, ADVANCED);
    }
    let mut settings = VantageSettings::default();
    if let Some(source) = &vantage {
        let path = root.join(VANTAGE);
        let gameplay_raw = yaml(&path, source)?;
        // Validate the Vantage root and partial settings independently before applying them.
        settings = serde_yaml::from_str(source).map_err(|e| {
            let location = e.location().map_or_else(String::new, |l| {
                format!(" at line {}, column {}", l.line(), l.column())
            });
            format!("{VANTAGE}: invalid gameplay setting{location}")
        })?;
        if settings.config_version != 1 {
            return Err(format!("{VANTAGE}: unsupported config-version"));
        }

        if let Some(settings) = gameplay_raw.get("settings").and_then(Value::as_table) {
            let layer = Value::Table(settings.clone());
            overlay(&mut raw, layer, VANTAGE);
        }
    }
    if let Some(source) = &props {
        properties::apply(source, &mut raw)?;
    }
    let origin = [
        legacy.is_some().then_some(LEGACY),
        advanced.is_some().then_some(ADVANCED),
        vantage.is_some().then_some(VANTAGE),
        props.is_some().then_some(PROPERTIES),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let config = parse_config(
        &raw,
        if origin.is_empty() {
            "default configuration"
        } else {
            &origin
        },
    )
    .map_err(|e| {
        describe_error(
            e,
            legacy.as_deref(),
            advanced.as_deref(),
            vantage.as_deref(),
            props.as_deref(),
        )
    })?;
    normalize_mobs(&mut settings)?;
    validate_worlds(&settings)?;
    settings.settings = crate::GameplaySettings {
        pvp: config.advanced.pvp.clone(),
        chat: config.advanced.chat.clone(),
        fun: config.advanced.fun.clone(),
        recipe: config.advanced.recipe.clone(),
    };
    if create && legacy.is_none() && (advanced.is_none() || vantage.is_none() || props.is_none()) {
        let files = split_config(&config, &settings, false)?;
        for (name, bytes) in OUTPUTS.iter().zip(files.iter()) {
            let path = root.join(name);
            if !exists(&path)? {
                write_new(&path, bytes.as_bytes())?;
            }
        }
    }
    Ok((config, settings))
}

/// Resolve server and gameplay settings from the same snapshot of all input files.
pub fn load_configuration_bundle(root: &Path) -> Result<(PumpkinConfig, VantageSettings), String> {
    load_bundle(root, true)
}

/// Load the effective server configuration and initialize missing modern files when appropriate.
pub fn load_server_config(root: &Path) -> Result<PumpkinConfig, String> {
    load_bundle(root, true).map(|(config, _)| config)
}

/// Load gameplay settings, including settings inherited from an existing TOML installation.
pub fn load_vantage_settings(root: &Path) -> Result<VantageSettings, String> {
    load_bundle(root, true).map(|(_, settings)| settings)
}

fn split_config(
    config: &PumpkinConfig,
    settings: &VantageSettings,
    migration: bool,
) -> Result<[String; 3], String> {
    let mut advanced = Value::try_from(config).map_err(|_| "cannot serialize configuration")?;
    let props = properties::extract(&mut advanced)?;
    if let Some(table) = advanced.as_table_mut() {
        for key in ["pvp", "chat", "fun", "recipe"] {
            table.remove(key);
        }
        // New installations store world system defaults separately.
        if !migration {
            table.remove("world");
        }
        table.insert("config-version".into(), Value::Integer(1));
    }
    let advanced =
        serde_yaml::to_string(&advanced).map_err(|_| "cannot serialize advanced settings")?;
    let gameplay = Value::try_from(settings).map_err(|_| "cannot serialize gameplay settings")?;
    let vantage =
        serde_yaml::to_string(&gameplay).map_err(|_| "cannot serialize gameplay settings")?;
    let vantage = format!(
        "# World overrides inherit world-settings.default. Dimensions use world/namespace:dimension.\n{vantage}"
    );
    Ok([props, vantage, advanced])
}

// A journal points only to a directory created by this migration. Recovery refuses
// to remove any file that has changed since it was staged.
fn recover(root: &Path) -> Result<(), String> {
    let Some(name) = read_optional(&root.join(JOURNAL))? else {
        return Ok(());
    };
    let name = name.trim();
    if !name.starts_with(".vantage-config-backup-")
        || name.contains(['/', '\\', ':'])
        || name.contains("..")
    {
        return Err(format!("{JOURNAL}: invalid migration journal"));
    }
    let backup = root.join(name);
    let original =
        fs::read(backup.join("original.toml")).map_err(|e| format!("migration backup: {e}"))?;
    let old_path = root.join(LEGACY);
    match fs::read(&old_path) {
        Ok(bytes) if bytes != original => {
            return Err("migration recovery stopped: pumpkin.toml has changed".into());
        }
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(format!("migration recovery: {e}")),
    }
    for (i, output) in OUTPUTS.iter().enumerate() {
        let path = root.join(output);
        if exists(&path)? {
            let expected = fs::read(backup.join(format!("expected-{i}")))
                .map_err(|e| format!("migration backup: {e}"))?;
            let actual = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            if actual != expected {
                return Err(format!("migration recovery stopped: {output} has changed"));
            }
        }
    }
    if !exists(&old_path)? {
        write_new(&old_path, &original)?;
    }
    for output in OUTPUTS {
        let path = root.join(output);
        if exists(&path)? {
            fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    fs::remove_file(root.join(JOURNAL)).map_err(|e| format!("{JOURNAL}: {e}"))?;
    tracing::warn!(
        "Recovered interrupted configuration migration from {}",
        backup.display()
    );
    Ok(())
}

/// Convert a legacy TOML installation to the three modern files, retaining a backup.
pub fn migrate_config(root: &Path) -> Result<(), String> {
    let _lock = acquire_config_lock(root)?;
    recover(root)?;
    let Some(original) = read_optional(&root.join(LEGACY))? else {
        if OUTPUTS
            .iter()
            .all(|p| exists(&root.join(p)).unwrap_or(false))
        {
            return Ok(());
        }
        return Err(format!("{LEGACY} not found"));
    };
    for output in OUTPUTS {
        if exists(&root.join(output))? {
            return Err(format!("{output} already exists; migration stopped"));
        }
    }
    let (before, settings) = load_bundle(root, false)?;
    let files = split_config(&before, &settings, true)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "system clock before epoch")?
        .as_nanos();
    let name = format!(".vantage-config-backup-{stamp}-{}", std::process::id());
    let backup = root.join(&name);
    fs::create_dir(&backup).map_err(|e| format!("{}: {e}", backup.display()))?;
    write_new(&backup.join("original.toml"), original.as_bytes())?;
    let stage: PathBuf = backup.join("stage");
    for (i, (output, contents)) in OUTPUTS.iter().zip(files.iter()).enumerate() {
        write_new(&backup.join(format!("expected-{i}")), contents.as_bytes())?;
        write_new(&stage.join(output), contents.as_bytes())?;
    }
    let (after, after_settings) = load_bundle(&stage, false)?;
    let before_text =
        toml::to_string(&before).map_err(|_| "cannot compare original configuration")?;
    let after_text =
        toml::to_string(&after).map_err(|_| "cannot compare migrated configuration")?;
    let before_game = serde_yaml::to_string(&settings)
        .map_err(|_| "cannot compare original gameplay settings")?;
    let after_game = serde_yaml::to_string(&after_settings)
        .map_err(|_| "cannot compare migrated gameplay settings")?;
    if before_text != after_text || before_game != after_game {
        return Err("migration verification failed; original configuration was retained".into());
    }
    // Preserve the original file permissions on the archived copy where supported.
    let perms = fs::metadata(root.join(LEGACY))
        .map_err(|e| format!("{LEGACY}: {e}"))?
        .permissions();
    fs::set_permissions(backup.join("original.toml"), perms)
        .map_err(|e| format!("migration backup permissions: {e}"))?;
    write_new(&root.join(JOURNAL), name.as_bytes())?;
    let finish = (|| -> Result<(), String> {
        for output in OUTPUTS {
            let target = root.join(output);
            if exists(&target)? {
                return Err(format!("{output} appeared during migration"));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            // A hard link publishes the complete staged file without replacing a
            // destination created concurrently. Both paths are on the same volume.
            fs::hard_link(stage.join(output), &target).map_err(|e| format!("{output}: {e}"))?;
            fs::remove_file(stage.join(output)).map_err(|e| format!("{output}: {e}"))?;
        }
        let current = fs::read(root.join(LEGACY)).map_err(|e| format!("{LEGACY}: {e}"))?;
        if current != original.as_bytes() {
            return Err("pumpkin.toml changed during migration".into());
        }
        fs::remove_file(root.join(LEGACY)).map_err(|e| format!("{LEGACY}: {e}"))?;
        fs::remove_file(root.join(JOURNAL)).map_err(|e| format!("{JOURNAL}: {e}"))?;
        Ok(())
    })();
    if finish.is_err() {
        recover(root)?;
    }
    finish?;
    tracing::info!("Configuration migrated. Backup: {}", backup.display());
    Ok(())
}
