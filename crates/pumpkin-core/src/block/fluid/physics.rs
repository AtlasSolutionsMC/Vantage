use crate::world::World;
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, BlockDirection, BlockState, fluid::Fluid, tag};
use pumpkin_util::math::position::BlockPos;

/// Check if a specific block can be replaced by fluid spreading.
#[must_use]
pub fn can_be_replaced(block: &Block) -> bool {
    // Waterloggable blocks and kelp/seagrass/tall seagrass can't be replaced by fluid spreading.
    if block.is_waterloggable()
        || block == &Block::KELP
        || block == &Block::KELP_PLANT
        || block == &Block::SEAGRASS
        || block == &Block::TALL_SEAGRASS
    {
        return false;
    }
    block.has_tag(&tag::Block::MINECRAFT_WASHED_AWAY_BY_FLUIDS)
}

/// Whether the target can accept this fluid without replacing a waterloggable block.
pub fn can_hold_fluid(world: &World, pos: &BlockPos, fluid: &Fluid) -> bool {
    // Paper does not load neighboring chunks to spread fluid.
    let Some(state) = world.get_block_state_id_if_loaded(pos) else {
        return false;
    };
    let block = Block::from_state_id(state);
    let (existing_fluid, existing_state) = Fluid::fluid_state_of(state);
    if existing_fluid.matches_type(fluid) && existing_state.is_source {
        return false;
    }
    if block.is_waterloggable() {
        return fluid.matches_type(&Fluid::WATER) && !block.is_waterlogged(state);
    }
    block == &Block::WATER || block == &Block::LAVA || can_be_replaced(block)
}

/// Whether the fluid already at the destination permits an incoming flow.
/// This is the destination fluid's `canBeReplacedWith`, called after the
/// block and collision checks.
pub fn can_replace_fluid(
    world: &World,
    pos: &BlockPos,
    incoming: &Fluid,
    direction: BlockDirection,
) -> bool {
    let (existing, state) = Fluid::fluid_state_of(world.get_block_state_id(pos));
    if state.is_empty {
        return true;
    }
    if existing.matches_type(&Fluid::WATER) {
        return direction == BlockDirection::Down && !incoming.matches_type(&Fluid::WATER);
    }
    if existing.matches_type(&Fluid::LAVA) && incoming.matches_type(&Fluid::WATER) {
        // Lava's height is one when another lava block is above it.
        return world.get_fluid_height(pos, existing, &state) >= 4.0 / 9.0;
    }
    false
}

/// A same-fluid block below also counts as a hole for horizontal flow decisions.
pub fn is_water_hole(world: &World, pos: &BlockPos, fluid: &Fluid) -> bool {
    let below = pos.down();
    can_pass_through_wall(world, pos, BlockDirection::Down)
        && (world.get_fluid(&below).matches_type(fluid) || can_hold_fluid(world, &below, fluid))
}

/// Vanilla `FlowingFluid.canPassThroughWall` joins the two collision faces.
pub fn can_pass_through_wall(world: &World, pos: &BlockPos, direction: BlockDirection) -> bool {
    let next = pos.offset(direction.to_offset());
    let from = world.get_block_state(pos);
    let to = world.get_block_state(&next);
    if from.is_full_cube() || to.is_full_cube() {
        return false;
    }
    if from.collision_shapes.is_empty() && to.collision_shapes.is_empty() {
        return true;
    }
    let axis = direction.to_axis().into();
    let target_faces = to.get_block_collision_shapes_at(&next).map(|mut shape| {
        // Reflect the target's opposite face onto the source's outward face.
        let min = shape.min.get_axis(axis);
        let max = shape.max.get_axis(axis);
        shape.min.set_axis(axis, 1.0 - max);
        shape.max.set_axis(axis, 1.0 - min);
        shape
    });
    !BlockState::collision_shape_is_face_full(
        from.get_block_collision_shapes_at(pos).chain(target_faces),
        direction,
    )
}

