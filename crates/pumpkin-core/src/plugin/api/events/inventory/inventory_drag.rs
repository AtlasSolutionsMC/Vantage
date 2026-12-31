use crate::entity::player::Player;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_macros::{Event, cancellable};
use std::sync::Arc;

/// An event that occurs when a player drags items across inventory slots.
#[cancellable]
#[derive(Event, Clone)]
pub struct InventoryDragEvent {
    /// The player dragging items.
    pub player: Arc<Player>,
    /// Final stack counts by raw slot. Each stack has the original cursor's components.
    #[event(extension = "inventory-drag-details")]
    pub new_items: Vec<(u32, u8)>,
    #[event(extension = "inventory-drag-details")]
    pub cursor_count: u8,
    #[event(extension = "inventory-drag-details")]
    pub right_click: bool,
    /// The cursor copied before any inventory callbacks.
    #[event(extension = "inventory-drag-details")]
    pub old_cursor: ItemStack,
    /// The cursor to keep after an accepted drag.
    #[event(extension = "inventory-drag-details")]
    pub cursor: ItemStack,
}

impl InventoryDragEvent {
    #[must_use]
    pub fn new(
        player: Arc<Player>,
        new_items: Vec<(u32, u8)>,
        cursor_count: u8,
        right_click: bool,
        old_cursor: ItemStack,
    ) -> Self {
        let cursor = old_cursor.copy_with_count(cursor_count);
        Self {
            player,
            new_items,
            cursor_count,
            right_click,
            old_cursor,
            cursor,
            cancelled: false,
        }
    }
}
