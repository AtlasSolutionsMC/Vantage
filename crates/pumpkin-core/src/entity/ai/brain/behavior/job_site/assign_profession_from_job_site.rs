use std::sync::Arc;

use pumpkin_data::entity::EntityStatus;
use pumpkin_data::villager::VillagerProfession;
use pumpkin_protocol::bedrock::server::actor_event::ActorEventID;

use super::super::super::memory::{GlobalPos, MemoryStatus, types};
use super::super::OneShot;
use super::super::utils::world_for_dimension;
use super::validate_nearby_poi::closer_to_center_than;
use crate::entity::EntityBase;
use crate::entity::mob::Mob;
use crate::entity::passive::villager::{VillagerData, VillagerEntity};
use crate::plugin::api::events::entity::VillagerCareerChangeEvent;
use crate::world::World;

#[must_use]
pub fn create() -> OneShot {
    OneShot::new(
        "AssignProfessionFromJobSite",
        vec![
            (types::POTENTIAL_JOB_SITE.id(), MemoryStatus::ValuePresent),
            (types::JOB_SITE.id(), MemoryStatus::Registered),
        ],
        move |tick| {
            if !tick.mob.cast_any().is::<VillagerEntity>() {
                return false;
            }
            let Some(global_pos) = tick.state.get(types::POTENTIAL_JOB_SITE).copied() else {
                return false;
            };
            if !closer_to_center_than(global_pos.pos, tick.mob.get_entity().pos.load(), 2.0) {
                return false;
            }
            tick.state.erase(types::POTENTIAL_JOB_SITE.id());
            tick.state.set(types::JOB_SITE, global_pos);
            let world = tick.world.clone();
            tick.defer_with_update(
                move |mob| {
                    world.send_entity_status(
                        mob.get_entity(),
                        EntityStatus::VillagerHappy,
                        ActorEventID::VillagerHappy,
                    );
                },
                move |tick, ()| {
                    if tick.state.get(types::JOB_SITE) != Some(&global_pos) {
                        return;
                    }
                    let world = tick.world.clone();
                    tick.defer_with_update(
                        move |mob| assign_profession(&world, mob, global_pos),
                        |tick, assigned| {
                            if assigned {
                                tick.mob.get_mob_entity().request_refresh_brain();
                            }
                        },
                    );
                },
            );
            true
        },
    )
}

fn assign_profession(world: &Arc<World>, mob: &dyn Mob, site: GlobalPos) -> bool {
    let Some(villager) = mob.cast_any().downcast_ref::<VillagerEntity>() else {
        return false;
    };
    let data = *villager
        .villager_data
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if data.profession_enum() != VillagerProfession::None {
        return false;
    }
    let Some(poi_world) = world_for_dimension(world, site.dimension) else {
        return false;
    };
    let poi_type = poi_world
        .portal_poi
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_type(&site.pos);
    let Some(profession) = poi_type.and_then(VillagerProfession::from_held_job_site) else {
        return false;
    };
    change_profession(world, villager, data, profession, "EMPLOYED")
}

