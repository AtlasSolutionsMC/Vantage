use std::sync::Arc;

use pumpkin_data::BlockStateId;
use pumpkin_data::block_properties::{
    EastRedstone, HorizontalFacing, NorthRedstone, ObserverLikeProperties,
    RedstoneWireLikeProperties, RepeaterLikeProperties, SouthRedstone, WestRedstone,
};
use pumpkin_data::block_rotation::{Mirror, Rotation};
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, BlockDirection, BlockState, HorizontalFacingExt};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::world::{BlockAccessor, BlockFlags};

use crate::block::registry::BlockActionResult;
use crate::block::{
    BlockBehaviour, CanPlaceAtArgs, EmitsRedstonePowerArgs, GetRedstonePowerArgs,
    GetStateForNeighborUpdateArgs, NormalUseArgs, OnNeighborUpdateArgs, OnPlaceArgs,
    OnStateReplacedArgs, PlacedArgs, PrepareArgs,
};
use crate::world::World;

use super::get_redstone_power_no_dust;

type RedstoneWireProperties = RedstoneWireLikeProperties;

#[pumpkin_block("minecraft:redstone_wire")]
pub struct RedstoneWireBlock;

impl BlockBehaviour for RedstoneWireBlock {
    fn can_place_at(&self, args: CanPlaceAtArgs<'_>) -> bool {
        can_survive(args.block_accessor, args.position)
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let initial_state = make_cross(0);
        let wire = get_connection_state(args.world, initial_state, args.position);
        wire.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        update_power_strength(args.world, args.position);

        for direction in [BlockDirection::Up, BlockDirection::Down] {
            let neighbor_pos = args.position.offset(direction.to_offset());
            update_neighbors_at(args.world, &neighbor_pos, &Block::REDSTONE_WIRE);
        }

        update_neighbors_of_neighboring_wires(args.world, args.position);
    }

    fn on_state_replaced(&self, args: OnStateReplacedArgs<'_>) {
        if !args.moved {
            for direction in BlockDirection::all() {
                let neighbor_pos = args.position.offset(direction.to_offset());
                update_neighbors_at(args.world, &neighbor_pos, &Block::REDSTONE_WIRE);
            }

            update_power_strength(args.world, args.position);
            update_neighbors_of_neighboring_wires(args.world, args.position);
        }
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        if args.direction == BlockDirection::Down {
            let (below_block, below_state) = args.world.get_block_and_state(args.neighbor_position);
            if !can_survive_on(below_block, below_state) {
                return Block::AIR.default_state.id;
            }
            return args.state_id;
        }

        let wire = RedstoneWireProperties::from_state_id(args.state_id);

        if args.direction == BlockDirection::Up {
            let new_wire = get_connection_state(args.world, wire, args.position);
            return new_wire.to_state_id(args.block);
        }

        let can_connect_up = !args
            .world
            .get_block_state(&args.position.up())
            .is_solid_block();
        let side_connection =
            get_connecting_side(args.world, args.position, args.direction, can_connect_up);

        let Some(horizontal) = args.direction.to_horizontal_facing() else {
            return args.state_id;
        };

        let current_side = get_side_connection(wire, horizontal);
        let is_connected_same = side_connection.is_connected() == current_side.is_connected();

        if is_connected_same && !is_cross(wire) {
            let mut new_wire = wire;
            set_side_connection(&mut new_wire, horizontal, side_connection);
            new_wire.to_state_id(args.block)
        } else {
            let mut cross = make_cross(wire.power);
            set_side_connection(&mut cross, horizontal, side_connection);
            let new_wire = get_connection_state(args.world, cross, args.position);
            new_wire.to_state_id(args.block)
        }
    }

    fn prepare(&self, args: PrepareArgs<'_>) {
        let wire = RedstoneWireProperties::from_state_id(args.state_id);

        for direction in BlockDirection::horizontal() {
            if is_side_connected_prop(wire, direction) {
                let dir_block_pos = args.position.offset(direction.to_offset());
                if args.world.get_block(&dir_block_pos) != &Block::REDSTONE_WIRE {
                    let down_pos = dir_block_pos.down();
                    if args.world.get_block(&down_pos) == &Block::REDSTONE_WIRE {
                        args.world.replace_with_state_for_neighbor_update(
                            &down_pos,
                            direction.opposite().to_block_direction(),
                            args.flags,
                        );
                    }

                    let up_pos = dir_block_pos.up();
                    if args.world.get_block(&up_pos) == &Block::REDSTONE_WIRE {
                        args.world.replace_with_state_for_neighbor_update(
                            &up_pos,
                            direction.opposite().to_block_direction(),
                            args.flags,
                        );
                    }
                }
            }
        }
    }

    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        if !args.player.may_build() {
            return BlockActionResult::Pass;
        }
        let state = args.world.get_block_state(args.position);
        let wire = RedstoneWireProperties::from_state_id(state.id);

