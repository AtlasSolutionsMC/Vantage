//! World settings and metadata: generator type, name, spawn, difficulty and game rules.

use crate::entity::player::Player;
use crate::server::scheduler::ScheduledFunctionQueue;
use crate::world::{LevelData, World};
use pumpkin_config::lighting::LightingEngineConfig;
use pumpkin_data::dimension::Dimension;
use pumpkin_data::game_rules::{GameRule, GameRuleValue};
use pumpkin_nbt::{NbtCompound, tag::NbtTag};
use pumpkin_util::{Difficulty, math::position::BlockPos};
use pumpkin_world::generation::generator::WorldGenerator;
use pumpkin_world::world_info::data_files::{
    game_rules_from_nbt, game_rules_to_nbt, read_saved_data, write_saved_data,
};
use std::path::Path;
use std::sync::Arc;
use tracing::warn;

// Leave vanilla's level.dat and Paper's existing data files intact. Worlds without
// an override inherit the root settings on the first load.
const DIMENSION_SETTINGS: &str = "vantage_settings.dat";

pub(super) fn load_dimension_settings(
    folder: &Path,
    info: Option<&mut LevelData>,
) -> Option<ScheduledFunctionQueue> {
    let data = match read_saved_data(folder, DIMENSION_SETTINGS) {
        Ok(None) => return Some(ScheduledFunctionQueue::new()),
        Ok(Some(data)) => data,
        Err(error) => {
            warn!("Failed to read settings in {}: {error}", folder.display());
            return None;
        }
    };
    let scheduled = match data.get("events") {
        None if info.is_some() => ScheduledFunctionQueue::new(),
        value => {
            let Some(queue) = value
                .and_then(NbtTag::extract_list)
                .and_then(ScheduledFunctionQueue::from_events)
            else {
                warn!("Invalid scheduled functions in {}", folder.display());
                return None;
            };
            queue
        }
    };
    let Some(info) = info else {
        return Some(scheduled);
    };
    let Some(rules) = data
        .get_compound("game_rules")
        .filter(|r| r.get_compound("data").is_some())
    else {
        warn!("Invalid dimension settings in {}", folder.display());
        return None;
    };
    info.game_rules = game_rules_from_nbt(rules);
    if let Some(difficulty) = data
        .get_numeric_int("difficulty")
        .and_then(|v| u8::try_from(v).ok())
        .and_then(|id| Difficulty::try_from(id).ok())
    {
        info.difficulty = if info.hardcore {
            Difficulty::Hard
        } else {
            difficulty
        };
    }
    if let Some(locked) = data.get_bool("difficulty_locked") {
        info.difficulty_locked = locked;
    }
    Some(scheduled)
}

pub(super) fn save_dimension_settings(
    folder: &Path,
    info: Option<&LevelData>,
    events: Vec<NbtTag>,
) -> Result<(), String> {
    let mut data = NbtCompound::new();
    // Overworld rules and difficulty already live in the save's root metadata.
    if let Some(info) = info {
        data.put_compound("game_rules", game_rules_to_nbt(info, info.data_version));
        data.put_byte("difficulty", info.difficulty as i8);
        data.put_bool("difficulty_locked", info.difficulty_locked);
    }
    data.put_list("events", events);
    write_saved_data(folder, DIMENSION_SETTINGS, data)
        .map_err(|err| format!("Failed to save dimension settings: {err}"))
}

impl World {
    #[must_use]
    pub fn is_flat(&self) -> bool {
        // Vanilla ServerLevel.isFlat uses the Overworld generator for every dimension.
        let overworld_id = Dimension::OVERWORLD.minecraft_name;
        if let Some(server) = self.server.upgrade()
            && let Some(overworld) = server
                .worlds
                .load()
                .iter()
                .find(|world| world.dimension.minecraft_name == overworld_id)
        {
            return matches!(
                overworld.level.world_gen().as_ref(),
                WorldGenerator::Flat(_)
            );
        }
        if self.dimension.minecraft_name == overworld_id {
            return matches!(self.level.world_gen().as_ref(), WorldGenerator::Flat(_));
        }
        self.level_info
            .load()
            .world_gen_settings
            .dimensions
            .get(overworld_id)
            .is_some_and(|dimension| dimension.generator.generator_type == "minecraft:flat")
    }

    pub fn get_lighting_config(&self) -> LightingEngineConfig {
        self.server
            .upgrade()
            .map(|s| s.advanced_config.world.lighting)
            .unwrap_or_default()
    }

