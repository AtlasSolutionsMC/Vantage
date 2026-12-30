use crate::entity::player::Player;
use pumpkin_data::Block;
use pumpkin_macros::{Event, cancellable};
use pumpkin_util::math::position::BlockPos;
use std::sync::Arc;

/// An event that occurs when a block ignites.
#[cancellable]
#[derive(Event, Clone)]
#[event(writeback = "selective")]
pub struct BlockIgniteEvent {
    /// The position of the ignited block.
    #[event(writable)]
    pub block_pos: BlockPos,

    /// The block that ignited this block.
    #[event(hidden = "fire")]
    pub igniting_block: &'static Block,

    /// The direct entity source, when present. `igniting_block` is air for entity ignition.
    #[event(hidden = "none")]
    pub igniting_entity_id: Option<i32>,

    /// The player that ignited the block, if any.
    #[event(hidden = "none")]
    pub player: Option<Arc<Player>>,
}

impl BlockIgniteEvent {
    #[must_use]
    pub const fn new(
        block_pos: BlockPos,
        igniting_block: &'static Block,
        player: Option<Arc<Player>>,
    ) -> Self {
        Self {
            block_pos,
            igniting_block,
            igniting_entity_id: None,
            player,
            cancelled: false,
        }
    }
}