        if is_cross(wire) || is_dot(wire) {
            let mut new_wire = if is_cross(wire) {
                RedstoneWireProperties::default(&Block::REDSTONE_WIRE)
            } else {
                make_cross(wire.power)
            };
            new_wire.power = wire.power;
            new_wire = get_connection_state(args.world, new_wire, args.position);

            if wire != new_wire {
                args.world.set_block_state(
                    args.position,
                    new_wire.to_state_id(&Block::REDSTONE_WIRE),
                    BlockFlags::NOTIFY_ALL,
                );

                for direction in BlockDirection::horizontal() {
                    let relative_pos = args.position.offset(direction.to_offset());
                    let old_connected = is_side_connected_prop(wire, direction);
                    let new_connected = is_side_connected_prop(new_wire, direction);

                    if old_connected != new_connected
                        && args.world.get_block_state(&relative_pos).is_solid_block()
                    {
                        args.world.update_neighbors(
                            &relative_pos,
                            Some(direction.opposite().to_block_direction()),
                        );
                    }
                }

                return BlockActionResult::Success;
            }
        }

        BlockActionResult::Pass
    }

    fn on_neighbor_update(&self, args: OnNeighborUpdateArgs<'_>) {
        if can_survive(args.world.as_ref(), args.position) {
            update_power_strength(args.world, args.position);
        } else {
            args.world
                .break_block(args.position, None, BlockFlags::NOTIFY_ALL);
        }
    }

    fn emits_redstone_power(&self, _args: EmitsRedstonePowerArgs<'_>) -> bool {
        true
    }

    fn get_weak_redstone_power(&self, args: GetRedstonePowerArgs<'_>) -> u8 {
        let wire = RedstoneWireProperties::from_state_id(args.state.id);
        if wire.power == 0 || args.direction == BlockDirection::Down {
            return 0;
        }
        if args.direction == BlockDirection::Up {
            return wire.power;
        }
        let wire = get_connection_state(args.world, wire, args.position);
        if let Some(horizontal) = args.direction.opposite().to_horizontal_facing()
            && is_side_connected_prop(wire, horizontal)
        {
            return wire.power;
        }
        0
    }

    fn get_strong_redstone_power(&self, args: GetRedstonePowerArgs<'_>) -> u8 {
        self.get_weak_redstone_power(args)
    }

    fn rotate(
        &self,
        block: &Block,
        state_id: BlockStateId,
        rotation: Rotation,
    ) -> &'static BlockState {
        let wire = RedstoneWireProperties::from_state_id(state_id);
        let new_wire = match rotation {
            Rotation::Rotate180 => RedstoneWireProperties {
                north: wire.south.to_wire_connection().to_north(),
                east: wire.west.to_wire_connection().to_east(),
                south: wire.north.to_wire_connection().to_south(),
                west: wire.east.to_wire_connection().to_west(),
                power: wire.power,
            },
            Rotation::CounterClockwise90 => RedstoneWireProperties {
                north: wire.east.to_wire_connection().to_north(),
                east: wire.south.to_wire_connection().to_east(),
                south: wire.west.to_wire_connection().to_south(),
                west: wire.north.to_wire_connection().to_west(),
                power: wire.power,
            },
            Rotation::Clockwise90 => RedstoneWireProperties {
                north: wire.west.to_wire_connection().to_north(),
                east: wire.north.to_wire_connection().to_east(),
                south: wire.east.to_wire_connection().to_south(),
                west: wire.south.to_wire_connection().to_west(),
                power: wire.power,
            },
            Rotation::None => wire,
        };
        BlockState::from_id(new_wire.to_state_id(block))
    }

    fn mirror(&self, block: &Block, state_id: BlockStateId, mirror: Mirror) -> &'static BlockState {
        let wire = RedstoneWireProperties::from_state_id(state_id);
        let new_wire = match mirror {
            Mirror::LeftRight => RedstoneWireProperties {
                north: wire.south.to_wire_connection().to_north(),
                south: wire.north.to_wire_connection().to_south(),
                east: wire.east,
                west: wire.west,
                power: wire.power,
            },
            Mirror::FrontBack => RedstoneWireProperties {
                north: wire.north,
                south: wire.south,
                east: wire.west.to_wire_connection().to_east(),
                west: wire.east.to_wire_connection().to_west(),
                power: wire.power,
            },
            Mirror::None => wire,
        };
        BlockState::from_id(new_wire.to_state_id(block))
    }
}

