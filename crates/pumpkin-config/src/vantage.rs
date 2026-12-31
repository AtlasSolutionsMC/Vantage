use crate::{ChatConfig, PVPConfig, UnsupportedSettings, fun::FunConfig, recipe::RecipeConfig};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Gameplay settings shared by all worlds.
#[derive(Clone, Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct GameplaySettings {
    /// Player combat rules.
    pub pvp: PVPConfig,
    /// Chat behavior.
    pub chat: ChatConfig,
    /// Seasonal features.
    pub fun: FunConfig,
    /// Recipe synchronization.
    pub recipe: RecipeConfig,
}

/// Root of vantage.yaml.
#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct VantageSettings {
    /// Configuration format version.
    #[serde(rename = "config-version")]
    pub config_version: u32,
    /// Server-wide gameplay settings.
    pub settings: GameplaySettings,
    /// Default and per-world gameplay settings.
    #[serde(rename = "world-settings")]
    pub world_settings: WorldSettings,
    /// Optional changes to legacy mechanics.
    #[serde(rename = "unsupported-settings")]
    pub unsupported_settings: UnsupportedSettings,
}

impl Default for VantageSettings {
    fn default() -> Self {
        Self {
            config_version: 1,
            settings: GameplaySettings::default(),
            world_settings: WorldSettings::default(),
            unsupported_settings: UnsupportedSettings::default(),
        }
    }
}

/// Gameplay settings for the default world and overrides keyed by world identifier.
#[derive(Clone, Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct WorldSettings {
    /// Values inherited by every world.
    pub default: WorldGameplayConfig,
    /// Partial overrides. Dimension names use the world name followed by /namespace:dimension.
    pub worlds: BTreeMap<String, toml::Table>,
}

/// Gameplay settings for one world.
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct WorldGameplayConfig {
    /// Block mechanics.
    pub blocks: BlockGameplayConfig,
    /// Entity-specific overrides.
    pub mobs: BTreeMap<String, MobSettings>,
}

/// Block mechanics for one world.
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct BlockGameplayConfig {
    /// Piston settings.
    pub piston: PistonSettings,
    /// Redstone settings.
    pub redstone: RedstoneSettings,
    /// Silk Touch settings.
    #[serde(rename = "silk-touch")]
    pub silk_touch: SilkTouchSettings,
}

/// Piston behavior.
#[derive(Deserialize, Serialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct PistonSettings {
    /// Maximum number of blocks a piston can push.
    #[serde(rename = "block-push-limit")]
    pub block_push_limit: usize,
}
impl Default for PistonSettings {
    fn default() -> Self {
        Self {
            block_push_limit: 12,
        }
    }
}

/// Redstone behavior.
#[derive(Deserialize, Serialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct RedstoneSettings {
    /// Powered rail signal distance.
    #[serde(rename = "powered-rail-powered-distance")]
    pub powered_rail_powered_distance: usize,
}
impl Default for RedstoneSettings {
    fn default() -> Self {
        Self {
            powered_rail_powered_distance: 8,
        }
    }
}

/// Silk Touch behavior.
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct SilkTouchSettings {
    /// Whether spawners drop when mined with Silk Touch.
    pub spawners: bool,
}

/// Optional entity attribute overrides.
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct MobSettings {
    /// Maximum health.
    pub max_health: Option<f64>,
    /// Attack damage.
    pub attack_damage: Option<f64>,
    /// Movement speed.
    pub movement_speed: Option<f64>,
    /// Whether players may ride the entity.
    pub ridable: Option<bool>,
}

pub fn merge_tables(base: &mut toml::Value, overlay: toml::Value) {
    if let (Some(left), toml::Value::Table(right)) = (base.as_table_mut(), &overlay) {
        for (key, value) in right {
            if let Some(existing) = left.get_mut(key) {
                merge_tables(existing, value.clone());
            } else {
                left.insert(key.clone(), value.clone());
            }
        }
    } else {
        *base = overlay;
    }
}

impl VantageSettings {
    /// Resolve the default settings and the overrides for a world identifier.
    #[must_use]
    pub fn resolve_world_settings(&self, world_name: &str) -> WorldGameplayConfig {
        let Some(overrides) = self.world_settings.worlds.get(world_name) else {
            return self.world_settings.default.clone();
        };
        let Ok(mut value) = toml::Value::try_from(&self.world_settings.default) else {
            return self.world_settings.default.clone();
        };
        merge_tables(&mut value, toml::Value::Table(overrides.clone()));
        // Overrides are validated during loading.
        value
            .try_into()
            .unwrap_or_else(|_| self.world_settings.default.clone())
    }
}
