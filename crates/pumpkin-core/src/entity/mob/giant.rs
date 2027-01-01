use std::sync::Arc;

use crate::entity::{
    Entity,
    mob::{Mob, MobEntity, spawn::SpawnRuleLevel},
};

pub struct GiantEntity {
    pub mob_entity: MobEntity,
}

impl GiantEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        Arc::new(Self {
            mob_entity: MobEntity::new(entity),
        })
    }
}

impl Mob for GiantEntity {
    fn get_walk_target_value_in(
        &self,
        pos: &pumpkin_util::math::position::BlockPos,
        level: &dyn SpawnRuleLevel,
    ) -> f32 {
        level.get_pathfinding_cost_from_light_levels(pos)
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::TestServer;
    use pumpkin_data::{dimension::Dimension, entity::EntityType};
    use pumpkin_util::math::vector3::Vector3;

    #[tokio::test]
    async fn summoned_giant_has_no_action_or_target_goals() -> Result<(), Box<dyn std::error::Error>>
    {
        let server = TestServer::new();
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let giant = crate::entity::r#type::from_type(
            &EntityType::GIANT,
            Vector3::new(0.5, 64.0, 0.5),
            &world,
            uuid::Uuid::new_v4(),
        );
        let mob = giant
            .get_mob()
            .ok_or("giant is not a mob")?
            .get_mob_entity();
        assert!(mob.goals_selector.is_empty());
        assert!(mob.target_selector.is_empty());
        Ok(())
    }
}