// ---------------------------------------------------------------------------
// Evaluator Logic (matching DefaultRedstoneWireEvaluator)
// ---------------------------------------------------------------------------

pub fn update_power_strength(world: &Arc<World>, pos: &BlockPos) {
    let (block, state) = world.get_block_and_state(pos);
    if block != &Block::REDSTONE_WIRE {
        return;
    }

    let mut wire = RedstoneWireProperties::from_state_id(state.id);
    let target_strength = calculate_target_strength(world, pos);

    if wire.power != target_strength {
        wire.power = target_strength;
        let new_state_id = wire.to_state_id(&Block::REDSTONE_WIRE);

        world.set_block_state(pos, new_state_id, BlockFlags::NOTIFY_LISTENERS);

        for block_pos in wire_update_positions(*pos) {
            update_neighbors_at(world, &block_pos, &Block::REDSTONE_WIRE);
        }
    }
}

// The default Java evaluator iterates a HashSet of the origin and its six
// neighbors. Its initial table has 16 buckets and seven entries never resize it.
fn wire_update_positions(pos: BlockPos) -> [BlockPos; 7] {
    let mut positions = [pos; 7];
    for (index, direction) in BlockDirection::all().into_iter().enumerate() {
        positions[index + 1] = pos.offset(direction.to_offset());
    }
    positions.sort_by_key(|position| {
        let p = position.0;
        let hash =
            p.y.wrapping_add(p.z.wrapping_mul(31))
                .wrapping_mul(31)
                .wrapping_add(p.x) as u32;
        (hash ^ (hash >> 16)) & 15
    });
    positions
}

fn calculate_target_strength(world: &World, pos: &BlockPos) -> u8 {
    let block_signal = get_block_signal(world, pos);
    if block_signal == 15 {
        return 15;
    }
    let wire_signal = get_incoming_wire_signal(world, pos);
    block_signal.max(wire_signal)
}

fn get_block_signal(world: &World, pos: &BlockPos) -> u8 {
    let mut max_signal = 0;
    for side in BlockDirection::all() {
        let neighbor_pos = pos.offset(side.to_offset());
        let (neighbor_block, neighbor_state) = world.get_block_and_state(&neighbor_pos);
        let signal =
            get_redstone_power_no_dust(neighbor_block, neighbor_state, world, neighbor_pos, side);
        if signal == 15 {
            return 15;
        }
        max_signal = max_signal.max(signal);
    }
    max_signal
}

fn get_incoming_wire_signal(world: &World, pos: &BlockPos) -> u8 {
    let mut max_wire_signal = 0;
    let up_pos = pos.up();
    let is_up_conductor = world.get_block_state(&up_pos).is_solid_block();

    for direction in BlockDirection::horizontal() {
        let neighbor_pos = pos.offset(direction.to_offset());
        let (neighbor_block, neighbor_state) = world.get_block_and_state(&neighbor_pos);

        // Same level
        if neighbor_block == &Block::REDSTONE_WIRE {
            let wire = RedstoneWireProperties::from_state_id(neighbor_state.id);
            max_wire_signal = max_wire_signal.max(wire.power);
        }

        // Wire UP: if pos.up() is not a solid conductor, and neighbor is a solid conductor
        if !is_up_conductor && neighbor_state.is_solid_block() {
            let neighbor_up_pos = neighbor_pos.up();
            let (up_block, up_state) = world.get_block_and_state(&neighbor_up_pos);
            if up_block == &Block::REDSTONE_WIRE {
                let wire = RedstoneWireProperties::from_state_id(up_state.id);
                max_wire_signal = max_wire_signal.max(wire.power);
            }
        } else if !neighbor_state.is_solid_block() {
            // Wire DOWN: if neighbor is not a solid conductor
            let neighbor_down_pos = neighbor_pos.down();
            let (down_block, down_state) = world.get_block_and_state(&neighbor_down_pos);
            if down_block == &Block::REDSTONE_WIRE {
                let wire = RedstoneWireProperties::from_state_id(down_state.id);
                max_wire_signal = max_wire_signal.max(wire.power);
            }
        }
    }

    max_wire_signal.saturating_sub(1)
}