#[cfg(test)]
mod tests {
    use pumpkin_data::{
        Block, BlockDirection,
        block_properties::{SlabType, WaterLikeProperties, WhiteWoolSlabLikeProperties},
        dimension::Dimension,
        fluid::{Falling, FlowingFluidProperties, Fluid, Level},
    };
    use pumpkin_util::math::position::BlockPos;
    use pumpkin_world::chunk::ChunkData;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    };

    use super::{can_pass_through_wall, can_replace_fluid};
    use crate::{
        block::fluid::{
            FluidBehaviour, flowing_trait::FlowingFluid, lava::FlowingLava, water::FlowingWater,
        },
        plugin::{
            BoxFuture, EventRwHandler,
            api::events::{
                EventPriority,
                block::{
                    block_break::BlockBreakEvent, block_from_to::BlockFromToEvent,
                    fluid_level_change::FluidLevelChangeEvent,
                },
            },
        },
        server::Server,
    };
    use pumpkin_util::random::legacy_rand::LegacyRand;

    struct CancelFlow {
        from: BlockPos,
        to: BlockPos,
        calls: AtomicUsize,
    }

    struct CancelBreak {
        pos: BlockPos,
        calls: AtomicUsize,
    }

    struct ChangeFluid {
        cancel: BlockPos,
        replace: BlockPos,
        calls: AtomicUsize,
    }

    impl EventRwHandler<FluidLevelChangeEvent> for ChangeFluid {
        fn handle<'a>(
            &'a self,
            _server: &'a Arc<Server>,
            event: &'a mut FluidLevelChangeEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                if event.block_pos == self.cancel || event.block_pos == self.replace {
                    assert_eq!(event.new_state_id, Block::AIR.default_state.id);
                    self.calls.fetch_add(1, SeqCst);
                    if event.block_pos == self.cancel {
                        event.cancelled = true;
                    } else {
                        event.new_state_id = Block::STONE.default_state.id;
                    }
                }
            })
        }
    }

    impl EventRwHandler<BlockBreakEvent> for CancelBreak {
        fn handle<'a>(
            &'a self,
            _server: &'a Arc<Server>,
            event: &'a mut BlockBreakEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                if event.block_position == self.pos {
                    self.calls.fetch_add(1, SeqCst);
                    event.cancelled = true;
                }
            })
        }
    }

    impl EventRwHandler<BlockFromToEvent> for CancelFlow {
        fn handle<'a>(
            &'a self,
            _server: &'a Arc<Server>,
            event: &'a mut BlockFromToEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                if event.to_pos == self.to {
                    assert_eq!(event.from_pos, self.from);
                    self.calls.fetch_add(1, SeqCst);
                    event.cancelled = true;
                }
            })
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancelled_redstone_break_prevents_water_from_overwriting_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = crate::entity::ai::test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let wire = BlockPos::new(8, 64, 8);
        let chunk = ChunkData::empty_sync(0, 0);
        for (pos, state) in [
            (wire.down(), Block::STONE.default_state.id),
            (wire, Block::REDSTONE_WIRE.default_state.id),
            (wire.up(), Block::WATER.default_state.id),
        ] {
            chunk.set_block_absolute_y(pos.0.x as usize, pos.0.y, pos.0.z as usize, state);
        }
        world
            .level
            .loaded_chunks
            .insert(wire.chunk_position(), chunk);
        let listener = Arc::new(CancelBreak {
            pos: wire,
            calls: AtomicUsize::new(0),
        });
        server
            .plugin_manager
            .register_blocking::<BlockBreakEvent, _>(listener.clone(), EventPriority::Normal, None);
        FlowingWater.on_scheduled_tick(&world, &Fluid::WATER, &wire.up());
        assert_eq!(listener.calls.load(SeqCst), 1);
        assert_eq!(
            world.get_block_state_id(&wire),
            Block::REDSTONE_WIRE.default_state.id
        );
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn fluid_level_change_can_be_cancelled_or_replaced()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = crate::entity::ai::test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let cancel = BlockPos::new(4, 64, 4);
        let replace = BlockPos::new(12, 64, 12);
        let flowing = WaterLikeProperties { level: 1 }.to_state_id(&Block::WATER);
        let chunk = ChunkData::empty_sync(0, 0);
        for pos in [cancel, replace] {
            chunk.set_block_absolute_y(pos.0.x as usize, pos.0.y, pos.0.z as usize, flowing);
        }
        world
            .level
            .loaded_chunks
            .insert(cancel.chunk_position(), chunk);
        let listener = Arc::new(ChangeFluid {
            cancel,
            replace,
            calls: AtomicUsize::new(0),
        });
        server
            .plugin_manager
            .register_blocking::<FluidLevelChangeEvent, _>(
                listener.clone(),
                EventPriority::Normal,
                None,
            );
        for pos in [cancel, replace] {
            FlowingWater.on_scheduled_tick(&world, &Fluid::WATER, &pos);
        }
        assert_eq!(listener.calls.load(SeqCst), 2);
        assert_eq!(world.get_block_state_id(&cancel), flowing);
        assert_eq!(
            world.get_block_state_id(&replace),
            Block::STONE.default_state.id
        );
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn existing_fluid_controls_replacement_direction_and_height()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = crate::entity::ai::test_support::world(&folder);
        let chunk = ChunkData::empty_sync(0, 0);
        let water = BlockPos::new(4, 64, 4);
        let shallow_lava = BlockPos::new(8, 64, 4);
        let deep_lava = BlockPos::new(12, 64, 4);
        let lava = |level| WaterLikeProperties { level }.to_state_id(&Block::LAVA);
        for (pos, state) in [
            (water, Block::WATER.default_state.id),
            (shallow_lava, lava(5)),
            (deep_lava, lava(4)),
        ] {
            chunk.set_block_absolute_y(pos.0.x as usize, pos.0.y, pos.0.z as usize, state);
        }
        world
            .level
            .loaded_chunks
            .insert(water.chunk_position(), chunk);
        assert!(!can_replace_fluid(
            &world,
            &water,
            &Fluid::LAVA,
            BlockDirection::East
        ));
        assert!(can_replace_fluid(
            &world,
            &water,
            &Fluid::LAVA,
            BlockDirection::Down
        ));
        assert!(!can_replace_fluid(
            &world,
            &water,
            &Fluid::WATER,
            BlockDirection::Down
        ));
        assert!(!can_replace_fluid(
            &world,
            &shallow_lava,
            &Fluid::WATER,
            BlockDirection::East
        ));
        assert!(can_replace_fluid(
            &world,
            &deep_lava,
            &Fluid::WATER,
            BlockDirection::East
        ));
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn falling_water_above_a_source_does_not_spread_sideways()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = crate::entity::ai::test_support::world(&folder);
        let chunk = ChunkData::empty_sync(0, 0);
        let column = BlockPos::new(8, 64, 8);
        let falling = WaterLikeProperties { level: 8 }.to_state_id(&Block::WATER);
        for (pos, state) in [
            (column.down(), Block::STONE.default_state.id),
            (column, Block::WATER.default_state.id),
            (column.up(), falling),
            (column.up().up(), Block::WATER.default_state.id),
        ] {
            chunk.set_block_absolute_y(pos.0.x as usize, pos.0.y, pos.0.z as usize, state);
        }
        world
            .level
            .loaded_chunks
            .insert(column.chunk_position(), chunk);
        FlowingWater.on_scheduled_tick(&world, &Fluid::WATER, &column.up());
        assert_eq!(
            world.get_block_state_id(&column),
            Block::WATER.default_state.id
        );
        for direction in BlockDirection::horizontal() {
            let neighbor = column.up().offset(direction.to_offset());
            assert_eq!(
                world.get_block_state_id(&neighbor),
                Block::AIR.default_state.id
            );
        }
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn lava_reinforcement_uses_the_randomized_spread_delay()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = crate::entity::ai::test_support::world(&folder);
        let chunk = ChunkData::empty_sync(0, 0);
        let pos = BlockPos::new(8, 64, 8);
        chunk.set_block_absolute_y(
            8,
            64,
            8,
            WaterLikeProperties { level: 5 }.to_state_id(&Block::LAVA),
        );
        world
            .level
            .loaded_chunks
            .insert(pos.chunk_position(), chunk);
        let stronger = FlowingFluidProperties {
            level: Level::L4,
            falling: Falling::False,
        };
        let delay = FlowingLava.get_flow_speed(&world);
        *world.random.lock().unwrap() = LegacyRand::from_seed(0);
        assert_eq!(
            FlowingLava.get_spread_delay(&world, &pos, stronger),
            delay * 4
        );
        *world.random.lock().unwrap() = LegacyRand::from_seed(100_000_000);
        assert_eq!(FlowingLava.get_spread_delay(&world, &pos, stronger), delay);
        let falling = FlowingFluidProperties {
            falling: Falling::True,
            ..stronger
        };
        assert_eq!(FlowingLava.get_spread_delay(&world, &pos, falling), delay);
        assert_eq!(
            FlowingWater.get_spread_delay(&world, &pos, stronger),
            FlowingWater.get_flow_speed(&world)
        );
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancelled_flow_leaves_the_waterloggable_target_unchanged()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = crate::entity::ai::test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let target = BlockPos::new(8, 64, 8);
        let source = target.up();
        let water = BlockPos::new(12, 64, 12);
        let lava = water.up();
        let chunk = ChunkData::empty_sync(0, 0);
        chunk.set_block_absolute_y(8, 64, 8, Block::OAK_SLAB.default_state.id);
        chunk.set_block_absolute_y(8, 65, 8, Block::WATER.default_state.id);
        chunk.set_block_absolute_y(12, 64, 12, Block::WATER.default_state.id);
        chunk.set_block_absolute_y(12, 65, 12, Block::LAVA.default_state.id);
        world
            .level
            .loaded_chunks
            .insert(target.chunk_position(), chunk);
        let listener = Arc::new(CancelFlow {
            from: source,
            to: target,
            calls: AtomicUsize::new(0),
        });
        server
            .plugin_manager
            .register_blocking::<BlockFromToEvent, _>(
                listener.clone(),
                EventPriority::Normal,
                None,
            );
        let lava_listener = Arc::new(CancelFlow {
            from: lava,
            to: water,
            calls: AtomicUsize::new(0),
        });
        server
            .plugin_manager
            .register_blocking::<BlockFromToEvent, _>(
                lava_listener.clone(),
                EventPriority::Normal,
                None,
            );
        FlowingWater.on_scheduled_tick(&world, &Fluid::WATER, &source);
        assert_eq!(listener.calls.load(SeqCst), 1);
        assert_eq!(
            world.get_block_state_id(&target),
            Block::OAK_SLAB.default_state.id
        );
        assert!(!world.is_fluid_tick_scheduled(&target, &Fluid::WATER));
        FlowingLava.on_scheduled_tick(&world, &Fluid::LAVA, &lava);
        assert_eq!(lava_listener.calls.load(SeqCst), 1);
        assert_eq!(
            world.get_block_state_id(&water),
            Block::WATER.default_state.id
        );
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn flowing_water_respects_collision_faces_and_waterlogs_redstone()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = crate::entity::ai::test_support::world(&folder);
        let chunk = ChunkData::empty_sync(0, 0);
        let bottom = BlockPos::new(4, 64, 4);
        let top = BlockPos::new(10, 64, 10);
        let rail = BlockPos::new(8, 64, 5);
        let bottom_slab = WhiteWoolSlabLikeProperties::default(&Block::OAK_SLAB);
        let mut top_slab = bottom_slab;
        top_slab.r#type = SlabType::Top;
        let mut wet_bottom = bottom_slab;
        wet_bottom.waterlogged = true;
        for (pos, state) in [
            (bottom, bottom_slab.to_state_id(&Block::OAK_SLAB)),
            (bottom.up(), Block::WATER.default_state.id),
            (top, top_slab.to_state_id(&Block::OAK_SLAB)),
            (top.up(), Block::WATER.default_state.id),
            (rail.down(), Block::STONE.default_state.id),
            (rail, Block::POWERED_RAIL.default_state.id),
            (rail.west(), Block::WATER.default_state.id),
            (rail.west().down(), Block::STONE.default_state.id),
            (rail.west().north(), Block::STONE.default_state.id),
            (rail.west().south(), Block::STONE.default_state.id),
            (rail.west().west(), Block::STONE.default_state.id),
            (
                BlockPos::new(4, 70, 4),
                wet_bottom.to_state_id(&Block::OAK_SLAB),
            ),
            (
                BlockPos::new(5, 70, 4),
                top_slab.to_state_id(&Block::OAK_SLAB),
            ),
            (BlockPos::new(4, 69, 4), Block::WATER.default_state.id),
        ] {
            chunk.set_block_absolute_y(pos.0.x as usize, pos.0.y, pos.0.z as usize, state);
        }
        world
            .level
            .loaded_chunks
            .insert(bottom.chunk_position(), chunk);
        FlowingWater.on_scheduled_tick(&world, &Fluid::WATER, &bottom.up());
        FlowingWater.on_scheduled_tick(&world, &Fluid::WATER, &top.up());
        FlowingWater.on_scheduled_tick(&world, &Fluid::WATER, &rail.west());
        assert!(world.get_block_state_id(&bottom).is_waterlogged());
        assert!(!world.get_block_state_id(&top).is_waterlogged());
        assert_eq!(world.get_block(&rail), &Block::POWERED_RAIL);
        assert!(world.get_block_state_id(&rail).is_waterlogged());
        assert!(world.is_fluid_tick_scheduled(&rail, &Fluid::WATER));
        let joined = BlockPos::new(4, 70, 4);
        assert!(
            !can_pass_through_wall(&world, &joined, BlockDirection::East),
            "two half faces seal the edge"
        );
        assert!(
            !can_pass_through_wall(&world, &joined, BlockDirection::Down),
            "a bottom slab seals its underside"
        );
        world.level.shutdown().await;
        Ok(())
    }
}
