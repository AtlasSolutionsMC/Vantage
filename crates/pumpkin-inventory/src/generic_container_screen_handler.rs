//! Generic container screen handler.
//!
//! This module provides a generic screen handler for simple containers like:
//! - Chests (single, double, ender chest)
//! - Hoppers
//! - Dispensers/Droppers
//! - Barrels
//!
//! These containers have a simple grid layout with no special behaviors
//! (no smelting, no crafting, just item storage).

use std::{any::Any, sync::Arc};

use crate::inventory::Inventory;
use pumpkin_data::{item_stack::ItemStack, screen::WindowType};

use crate::{
    player::player_inventory::PlayerInventory,
    screen_handler::{InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour, ScreenProperty},
    slot::{NormalSlot, Slot},
    window_property::PropertyDelegate,
};

/// Creates a generic 9x3 container (single chest).
///
/// Used for single chests, ender chests, and similar containers.
pub fn create_generic_9x3(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::Generic9x3,
        sync_id,
        player_inventory,
        inventory,
        3,
        9,
        player.is_spectator(),
    )
}

pub fn create_jukebox(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
    jukebox_data: Arc<dyn PropertyDelegate>,
) -> GenericContainerScreenHandler {
    let mut handler = GenericContainerScreenHandler::new(
        WindowType::Jukebox,
        sync_id,
        player_inventory,
        inventory,
        3,
        9,
        player.is_spectator(),
    );
    handler.add_property(ScreenProperty::new(jukebox_data, 0));
    handler
}

/// Creates a generic 9x6 container (double chest).
///
/// Used for double chests and similar large containers.
pub fn create_generic_9x6(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::Generic9x6,
        sync_id,
        player_inventory,
        inventory,
        6,
        9,
        player.is_spectator(),
    )
}

/// Creates a generic 3x3 container.
///
/// Used for dispensers, droppers, and similar containers.
pub fn create_generic_3x3(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::Generic3x3,
        sync_id,
        player_inventory,
        inventory,
        3,
        3,
        player.is_spectator(),
    )
}

/// Creates a hopper container (5 slots).
///
/// Hoppers have a single row of 5 slots.
pub fn create_hopper(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::Hopper,
        sync_id,
        player_inventory,
        inventory,
        1,
        5,
        player.is_spectator(),
    )
}

/// Generic container screen handler.
///
/// Handles simple grid-based containers without special behaviors.
/// The container grid is followed by the player's inventory (27 slots + 9 hotbar).
pub struct GenericContainerScreenHandler {
    /// The container's inventory.
    pub inventory: Arc<dyn Inventory>,
    /// Number of rows in the container grid.
    pub rows: u8,
    /// Number of columns in the container grid.
    pub columns: u8,
    /// Whether the opener is in spectator mode.
    pub is_spectator: bool,
    viewer_registered: bool,
    /// Core screen handler behavior (slots, sync ID, listeners).
    behaviour: ScreenHandlerBehaviour,
}

impl GenericContainerScreenHandler {
    /// Creates a new generic container screen handler.
    ///
    /// # Arguments
    /// - `screen_type` - The window type for this container
    /// - `sync_id` - The sync ID for client-server matching
    /// - `player_inventory` - The player's inventory
    /// - `inventory` - The container's inventory
    /// - `rows` - Number of rows in the container
    /// - `columns` - Number of columns in the container
    /// - `is_spectator` - Whether the opener is a spectator
    fn new(
        screen_type: WindowType,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        inventory: Arc<dyn Inventory>,
        rows: u8,
        columns: u8,
        is_spectator: bool,
    ) -> Self {
        let mut handler = Self {
            inventory,
            rows,
            columns,
            is_spectator,
            viewer_registered: false,
            behaviour: ScreenHandlerBehaviour::new(sync_id, Some(screen_type)),
        };

        handler.add_inventory_slots();
        let player_inventory: Arc<dyn Inventory> = player_inventory.clone();
        handler.add_player_slots(&player_inventory);

        handler
    }

    /// Called only after the inventory open event has been accepted.
    pub fn register_viewer(&mut self) -> Option<Arc<dyn Inventory>> {
        if self.is_spectator || self.viewer_registered {
            return None;
        }
        self.viewer_registered = true;
        Some(self.inventory.clone())
    }

    pub fn take_viewer(&mut self) -> Option<Arc<dyn Inventory>> {
        std::mem::take(&mut self.viewer_registered).then(|| self.inventory.clone())
    }

