use std::sync::{
    Arc,
    atomic::{AtomicI32, Ordering},
};

use arc_swap::ArcSwapOption;
use crossbeam::atomic::AtomicCell;
use pumpkin_data::{Block, entity::EntityType, world::WorldEvent};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::{boundingbox::BoundingBox, position::BlockPos, vector3::Vector3};
use rand::RngExt;

use super::trial_spawner::{SpawnData, WeightedSpawnData};
use crate::entity::r#type::{from_type, load_entity, self_and_passengers};
use crate::{
    block::entities::BlockEntity, entity::EntityBase, entity::mob::spawn::finalize_spawn,
    world::World,
};

const DELAY_TAG: &str = "Delay";

pub(crate) struct SpawnerParams {
    pub delay: i32,
    pub min_delay: i32,
    pub max_delay: i32,
    pub spawn_count: i32,
    pub spawn_range: i32,
    pub max_nearby_entities: i32,
    pub required_player_range: i32,
    pub spawn_data: Option<Arc<SpawnData>>,
    pub spawn_potentials: Option<Arc<SpawnPotentials>>,
}

/// Immutable weighted choices shared by the spawner and its snapshots.
pub(crate) struct SpawnPotentials(Vec<WeightedSpawnData>);

/// The next spawn and the weighted choices retained by a block or minecart spawner.
pub(crate) struct SpawnerData {
    next: ArcSwapOption<SpawnData>,
    potentials: ArcSwapOption<SpawnPotentials>,
    initial_type: AtomicCell<Option<&'static EntityType>>,
}

impl SpawnerData {
    pub(crate) const fn new(entity_type: Option<&'static EntityType>) -> Self {
        Self {
            next: ArcSwapOption::const_empty(),
            potentials: ArcSwapOption::const_empty(),
            initial_type: AtomicCell::new(entity_type),
        }
    }

    pub(crate) fn load(&self, params: &SpawnerParams) {
        self.initial_type.store(None);
        self.next.store(params.spawn_data.clone());
        self.potentials.store(params.spawn_potentials.clone());
    }

    fn next(&self) -> Option<Arc<SpawnData>> {
        self.next.load_full().or_else(|| {
            self.initial_type
                .load()
                .map(|entity_type| Arc::new(SpawnData::from_entity_type(entity_type)))
        })
    }

    pub(crate) fn snapshot(&self, mut params: SpawnerParams) -> SpawnerParams {
        params.spawn_data = self.next();
        params.spawn_potentials = self.potentials.load_full();
        params
    }

    pub(crate) fn select_next(&self) {
        if let Some(data) = self
            .potentials
            .load_full()
            .as_deref()
            .and_then(|entries| select_spawn_data(&entries.0))
        {
            self.next.store(Some(Arc::new(data)));
            self.initial_type.store(None);
        }
    }

    pub(crate) fn set_entity_type(&self, entity_type: &'static EntityType) {
        let mut data = self.next().map_or_else(
            || SpawnData::from_entity_type(entity_type),
            |data| (*data).clone(),
        );
        data.entity_type = Some(entity_type);
        if let Some(tag) = &mut data.raw_entity_nbt {
            tag.put_string("id", format!("minecraft:{}", entity_type.resource_name));
        }
        self.next.store(Some(Arc::new(data)));
        self.initial_type.store(None);
        // Paper clears the potential list when a spawn egg changes the entity type.
        self.potentials.store(None);
    }
}

fn select_spawn_data(potentials: &[WeightedSpawnData]) -> Option<SpawnData> {
    let total: u64 = potentials
        .iter()
        .map(|p| u64::try_from(p.weight).unwrap_or(0))
        .sum();
    if total == 0 {
        return None;
    }
    let mut selected = rand::random_range(0..total);
    for potential in potentials {
        let weight = u64::try_from(potential.weight).unwrap_or(0);
        if selected < weight {
            return Some(potential.data.clone());
        }
        selected -= weight;
    }
    None
}

