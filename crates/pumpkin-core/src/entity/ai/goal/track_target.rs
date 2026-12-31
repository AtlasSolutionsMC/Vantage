use super::{Controls, Goal, to_goal_ticks};

use crate::entity::EntityBase;
use crate::entity::ai::target_predicate::TargetPredicate;
use crate::entity::mob::{Mob, MobEntity};
use crate::plugin::api::events::entity::entity_target::TargetReason;
use pumpkin_data::attributes::Attributes;
use rand::RngExt;
use std::sync::{Arc, Weak};

const UNSET: i32 = 0;
const CAN_TRACK: i32 = 1;
const CANNOT_TRACK: i32 = 2;

pub struct TrackTargetGoal {
    goal_control: Controls,
    pub(super) check_visibility: bool,
    check_can_navigate: bool,
    can_navigate_flag: i32,
    check_can_navigate_cooldown: i32,
    time_without_visibility: i32,
    pub max_time_without_visibility: i32,
    /// Factor on the follow range, vanilla `getFollowDistance` overrides.
    pub follow_range_scale: f64,
    /// Fallback target, used while the mob's own target is cleared.
    target_mob: Option<Weak<dyn EntityBase>>,
    /// A plugin cancelled the target change in `start`, so the goal ends without
    /// clearing a target it never set.
    cancelled: bool,
}

#[expect(dead_code)]
impl TrackTargetGoal {
    #[must_use]
    pub fn new(check_visibility: bool, check_can_navigate: bool) -> Self {
        Self {
            goal_control: Controls::TARGET,
            check_visibility,
            check_can_navigate,
            can_navigate_flag: UNSET,
            check_can_navigate_cooldown: 0,
            time_without_visibility: 0,
            max_time_without_visibility: 60,
            follow_range_scale: 1.0,
            target_mob: None,
            cancelled: false,
        }
    }

    pub fn with_default(check_visibility: bool) -> Self {
        Self::new(check_visibility, false)
    }

    pub const fn set_unseen_memory_ticks(mut self, ticks: i32) -> Self {
        self.max_time_without_visibility = ticks;
        self
    }

    pub fn follow_range(&self, mob: &MobEntity) -> f64 {
        mob.living_entity
            .get_attribute_value(&Attributes::FOLLOW_RANGE)
            * self.follow_range_scale
    }

    /// Sets the mob's target as the owning goal starts. If a plugin cancels the
    /// change, the goal ends on its next check and the mob keeps its old target.
    pub fn start_targeting(
        &mut self,
        mob: &dyn Mob,
        target: Option<Arc<dyn EntityBase>>,
        reason: TargetReason,
    ) {
        self.cancelled = !mob.set_mob_target(target, reason);
    }

    #[must_use]
    pub const fn was_cancelled(&self) -> bool {
        self.cancelled
    }

    /// Set by goals that already know their target.
    pub fn set_target_mob(&mut self, target: Option<&Arc<dyn EntityBase>>) {
        self.target_mob = target.map(Arc::downgrade);
    }

    fn can_navigate_to_entity(&mut self, mob: &dyn Mob, target: &dyn EntityBase) -> bool {
        self.check_can_navigate_cooldown = to_goal_ticks(10 + mob.get_random().random_range(0..5));
        let mob_entity = mob.get_mob_entity();
        let target_pos = target.get_entity().block_pos.load();
        // Vanilla checks the last node, including partial paths that finish
        // within 1.5 blocks horizontally of the target.
        mob_entity
            .navigator
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .create_path(&mob_entity.living_entity, target_pos.0.to_f64(), 0)
            .and_then(|path| path.get_end_node().map(|node| node.pos))
            .is_some_and(|end| {
                let dx = f64::from(end.0.x) - f64::from(target_pos.0.x);
                let dz = f64::from(end.0.z) - f64::from(target_pos.0.z);
                dx * dx + dz * dz <= 2.25
            })
    }

    const fn remembers_visible_target(&mut self, has_line_of_sight: bool) -> bool {
        if has_line_of_sight {
            self.time_without_visibility = 0;
            true
        } else {
            self.time_without_visibility += 1;
            self.time_without_visibility <= to_goal_ticks(self.max_time_without_visibility)
        }
    }

    /// Targeting check goals run inside `can_start`.
    pub fn can_track(
        &mut self,
        mob: &dyn Mob,
        target: Option<&dyn EntityBase>,
        target_predicate: &TargetPredicate,
    ) -> bool {
        let Some(target) = target else {
            return false;
        };

        let mob_entity = mob.get_mob_entity();
        let world = mob_entity.living_entity.entity.world.load();

        if !target_predicate.test(&world, Some(mob), target) {
            return false;
        }

        if !mob_entity.is_in_position_target_range_pos(&target.get_entity().block_pos.load()) {
            return false;
        }

        if self.check_can_navigate {
            self.check_can_navigate_cooldown -= 1;
            if self.check_can_navigate_cooldown <= 0 {
                self.can_navigate_flag = UNSET;
            }

            if self.can_navigate_flag == UNSET {
                self.can_navigate_flag = if self.can_navigate_to_entity(mob, target) {
                    CAN_TRACK
                } else {
                    CANNOT_TRACK
                };
            }

            if self.can_navigate_flag == CANNOT_TRACK {
                return false;
            }
        }

        true
    }
}

