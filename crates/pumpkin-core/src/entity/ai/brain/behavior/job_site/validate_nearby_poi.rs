use pumpkin_data::block_properties::WhiteBedLikeProperties as BedProperties;
use pumpkin_data::poi_type::PoiType;
use pumpkin_data::tag::{Block as BlockTag, Taggable};
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;

use super::super::super::memory::{GlobalPos, MemoryModuleType, MemoryStatus};
use super::super::OneShot;
use super::super::utils::world_for_dimension;
use crate::entity::mob::Mob;
use crate::entity::passive::villager::VillagerEntity;
use crate::world::World;

const MAX_DISTANCE: i32 = 16;

#[must_use]
pub fn create(
    poi_type: impl Fn(PoiType) -> bool + Send + Sync + 'static,
    memory_type: MemoryModuleType<GlobalPos>,
) -> OneShot {
    OneShot::new(
        "ValidateNearbyPoi",
        vec![(memory_type.id(), MemoryStatus::ValuePresent)],
        move |tick| {
            let Some(global_pos) = tick.state.get(memory_type).copied() else {
                return false;
            };
            let pos = global_pos.pos;
            if tick.world.dimension.id != global_pos.dimension.id
                || !closer_to_center_than(
                    pos,
                    tick.mob.get_entity().pos.load(),
                    f64::from(MAX_DISTANCE),
                )
            {
                return false;
            }
            let Some(poi_level) = world_for_dimension(tick.world, global_pos.dimension) else {
                tick.state.erase(memory_type.id());
                return true;
            };
            let exists = {
                let mut pois = poi_level
                    .portal_poi
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                pois.exists(&pos, &poi_type)
            };
            if !exists {
                tick.state.erase(memory_type.id());
            } else if bed_is_occupied(&poi_level, pos, tick.mob) {
                tick.state.erase(memory_type.id());
                if !bed_is_occupied_by_villager(&poi_level, pos) {
                    poi_level
                        .portal_poi
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .release(&pos);
                }
            }
            true
        },
    )
}

pub(super) fn closer_to_center_than(pos: BlockPos, point: Vector3<f64>, distance: f64) -> bool {
    let dx = f64::from(pos.0.x) + 0.5 - point.x;
    let dy = f64::from(pos.0.y) + 0.5 - point.y;
    let dz = f64::from(pos.0.z) + 0.5 - point.z;
    dx * dx + dy * dy + dz * dz < distance * distance
}

fn bed_is_occupied(poi_level: &World, poi_pos: BlockPos, body: &dyn Mob) -> bool {
    let (block, state) = poi_level.get_block_and_state(&poi_pos);
    block.has_tag(&BlockTag::MINECRAFT_VILLAGERS_CAN_SLEEP_ON_BED)
        && BedProperties::from_state_id(state.id).occupied
        && !body
            .cast_any()
            .downcast_ref::<VillagerEntity>()
            .is_some_and(VillagerEntity::is_sleeping)
}

fn bed_is_occupied_by_villager(poi_level: &World, poi_pos: BlockPos) -> bool {
    poi_level
        .get_entities_at_box(&BoundingBox::from_block(&poi_pos))
        .iter()
        .filter_map(|entity| entity.cast_any().downcast_ref::<VillagerEntity>())
        .any(VillagerEntity::is_sleeping)
}

#[cfg(test)]
mod tests {
    use pumpkin_data::Block;
    use pumpkin_data::block_properties::BedPart;
    use pumpkin_data::dimension::Dimension;
    use pumpkin_data::entity::{EntityPose, EntityType};
    use pumpkin_data::environment_attribute::Activity;
    use pumpkin_util::math::vector2::Vector2;
    use pumpkin_world::{chunk::ChunkData, world::BlockFlags};

    use super::*;
    use crate::entity::ai::brain::memory::types;
    use crate::entity::ai::brain::{Brain, activity::ActivityData};
    use crate::entity::ai::test_support::world;
    use crate::entity::{Entity, EntityBase};

    fn home_brain(pos: BlockPos) -> Brain {
        let mut brain = Brain::default();
        brain.register_memory(types::HOME.id());
        brain.set(types::HOME, GlobalPos::new(&Dimension::OVERWORLD, pos));
        brain.add_activity(ActivityData::with_priority_start(
            Activity::Core,
            0,
            vec![Box::new(create(|kind| kind == PoiType::Home, types::HOME))],
        ));
        brain
    }

