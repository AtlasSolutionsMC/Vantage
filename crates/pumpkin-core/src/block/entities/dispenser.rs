use crate::block::entities::BlockEntity;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_inventory::{Clearable, Inventory, sync_write_items_to_nbt};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use rand::{RngExt, rng};
use std::any::Any;
use std::array::from_fn;
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct DispenserBlockEntity {
    pub position: BlockPos,
    pub items: RwLock<[ItemStack; Self::INVENTORY_SIZE]>,
    pub dirty: AtomicBool,
    pub comparator_dirty: AtomicBool,
    pub metadata: super::ContainerMetadata,
}

impl BlockEntity for DispenserBlockEntity {
    fn write_nbt(&self, nbt: &mut NbtCompound) {
        self.write_inventory_nbt(nbt, true);
        self.metadata.write_nbt(nbt);
    }

    fn from_nbt(nbt: &pumpkin_nbt::compound::NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        let mut dispenser = Self {
            position,
            items: RwLock::new(from_fn(|_| ItemStack::EMPTY.clone())),
            dirty: AtomicBool::new(false),
            comparator_dirty: AtomicBool::new(false),
            metadata: super::ContainerMetadata::from_nbt(nbt),
        };

        pumpkin_inventory::sync_read_items_from_nbt(
            nbt,
            dispenser
                .items
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );

        dispenser
    }

    fn apply_item_components(&self, stack: &ItemStack) {
        self.metadata.apply_item_components(stack);
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        super::apply_container_items_to_slice(stack, &mut *items);
    }

    fn collect_item_components(&self, stack: &mut ItemStack) {
        self.metadata.collect_name_only(stack);
    }

    fn collect_pick_item_components(&self, stack: &mut ItemStack) {
        self.metadata.collect_item_components(stack);
        let items = self
            .items
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        super::collect_container_items_from_slice(&*items, stack);
    }

    fn get_lock(&self) -> Option<pumpkin_data::data_component_impl::LockImpl> {
        self.metadata.get_lock()
    }

    fn get_custom_name(&self) -> Option<pumpkin_util::text::TextComponent> {
        self.metadata.get_custom_name()
    }

    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn get_inventory(self: Arc<Self>) -> Option<Arc<dyn Inventory>> {
        Some(self)
    }

    fn is_comparator_dirty(&self) -> bool {
        self.comparator_dirty.load(Ordering::Relaxed)
    }

    fn clear_comparator_dirty(&self) {
        self.comparator_dirty.store(false, Ordering::Relaxed);
    }

    fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Relaxed)
    }

    fn clear_dirty(&self) {
        self.dirty.store(false, Ordering::Relaxed);
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        if let Ok(items) = self.items.try_read() {
            sync_write_items_to_nbt(items.as_slice(), &mut nbt);
        }
        Some(nbt)
    }

    fn bedrock_block_actor_data(
        &self,
        _state_id: pumpkin_data::BlockStateId,
    ) -> Option<NbtCompound> {
        Some(crate::block::entities::bedrock::build_container_actor(
            "Dispenser",
            self.position,
            None,
        ))
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl DispenserBlockEntity {
    /// Reserve one item without hiding the rest of the stack during dispensing.
    pub(crate) fn take_selected(&self, slot: usize, expected: &ItemStack) -> Option<ItemStack> {
        let mut taken = None;
        self.update_stack(slot, &mut |current| {
            if current.is_empty() || !current.are_items_and_components_equal(expected) {
                return false;
            }
            taken = Some(current.split(1));
            true
        });
        if taken.is_some() {
            self.mark_dirty();
        }
        taken
    }

    /// Restore the remainder without replacing a stack inserted during dispensing.
    pub(crate) fn restore_selected(&self, slot: usize, stack: ItemStack) -> ItemStack {
        if stack.is_empty() {
            return stack;
        }
        let mut remaining = Some(stack);
        let changed = self.update_stack(slot, &mut |current| {
            if current.is_empty() {
                let Some(stack) = remaining.take() else {
                    return false;
                };
                *current = stack;
                true
            } else {
                let Some(stack) = remaining.as_mut() else {
                    return false;
                };
                if !current.are_items_and_components_equal(stack) {
                    return false;
                }
                let count = stack.item_count.min(
                    current
                        .get_max_stack_size()
                        .saturating_sub(current.item_count),
                );
                current.increment(count);
                stack.decrement(count);
                if stack.is_empty() {
                    remaining = None;
                }
                count > 0
            }
        });
        if changed {
            self.mark_dirty();
        }
        remaining.unwrap_or_else(|| ItemStack::EMPTY.clone())
    }

    pub const INVENTORY_SIZE: usize = 9;
    pub const ID: &'static str = "minecraft:dispenser";

    #[must_use]
    pub fn new(position: BlockPos) -> Self {
        Self {
            position,
            items: RwLock::new(from_fn(|_| ItemStack::EMPTY.clone())),
            dirty: AtomicBool::new(false),
            comparator_dirty: AtomicBool::new(false),
            metadata: super::ContainerMetadata::default(),
        }
    }

    pub fn get_random_slot(&self) -> Option<(usize, ItemStack)> {
        let items = self
            .items
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut non_empty = Vec::new();
        for (i, stack) in items.iter().enumerate() {
            if !stack.is_empty() {
                non_empty.push((i, stack.clone()));
            }
        }
        if non_empty.is_empty() {
            None
        } else {
            let selected = rng().random_range(0..non_empty.len());
            Some(non_empty[selected].clone())
        }
    }
}

impl Inventory for DispenserBlockEntity {
    fn size(&self) -> usize {
        Self::INVENTORY_SIZE
    }

    fn is_empty(&self) -> bool {
        let items = self
            .items
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items.iter().all(ItemStack::is_empty)
    }

    fn get_stack(&self, slot: usize) -> ItemStack {
        let items = self
            .items
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items[slot].clone()
    }

    fn remove_stack(&self, slot: usize) -> ItemStack {
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let removed = std::mem::replace(&mut items[slot], ItemStack::EMPTY.clone());
        self.mark_dirty();
        removed
    }

    fn remove_stack_specific(&self, slot: usize, amount: u8) -> ItemStack {
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let res = if !items[slot].is_empty() && amount > 0 {
            items[slot].split(amount)
        } else {
            ItemStack::EMPTY.clone()
        };
        self.mark_dirty();
        res
    }

    fn set_stack(&self, slot: usize, stack: ItemStack) {
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items[slot] = stack;
        self.mark_dirty();
    }

    fn update_stack(&self, slot: usize, update: &mut dyn FnMut(&mut ItemStack) -> bool) -> bool {
        pumpkin_inventory::update_locked_stack(&self.items, slot, update)
    }

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
        self.comparator_dirty.store(true, Ordering::Relaxed);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Clearable for DispenserBlockEntity {
    fn clear(&self) {
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items.fill_with(|| ItemStack::EMPTY.clone());
        self.mark_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::item::Item;

    #[test]
    fn dispensing_preserves_a_concurrent_slot_replacement() {
        let dispenser = DispenserBlockEntity::new(BlockPos::new(0, 64, 0));
        let selected = ItemStack::new(10, &Item::DIAMOND);
        dispenser.set_stack(0, selected.clone());
        let detached = dispenser.take_selected(0, &selected).unwrap();
        assert_eq!(detached.item_count, 1);
        assert_eq!(dispenser.get_stack(0).item_count, 9);
        dispenser.set_stack(0, ItemStack::new(4, &Item::DIRT));
        let remainder = dispenser.restore_selected(0, detached);
        assert_eq!(remainder.item_count, 1);
        assert_eq!(remainder.item.id, Item::DIAMOND.id);
        assert_eq!(dispenser.get_stack(0).item.id, Item::DIRT.id);
        assert_eq!(dispenser.get_stack(0).item_count, 4);
    }

    #[test]
    fn unused_item_returns_to_its_selected_stack() {
        let dispenser = DispenserBlockEntity::new(BlockPos::new(0, 64, 0));
        let selected = ItemStack::new(10, &Item::DIAMOND);
        dispenser.set_stack(3, selected.clone());
        let detached = dispenser.take_selected(3, &selected).unwrap();
        assert!(dispenser.restore_selected(3, detached).is_empty());
        assert_eq!(dispenser.get_stack(3).item_count, 10);
    }

    #[test]
    fn changed_selection_is_not_detached() {
        let dispenser = DispenserBlockEntity::new(BlockPos::new(0, 64, 0));
        dispenser.set_stack(0, ItemStack::new(3, &Item::DIRT));
        assert!(
            dispenser
                .take_selected(0, &ItemStack::new(1, &Item::DIAMOND))
                .is_none()
        );
        assert_eq!(dispenser.get_stack(0).item_count, 3);
    }
}