pub fn update_neighbors_at(world: &Arc<World>, pos: &BlockPos, source_block: &Block) {
    world.update_block_neighbors_at(pos, source_block, None);
}

fn check_corner_change_at(world: &Arc<World>, pos: &BlockPos) {
    if world.get_block(pos) == &Block::REDSTONE_WIRE {
        update_neighbors_at(world, pos, &Block::REDSTONE_WIRE);
        for direction in BlockDirection::all() {
            let neighbor_pos = pos.offset(direction.to_offset());
            update_neighbors_at(world, &neighbor_pos, &Block::REDSTONE_WIRE);
        }
    }
}

fn update_neighbors_of_neighboring_wires(world: &Arc<World>, pos: &BlockPos) {
    const HORIZONTAL: [BlockDirection; 4] = [
        BlockDirection::North,
        BlockDirection::East,
        BlockDirection::South,
        BlockDirection::West,
    ];
    for direction in HORIZONTAL {
        let neighbor_pos = pos.offset(direction.to_offset());
        check_corner_change_at(world, &neighbor_pos);
    }

    for direction in HORIZONTAL {
        let target = pos.offset(direction.to_offset());
        if world.get_block_state(&target).is_solid_block() {
            check_corner_change_at(world, &target.up());
        } else {
            check_corner_change_at(world, &target.down());
        }
    }
}

// ---------------------------------------------------------------------------
// Connection & Shape Helper Functions
// ---------------------------------------------------------------------------

pub fn get_connection_state(
    world: &World,
    state: RedstoneWireProperties,
    pos: &BlockPos,
) -> RedstoneWireProperties {
    let was_dot = is_dot(state);
    let mut default_state = RedstoneWireProperties::default(&Block::REDSTONE_WIRE);
    default_state.power = state.power;

    let mut new_state = get_missing_connections(world, default_state, pos);
    if was_dot && is_dot(new_state) {
        return new_state;
    }

    let north = new_state.north.to_wire_connection().is_connected();
    let south = new_state.south.to_wire_connection().is_connected();
    let east = new_state.east.to_wire_connection().is_connected();
    let west = new_state.west.to_wire_connection().is_connected();

    let north_south_empty = !north && !south;
    let east_west_empty = !east && !west;

    if !west && north_south_empty {
        new_state.west = WestRedstone::Side;
    }
    if !east && north_south_empty {
        new_state.east = EastRedstone::Side;
    }
    if !north && east_west_empty {
        new_state.north = NorthRedstone::Side;
    }
    if !south && east_west_empty {
        new_state.south = SouthRedstone::Side;
    }

    new_state
}

fn get_missing_connections(
    world: &World,
    mut state: RedstoneWireProperties,
    pos: &BlockPos,
) -> RedstoneWireProperties {
    let can_connect_up = !world.get_block_state(&pos.up()).is_solid_block();

    for direction in BlockDirection::horizontal() {
        if !is_side_connected_prop(state, direction) {
            let side_connection =
                get_connecting_side(world, pos, direction.to_block_direction(), can_connect_up);
            set_side_connection(&mut state, direction, side_connection);
        }
    }

    state
}