pub(crate) fn write_spawner_params_nbt(params: &SpawnerParams, nbt: &mut NbtCompound) {
    nbt.put_short(DELAY_TAG, params.delay as i16);
    nbt.put_short("MinSpawnDelay", params.min_delay as i16);
    nbt.put_short("MaxSpawnDelay", params.max_delay as i16);
    nbt.put_short("SpawnCount", params.spawn_count as i16);
    nbt.put_short("SpawnRange", params.spawn_range as i16);
    nbt.put_short("MaxNearbyEntities", params.max_nearby_entities as i16);
    nbt.put_short("RequiredPlayerRange", params.required_player_range as i16);

    if let Some(data) = &params.spawn_data {
        let mut spawn_entry = NbtCompound::new();
        data.write_nbt(&mut spawn_entry);
        nbt.put_compound("SpawnData", spawn_entry);
    }
    if let Some(potentials) = &params.spawn_potentials {
        let entries = potentials
            .0
            .iter()
            .map(|potential| {
                let mut entry = NbtCompound::new();
                let mut data = NbtCompound::new();
                potential.data.write_nbt(&mut data);
                entry.put_compound("data", data);
                entry.put_int("weight", potential.weight);
                NbtTag::Compound(entry)
            })
            .collect();
        nbt.put("SpawnPotentials", NbtTag::List(entries));
    }
}

pub(crate) fn parse_spawner_nbt(nbt: &NbtCompound) -> SpawnerParams {
    let get_num = |name: &str| {
        nbt.get_short(name)
            .map(i32::from)
            .or_else(|| nbt.get_int(name))
            .or_else(|| nbt.get_byte(name).map(i32::from))
    };

    let delay = get_num(DELAY_TAG).unwrap_or(MobSpawnerBlockEntity::DEFAULT_DELAY);
    let min_delay =
        get_num("MinSpawnDelay").unwrap_or(MobSpawnerBlockEntity::DEFAULT_MIN_SPAWN_DELAY);
    let max_delay =
        get_num("MaxSpawnDelay").unwrap_or(MobSpawnerBlockEntity::DEFAULT_MAX_SPAWN_DELAY);
    let spawn_count = get_num("SpawnCount").unwrap_or(MobSpawnerBlockEntity::DEFAULT_SPAWN_COUNT);
    let spawn_range = get_num("SpawnRange").unwrap_or(MobSpawnerBlockEntity::DEFAULT_SPAWN_RANGE);
    let max_nearby_entities =
        get_num("MaxNearbyEntities").unwrap_or(MobSpawnerBlockEntity::DEFAULT_MAX_NEARBY_ENTITIES);
    let required_player_range = get_num("RequiredPlayerRange")
        .unwrap_or(MobSpawnerBlockEntity::DEFAULT_REQUIRED_PLAYER_RANGE);

    let potentials = nbt
        .get_list("SpawnPotentials")
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let entry = entry.extract_compound()?;
                    let data = entry.get_compound("data")?;
                    let weight = entry.get_numeric_int("weight")?;
                    (weight > 0).then(|| WeightedSpawnData {
                        data: SpawnData::from_nbt(data),
                        weight,
                    })
                })
                .collect::<Vec<_>>()
        })
        .map(|entries| Arc::new(SpawnPotentials(entries)));
    let spawn_data = nbt
        .get_compound("SpawnData")
        .map(SpawnData::from_nbt)
        .or_else(|| {
            potentials
                .as_deref()
                .and_then(|entries| select_spawn_data(&entries.0))
        })
        .or_else(|| {
            nbt.get_string("EntityId")
                .and_then(|id| EntityType::from_name(id.strip_prefix("minecraft:").unwrap_or(id)))
                .map(SpawnData::from_entity_type)
        });

    SpawnerParams {
        delay,
        min_delay,
        max_delay,
        spawn_count,
        spawn_range,
        max_nearby_entities,
        required_player_range,
        spawn_data: spawn_data.map(Arc::new),
        spawn_potentials: potentials,
    }
}

fn reset_spawner_delay<F: FnOnce()>(
    delay: &AtomicI32,
    min_delay: i32,
    max_delay: i32,
    on_reset: F,
) {
    delay.store(
        if max_delay <= min_delay {
            min_delay
        } else {
            min_delay + rand::random_range(0..max_delay - min_delay)
        },
        Ordering::Relaxed,
    );
    on_reset();
}

