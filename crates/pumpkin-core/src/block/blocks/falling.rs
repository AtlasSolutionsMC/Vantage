use crate::{
    block::{
        BlockBehaviour, BlockMetadata, GetStateForNeighborUpdateArgs, OnPlaceArgs,
        OnScheduledTickArgs, PlacedArgs,
    },
    entity::falling::FallingEntity,
};
use pumpkin_data::{
    Block, BlockDirection, BlockId, BlockState, BlockStateId,
    fluid::Fluid,
    tag::{self, Taggable},
};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::BlockAccessor;

pub struct FallingBlock;

impl FallingBlock {
    // FallingBlock.getDelayAfterPlace
    const DELAY_AFTER_PLACE: u8 = 2;

    /// `FallingBlock.onPlace`, for subclasses that override `getDelayAfterPlace` in vanilla (`DragonEggBlock`).
    pub fn placed_with_delay(args: &PlacedArgs<'_>, delay: u8) {
        args.world
            .schedule_block_tick(args.block, *args.position, delay, TickPriority::Normal);
    }

    /// `FallingBlock.updateShape`, for subclasses that override `getDelayAfterPlace`.
    #[must_use]
    pub fn get_state_for_neighbor_update_with_delay(
        args: &GetStateForNeighborUpdateArgs<'_>,
        delay: u8,
    ) -> BlockStateId {
        args.world
            .schedule_block_tick(args.block, *args.position, delay, TickPriority::Normal);
        args.state_id
    }

    #[must_use]
    pub fn can_fall_through(state: &BlockState, block: &Block) -> bool {
        // The stored liquid flag also covers waterlogged solids. Vanilla's
        // `liquid()` does not treat those blocks as free space.
        state.is_air()
            || block.has_tag(&tag::Block::MINECRAFT_FIRE)
            || (state.is_liquid() && !state.is_waterlogged())
            || state.replaceable()
    }

    #[must_use]
    pub fn can_solidify(state: &BlockState) -> bool {
        state.is_waterlogged()
            || Fluid::from_state_id(state.id)
                .is_some_and(|f| f.has_tag(&tag::Fluid::MINECRAFT_WATER))
    }

    #[must_use]
    pub fn touches_liquid(world: &dyn BlockAccessor, pos: &BlockPos) -> bool {
        let current = world.get_block_state(pos);
        for dir in BlockDirection::all() {
            if dir == BlockDirection::Down && !Self::can_solidify(current) {
                continue;
            }
            let neighbor = world.get_block_state(&pos.offset(dir.to_offset()));
            if Self::can_solidify(neighbor) && !neighbor.is_side_solid(dir.opposite()) {
                return true;
            }
        }
        false
    }

    #[must_use]
    pub fn should_solidify(world: &dyn BlockAccessor, pos: &BlockPos) -> bool {
        Self::can_solidify(world.get_block_state(pos)) || Self::touches_liquid(world, pos)
    }

    /// Vanilla `ConcretePowderBlock.concrete`: the block a powder hardens into.
    #[must_use]
    pub fn concrete_of(block: &Block) -> Option<&'static Block> {
        if !block.has_built_in_tag(&tag::Block::MINECRAFT_CONCRETE_POWDERS) {
            return None;
        }
        Block::from_name(block.name.strip_suffix("_powder")?)
    }
}

impl BlockMetadata for FallingBlock {
    fn ids() -> Box<[BlockId]> {
        [
            BlockId::GRAVEL,
            BlockId::SAND,
            BlockId::RED_SAND,
            BlockId::WHITE_CONCRETE_POWDER,
            BlockId::ORANGE_CONCRETE_POWDER,
            BlockId::MAGENTA_CONCRETE_POWDER,
            BlockId::LIGHT_BLUE_CONCRETE_POWDER,
            BlockId::YELLOW_CONCRETE_POWDER,
            BlockId::LIME_CONCRETE_POWDER,
            BlockId::PINK_CONCRETE_POWDER,
            BlockId::GRAY_CONCRETE_POWDER,
            BlockId::LIGHT_GRAY_CONCRETE_POWDER,
            BlockId::CYAN_CONCRETE_POWDER,
            BlockId::PURPLE_CONCRETE_POWDER,
            BlockId::BLUE_CONCRETE_POWDER,
            BlockId::BROWN_CONCRETE_POWDER,
            BlockId::GREEN_CONCRETE_POWDER,
            BlockId::RED_CONCRETE_POWDER,
            BlockId::BLACK_CONCRETE_POWDER,
        ]
        .into()
    }
}