impl Goal for TrackTargetGoal {
    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        if self.cancelled {
            return false;
        }
        let mob_entity = mob.get_mob_entity();
        let Some(target_base) = mob_entity
            .get_target()
            .or_else(|| self.target_mob.as_ref().and_then(Weak::upgrade))
        else {
            return false;
        };

        let Some(target) = target_base.get_living_entity() else {
            return false;
        };

        if !mob.can_attack(target_base.as_ref()) {
            return false;
        }

        // Only a shared scoreboard team here, not the wider ally rules of the targeting test.
        let mob_base: &dyn EntityBase = mob;
        if mob_base.get_team_name().is_some_and(|team| {
            target_base
                .get_team_name()
                .is_some_and(|other| other == team)
        }) {
            return false;
        }

        let dist_sq = mob_entity
            .living_entity
            .entity
            .pos
            .load()
            .squared_distance_to_vec(&target.entity.pos.load());

        let follow_range = self.follow_range(mob_entity);

        if dist_sq > follow_range * follow_range {
            return false;
        }

        if self.check_visibility {
            let has_line_of_sight = mob.has_line_of_sight(&target.entity);

            if !self.remembers_visible_target(has_line_of_sight) {
                return false;
            }
        }

        mob.set_mob_target(Some(target_base.clone()), TargetReason::Unknown);
        true
    }

    fn start(&mut self, _mob: &dyn Mob) {
        self.can_navigate_flag = UNSET;
        self.check_can_navigate_cooldown = 0;
        self.time_without_visibility = 0;
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.target_mob = None;
        if self.cancelled {
            return;
        }
        mob.set_mob_target(None, TargetReason::ForgotTarget);
    }

    fn controls(&self) -> Controls {
        self.goal_control
    }
}

#[cfg(test)]
mod tests {
    use super::{Goal, TrackTargetGoal, to_goal_ticks};
    use crate::entity::{
        Entity,
        ai::{target_predicate::TargetPredicate, test_support::world},
        living::LivingEntity,
        mob::{Mob, MobEntity},
    };
    use pumpkin_data::{Block, entity::EntityType};
    use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
    use pumpkin_world::chunk::ChunkData;
    use std::sync::atomic::Ordering::Relaxed;

    struct TestMob(MobEntity);

    impl Mob for TestMob {
        fn get_mob_entity(&self) -> &MobEntity {
            &self.0
        }
    }

    #[tokio::test]
    async fn reach_checks_use_the_path_endpoint_and_refresh_the_cache()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = world(&folder);
        let chunk = ChunkData::empty_sync(0, 0);
        for x in 0..16 {
            for z in 0..16 {
                chunk.set_block_absolute_y(x, 63, z, Block::STONE.default_state.id);
            }
        }
        // A two-block-thick enclosure leaves the target's own cell open.
        for x in 9..=13 {
            for z in 6..=10 {
                if (x, z) == (11, 8) {
                    continue;
                }
                for y in 64..=69 {
                    chunk.set_block_absolute_y(x, y, z, Block::STONE.default_state.id);
                }
            }
        }
        world
            .level
            .loaded_chunks
            .insert(BlockPos::new(0, 64, 0).chunk_position(), chunk);
        let mob = TestMob(MobEntity::new(Entity::new(
            world.clone(),
            Vector3::new(2.5, 64.0, 8.5),
            &EntityType::ZOMBIE,
        )));
        mob.0.living_entity.entity.on_ground.store(true, Relaxed);
        let reachable = LivingEntity::new(Entity::new(
            world.clone(),
            Vector3::new(6.5, 64.0, 8.5),
            &EntityType::COW,
        ));
        let enclosed = LivingEntity::new(Entity::new(
            world.clone(),
            Vector3::new(11.5, 64.0, 8.5),
            &EntityType::COW,
        ));
        let predicate = TargetPredicate::create_attackable().ignore_visibility();
        let mut goal = TrackTargetGoal::new(false, true);
        assert!(goal.can_track(&mob, Some(&reachable), &predicate));
        assert!(mob.0.navigator.lock().unwrap().is_idle());
        // Vanilla caches the result until its short reach timer expires.
        assert!(goal.can_track(&mob, Some(&enclosed), &predicate));
        goal.start(&mob);
        assert!(!goal.can_track(&mob, Some(&enclosed), &predicate));
        goal.check_can_navigate_cooldown = 1;
        assert!(!goal.can_track(&mob, Some(&enclosed), &predicate));
        world.level.shutdown().await;
        Ok(())
    }

    #[test]
    fn forgets_unseen_target_after_vanilla_memory_window() {
        let mut goal = TrackTargetGoal::with_default(true);
        let memory_ticks = to_goal_ticks(goal.max_time_without_visibility);

        for _ in 0..memory_ticks {
            assert!(goal.remembers_visible_target(false));
        }
        assert!(!goal.remembers_visible_target(false));
    }

    #[test]
    fn seeing_target_resets_unseen_memory() {
        let mut goal = TrackTargetGoal::with_default(true);
        assert!(goal.remembers_visible_target(false));
        assert!(goal.remembers_visible_target(true));
        assert_eq!(goal.time_without_visibility, 0);
    }
}
