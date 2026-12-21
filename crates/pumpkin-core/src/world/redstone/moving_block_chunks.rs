//! Moving blocks at chunk borders.

use pumpkin_data::{BlockDirection, BlockState};
use pumpkin_util::math::position::BlockPos;

use crate::world::World;

/// The position checks of vanilla `PistonBaseBlock.isPushable`.
///
/// Inside the height limit and the world border, and not pushed off the top or bottom of the
/// world. Vanilla loads a chunk when the resolver reads it; Pumpkin can't, so an unloaded cell
/// stops the push instead of reading as air and losing the blocks moved into it.
#[must_use]
pub fn is_pushable_at(
    world: &World,
    pos: &BlockPos,
    state: &BlockState,
    direction: BlockDirection,
) -> bool {
    // Paper also checks the destination, preventing a push across the border.
    let destination = pos.offset(direction.to_offset());
    let within_border = {
        let border = world
            .worldborder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        border.is_within_bounds(f64::from(pos.0.x), f64::from(pos.0.z), 0.0)
            && border.is_within_bounds(f64::from(destination.0.x), f64::from(destination.0.z), 0.0)
    };
    if !within_border || !world.is_loaded(pos) {
        return false;
    }
    if state.is_air() {
        return true;
    }
    !(direction == BlockDirection::Down && pos.0.y == world.get_bottom_y()
        || direction == BlockDirection::Up && pos.0.y == world.get_top_y())
}