    /// Adds slots for the container's inventory grid.
    fn add_inventory_slots(&mut self) {
        for i in 0..self.rows {
            for j in 0..self.columns {
                self.add_slot(Arc::new(NormalSlot::new(
                    self.inventory.clone(),
                    (j + i * self.columns) as usize,
                )));
            }
        }
    }
}

impl GenericContainerScreenHandler {
    /// Move items into a normal slot under its inventory's write lock.
    fn insert_into_slot(slot: &dyn Slot, stack: &mut ItemStack, allow_empty: bool) {
        if stack.is_empty() || !slot.can_insert(stack) {
            return;
        }
        let max = slot.get_max_item_count_for_stack(stack);
        let inventory = slot.get_inventory();
        let mut moved = 0;
        let changed = inventory.update_stack(slot.get_index(), &mut |target| {
            if target.is_empty() {
                if !allow_empty {
                    return false;
                }
                moved = max.min(stack.item_count);
                *target = stack.copy_with_count(moved);
            } else {
                // A concurrent deposit may have filled an empty slot since the merge pass.
                if !target.are_items_and_components_equal(stack) {
                    return false;
                }
                moved = max.saturating_sub(target.item_count).min(stack.item_count);
                if moved == 0 {
                    return false;
                }
                target.increment(moved);
            }
            moved != 0
        });
        if changed {
            stack.decrement(moved);
            slot.mark_dirty();
        }
    }

    fn transfer_to_slots(&self, stack: &mut ItemStack, start: usize, end: usize, reverse: bool) {
        for allow_empty in [false, true] {
            for offset in 0..(end - start) {
                if stack.is_empty() {
                    return;
                }
                let index = if reverse {
                    end - 1 - offset
                } else {
                    start + offset
                };
                if self.behaviour.can_put_in_slot(index) {
                    Self::insert_into_slot(
                        self.behaviour.slots[index].as_ref(),
                        stack,
                        allow_empty,
                    );
                }
            }
        }
    }
}

impl ScreenHandler for GenericContainerScreenHandler {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn get_behaviour(&self) -> &ScreenHandlerBehaviour {
        &self.behaviour
    }

    fn get_behaviour_mut(&mut self) -> &mut ScreenHandlerBehaviour {
        &mut self.behaviour
    }

    fn on_closed(&mut self, _player: &dyn InventoryPlayer) -> Vec<ItemStack> {
        self.get_behaviour_mut().drag_slots.clear();
        self.get_behaviour_mut().drag_mode = None;
        let items = self.take_cursor_items();
        if std::mem::take(&mut self.viewer_registered) {
            self.inventory.on_close();
        }
        items
    }

    /// Quick move logic for generic containers.
    ///
    /// - From container: Move to player inventory (end first)
    /// - From player inventory: Move to container (start first)
    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let Some(slot) = usize::try_from(slot_index)
            .ok()
            .and_then(|index| self.behaviour.slots.get(index))
            .cloned()
        else {
            return ItemStack::EMPTY.clone();
        };
        if self.is_spectator {
            return ItemStack::EMPTY.clone();
        }

        // Reserve the source before changing any destination. Different viewers
        // have separate menus but share the underlying container inventory.
        let mut remaining = slot.take_stack(u8::MAX);
        if remaining.is_empty() {
            return ItemStack::EMPTY.clone();
        }
        slot.mark_dirty();
        let original = remaining.clone();
        let container_size = usize::from(self.rows) * usize::from(self.columns);
        if (slot_index as usize) < container_size {
            self.transfer_to_slots(
                &mut remaining,
                container_size,
                self.behaviour.slots.len(),
                true,
            );
        } else {
            self.transfer_to_slots(&mut remaining, 0, container_size, false);
        }
        let moved = remaining.item_count != original.item_count;
        if !remaining.is_empty() {
            // A second viewer may already have filled the source. Restore what
            // fits there and safely return any remainder to this player.
            Self::insert_into_slot(slot.as_ref(), &mut remaining, true);
            Self::insert_into_slot(slot.as_ref(), &mut remaining, false);
            if !remaining.is_empty() {
                player
                    .get_inventory()
                    .offer_or_drop_stack(remaining, player);
            }
        }
        if moved {
            original
        } else {
            ItemStack::EMPTY.clone()
        }
    }
}
