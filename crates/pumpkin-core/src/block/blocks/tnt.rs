use pumpkin_data::Block;
use pumpkin_data::BlockStateId;
use pumpkin_data::block_properties::TntLikeProperties;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item::Item;
use pumpkin_data::sound::SoundCategory;
use pumpkin_data::translation;
use pumpkin_macros::pumpkin_block;
use pumpkin_util::GameMode;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::text::TextComponent;
use pumpkin_world::world::BlockFlags;
use std::sync::Arc;

use super::redstone::block_receives_redstone_power;
use crate::block::registry::BlockActionResult;
use crate::block::{
    BlockBehaviour, ExplodeArgs, OnNeighborUpdateArgs, OnProjectileHitArgs, PlacedArgs,
    UseWithItemArgs,
};
use crate::entity::projectile::may_interact;
use crate::entity::tnt::TNTEntity;
use crate::entity::{Entity, EntityBase};
use crate::world::World;

#[pumpkin_block("minecraft:tnt")]
pub struct TNTBlock;

impl TNTBlock {
    /// Vanilla `TntBlock.prime` plus the block removal its callers do.
    pub fn prime(world: &Arc<World>, location: &BlockPos) -> bool {
        Self::prime_with_reason(world, location, None, "REDSTONE")
    }

    /// Like [`Self::prime`], crediting the explosion to `source`.
    pub fn prime_by(world: &Arc<World>, location: &BlockPos, source: Option<&Entity>) -> bool {
        Self::prime_with_reason(world, location, source, "PLAYER")
    }

    pub(crate) fn prime_with_reason(
        world: &Arc<World>,
        location: &BlockPos,
        source: Option<&Entity>,
        reason: &str,
    ) -> bool {
        let state = world.get_block_state_id(location);
        if !world.level_info.load().game_rules.tnt_explodes
            || state.to_block() != &Block::TNT
            || !Self::allow_prime(world, location, reason)
        {
            return false;
        }

        // Claim the block atomically: if another task replaced the TNT in the meantime, its
        // block stays untouched and only one caller ever ignites this TNT.
        let Some(_) = world.set_block_state_if(
            location,
            BlockStateId::AIR,
            BlockFlags::NOTIFY_ALL,
            |current| current == state,
        ) else {
            return false;
        };

        Self::spawn_primed(world, location, source)
    }

    /// Primes a TNT block the caller already took out of the world.
    pub fn spawn_primed(world: &Arc<World>, location: &BlockPos, source: Option<&Entity>) -> bool {
        if !world.level_info.load().game_rules.tnt_explodes {
            return false;
        }
        let tnt = TNTEntity::primed(world, location, TNTEntity::DEFAULT_FUSE, source);
        Self::ignite(world, location, tnt);
        true
    }

    /// Call while the block is still present so cancellation leaves it in place.
    pub(crate) fn allow_prime(world: &Arc<World>, location: &BlockPos, reason: &str) -> bool {
        let mut event = crate::plugin::api::events::block::tnt_prime::TNTPrimeEvent::new(
            *location,
            reason.to_string(),
        );
        if let Some(server) = world.server.upgrade() {
            event = server.plugin_manager.fire_blocking(&server, event);
        }
        !event.cancelled
    }

    fn ignite(world: &Arc<World>, location: &BlockPos, tnt: Arc<TNTEntity>) {
        let pos = tnt.get_entity().pos.load();
        let source = tnt.owner.get(world);
        world.spawn_entity(tnt);
        world.play_sound(
            pumpkin_data::sound::Sound::EntityTntPrimed,
            SoundCategory::Blocks,
            &pos,
        );
        world.game_event(
            source.as_deref(),
            GameEvent::PrimeFuse,
            location.to_centered_f64(),
        );
    }

    pub(crate) fn player_will_destroy(
        world: &Arc<World>,
        position: &BlockPos,
        state: &pumpkin_data::BlockState,
        player: &crate::entity::player::Player,
    ) {
        if player.gamemode.load() != GameMode::Creative
            && world.level_info.load().game_rules.tnt_explodes
            && TntLikeProperties::from_state_id(state.id).r#unstable
            && Self::allow_prime(world, position, "BLOCK_BREAK")
            && world.get_block_state_id(position) == state.id
        {
            Self::spawn_primed(world, position, None);
        }
    }
}

impl BlockBehaviour for TNTBlock {
    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        let item_id = args.item_stack.item.id;
        if item_id != Item::FLINT_AND_STEEL.id && item_id != Item::FIRE_CHARGE.id {
            return BlockActionResult::PassToDefaultBlockAction;
        }