    /// Get the world folder name (e.g., `world`, `world_nether`, `world_the_end`).
    /// Falls back to "world" if the name cannot be determined.
    pub fn get_world_name(&self) -> &str {
        self.level
            .level_folder
            .root_folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("world")
    }

    /// Returns the configured shared world spawn block position and rotation.
    #[must_use]
    pub fn get_spawn_location(&self) -> (BlockPos, f32, f32) {
        let level_info = self.save_info.load();
        (
            BlockPos::new(level_info.spawn_x, level_info.spawn_y, level_info.spawn_z),
            level_info.spawn_yaw,
            level_info.spawn_pitch,
        )
    }

    #[must_use]
    pub fn is_in_spawn_protection(&self, player: &Player, position: &BlockPos) -> bool {
        let level_info = self.save_info.load();
        if level_info.spawn_dimension != self.dimension.minecraft_name {
            return false;
        }

        if player.permission_lvl.load() == pumpkin_util::permission::PermissionLvl::Four {
            return false;
        }

        let Some(server) = self.server.upgrade() else {
            return false;
        };

        let radius = server.basic_config.spawn_protection;
        if radius == 0 {
            return false;
        }

        let radius = i32::try_from(radius).unwrap_or(i32::MAX);
        let dx = (level_info.spawn_x - position.0.x).abs();
        let dz = (level_info.spawn_z - position.0.z).abs();

        dx <= radius && dz <= radius
    }

    pub fn set_difficulty(&self, difficulty: Difficulty) {
        self.level_info.rcu(|current_info| {
            let mut new_info = (**current_info).clone();
            new_info.difficulty = difficulty;
            new_info
        });
    }

    pub fn get_game_rule(&self, rule: &GameRule) -> GameRuleValue<i64, bool> {
        let level_info = self.level_info.load();
        match level_info.game_rules.get(rule) {
            GameRuleValue::Int(v) => GameRuleValue::Int(*v),
            GameRuleValue::Bool(v) => GameRuleValue::Bool(*v),
        }
    }

    /// Vanilla `GameRules.set`. Returns whether `value` was applied.
    pub fn set_game_rule(&self, rule: &GameRule, value: GameRuleValue<i64, bool>) -> bool {
        let level_info = self.level_info.clone();
        let result = self.level.coordinate_world_sync(move || {
            let mut applied = false;
            level_info.rcu(|current_info| {
                applied = false;
                if !current_info.is_game_rule_enabled(rule) {
                    warn!("Tried to set invalid game rule '{rule}' to value '{value}'");
                    return current_info.clone();
                }
                let mut new_info = (**current_info).clone();
                match (new_info.game_rules.get_mut(rule), &value) {
                    (GameRuleValue::Int(target), GameRuleValue::Int(val)) => {
                        if rule.int_bounds().is_some_and(|(min, max)| {
                            !(i64::from(min)..=i64::from(max)).contains(val)
                        }) {
                            warn!("Game rule {rule} value {val} is out of range");
                            return current_info.clone();
                        }
                        *target = *val;
                    }
                    (GameRuleValue::Bool(target), GameRuleValue::Bool(val)) => {
                        *target = *val;
                    }
                    _ => return current_info.clone(),
                }
                applied = true;
                Arc::new(new_info)
            });
            applied
        });
        match result {
            Ok(true) => {}
            Ok(false) => return false,
            Err(err) => {
                warn!(
                    "Failed to change game rule in world {}: {err}",
                    self.get_world_name()
                );
                return false;
            }
        }
        if *rule == GameRule::AdvanceTime {
            let clock = self
                .level_time
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let send_pending = self.clock_packet_queue.enqueue([clock.clone()]);
            drop(clock);
            if send_pending {
                self.clock_packet_queue.drain(|clock| clock.send_time(self));
            }
        }
        true
    }

    pub fn is_spawning_monsters(&self) -> bool {
        let level_data = self.level_info.load();
        level_data.game_rules.spawn_mobs && level_data.game_rules.spawn_monsters
    }

    /// Returns whether monsters can be spawned in the world
    pub fn should_spawn_monsters(&self) -> bool {
        let level_data = self.level_info.load();
        level_data.game_rules.spawn_mobs
            && level_data.game_rules.spawn_monsters
            && level_data.difficulty != Difficulty::Peaceful
    }
}
