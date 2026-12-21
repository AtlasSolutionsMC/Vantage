use pumpkin_data::{effect::StatusEffect, potion::Effect};
use pumpkin_util::difficulty::Difficulty;

use crate::entity::effect::MobEffect;
use crate::entity::living::LivingEntity;
use crate::world::raid::Raid;

pub struct BadOmenMobEffect;

impl MobEffect for BadOmenMobEffect {
    fn should_apply_effect_tick(&self, _duration: i32, _amplifier: u8) -> bool {
        true
    }

    fn apply_effect_tick(&self, living: &LivingEntity, amplifier: u8) -> bool {
        let world = living.entity.world.load();
        let Some(player) = world.get_player_by_id(living.entity.entity_id) else {
            return true;
        };
        let position = living.entity.block_pos.load();
        if player.is_spectator()
            || world.level_info.load().difficulty == Difficulty::Peaceful
            || !world.is_village(&position)
        {
            return true;
        }
        let raid_at_maximum = world
            .raids
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_raid_at(&position)
            .is_some_and(|raid| raid.raid_omen_level >= Raid::MAX_RAID_OMEN_LEVEL);
        if raid_at_maximum {
            return true;
        }

        player.add_effect(Effect {
            effect_type: &StatusEffect::RAID_OMEN,
            duration: 600,
            amplifier,
            ambient: false,
            show_particles: true,
            show_icon: true,
            blend: true,
        });
        player.set_raid_omen_position(position);
        false
    }
}
