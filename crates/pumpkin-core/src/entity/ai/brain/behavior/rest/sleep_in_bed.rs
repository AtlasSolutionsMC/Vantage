use pumpkin_data::Block;
use pumpkin_data::block_properties::WhiteBedLikeProperties as BedProperties;
use pumpkin_data::environment_attribute::Activity;
use pumpkin_data::tag::{Block as BlockTag, Taggable};

use super::super::super::BrainTick;
use super::super::super::memory::{MemoryModuleId, MemoryStatus, types};
use super::super::door::close_doors_that_i_have_opened_or_passed_through;
use super::super::timed::Behavior;
use super::wake_up::{defer_wake_up, is_sleeping};
use crate::entity::passive::villager::VillagerEntity;

pub const COOLDOWN_AFTER_BEING_WOKEN: i32 = 100;

const NO_TIMEOUT: i32 = i32::MAX / 2;

const ENTRY_CONDITIONS: [(MemoryModuleId, MemoryStatus); 5] = [
    (types::HOME.id(), MemoryStatus::ValuePresent),
    (types::LAST_WOKEN.id(), MemoryStatus::Registered),
    (types::LAST_SLEPT.id(), MemoryStatus::Registered),
    (types::WALK_TARGET.id(), MemoryStatus::Registered),
    (
        types::CANT_REACH_WALK_TARGET_SINCE.id(),
        MemoryStatus::Registered,
    ),
];

#[derive(Default)]
pub struct SleepInBed {
    next_ok_start_time: i64,
}

impl SleepInBed {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_ok_start_time: 0,
        }
    }
}

impl Behavior for SleepInBed {
    fn entry_conditions(&self) -> &[(MemoryModuleId, MemoryStatus)] {
        &ENTRY_CONDITIONS
    }

    fn min_duration(&self) -> i32 {
        NO_TIMEOUT
    }

    fn max_duration(&self) -> i32 {
        NO_TIMEOUT
    }

    fn check_extra_start_conditions(&mut self, tick: &mut BrainTick<'_>) -> bool {
        if tick.mob.is_passenger() {
            return false;
        }
        let Some(target) = tick.state.get(types::HOME).copied() else {
            return false;
        };
        if tick.world.dimension.id != target.dimension.id {
            return false;
        }
        if let Some(last_woken) = tick.state.get(types::LAST_WOKEN).copied()
            && recently_woken(tick.time - last_woken)
        {
            return false;
        }
        let Some(state) = tick.world.get_block_state_if_loaded(&target.pos) else {
            return false;
        };
        let block = Block::from_state_id(state.id);
        let body_pos = tick.mob.get_entity().pos.load();
        target
            .pos
            .dist_to_center_sqr(body_pos.x, body_pos.y, body_pos.z)
            < 2.0 * 2.0
            && block.has_tag(&BlockTag::MINECRAFT_VILLAGERS_CAN_SLEEP_ON_BED)
            && !BedProperties::from_state_id(state.id).occupied
    }

    fn can_still_use(&mut self, tick: &mut BrainTick<'_>) -> bool {
        let Some(target) = tick.state.get(types::HOME).copied() else {
            return false;
        };
        let body_pos = tick.mob.get_entity().pos.load();
        tick.state.is_active(Activity::Rest)
            && body_pos.y > f64::from(target.pos.0.y) + 0.4
            && target
                .pos
                .dist_to_center_sqr(body_pos.x, body_pos.y, body_pos.z)
                < 1.14 * 1.14
    }