fn is_near_player(world: &World, position: BlockPos, required_player_range: i32) -> bool {
    let center = position.to_centered_f64();
    let max_player_dist_sq = f64::from(required_player_range).powi(2);
    world.players.load().iter().any(|p| {
        p.gamemode.load() != pumpkin_util::GameMode::Spectator
            && p.living_entity.health.load() > 0.0
            && p.get_entity().pos.load().squared_distance_to_vec(&center) < max_player_dist_sq
    })
}

fn light_limit(rules: &NbtCompound, key: &str) -> (i32, i32) {
    let range = rules.get(key).and_then(|tag| match tag {
        NbtTag::Compound(range) => Some((
            range.get_numeric_int("min_inclusive")?,
            range.get_numeric_int("max_inclusive")?,
        )),
        NbtTag::List(values) => {
            let [min, max] = values.as_slice() else {
                return None;
            };
            Some((min.as_numeric_int()?, max.as_numeric_int()?))
        }
        _ => tag.as_numeric_int().map(|value| (value, value)),
    });
    range
        .filter(|&(min, max)| 0 <= min && min <= max && max <= 15)
        .unwrap_or((0, 15))
}

/// Vanilla SpawnData.CustomSpawnRules checks block light and effective sky light separately.
pub(super) fn custom_spawn_rules_allow(rules: &NbtCompound, world: &World, pos: &BlockPos) -> bool {
    let (block_min, block_max) = light_limit(rules, "block_light_limit");
    let (sky_min, sky_max) = light_limit(rules, "sky_light_limit");
    let block_light = i32::from(world.get_block_light_level(pos).unwrap_or(0));
    let sky_light = world.get_effective_sky_brightness(pos).max(0);
    (block_min..=block_max).contains(&block_light) && (sky_min..=sky_max).contains(&sky_light)
}

/// Apply the equipment table after finalization, as EquipmentUser.equip does.
pub(super) fn equip_spawned_mob(
    entity: &Arc<dyn EntityBase>,
    world: &World,
    equipment: Option<&NbtCompound>,
) {
    use pumpkin_data::data_component_impl::{EquipmentSlot, EquippableImpl};

    let Some(equipment) = equipment else { return };
    let Some(table) = equipment
        .get_string("loot_table")
        .and_then(|key| world.get_loot_table(key))
    else {
        return;
    };
    let Some(mob) = entity.get_mob() else { return };
    let Some(living) = entity.get_living_entity() else {
        return;
    };
    let items = table.generate_loot_with_context(
        rand::random(),
        &crate::world::loot::LootContextParameters {
            world: Some(world),
            this_entity: Some(entity.as_ref()),
            position: Some(entity.get_entity().pos.load()),
            ..Default::default()
        },
    );
    let chances = equipment.get_compound("slot_drop_chances");
    let all_slots_chance = equipment.get_numeric_float("slot_drop_chances");
    let mut occupied = rustc_hash::FxHashSet::default();
    let mut slots = living
        .entity_equipment
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut changes = Vec::new();
    for mut item in items {
        if item.is_empty() {
            continue;
        }
        let slot = item
            .get_data_component::<EquippableImpl>()
            .map_or(EquipmentSlot::MAIN_HAND, |eq| eq.slot.clone());
        if !occupied.insert(slot.clone()) {
            continue;
        }
        if !matches!(slot, EquipmentSlot::MainHand(_) | EquipmentSlot::OffHand(_)) {
            item.set_count(1);
        }
        if let Some(chance) = all_slots_chance
            .or_else(|| chances.and_then(|map| map.get_numeric_float(slot.to_name())))
        {
            mob.get_mob_entity().set_drop_chance(&slot, chance);
        }
        slots.put(&slot, item.clone());
        changes.push((slot, item));
    }
    drop(slots);
    living.send_equipment_changes(&changes);
}