    #[tokio::test]
    async fn occupied_bed_validation_preserves_the_sleepers_ticket_even_with_a_standing_pose() {
        let folder = tempfile::tempdir().unwrap();
        let world = world(&folder);
        world
            .level
            .loaded_chunks
            .insert(Vector2::new(0, 0), ChunkData::empty_sync(0, 0));
        let bed = BlockPos::new(8, 64, 8);
        let head = Block::WHITE_BED
            .states
            .iter()
            .find(|state| {
                let properties = BedProperties::from_state_id(state.id);
                properties.part == BedPart::Head && !properties.occupied
            })
            .unwrap();
        let mut foot_properties = BedProperties::from_state_id(head.id);
        let foot = bed.offset(foot_properties.facing.opposite().to_offset());
        foot_properties.part = BedPart::Foot;
        let setup_flags = BlockFlags::UPDATE_KNOWN_SHAPE | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK;
        world.set_block_state(
            &foot,
            foot_properties.to_state_id(&Block::WHITE_BED),
            setup_flags,
        );
        world.set_block_state(&bed, head.id, setup_flags);
        {
            let mut pois = world.portal_poi.lock().unwrap();
            pois.add_poi(bed, PoiType::Home);
            assert!(pois.acquire_ticket(&bed));
        };
        let sleeper = VillagerEntity::new(Entity::new(
            world.clone(),
            bed.to_f64(),
            &EntityType::VILLAGER,
        ));
        let awake = VillagerEntity::new(Entity::new(
            world.clone(),
            bed.to_f64(),
            &EntityType::VILLAGER,
        ));
        assert!(sleeper.start_sleeping(bed));
        sleeper.get_entity().set_pose(EntityPose::Standing);
        assert!(sleeper.is_sleeping());
        assert!(world.add_entity_silent(sleeper.clone()));
        assert!(!world.portal_poi.lock().unwrap().acquire_ticket(&bed));
        assert!(bed_is_occupied_by_villager(&world, bed));
        let (bed_block, bed_state) = world.get_block_and_state(&bed);
        assert!(
            bed_is_occupied(&world, bed, awake.as_ref()),
            "is white bed {}, state {}",
            bed_block == &Block::WHITE_BED,
            bed_state.id.as_u16()
        );
        assert_eq!(
            world.portal_poi.lock().unwrap().get_type(&bed),
            Some(PoiType::Home)
        );

        let mut sleeper_brain = home_brain(bed);
        sleeper_brain.tick(&world, sleeper.as_ref(), 10);
        assert!(sleeper_brain.get(types::HOME).is_some());
        assert!(bed_is_occupied_by_villager(&world, bed));
        assert!(!world.portal_poi.lock().unwrap().acquire_ticket(&bed));

        let mut awake_brain = home_brain(bed);
        awake_brain.tick(&world, awake.as_ref(), 10);
        assert!(awake_brain.get(types::HOME).is_none());
        assert!(bed_is_occupied_by_villager(&world, bed));
        assert!(!world.portal_poi.lock().unwrap().acquire_ticket(&bed));

        // An occupied bed with no sleeping villager releases its stale ticket once.
        *sleeper.sleeping_pos.lock().unwrap() = None;
        let mut stale_brain = home_brain(bed);
        stale_brain.tick(&world, awake.as_ref(), 11);
        assert!(stale_brain.get(types::HOME).is_none());
        {
            let mut pois = world.portal_poi.lock().unwrap();
            assert!(pois.acquire_ticket(&bed));
            assert!(!pois.acquire_ticket(&bed));
        };
        world.level.shutdown().await;
    }

    #[test]
    fn closer_to_center_uses_euclidean_distance_from_the_block_center() {
        let pos = BlockPos::new(0, 0, 0);
        assert!(closer_to_center_than(
            pos,
            Vector3::new(16.0, 0.5, 0.5),
            16.0
        ));
        assert!(!closer_to_center_than(
            pos,
            Vector3::new(16.5, 0.5, 0.5),
            16.0
        ));
        assert!(closer_to_center_than(
            pos,
            Vector3::new(0.5, 0.5, 0.5),
            0.001
        ));
        assert!(!closer_to_center_than(
            pos,
            Vector3::new(12.0, 12.0, 0.5),
            16.0
        ));
    }
}