fn get_connecting_side(
    world: &World,
    pos: &BlockPos,
    direction: BlockDirection,
    can_connect_up: bool,
) -> WireConnection {
    let relative_pos = pos.offset(direction.to_offset());
    let (relative_block, relative_state) = world.get_block_and_state(&relative_pos);

    if can_connect_up {
        let is_placeable_above =
            is_trapdoor(relative_block) || can_survive_on(relative_block, relative_state);
        let (above_block, above_state) = world.get_block_and_state(&relative_pos.up());
        if is_placeable_above && should_connect_to(world, above_block, above_state, None) {
            if relative_state.is_side_solid(direction.opposite()) {
                return WireConnection::Up;
            }
            return WireConnection::Side;
        }
    }

    let connects_to_relative =
        should_connect_to(world, relative_block, relative_state, Some(direction));
    let (below_block, below_state) = world.get_block_and_state(&relative_pos.down());
    let connects_to_below = should_connect_to(world, below_block, below_state, None);

    if !connects_to_relative && (relative_state.is_solid_block() || !connects_to_below) {
        WireConnection::None
    } else {
        WireConnection::Side
    }
}

fn should_connect_to(
    world: &World,
    block: &Block,
    state: &BlockState,
    direction: Option<BlockDirection>,
) -> bool {
    if block == &Block::REDSTONE_WIRE {
        return true;
    }
    if block == &Block::REPEATER {
        let repeater_props = RepeaterLikeProperties::from_state_id(state.id);
        let repeater_facing = repeater_props.facing.to_block_direction();
        return direction
            .is_some_and(|dir| repeater_facing == dir || repeater_facing == dir.opposite());
    }
    if block == &Block::OBSERVER {
        let observer_props = ObserverLikeProperties::from_state_id(state.id);
        let observer_facing = observer_props.facing;
        return direction.is_some_and(|dir| dir.to_facing() == observer_facing);
    }
    direction.is_some_and(|dir| world.block_registry.emits_redstone_power(block, state, dir))
}

fn is_trapdoor(block: &Block) -> bool {
    block.has_tag(&pumpkin_data::tag::Block::MINECRAFT_TRAPDOORS)
}

fn can_survive(world: &dyn BlockAccessor, pos: &BlockPos) -> bool {
    let below = pos.down();
    let (below_block, below_state) = world.get_block_and_state(&below);
    can_survive_on(below_block, below_state)
}

fn can_survive_on(relative_block: &Block, relative_state: &BlockState) -> bool {
    relative_state.is_side_solid(BlockDirection::Up) || relative_block == &Block::HOPPER
}

#[must_use]
pub fn is_dot(wire: RedstoneWireProperties) -> bool {
    !wire.north.to_wire_connection().is_connected()
        && !wire.south.to_wire_connection().is_connected()
        && !wire.east.to_wire_connection().is_connected()
        && !wire.west.to_wire_connection().is_connected()
}

#[must_use]
pub fn is_cross(wire: RedstoneWireProperties) -> bool {
    wire.north.to_wire_connection().is_connected()
        && wire.south.to_wire_connection().is_connected()
        && wire.east.to_wire_connection().is_connected()
        && wire.west.to_wire_connection().is_connected()
}

#[must_use]
pub const fn make_cross(power: u8) -> RedstoneWireProperties {
    RedstoneWireProperties {
        north: NorthRedstone::Side,
        south: SouthRedstone::Side,
        east: EastRedstone::Side,
        west: WestRedstone::Side,
        power,
    }
}

fn get_side_connection(
    wire: RedstoneWireProperties,
    direction: HorizontalFacing,
) -> WireConnection {
    match direction {
        HorizontalFacing::North => wire.north.to_wire_connection(),
        HorizontalFacing::South => wire.south.to_wire_connection(),
        HorizontalFacing::East => wire.east.to_wire_connection(),
        HorizontalFacing::West => wire.west.to_wire_connection(),
    }
}

const fn set_side_connection(
    wire: &mut RedstoneWireProperties,
    direction: HorizontalFacing,
    connection: WireConnection,
) {
    match direction {
        HorizontalFacing::North => wire.north = connection.to_north(),
        HorizontalFacing::South => wire.south = connection.to_south(),
        HorizontalFacing::East => wire.east = connection.to_east(),
        HorizontalFacing::West => wire.west = connection.to_west(),
    }
}