pub(super) fn spawn_position(
    entity_nbt: Option<&NbtCompound>,
    spawner_pos: BlockPos,
    spawn_range: i32,
) -> Vector3<f64> {
    let mut rng = rand::rng();
    entity_nbt
        .and_then(|tag| tag.get_list("Pos"))
        .and_then(|pos| {
            let [x, y, z] = pos else { return None };
            Some(Vector3::new(
                x.as_numeric_double()?,
                y.as_numeric_double()?,
                z.as_numeric_double()?,
            ))
        })
        .filter(|pos| pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite())
        .unwrap_or_else(|| {
            Vector3::new(
                f64::from(spawner_pos.0.x)
                    + (rng.random::<f64>() - rng.random::<f64>()) * f64::from(spawn_range)
                    + 0.5,
                f64::from(spawner_pos.0.y + rng.random_range(0..3) - 1),
                f64::from(spawner_pos.0.z)
                    + (rng.random::<f64>() - rng.random::<f64>()) * f64::from(spawn_range)
                    + 0.5,
            )
        })
}

pub(super) fn spawn_with_passengers(world: &Arc<World>, entities: &[Arc<dyn EntityBase>]) -> bool {
    let Some((root, passengers)) = entities.split_first() else {
        return false;
    };
    if entities.iter().any(|entity| {
        world
            .get_entity_by_uuid(entity.get_entity().entity_uuid)
            .is_some()
    }) || !world.spawn_entity(root.clone())
    {
        return false;
    }
    // Parents come first. A cancelled spawn must not leave a saved rider or spawn its children.
    for passenger in passengers {
        let Some(vehicle) = passenger.get_entity().get_vehicle() else {
            continue;
        };
        let parent = vehicle.get_entity();
        if world.get_entity_by_id(parent.entity_id).is_some() {
            let id = passenger.get_entity().entity_id;
            if !world.spawn_entity(passenger.clone()) {
                parent.remove_passenger_sync(id);
            }
        }
    }

    true
}

pub(crate) fn tick_spawner<F: FnOnce()>(
    world: &Arc<World>,
    position: BlockPos,
    delay: &AtomicI32,
    params: &SpawnerParams,
    on_reset: F,
) {
    let Some(data) = &params.spawn_data else {
        return;
    };
    let Some(entity_type) = data.entity_type else {
        return;
    };

    if !world.level_info.load().game_rules.spawner_blocks_work
        || !is_near_player(world, position, params.required_player_range)
    {
        return;
    }

    if delay.load(Ordering::Relaxed) < 0 {
        reset_spawner_delay(delay, params.min_delay, params.max_delay, on_reset);
        return;
    }
    if delay.load(Ordering::Relaxed) > 0 {
        delay.fetch_sub(1, Ordering::Relaxed);
        return;
    }

    let search_box = BoundingBox::from_block(&position).expand_all(f64::from(params.spawn_range));
    let entity_nbt = data
        .raw_entity_nbt
        .as_ref()
        .filter(|tag| tag.child_tags.len() > 1);
    let mut reset_delay = false;
    for _ in 0..params.spawn_count {
        let spawn_pos = spawn_position(entity_nbt, position, params.spawn_range);
        if !can_spawn_at(world, entity_type, data, spawn_pos) {
            continue;
        }
        if world
            .get_entities_of_type_at_box(&search_box, |ty| ty.id == entity_type.id)
            .len() as i32
            >= params.max_nearby_entities
        {
            reset_spawner_delay(delay, params.min_delay, params.max_delay, on_reset);
            return;
        }
        let entity = entity_nbt.map_or_else(
            || from_type(entity_type, spawn_pos, world, uuid::Uuid::new_v4()),
            |tag| load_entity(entity_type, spawn_pos, tag, world),
        );
        let entities = self_and_passengers(&entity);
        for loaded in &entities {
            loaded.get_entity().set_pos(spawn_pos);
        }
        entity
            .get_entity()
            .set_rotation(rand::random::<f32>() * 360.0, 0.0);
        if entity.get_mob().is_some_and(|mob| {
            (data.custom_spawn_rules.is_none() && !mob.check_spawn_rules(world.as_ref()))
                || !mob.check_spawn_obstruction(world.as_ref())
        }) {
            continue;
        }

        if entity_nbt.is_none() {
            finalize_spawn(
                &entity,
                world,
                crate::entity::mob::spawn::EntitySpawnReason::Spawner,
                None,
            );
        }
        equip_spawned_mob(&entity, world, data.equipment.as_ref());
        let mut event = crate::plugin::api::events::entity::spawner_spawn::SpawnerSpawnEvent::new(
            entity.get_entity().entity_id,
            position,
        );
        if let Some(server) = world.server.upgrade() {
            event = server.plugin_manager.fire_blocking(&server, event);
        }
        if event.cancelled {
            reset_delay = true;
            continue;
        }
        if !spawn_with_passengers(world, &entities) {
            reset_delay = true;
            break;
        }
        world.sync_world_event(WorldEvent::ParticlesMobblockSpawn, position, 0);
        reset_delay = true;
    }
    if reset_delay {
        reset_spawner_delay(delay, params.min_delay, params.max_delay, on_reset);
    }
}

