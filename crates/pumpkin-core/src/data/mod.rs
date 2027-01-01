use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use tracing::{error, warn};

/// Select the same file for reads and writes. Existing data/ files remain in place.
pub(crate) fn runtime_path(name: &Path) -> io::Result<PathBuf> {
    fn exists(path: &Path) -> io::Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
    let root = name.to_path_buf();
    let legacy = Path::new("data").join(name);
    let root_exists = exists(&root)?;
    let legacy_exists = exists(&legacy)?;
    if root_exists && legacy_exists && fs::read(&root)? != fs::read(&legacy)? {
        return Err(io::Error::other(format!(
            "conflicting runtime files {} and {}; resolve the conflict before starting",
            root.display(),
            legacy.display()
        )));
    }
    Ok(if !root_exists && legacy_exists {
        legacy
    } else {
        root
    })
}

/// Check all permission and player-list paths before starting the server.
pub fn check_runtime_paths() -> io::Result<()> {
    fn check<T: serde::de::DeserializeOwned>(name: &str) -> io::Result<()> {
        let path = runtime_path(Path::new(name))?;
        if path.try_exists()? {
            let contents = fs::read(&path)?;
            serde_json::from_slice::<T>(&contents).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: {error}", path.display()),
                )
            })?;
        }
        Ok(())
    }
    check::<op::OperatorConfig>("ops.json")?;
    check::<whitelist::WhitelistConfig>("whitelist.json")?;
    check::<banned_ip::BannedIpList>("banned-ips.json")?;
    check::<banned_player::BannedPlayerList>("banned-players.json")?;
    check::<Vec<serde_json::Value>>("usercache.json")?;
    Ok(())
}

/// Replace a runtime JSON file only after preserving the previous contents.
pub(crate) fn write_runtime_file(path: &Path, contents: &str) -> io::Result<()> {
    // Identical legacy and root files can coexist. Keep them in sync when saving
    // so a subsequent startup cannot silently select stale permissions.
    let legacy = Path::new("data").join(path);
    if path
        .parent()
        .is_none_or(|parent| parent.as_os_str().is_empty())
        && path.try_exists()?
        && legacy.try_exists()?
    {
        let previous = fs::read(path)?;
        if previous != fs::read(&legacy)? {
            return Err(io::Error::other(format!(
                "conflicting runtime files {} and {}",
                path.display(),
                legacy.display()
            )));
        }
        replace_runtime_file(path, contents.as_bytes())?;
        if let Err(error) = replace_runtime_file(&legacy, contents.as_bytes()) {
            if let Err(restore_error) = replace_runtime_file(path, &previous) {
                warn!(
                    "Cannot restore {} after failed save: {restore_error}",
                    path.display()
                );
            }
            return Err(error);
        }
        return Ok(());
    }
    replace_runtime_file(path, contents.as_bytes())
}

fn replace_runtime_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        if path.try_exists()? {
            fs::set_permissions(&temp, fs::metadata(path)?.permissions())?;
            fs::copy(path, path.with_extension("json.bak"))?;
        }
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub mod op;

pub mod advancement_data;
pub mod banlist_serializer;
pub mod banned_ip;
pub mod banned_player;
pub mod datapack;
pub mod player_server;
pub mod usercache;
pub mod whitelist;

#[derive(Default)]
pub struct VanillaData {
    pub banned_ip_list: RwLock<banned_ip::BannedIpList>,
    pub banned_player_list: RwLock<banned_player::BannedPlayerList>,
    pub operator_config: RwLock<op::OperatorConfig>,
    pub user_cache: RwLock<usercache::UserCache>,
    pub whitelist_config: RwLock<whitelist::WhitelistConfig>,
}

impl VanillaData {
    #[must_use]
    pub fn load() -> Self {
        Self {
            banned_ip_list: RwLock::new(banned_ip::BannedIpList::load()),
            banned_player_list: RwLock::new(banned_player::BannedPlayerList::load()),
            operator_config: RwLock::new(op::OperatorConfig::load()),
            user_cache: RwLock::new(usercache::UserCache::load()),
            whitelist_config: RwLock::new(whitelist::WhitelistConfig::load()),
        }
    }
}

pub trait LoadJSONConfiguration {
    #[must_use]
    fn load() -> Self
    where
        Self: Sized + Default + Serialize + for<'de> Deserialize<'de>,
    {
        let path = match runtime_path(Self::get_path()) {
            Ok(path) => path,
            Err(err) => {
                error!(
                    "Cannot select runtime file {}: {err}",
                    Self::get_path().display()
                );
                return Self::default();
            }
        };

        let config = if path.try_exists().unwrap_or(true) {
            let file_content = match fs::read_to_string(&path) {
                Ok(content) => content,
                Err(err) => {
                    error!("Couldn't read {}: {err}", path.display());
                    return Self::default();
                }
            };
            match serde_json::from_str(&file_content) {
                Ok(config) => config,
                Err(err) => {
                    error!("Couldn't parse {}: {err}", path.display());
                    Self::default()
                }
            }
        } else {
            let content = Self::default();
            if let Ok(json) = serde_json::to_string_pretty(&content)
                && let Err(err) = write_runtime_file(&path, &json)
            {
                warn!("Couldn't create {}: {err}", path.display());
            }
            content
        };

        config.validate();
        config
    }

    fn get_path() -> &'static Path;

    fn validate(&self);
}

pub trait SaveJSONConfiguration: LoadJSONConfiguration {
    fn save(&self)
    where
        Self: Sized + Default + Serialize + for<'de> Deserialize<'de>,
    {
        let path = match runtime_path(Self::get_path()) {
            Ok(path) => path,
            Err(err) => {
                warn!(
                    "Cannot select runtime file {}: {err}",
                    Self::get_path().display()
                );
                return;
            }
        };

        let content = match serde_json::to_string_pretty(self) {
            Ok(content) => content,
            Err(err) => {
                warn!(
                    "Couldn't serialize operator data config to {}. Reason: {err}",
                    path.display()
                );
                return;
            }
        };

        if let Err(err) = write_runtime_file(&path, &content) {
            warn!(
                "Couldn't write operator config to {}. Reason: {err}",
                path.display()
            );
        }
    }
}
