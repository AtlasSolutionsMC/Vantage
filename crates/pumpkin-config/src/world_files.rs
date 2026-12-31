use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Component, Path},
};

use serde_yaml::Value;

use crate::world::LevelConfig;

const DEFAULTS_FILE: &str = "config/pumpkin-world-defaults.yml";

fn read_overlay(path: &Path, base: &mut Value) -> Result<(), String> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let overlay: Value =
        serde_yaml::from_str(&contents).map_err(|error| format!("{}: {error}", path.display()))?;
    if overlay.is_null() {
        return Ok(());
    }
    if !overlay.is_mapping() {
        return Err(format!("{}: expected a mapping", path.display()));
    }
    merge(base, overlay, path, "")
}

fn merge(base: &mut Value, overlay: Value, path: &Path, key_path: &str) -> Result<(), String> {
    match (base, overlay) {
        (Value::Mapping(base), Value::Mapping(overlay)) => {
            if key_path == "chunk"
                && let Some(kind) = overlay.get("type")
            {
                let replacement = match kind.as_str() {
                    Some("pump") => crate::chunk::ChunkConfig::Pump,
                    Some("linear") => crate::chunk::ChunkConfig::Linear,
                    Some("anvil") => {
                        crate::chunk::ChunkConfig::Anvil(crate::chunk::AnvilChunkConfig::default())
                    }
                    _ => return Err(format!("{}: invalid chunk.type", path.display())),
                };
                if base.get("type") != Some(kind) {
                    let Value::Mapping(mapping) =
                        serde_yaml::to_value(replacement).map_err(|error| error.to_string())?
                    else {
                        return Err(format!("{}: invalid chunk configuration", path.display()));
                    };
                    *base = mapping;
                }
            }
            for (key, value) in overlay {
                let name = key
                    .as_str()
                    .ok_or_else(|| format!("{}: expected a string key", path.display()))?;
                let child = if key_path.is_empty() {
                    name.to_owned()
                } else {
                    format!("{key_path}.{name}")
                };
                let existing = base
                    .get_mut(&key)
                    .ok_or_else(|| format!("{}: unknown setting {child}", path.display()))?;
                merge(existing, value, path, &child)?;
            }
        }
        (base, overlay) => *base = overlay,
    }
    Ok(())
}

fn decode(base: &LevelConfig, path: &Path) -> Result<LevelConfig, String> {
    let mut value = serde_yaml::to_value(base).map_err(|error| error.to_string())?;
    read_overlay(path, &mut value)?;
    serde_yaml::from_value(value).map_err(|error| format!("{}: {error}", path.display()))
}

/// Load system defaults over the legacy world configuration.
pub fn load_world_defaults(
    root: &Path,
    base: &LevelConfig,
    create: bool,
) -> Result<LevelConfig, String> {
    let path = root.join(DEFAULTS_FILE);
    if create && !path.exists() {
        let contents = serde_yaml::to_string(base).map_err(|error| error.to_string())?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(contents.as_bytes())
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    decode(base, &path)
}

/// Load sparse system overrides for one dimension of a world.
pub fn load_dimension_config(
    root: &Path,
    dimension: &str,
    defaults: &LevelConfig,
) -> Result<LevelConfig, String> {
    let (namespace, name) = dimension
        .split_once(':')
        .unwrap_or(("minecraft", dimension));
    let valid_component = |part: &str| {
        let mut components = Path::new(part).components();
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
    };
    if !valid_component(namespace) || name.split('/').any(|part| !valid_component(part)) {
        return Err(format!("invalid dimension name '{dimension}'"));
    }
    let path = root
        .join("dimensions")
        .join(namespace)
        .join(name)
        .join("pumpkin-world.yml");
    decode(defaults, &path)
}