fn can_spawn_at(
    world: &World,
    entity_type: &'static EntityType,
    data: &SpawnData,
    spawn_pos: Vector3<f64>,
) -> bool {
    let block_pos = BlockPos::floored_v(spawn_pos);
    if !World::is_valid(block_pos) {
        return false;
    }
    let spawn_box = entity_type.get_spawn_bounding_box(spawn_pos.x, spawn_pos.y, spawn_pos.z);
    if !world.is_space_empty(spawn_box) || !world.no_entity_collision(None, spawn_box) {
        return false;
    }
    if let Some(rules) = &data.custom_spawn_rules {
        return (entity_type.category.is_friendly
            || world.level_info.load().difficulty != pumpkin_util::Difficulty::Peaceful)
            && custom_spawn_rules_allow(rules, world, &block_pos);
    }
    crate::entity::r#type::check_spawn_rules(
        entity_type,
        world,
        &block_pos,
        world.is_thundering(),
        crate::entity::mob::spawn::EntitySpawnReason::Spawner,
    )
}

pub struct MobSpawnerBlockEntity {
    pub position: BlockPos,
    pub delay: AtomicI32,
    pub max_delay: i32,
    pub min_delay: i32,
    pub spawn_count: i32,
    pub spawn_range: i32,
    pub max_nearby_entities: i32,
    pub required_player_range: i32,
    data: SpawnerData,
}

impl MobSpawnerBlockEntity {
    pub const ID: &'static str = "minecraft:mob_spawner";
    pub const DEFAULT_DELAY: i32 = 20;
    pub const DEFAULT_MAX_SPAWN_DELAY: i32 = 800;
    pub const DEFAULT_MIN_SPAWN_DELAY: i32 = 200;
    pub const DEFAULT_SPAWN_COUNT: i32 = 4;
    pub const DEFAULT_SPAWN_RANGE: i32 = 4;
    pub const DEFAULT_MAX_NEARBY_ENTITIES: i32 = 6;
    pub const DEFAULT_REQUIRED_PLAYER_RANGE: i32 = 16;

    pub(crate) fn delay_changed(&self, saved: &NbtCompound) -> bool {
        i32::from(self.delay.load(Ordering::Relaxed) as i16)
            != saved
                .get_numeric_int(DELAY_TAG)
                .unwrap_or(Self::DEFAULT_DELAY)
    }

    #[must_use]
    pub const fn new(position: BlockPos, entity_type: Option<&'static EntityType>) -> Self {
        Self {
            position,
            delay: AtomicI32::new(Self::DEFAULT_DELAY),
            max_delay: Self::DEFAULT_MAX_SPAWN_DELAY,
            min_delay: Self::DEFAULT_MIN_SPAWN_DELAY,
            spawn_count: Self::DEFAULT_SPAWN_COUNT,
            spawn_range: Self::DEFAULT_SPAWN_RANGE,
            max_nearby_entities: Self::DEFAULT_MAX_NEARBY_ENTITIES,
            required_player_range: Self::DEFAULT_REQUIRED_PLAYER_RANGE,
            data: SpawnerData::new(entity_type),
        }
    }