impl BlockBehaviour for FallingBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        // Vanilla getPlacementState uses shouldSolidify (own position OR neighbors),
        // so powder placed directly into water hardens even without a water neighbor.
        if let Some(concrete) = Self::concrete_of(args.block)
            && Self::should_solidify(args.world, args.position)
        {
            return concrete.default_state.id;
        }
        args.block.default_state.id
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        Self::placed_with_delay(&args, Self::DELAY_AFTER_PLACE);
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        if let Some(concrete) = Self::concrete_of(args.block)
            && Self::touches_liquid(args.world, args.position)
        {
            return concrete.default_state.id;
        }

        Self::get_state_for_neighbor_update_with_delay(&args, Self::DELAY_AFTER_PLACE)
    }

    fn on_scheduled_tick(&self, args: OnScheduledTickArgs<'_>) {
        let (block, state) = args.world.get_block_and_state(&args.position.down());
        if !Self::can_fall_through(state, block) || args.position.0.y < args.world.min_y {
            return;
        }
        let state = args.world.get_block_state(args.position);
        FallingEntity::replace_spawn(args.world, *args.position, state.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::ai::test_support;
    use pumpkin_util::math::vector2::Vector2;
    use pumpkin_world::{chunk::ChunkData, level::TickData, world::BlockFlags};
    use rustc_hash::FxHashSet;

    #[test]
    fn falling_through_liquid_excludes_waterlogged_solids() -> Result<(), Box<dyn std::error::Error>>
    {
        let waterlogged = Block::OAK_SLAB
            .set_waterlogged(Block::OAK_SLAB.default_state.id, true)
            .ok_or("slab cannot be waterlogged")?
            .to_state();
        assert!(FallingBlock::can_fall_through(
            Block::WATER.default_state,
            &Block::WATER
        ));
        assert!(FallingBlock::can_fall_through(
            Block::LAVA.default_state,
            &Block::LAVA
        ));
        assert!(!FallingBlock::can_fall_through(
            waterlogged,
            &Block::OAK_SLAB
        ));
        Ok(())
    }

    #[tokio::test]
    async fn falling_support_removal_waits_two_ticks() -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = test_support::world(&folder);
        let chunk = ChunkData::empty_sync(0, 0);
        world
            .level
            .loaded_chunks
            .insert(Vector2::new(0, 0), chunk.clone());
        test_support::load_entities(&world, Vector2::new(0, 0));
        let active: FxHashSet<_> = std::iter::once(Vector2::new(0, 0)).collect();
        let pos = BlockPos::new(8, 65, 8);
        chunk.set_block_absolute_y(8, 64, 8, Block::STONE.default_state.id);
        world.set_block_state(&pos, Block::SAND.default_state.id, BlockFlags::NOTIFY_ALL);
        let step = || {
            let mut ticks = TickData::default();
            world.level.get_tick_data(&mut ticks, &active, 0);
            ticks.block_ticks
        };
        assert!(step().is_empty());
        let placed = step();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].position, pos);
        FallingBlock.on_scheduled_tick(OnScheduledTickArgs {
            world: &world,
            block: &Block::SAND,
            position: &pos,
            state_id: world.get_block_state_id(&pos),
        });
        assert_eq!(world.get_block(&pos), &Block::SAND);

        world.set_block_state(
            &pos.down(),
            Block::AIR.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        assert!(step().is_empty());
        let due = step();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].position, pos);
        // A restored support prevents the queued fall.
        world.set_block_state(
            &pos.down(),
            Block::STONE.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        FallingBlock.on_scheduled_tick(OnScheduledTickArgs {
            world: &world,
            block: &Block::SAND,
            position: &pos,
            state_id: world.get_block_state_id(&pos),
        });
        assert_eq!(world.get_block(&pos), &Block::SAND);
        assert!(world.entities.load().is_empty());

        // Drain any update scheduled by restoring the support before removing it again.
        step();
        step();
        world.set_block_state(
            &pos.down(),
            Block::AIR.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        assert!(step().is_empty());
        assert_eq!(step().len(), 1);
        FallingBlock.on_scheduled_tick(OnScheduledTickArgs {
            world: &world,
            block: &Block::SAND,
            position: &pos,
            state_id: world.get_block_state_id(&pos),
        });
        assert_eq!(world.get_block(&pos), &Block::AIR);
        assert_eq!(world.entities.load().len(), 1);
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn concrete_powder_hardens_on_neighbor_shape_update()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = test_support::world(&folder);
        let chunk = ChunkData::empty_sync(0, 0);
        world
            .level
            .loaded_chunks
            .insert(Vector2::new(0, 0), chunk.clone());
        let pos = BlockPos::new(8, 65, 8);
        chunk.set_block_absolute_y(8, 64, 8, Block::STONE.default_state.id);
        world.set_block_state(
            &pos,
            Block::WHITE_CONCRETE_POWDER.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        assert_eq!(world.get_block(&pos), &Block::WHITE_CONCRETE_POWDER);
        world.set_block_state(
            &pos.offset(BlockDirection::East.to_offset()),
            Block::WATER.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        assert_eq!(world.get_block(&pos), &Block::WHITE_CONCRETE);
        world.level.shutdown().await;
        Ok(())
    }
}