        if Self::prime_by(args.world, args.position, Some(args.player.get_entity())) {
            if args.player.gamemode.load() != GameMode::Creative {
                if item_id == Item::FLINT_AND_STEEL.id {
                    let _ = args.item_stack.damage_item(1);
                } else {
                    args.item_stack.decrement(1);
                }
            }
            BlockActionResult::Success
        } else if !args.world.level_info.load().game_rules.tnt_explodes {
            args.player.send_system_message_raw(
                &TextComponent::translate(translation::java::BLOCK_MINECRAFT_TNT_DISABLED, []),
                true,
            );
            BlockActionResult::Pass
        } else {
            BlockActionResult::Success
        }
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        if args.block != Block::from_state_id(args.old_state_id)
            && block_receives_redstone_power(args.world, args.position)
        {
            Self::prime(args.world, args.position);
        }
    }

    fn on_neighbor_update(&self, args: OnNeighborUpdateArgs<'_>) {
        if block_receives_redstone_power(args.world, args.position) {
            Self::prime(args.world, args.position);
        }
    }

    fn on_projectile_hit(&self, args: OnProjectileHitArgs<'_>) {
        if args.projectile.is_on_fire() && may_interact(args.projectile, args.world, args.position)
        {
            let owner = args
                .projectile
                .get_projectile_owner()
                .and_then(|owner| owner.get(args.world))
                .filter(|owner| owner.get_living_entity().is_some());
            Self::prime_with_reason(
                args.world,
                args.position,
                owner.as_ref().map(|owner| owner.get_entity()),
                "PROJECTILE",
            );
        }
    }

    fn explode(&self, args: ExplodeArgs<'_>) {
        // Vanilla `TntBlock.wasExploded`: gated on `GameRules.TNT_EXPLODES`, no sound.
        if !args.explosion.destroys_blocks()
            || !args.world.level_info.load().game_rules.tnt_explodes
        {
            return;
        }
        let fuse = TNTEntity::random_short_fuse(TNTEntity::DEFAULT_FUSE);
        let owner = args.explosion.indirect_source().map(EntityBase::get_entity);
        let tnt = TNTEntity::primed(args.world, args.position, fuse, owner);
        args.world.spawn_entity(tnt);
    }

    fn should_drop_items_on_explosion(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    };

    use pumpkin_data::{
        Block,
        block_properties::TntLikeProperties,
        dimension::Dimension,
        game_rules::{GameRule, GameRuleValue},
    };
    use pumpkin_util::{GameMode, math::position::BlockPos, permission::PermissionLvl};
    use pumpkin_world::{chunk::ChunkData, world::BlockFlags};

    use super::TNTBlock;
    use crate::{
        entity::{EntityBase, tnt::TNTEntity},
        plugin::{
            BoxFuture, EventRwHandler,
            api::events::{
                EventPriority, block::tnt_prime::TNTPrimeEvent,
                entity::explosion_prime::ExplosionPrimeEvent,
            },
        },
        server::Server,
        world::explosion::{BlockInteraction, Explosion},
    };

    struct PrimeEvents {
        cancel: AtomicBool,
        reasons: Mutex<Vec<String>>,
        detonations: AtomicUsize,
    }

    impl EventRwHandler<TNTPrimeEvent> for PrimeEvents {
        fn handle<'a>(
            &'a self,
            server: &'a Arc<Server>,
            event: &'a mut TNTPrimeEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
                assert_eq!(world.get_block(&event.block_pos), &Block::TNT);
                self.reasons
                    .lock()
                    .unwrap()
                    .push(event.prime_reason.clone());
                event.cancelled = self.cancel.load(SeqCst);
            })
        }
    }

    impl EventRwHandler<ExplosionPrimeEvent> for PrimeEvents {
        fn handle<'a>(
            &'a self,
            server: &'a Arc<Server>,
            event: &'a mut ExplosionPrimeEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
                assert!(
                    !world
                        .get_entity_by_id(event.entity_id)
                        .expect("live TNT")
                        .get_entity()
                        .is_removed()
                );
                self.detonations.fetch_add(1, SeqCst);
                event.cancelled = self.cancel.load(SeqCst);
                event.radius = 0.0;
            })
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tnt_prime_cancellation_and_fuse_respect_game_rules()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = crate::entity::ai::test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let pos = BlockPos::new(8, 64, 8);
        let chunk = pos.chunk_position();
        world
            .level
            .loaded_chunks
            .insert(chunk, ChunkData::empty_sync(chunk.x, chunk.y));
        world.set_block_state(&pos, Block::TNT.default_state.id, BlockFlags::NOTIFY_ALL);
        let events = Arc::new(PrimeEvents {
            cancel: AtomicBool::new(true),
            reasons: Mutex::new(Vec::new()),
            detonations: AtomicUsize::new(0),
        });
        server.plugin_manager.register_blocking::<TNTPrimeEvent, _>(
            events.clone(),
            EventPriority::Normal,
            None,
        );
        server
            .plugin_manager
            .register_blocking::<ExplosionPrimeEvent, _>(
                events.clone(),
                EventPriority::Normal,
                None,
            );
        assert!(!TNTBlock::prime(&world, &pos));
        assert_eq!(world.get_block(&pos), &Block::TNT);
        Explosion::new(2.0, pos.to_centered_f64(), BlockInteraction::Destroy).explode(&world);
        assert_eq!(world.get_block(&pos), &Block::TNT);
        assert_eq!(*events.reasons.lock().unwrap(), ["REDSTONE", "EXPLOSION"]);
        events.cancel.store(false, SeqCst);
        assert!(TNTBlock::prime(&world, &pos));
        assert!(world.get_block_state(&pos).is_air());
        assert_eq!(events.detonations.load(SeqCst), 0);

        world.set_block_state(
            &pos,
            Block::OAK_PLANKS.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        for cancel in [true, false] {
            events.cancel.store(cancel, SeqCst);
            let tnt = TNTEntity::primed(&world, &pos, 1, None);
            assert!(world.spawn_entity(tnt.clone()));
            tnt.tick(tnt.as_ref(), &server);
            assert!(tnt.get_entity().is_removed());
            assert_eq!(
                world.get_block(&pos),
                &Block::OAK_PLANKS,
                "cancellation or zero radius preserves blocks"
            );
        }
        assert_eq!(events.detonations.load(SeqCst), 2);
        assert!(world.set_game_rule(&GameRule::TntExplodes, GameRuleValue::Bool(false)));
        world.set_block_state(&pos, Block::TNT.default_state.id, BlockFlags::NOTIFY_ALL);
        assert!(!TNTBlock::prime(&world, &pos));
        let tnt = TNTEntity::primed(&world, &pos, 1, None);
        assert!(world.spawn_entity(tnt.clone()));
        tnt.tick(tnt.as_ref(), &server);
        assert!(tnt.get_entity().is_removed());
        assert_eq!(world.get_block(&pos), &Block::TNT);
        assert_eq!(events.detonations.load(SeqCst), 2);
        assert_eq!(
            *events.reasons.lock().unwrap(),
            ["REDSTONE", "EXPLOSION", "REDSTONE"]
        );
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn unstable_tnt_mining_primes_before_removal_only_in_survival()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = crate::entity::ai::test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let (player, _peer) =
            crate::entity::ai::test_support::java_sound_recipient(&server, &world, "TntMiner")?;
        player.permission_lvl.store(PermissionLvl::Four);
        let pos = BlockPos::new(8, 64, 8);
        let chunk = pos.chunk_position();
        world
            .level
            .loaded_chunks
            .insert(chunk, ChunkData::empty_sync(chunk.x, chunk.y));
        let mut props = TntLikeProperties::from_state_id(Block::TNT.default_state.id);
        props.r#unstable = true;
        let unstable = props.to_state_id(&Block::TNT);
        let events = Arc::new(PrimeEvents {
            cancel: AtomicBool::new(true),
            reasons: Mutex::new(Vec::new()),
            detonations: AtomicUsize::new(0),
        });
        server.plugin_manager.register_blocking::<TNTPrimeEvent, _>(
            events.clone(),
            EventPriority::Normal,
            None,
        );
        let live_tnt = || {
            world
                .entities
                .load()
                .iter()
                .filter(|entity| {
                    entity.get_entity().entity_type == &pumpkin_data::entity::EntityType::TNT
                        && !entity.get_entity().is_removed()
                })
                .count()
        };
        for (mode, cancel, expected_spawns) in [
            (GameMode::Survival, true, 0),
            (GameMode::Survival, false, 1),
            (GameMode::Creative, false, 0),
        ] {
            player.gamemode.store(mode);
            events.cancel.store(cancel, SeqCst);
            world.set_block_state(&pos, unstable, BlockFlags::NOTIFY_ALL);
            let before = live_tnt();
            assert!(player.break_block(&world, &pos));
            assert!(world.get_block_state(&pos).is_air());
            assert_eq!(live_tnt(), before + expected_spawns);
        }
        assert_eq!(
            *events.reasons.lock().unwrap(),
            ["BLOCK_BREAK", "BLOCK_BREAK"]
        );
        world.level.shutdown().await;
        Ok(())
    }
}