    fn params(&self) -> SpawnerParams {
        self.data.snapshot(SpawnerParams {
            delay: self.delay.load(Ordering::Relaxed),
            min_delay: self.min_delay,
            max_delay: self.max_delay,
            spawn_count: self.spawn_count,
            spawn_range: self.spawn_range,
            max_nearby_entities: self.max_nearby_entities,
            required_player_range: self.required_player_range,
            spawn_data: None,
            spawn_potentials: None,
        })
    }

    pub fn write_spawner_nbt(&self, nbt: &mut NbtCompound) {
        write_spawner_params_nbt(&self.params(), nbt);
    }

    pub fn set_entity_type(&self, entity_type: &'static EntityType) {
        self.data.set_entity_type(entity_type);
    }
}

impl BlockEntity for MobSpawnerBlockEntity {
    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn is_ticking(&self) -> bool {
        true
    }

    fn tick(&self, world: &Arc<World>) {
        tick_spawner(world, self.position, &self.delay, &self.params(), || {
            self.data.select_next();
            world.add_synced_block_event(self.position, &Block::SPAWNER, 1, 0);
        });
    }

    fn from_nbt(nbt: &pumpkin_nbt::compound::NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        let params = parse_spawner_nbt(nbt);
        let data = SpawnerData::new(None);
        data.load(&params);
        Self {
            position,
            delay: AtomicI32::new(params.delay),
            max_delay: params.max_delay,
            min_delay: params.min_delay,
            spawn_count: params.spawn_count,
            spawn_range: params.spawn_range,
            max_nearby_entities: params.max_nearby_entities,
            required_player_range: params.required_player_range,
            data,
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        self.write_spawner_nbt(nbt);
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut final_nbt = NbtCompound::new();
        self.write_spawner_nbt(&mut final_nbt);
        Some(final_nbt)
    }

    fn bedrock_block_actor_data(
        &self,
        _state_id: pumpkin_data::BlockStateId,
    ) -> Option<NbtCompound> {
        let entity_id = self
            .data
            .next()
            .and_then(|data| data.entity_type)
            .map_or_else(String::new, |et| {
                super::bedrock::bedrock_item_name(et.resource_name)
            });
        Some(
            super::bedrock::BedrockBlockActorBuilder::new("MobSpawner", self.position)
                .movable(false)
                .put_string("EntityIdentifier", entity_id)
                .put_short("Delay", self.delay.load(Ordering::Relaxed) as i16)
                .put_short("MinSpawnDelay", self.min_delay as i16)
                .put_short("MaxSpawnDelay", self.max_delay as i16)
                .put_short("SpawnCount", self.spawn_count as i16)
                .put_short("MaxNearbyEntities", self.max_nearby_entities as i16)
                .put_short("RequiredPlayerRange", self.required_player_range as i16)
                .put_short("SpawnRange", self.spawn_range as i16)
                .put_float("DisplayEntityWidth", 0.8)
                .put_float("DisplayEntityHeight", 1.8)
                .put_float("DisplayEntityScale", 1.0)
                .finish(),
        )
    }

    fn has_unsaved_changes(&self, saved: &NbtCompound) -> bool {
        self.is_dirty() || self.delay_changed(saved)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::ai::test_support;
    use pumpkin_data::dimension::Dimension;
    use pumpkin_util::GameMode;
    use pumpkin_world::chunk::ChunkData;

    #[test]
    fn spawner_light_limits_are_inclusive_and_default_on_invalid_values() {
        let mut rules = NbtCompound::new();
        let mut range = NbtCompound::new();
        range.put_int("min_inclusive", 2);
        range.put_int("max_inclusive", 7);
        rules.put_compound("block_light_limit", range.clone());
        rules.put_int("sky_light_limit", 4);
        assert_eq!(light_limit(&rules, "block_light_limit"), (2, 7));
        assert_eq!(light_limit(&rules, "sky_light_limit"), (4, 4));
        range.put_int("min_inclusive", 8);
        rules.put_compound("block_light_limit", range);
        assert_eq!(light_limit(&rules, "block_light_limit"), (0, 15));
        rules.put_list("sky_light_limit", vec![NbtTag::Int(1), NbtTag::Int(15)]);
        assert_eq!(light_limit(&rules, "sky_light_limit"), (1, 15));
        rules.put_int("sky_light_limit", 16);
        assert_eq!(light_limit(&rules, "sky_light_limit"), (0, 15));
    }

    #[test]
    fn spawner_potentials_survive_reload_and_are_selected_on_reset() {
        let mut entity = NbtCompound::new();
        entity.put_string("id", "minecraft:frog".to_string());
        let mut rules = NbtCompound::new();
        rules.put_int("block_light_limit", 0);
        let mut data = NbtCompound::new();
        data.put_compound("entity", entity);
        data.put_compound("custom_spawn_rules", rules);
        let mut potential = NbtCompound::new();
        potential.put_compound("data", data);
        potential.put_int("weight", 3);
        let mut tag = NbtCompound::new();
        tag.put(
            "SpawnPotentials",
            NbtTag::List(vec![NbtTag::Compound(potential)]),
        );
        let mut initial = NbtCompound::new();
        initial.put_string("id", "minecraft:cow".to_string());
        let mut current = NbtCompound::new();
        current.put_compound("entity", initial);
        tag.put_compound("SpawnData", current);
        let spawner = MobSpawnerBlockEntity::from_nbt(&tag, BlockPos::new(0, 64, 0));
        assert_eq!(
            spawner.data.next().unwrap().entity_type,
            Some(&EntityType::COW)
        );
        spawner.data.select_next();
        let mut saved = NbtCompound::new();
        spawner.write_nbt(&mut saved);
        let loaded = MobSpawnerBlockEntity::from_nbt(&saved, BlockPos::new(0, 64, 0));
        let next = loaded.data.next().unwrap();
        assert_eq!(next.entity_type, Some(&EntityType::FROG));
        assert_eq!(
            next.custom_spawn_rules
                .as_ref()
                .unwrap()
                .get_int("block_light_limit"),
            Some(0)
        );
        assert_eq!(
            loaded.data.potentials.load().as_ref().unwrap().0[0].weight,
            3
        );
        loaded.set_entity_type(&EntityType::COW);
        assert!(loaded.data.potentials.load().is_none());
        assert_eq!(
            loaded.data.next().unwrap().entity_type,
            Some(&EntityType::COW)
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn custom_spawner_rules_override_placement_but_respect_light_and_peaceful()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let pos = BlockPos::new(8, 64, 8);
        world
            .level
            .loaded_chunks
            .insert(pos.chunk_position(), ChunkData::empty_sync(0, 0));
        let _player = server
            .spawn_simulated_player(
                &world,
                "SpawnerRulesTest",
                Vector3::new(3.5, 64.0, 8.5),
                GameMode::Survival,
            )
            .await?;
        let make_tag = |id: &str, x: f64, rules: Option<NbtCompound>| {
            let mut entity = NbtCompound::new();
            entity.put_string("id", id.to_string());
            entity.put_list("Pos", vec![x.into(), 64.0.into(), 8.5.into()]);
            let mut data = NbtCompound::new();
            data.put_compound("entity", entity);
            if let Some(rules) = rules {
                data.put_compound("custom_spawn_rules", rules);
            }
            let mut tag = NbtCompound::new();
            tag.put_compound("SpawnData", data);
            tag.put_short("Delay", 0);
            tag.put_short("SpawnCount", 1);
            tag
        };
        // Frogs cannot normally spawn over the empty air in this chunk.
        MobSpawnerBlockEntity::from_nbt(&make_tag("minecraft:frog", 10.5, None), pos).tick(&world);
        assert!(
            !world
                .entities
                .load()
                .iter()
                .any(|e| e.get_entity().entity_type == &EntityType::FROG)
        );
        let mut denied = NbtCompound::new();
        denied.put_int("block_light_limit", 15);
        MobSpawnerBlockEntity::from_nbt(&make_tag("minecraft:frog", 10.5, Some(denied)), pos)
            .tick(&world);
        assert!(
            !world
                .entities
                .load()
                .iter()
                .any(|e| e.get_entity().entity_type == &EntityType::FROG)
        );
        let mut allowed = NbtCompound::new();
        allowed.put_int("block_light_limit", 0);
        MobSpawnerBlockEntity::from_nbt(&make_tag("minecraft:frog", 10.5, Some(allowed)), pos)
            .tick(&world);
        assert_eq!(
            world
                .entities
                .load()
                .iter()
                .filter(|e| e.get_entity().entity_type == &EntityType::FROG)
                .count(),
            1
        );
        let mut equipped = make_tag("minecraft:cow", 13.5, Some(NbtCompound::new()));
        let mut spawn_data = equipped.get_compound("SpawnData").unwrap().clone();
        let mut equipment = NbtCompound::new();
        equipment.put_string(
            "loot_table",
            "minecraft:equipment/trial_chamber_melee".to_string(),
        );
        let mut chances = NbtCompound::new();
        chances.put_float("mainhand", 1.5);
        equipment.put_compound("slot_drop_chances", chances);
        spawn_data.put_compound("equipment", equipment);
        equipped.put_compound("SpawnData", spawn_data);
        MobSpawnerBlockEntity::from_nbt(&equipped, pos).tick(&world);
        let entities = world.entities.load_full();
        let cow = entities
            .iter()
            .find(|e| e.get_entity().entity_type == &EntityType::COW)
            .ok_or("No equipped cow spawned")?;
        let living = cow.get_living_entity().ok_or("Missing cow living entity")?;
        let slot = pumpkin_data::data_component_impl::EquipmentSlot::MAIN_HAND;
        let held = living.entity_equipment.lock().unwrap().get(&slot);
        assert!(
            matches!(held.item.id, id if id == pumpkin_data::item::Item::IRON_SWORD.id || id == pumpkin_data::item::Item::DIAMOND_SWORD.id)
        );
        assert_eq!(
            living.equipment_drop_chances.lock().unwrap().get(&slot),
            Some(&1.5)
        );
        world.set_difficulty(pumpkin_util::Difficulty::Peaceful);
        MobSpawnerBlockEntity::from_nbt(
            &make_tag("minecraft:zombie", 13.5, Some(NbtCompound::new())),
            pos,
        )
        .tick(&world);
        assert_eq!(
            world
                .entities
                .load()
                .iter()
                .filter(|e| e.get_entity().entity_type == &EntityType::ZOMBIE)
                .count(),
            0
        );
        server.shutdown().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn configured_slime_keeps_its_size_after_reload() -> Result<(), Box<dyn std::error::Error>>
    {
        let folder = tempfile::tempdir()?;
        let server = test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let pos = BlockPos::new(8, 64, 8);
        world
            .level
            .loaded_chunks
            .insert(pos.chunk_position(), ChunkData::empty_sync(0, 0));
        let _player = server
            .spawn_simulated_player(
                &world,
                "SpawnerTest",
                Vector3::new(3.5, 64.0, 8.5),
                GameMode::Survival,
            )
            .await?;

        let mut entity = NbtCompound::new();
        entity.put_string("id", "minecraft:slime".to_string());
        entity.put_int("Size", 2);
        entity.put_list("Pos", vec![10.5.into(), 64.0.into(), 8.5.into()]);
        let mut data = NbtCompound::new();
        data.put_compound("entity", entity);
        let mut tag = NbtCompound::new();
        tag.put_compound("SpawnData", data);
        tag.put_short("Delay", 0);
        tag.put_short("SpawnCount", 1);
        let mut saved = NbtCompound::new();
        MobSpawnerBlockEntity::from_nbt(&tag, pos).write_nbt(&mut saved);
        MobSpawnerBlockEntity::from_nbt(&saved, pos).tick(&world);

        let entities = world.entities.load_full();
        let slime = entities
            .iter()
            .find_map(|entity| entity.get_mob()?.as_cube_mob())
            .ok_or("No slime spawned")?;
        assert_eq!(slime.get_size(), 3);
        assert_eq!(slime.get_entity().pos.load(), Vector3::new(10.5, 64.0, 8.5));
        server.shutdown().await;
        Ok(())
    }
}