    fn start(&mut self, tick: &mut BrainTick<'_>) {
        if tick.time > self.next_ok_start_time {
            if tick.state.has_memory_value(types::DOORS_TO_CLOSE.id()) {
                let mut doors = tick
                    .state
                    .get(types::DOORS_TO_CLOSE)
                    .cloned()
                    .unwrap_or_default();
                let nearest_entities = tick
                    .state
                    .get(types::NEAREST_LIVING_ENTITIES)
                    .map(Vec::as_slice);
                close_doors_that_i_have_opened_or_passed_through(
                    tick.world,
                    tick.mob,
                    None,
                    None,
                    &mut doors,
                    nearest_entities,
                );
                tick.state.set_optional(types::DOORS_TO_CLOSE, Some(doors));
            }

            if let Some(home) = tick.state.get(types::HOME).copied() {
                let time = tick.time;
                tick.defer_with_update(
                    move |mob| {
                        mob.get_mob_entity().living_entity.is_alive()
                            && mob
                                .cast_any()
                                .downcast_ref::<VillagerEntity>()
                                .is_some_and(|villager| villager.start_sleeping(home.pos))
                    },
                    move |tick, slept| {
                        if slept {
                            tick.state.set(types::LAST_SLEPT, time);
                        }
                    },
                );
            }

            tick.state.erase(types::WALK_TARGET.id());
            tick.state.erase(types::CANT_REACH_WALK_TARGET_SINCE.id());
        }
    }

    fn stop(&mut self, tick: &mut BrainTick<'_>, _timed_out: bool) {
        if is_sleeping(tick) {
            defer_wake_up(tick);
            self.next_ok_start_time = tick.time + 40;
        }
    }

    fn debug_name(&self) -> &'static str {
        "SleepInBed"
    }
}

fn recently_woken(time_since_last_woken: i64) -> bool {
    time_since_last_woken > 0 && time_since_last_woken < i64::from(COOLDOWN_AFTER_BEING_WOKEN)
}

#[cfg(test)]
mod tests {
    use pumpkin_data::dimension::Dimension;
    use pumpkin_data::entity::EntityType;
    use pumpkin_util::math::{position::BlockPos, vector2::Vector2, vector3::Vector3};
    use pumpkin_world::{chunk::ChunkData, world::BlockFlags};

    use super::*;
    use crate::entity::Entity;
    use crate::entity::ai::brain::{Brain, memory::GlobalPos};
    use crate::entity::ai::test_support::world;

    #[test]
    fn recently_woken_is_strictly_inside_the_cooldown_window() {
        assert!(!recently_woken(-1));
        assert!(!recently_woken(0));
        assert!(recently_woken(1));
        assert!(recently_woken(99));
        assert!(!recently_woken(100));
        assert!(!recently_woken(101));
    }

    #[tokio::test]
    async fn sleep_checks_only_loaded_beds_and_respects_occupancy_and_cooldown() {
        let folder = tempfile::tempdir().unwrap();
        let world = world(&folder);
        world
            .level
            .loaded_chunks
            .insert(Vector2::new(0, 0), ChunkData::empty_sync(0, 0));
        let bed = BlockPos::new(16, 64, 8);
        let villager = VillagerEntity::new(Entity::new(
            world.clone(),
            Vector3::new(15.9, 64.5, 8.5),
            &EntityType::VILLAGER,
        ));
        let mut brain = Brain::default();
        brain.register_memory(types::HOME.id());
        brain.register_memory(types::LAST_WOKEN.id());
        brain.set(types::HOME, GlobalPos::new(&Dimension::OVERWORLD, bed));
        let mut sleep = SleepInBed::new();
        let mut tick = BrainTick {
            state: &mut brain,
            world: &world,
            mob: villager.as_ref(),
            time: 200,
        };
        assert!(!sleep.check_extra_start_conditions(&mut tick));
        assert!(!world.level.is_chunk_loaded(&Vector2::new(1, 0)));

        world
            .level
            .loaded_chunks
            .insert(Vector2::new(1, 0), ChunkData::empty_sync(1, 0));
        world.set_block_state(&bed, Block::WHITE_BED.default_state.id, BlockFlags::empty());
        assert!(sleep.check_extra_start_conditions(&mut tick));
        tick.state.set(types::LAST_WOKEN, 150);
        assert!(!sleep.check_extra_start_conditions(&mut tick));
        tick.state.erase(types::LAST_WOKEN.id());
        let (block, state) = world.get_block_and_state(&bed);
        crate::block::blocks::bed::BedBlock::set_occupied(true, &world, block, &bed, state.id);
        assert!(!sleep.check_extra_start_conditions(&mut tick));
        world.level.shutdown().await;
    }
}
