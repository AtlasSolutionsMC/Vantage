use pumpkin_data::{Block, BlockStateId, item_stack::ItemStack};
use pumpkin_macros::{Event, cancellable};
use pumpkin_util::Hand;
use pumpkin_util::math::position::BlockPos;
use std::sync::Arc;

use crate::entity::player::Player;

use super::BlockEvent;

/// An event that occurs when a block is placed.
///
/// This event contains information about the player placing the block, the block being placed,
/// the block being placed against, and whether the player can build.
#[cancellable]
#[derive(Event, Clone)]
pub struct BlockPlaceEvent {
    /// The player placing the block.
    pub player: Arc<Player>,

    /// The block that is being placed.
    pub block_placed: &'static Block,

    /// The block that the new block is being placed against.
    pub block_placed_against: &'static Block,

    /// The position where the block is being placed.
    pub block_position: BlockPos,

    /// A boolean indicating whether the player can build.
    pub can_build: bool,

    #[event(extension = "block-place-details")]
    pub clicked_pos: BlockPos,
    #[event(extension = "block-place-details")]
    pub state_id: BlockStateId,
    #[event(extension = "block-place-details")]
    pub hand: Hand,
    /// The item used for the placement, before callbacks can replace the hand.
    #[event(extension = "block-place-details")]
    pub item_in_hand: ItemStack,
}

impl BlockPlaceEvent {
    #[must_use]
    pub const fn new(
        player: Arc<Player>,
        block_placed: &'static Block,
        block_placed_against: &'static Block,
        block_position: BlockPos,
        clicked_pos: BlockPos,
        state_id: BlockStateId,
        hand: Hand,
        item_in_hand: ItemStack,
    ) -> Self {
        Self {
            player,
            block_placed,
            block_placed_against,
            block_position,
            can_build: true,
            clicked_pos,
            state_id,
            hand,
            item_in_hand,
            cancelled: false,
        }
    }
}

impl BlockEvent for BlockPlaceEvent {
    fn get_block(&self) -> &Block {
        self.block_placed
    }
}