fn is_side_connected_prop(wire: RedstoneWireProperties, direction: HorizontalFacing) -> bool {
    get_side_connection(wire, direction).is_connected()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireConnection {
    Up,
    Side,
    None,
}

impl WireConnection {
    #[must_use]
    pub const fn is_connected(self) -> bool {
        !matches!(self, Self::None)
    }

    #[must_use]
    pub const fn to_north(self) -> NorthRedstone {
        match self {
            Self::Up => NorthRedstone::Up,
            Self::Side => NorthRedstone::Side,
            Self::None => NorthRedstone::None,
        }
    }

    #[must_use]
    pub const fn to_south(self) -> SouthRedstone {
        match self {
            Self::Up => SouthRedstone::Up,
            Self::Side => SouthRedstone::Side,
            Self::None => SouthRedstone::None,
        }
    }

    #[must_use]
    pub const fn to_east(self) -> EastRedstone {
        match self {
            Self::Up => EastRedstone::Up,
            Self::Side => EastRedstone::Side,
            Self::None => EastRedstone::None,
        }
    }

    #[must_use]
    pub const fn to_west(self) -> WestRedstone {
        match self {
            Self::Up => WestRedstone::Up,
            Self::Side => WestRedstone::Side,
            Self::None => WestRedstone::None,
        }
    }
}

pub trait CardinalWireConnectionExt {
    fn to_wire_connection(&self) -> WireConnection;
}

impl CardinalWireConnectionExt for NorthRedstone {
    fn to_wire_connection(&self) -> WireConnection {
        match self {
            Self::Side => WireConnection::Side,
            Self::Up => WireConnection::Up,
            Self::None => WireConnection::None,
        }
    }
}

impl CardinalWireConnectionExt for SouthRedstone {
    fn to_wire_connection(&self) -> WireConnection {
        match self {
            Self::Side => WireConnection::Side,
            Self::Up => WireConnection::Up,
            Self::None => WireConnection::None,
        }
    }
}

impl CardinalWireConnectionExt for EastRedstone {
    fn to_wire_connection(&self) -> WireConnection {
        match self {
            Self::Side => WireConnection::Side,
            Self::Up => WireConnection::Up,
            Self::None => WireConnection::None,
        }
    }
}

impl CardinalWireConnectionExt for WestRedstone {
    fn to_wire_connection(&self) -> WireConnection {
        match self {
            Self::Side => WireConnection::Side,
            Self::Up => WireConnection::Up,
            Self::None => WireConnection::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::ai::test_support;
    use crate::plugin::{
        BoxFuture, EventRwHandler,
        api::events::{EventPriority, block::block_physics::BlockPhysicsEvent},
    };
    use crate::server::Server;
    use pumpkin_data::dimension::Dimension;
    use pumpkin_util::math::vector2::Vector2;
    use pumpkin_world::chunk::ChunkData;
    use std::sync::Mutex;

    struct Recorder(Mutex<Vec<(BlockPos, BlockPos)>>);

    impl EventRwHandler<BlockPhysicsEvent> for Recorder {
        fn handle<'a>(
            &'a self,
            _server: &'a Arc<Server>,
            event: &'a mut BlockPhysicsEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.0
                    .lock()
                    .unwrap()
                    .push((event.block_pos, event.changed_pos));
            })
        }
    }

    #[test]
    fn wire_update_order_matches_java_hash_set_iteration() {
        // Java HashSet iteration over BlockPos values, including negative coordinates.
        assert_eq!(
            wire_update_positions(BlockPos::new(4, 64, 8)),
            [
                BlockPos::new(4, 65, 8),
                BlockPos::new(4, 64, 7),
                BlockPos::new(3, 64, 8),
                BlockPos::new(4, 64, 8),
                BlockPos::new(4, 63, 8),
                BlockPos::new(4, 64, 9),
                BlockPos::new(5, 64, 8),
            ]
        );
        assert_eq!(
            wire_update_positions(BlockPos::new(-10, -32, 100)),
            [
                BlockPos::new(-10, -31, 100),
                BlockPos::new(-10, -32, 99),
                BlockPos::new(-11, -32, 100),
                BlockPos::new(-10, -33, 100),
                BlockPos::new(-10, -32, 101),
                BlockPos::new(-9, -32, 100),
                BlockPos::new(-10, -32, 100),
            ]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn wire_redstone_updates_report_ordered_neighbor_sources()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let chunk = ChunkData::empty_sync(0, 0);
        world
            .level
            .loaded_chunks
            .insert(Vector2::new(0, 0), chunk.clone());
        let pos = BlockPos::new(4, 64, 8);
        chunk.set_block_absolute_y(4, 63, 8, Block::STONE.default_state.id);
        chunk.set_block_absolute_y(4, 64, 8, make_cross(0).to_state_id(&Block::REDSTONE_WIRE));
        chunk.set_block_absolute_y(5, 64, 8, Block::REDSTONE_BLOCK.default_state.id);
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        server
            .plugin_manager
            .register_blocking::<BlockPhysicsEvent, _>(
                recorder.clone(),
                EventPriority::Normal,
                None,
            );
        update_power_strength(&world, &pos);
        assert_eq!(
            RedstoneWireProperties::from_state_id(world.get_block_state_id(&pos)).power,
            15
        );
        let sources = [
            BlockPos::new(4, 65, 8),
            BlockPos::new(4, 64, 7),
            BlockPos::new(3, 64, 8),
            BlockPos::new(4, 64, 8),
            BlockPos::new(4, 63, 8),
            BlockPos::new(4, 64, 9),
            BlockPos::new(5, 64, 8),
        ];
        let expected: Vec<_> = sources
            .into_iter()
            .flat_map(|source| {
                BlockDirection::update_order()
                    .into_iter()
                    .map(move |direction| (source.offset(direction.to_offset()), source))
            })
            .collect();
        assert_eq!(*recorder.0.lock().unwrap(), expected);
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn wire_circuit_updates_children_before_the_next_source_neighbor()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let chunk = ChunkData::empty_sync(0, 0);
        world
            .level
            .loaded_chunks
            .insert(Vector2::new(0, 0), chunk.clone());
        for x in [3, 4] {
            chunk.set_block_absolute_y(x, 63, 8, Block::STONE.default_state.id);
            chunk.set_block_absolute_y(x, 64, 8, make_cross(0).to_state_id(&Block::REDSTONE_WIRE));
        }
        let source = BlockPos::new(5, 64, 8);
        chunk.set_block_absolute_y(5, 64, 8, Block::REDSTONE_BLOCK.default_state.id);
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        server
            .plugin_manager
            .register_blocking::<BlockPhysicsEvent, _>(
                recorder.clone(),
                EventPriority::Normal,
                None,
            );

        world.update_block_neighbors_at(&source, &Block::REDSTONE_BLOCK, None);
        let events = recorder.0.lock().unwrap().clone();
        assert_eq!(events[0], (BlockPos::new(4, 64, 8), source));
        assert_eq!(
            events[1],
            (BlockPos::new(3, 65, 8), BlockPos::new(4, 65, 8))
        );
        let next_source_neighbor = events
            .iter()
            .position(|event| *event == (BlockPos::new(6, 64, 8), source))
            .ok_or("missing source neighbor")?;
        let second_wire = events
            .iter()
            .position(|event| event.0 == BlockPos::new(3, 64, 8))
            .ok_or("missing second wire update")?;
        assert!(second_wire < next_source_neighbor);
        for (x, power) in [(4, 15), (3, 14)] {
            assert_eq!(
                RedstoneWireProperties::from_state_id(
                    world.get_block_state_id(&BlockPos::new(x, 64, 8))
                )
                .power,
                power
            );
        }
        world.level.shutdown().await;
        Ok(())
    }

    #[tokio::test]
    async fn redstone_wire_propagates_and_removes_the_full_gradient()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = test_support::world(&folder);
        let chunk = ChunkData::empty_sync(0, 0);
        world
            .level
            .loaded_chunks
            .insert(Vector2::new(0, 0), chunk.clone());
        let source = BlockPos::new(4, 64, 8);
        for x in 5..=8 {
            chunk.set_block_absolute_y(x, 63, 8, Block::STONE.default_state.id);
            chunk.set_block_absolute_y(x, 64, 8, make_cross(0).to_state_id(&Block::REDSTONE_WIRE));
        }
        let strength = |x| {
            RedstoneWireProperties::from_state_id(
                world.get_block_state_id(&BlockPos::new(x, 64, 8)),
            )
            .power
        };
        world.set_block_state(
            &source,
            Block::REDSTONE_BLOCK.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        assert_eq!((5..=8).map(strength).collect::<Vec<_>>(), [15, 14, 13, 12]);
        world.set_block_state(&source, Block::AIR.default_state.id, BlockFlags::NOTIFY_ALL);
        assert_eq!((5..=8).map(strength).collect::<Vec<_>>(), [0, 0, 0, 0]);
        world.level.shutdown().await;
        Ok(())
    }
}