pub(super) fn change_profession(
    world: &World,
    villager: &VillagerEntity,
    expected: VillagerData,
    profession: VillagerProfession,
    reason: &str,
) -> bool {
    // Callers run this outside the Brain lock, since a listener may inspect the villager.
    let event = world.plugin_event(|| VillagerCareerChangeEvent {
        entity_id: villager.get_entity().entity_id,
        profession: profession.to_name().to_string(),
        reason: reason.to_string(),
        cancelled: false,
    });
    let profession = match event {
        Some(event) if event.cancelled => return false,
        Some(event) => {
            let Some(profession) = VillagerProfession::from_name(&event.profession) else {
                return false;
            };
            profession
        }
        None => profession,
    };
    if *villager
        .villager_data
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        != expected
    {
        return false;
    }
    villager.set_villager_data(VillagerData::new(
        expected.type_enum(),
        profession,
        expected.level.0,
    ));
    true
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU8, Ordering};

    use pumpkin_data::dimension::Dimension;
    use pumpkin_data::entity::EntityType;
    use pumpkin_data::environment_attribute::Activity;
    use pumpkin_data::poi_type::PoiType;
    use pumpkin_util::math::position::BlockPos;

    use super::*;
    use crate::entity::Entity;
    use crate::entity::ai::brain::{Brain, activity::ActivityData};
    use crate::entity::ai::test_support::server;
    use crate::plugin::{BoxFuture, EventRwHandler, api::events::EventPriority};
    use crate::server::Server;

    struct CareerListener {
        mode: AtomicU8,
        seen: Mutex<Vec<(String, String)>>,
    }

    impl EventRwHandler<VillagerCareerChangeEvent> for CareerListener {
        fn handle<'a>(
            &'a self,
            _server: &'a Arc<Server>,
            event: &'a mut VillagerCareerChangeEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push((event.profession.clone(), event.reason.clone()));
                match self.mode.load(Ordering::Relaxed) {
                    0 => event.cancelled = true,
                    1 => event.profession = "minecraft:fisherman".to_string(),
                    _ => {}
                }
            })
        }
    }

    fn assignment_brain(pos: BlockPos) -> Brain {
        let mut brain = Brain::default();
        brain.register_memory(types::POTENTIAL_JOB_SITE.id());
        brain.register_memory(types::JOB_SITE.id());
        brain.set(
            types::POTENTIAL_JOB_SITE,
            GlobalPos::new(&Dimension::OVERWORLD, pos),
        );
        brain.add_activity(ActivityData::with_priority_start(
            Activity::Core,
            0,
            vec![Box::new(create())],
        ));
        brain
    }

    fn reset_brain() -> Brain {
        let mut brain = Brain::default();
        brain.register_memory(types::JOB_SITE.id());
        brain.add_activity(ActivityData::with_priority_start(
            Activity::Core,
            0,
            vec![Box::new(super::super::reset_profession::create())],
        ));
        brain
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn career_changes_respect_cancellation_and_plugin_profession() {
        let folder = tempfile::tempdir().unwrap();
        let server = server(&folder).await.unwrap();
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let pos = BlockPos::new(8, 64, 8);
        let villager = VillagerEntity::new(Entity::new(
            world.clone(),
            pos.to_centered_f64(),
            &EntityType::VILLAGER,
        ));
        world
            .portal_poi
            .lock()
            .unwrap()
            .add_poi(pos, PoiType::Farmer);
        let listener = Arc::new(CareerListener {
            mode: AtomicU8::new(0),
            seen: Mutex::new(Vec::new()),
        });
        server
            .plugin_manager
            .register_blocking(listener.clone(), EventPriority::Normal, None);

        let mut brain = assignment_brain(pos);
        brain.tick(&world, villager.as_ref(), 10);
        assert!(brain.get(types::POTENTIAL_JOB_SITE).is_none());
        assert_eq!(brain.get(types::JOB_SITE).map(|site| site.pos), Some(pos));
        assert_eq!(
            villager.villager_data.lock().unwrap().profession_enum(),
            VillagerProfession::None
        );

        listener.mode.store(1, Ordering::Relaxed);
        let mut brain = assignment_brain(pos);
        brain.tick(&world, villager.as_ref(), 11);
        assert_eq!(
            villager.villager_data.lock().unwrap().profession_enum(),
            VillagerProfession::Fisherman
        );

        listener.mode.store(0, Ordering::Relaxed);
        reset_brain().tick(&world, villager.as_ref(), 12);
        assert_eq!(
            villager.villager_data.lock().unwrap().profession_enum(),
            VillagerProfession::Fisherman
        );
        listener.mode.store(2, Ordering::Relaxed);
        reset_brain().tick(&world, villager.as_ref(), 13);
        assert_eq!(
            villager.villager_data.lock().unwrap().profession_enum(),
            VillagerProfession::None
        );
        assert_eq!(
            *listener.seen.lock().unwrap(),
            vec![
                ("farmer".to_string(), "EMPLOYED".to_string()),
                ("farmer".to_string(), "EMPLOYED".to_string()),
                ("none".to_string(), "LOSING_JOB".to_string()),
                ("none".to_string(), "LOSING_JOB".to_string()),
            ]
        );
        server.shutdown().await;
    }
}
