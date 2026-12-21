use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::recipes::RecipeIngredientTypes;
use pumpkin_inventory::Inventory;
use pumpkin_inventory::crafting::crafting_inventory::CraftingInventory;
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use pumpkin_protocol::codec::recipe::OwnedRecipeIngredient;

#[derive(Clone, Copy)]
pub enum GenericIngredient<'a> {
    Vanilla(&'a RecipeIngredientTypes),
    Dynamic(&'a OwnedRecipeIngredient),
}

impl GenericIngredient<'_> {
    #[must_use]
    pub fn match_item(&self, item: &Item) -> bool {
        match self {
            Self::Vanilla(v) => v.match_item(item),
            Self::Dynamic(d) => d.match_item(item),
        }
    }
}

/// Plans a complete placement before changing either inventory. `None` requests the largest fill.
#[must_use]
pub fn plan_placement(
    ingredients: &[Option<GenericIngredient<'_>>],
    inventory: &[ItemStack],
    grid: &[ItemStack],
    requested: Option<u8>,
) -> Option<(Vec<ItemStack>, Vec<ItemStack>)> {
    let mut inventory = return_grid_to_inventory(inventory, grid)?;

    let active: Vec<_> = ingredients.iter().flatten().copied().collect();
    if active.is_empty() {
        return None;
    }
    let mut groups: Vec<(ItemStack, u16)> = Vec::new();
    for stack in inventory.iter().filter(|stack| {
        !(stack.is_empty()
            || stack.is_damageable() && !stack.is_unbreakable() && stack.get_damage() > 0
            || stack.has_enchantments()
            || stack.has_custom_name())
    }) {
        if let Some((_, count)) = groups
            .iter_mut()
            .find(|(group, _)| group.are_items_and_components_equal(stack))
        {
            *count += u16::from(stack.item_count);
        } else {
            groups.push((stack.clone(), u16::from(stack.item_count)));
        }
    }

    let (amount, assignment) = if let Some(amount) = requested {
        (amount, assign_ingredients(&active, &groups, amount)?)
    } else {
        let mut low = 1u16;
        let mut high = groups
            .iter()
            .map(|(stack, _)| u16::from(stack.get_max_stack_size()))
            .max()?;
        let mut best = None;
        while low <= high {
            let amount = u16::midpoint(low, high);
            if let Some(assignment) = assign_ingredients(&active, &groups, amount as u8) {
                best = Some((amount as u8, assignment));
                low = amount + 1;
            } else {
                high = amount - 1;
            }
        }
        best?
    };

    let mut result = vec![ItemStack::EMPTY.clone(); ingredients.len()];
    let mut assignment = assignment.into_iter();
    for (slot, ingredient) in ingredients.iter().enumerate() {
        if ingredient.is_none() {
            continue;
        }
        let group = &groups[assignment.next()?].0;
        let mut remaining = amount;
        let mut placed: Option<ItemStack> = None;
        for stack in &mut inventory {
            if remaining == 0 {
                break;
            }
            if stack.is_empty() || !stack.are_items_and_components_equal(group) {
                continue;
            }
            let part = stack.split(remaining);
            remaining -= part.item_count;
            if let Some(placed) = &mut placed {
                placed.increment(part.item_count);
            } else {
                placed = Some(part);
            }
        }
        if remaining != 0 {
            return None;
        }
        result[slot] = placed?;
    }
    Some((inventory, result))
}

/// Returns all grid stacks to inventory when there is room for them.
#[must_use]
pub fn return_grid_to_inventory(
    inventory: &[ItemStack],
    grid: &[ItemStack],
) -> Option<Vec<ItemStack>> {
    let mut inventory = inventory.to_vec();
    for stack in grid {
        let mut stack = stack.clone();
        for slot in &mut inventory {
            if stack.is_empty() {
                break;
            }
            if !slot.is_empty() && slot.are_items_and_components_equal(&stack) {
                let count = stack
                    .item_count
                    .min(slot.get_max_stack_size().saturating_sub(slot.item_count));
                slot.increment(count);
                stack.decrement(count);
            }
        }
        for slot in &mut inventory {
            if stack.is_empty() {
                break;
            }
            if slot.is_empty() {
                *slot = stack.split(stack.get_max_stack_size());
            }
        }
        if !stack.is_empty() {
            return None;
        }
    }

    Some(inventory)
}

fn assign_ingredients(
    ingredients: &[GenericIngredient<'_>],
    groups: &[(ItemStack, u16)],
    amount: u8,
) -> Option<Vec<usize>> {
    if amount == 0 {
        return None;
    }
    let mut units = Vec::new();
    for (index, (stack, count)) in groups.iter().enumerate() {
        if amount <= stack.get_max_stack_size() {
            let slots = usize::from(*count / u16::from(amount)).min(ingredients.len());
            units.extend(std::iter::repeat_n(index, slots));
        }
    }
    if units.len() < ingredients.len() {
        return None;
    }
    let mut owners = vec![None; units.len()];
    for ingredient in 0..ingredients.len() {
        let mut visited = vec![false; units.len()];
        if !assign_ingredient(
            ingredient,
            ingredients,
            groups,
            &units,
            &mut owners,
            &mut visited,
        ) {
            return None;
        }
    }
    let mut assignment = vec![0; ingredients.len()];
    for (unit, owner) in units.iter().zip(owners) {
        if let Some(owner) = owner {
            assignment[owner] = *unit;
        }
    }
    Some(assignment)
}

fn assign_ingredient(
    ingredient: usize,
    ingredients: &[GenericIngredient<'_>],
    groups: &[(ItemStack, u16)],
    units: &[usize],
    owners: &mut [Option<usize>],
    visited: &mut [bool],
) -> bool {
    for (index, &group) in units.iter().enumerate() {
        if visited[index] || !ingredients[ingredient].match_item(groups[group].0.item) {
            continue;
        }
        visited[index] = true;
        if owners[index].is_none_or(|owner| {
            assign_ingredient(owner, ingredients, groups, units, owners, visited)
        }) {
            owners[index] = Some(ingredient);
            return true;
        }
    }
    false
}

fn same_stack(a: &ItemStack, b: &ItemStack) -> bool {
    (a.is_empty() && b.is_empty())
        || (a.item_count == b.item_count && a.are_items_and_components_equal(b))
}

pub fn commit_placement(
    inventory: &PlayerInventory,
    grid: &dyn Inventory,
    old_inventory: &[ItemStack],
    old_grid: &[ItemStack],
    new_inventory: &[ItemStack],
    new_grid: &[ItemStack],
) -> bool {
    let mut main = inventory
        .main_inventory
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if main.len() != old_inventory.len()
        || main.len() != new_inventory.len()
        || old_grid.len() != new_grid.len()
        || !main
            .iter()
            .zip(old_inventory)
            .all(|(a, b)| same_stack(a, b))
    {
        return false;
    }
    if let Some(crafting) = grid.as_any().downcast_ref::<CraftingInventory>() {
        let mut slots = crafting
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slots.len() != old_grid.len()
            || !slots.iter().zip(old_grid).all(|(a, b)| same_stack(a, b))
        {
            return false;
        }
        slots.clone_from_slice(new_grid);
    } else if old_grid.len() == 1 {
        if !grid.update_stack(0, &mut |stack| {
            if !same_stack(stack, &old_grid[0]) {
                return false;
            }
            *stack = new_grid[0].clone();
            true
        }) {
            return false;
        }
    } else {
        return false;
    }
    main.clone_from_slice(new_inventory);
    drop(main);
    grid.mark_dirty();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_inventory::entity_equipment::EntityEquipment;
    use std::sync::{Arc, Mutex};

    #[test]
    fn overlapping_ingredients_use_a_complete_assignment() {
        let either = OwnedRecipeIngredient::OneOf(vec![
            "minecraft:diamond".into(),
            "minecraft:stone".into(),
        ]);
        let diamond = OwnedRecipeIngredient::Simple("minecraft:diamond".into());
        let ingredients = [
            Some(GenericIngredient::Dynamic(&either)),
            Some(GenericIngredient::Dynamic(&diamond)),
        ];
        let inventory = [
            ItemStack::new(2, &Item::DIAMOND),
            ItemStack::new(2, &Item::STONE),
        ];
        let grid = [ItemStack::EMPTY.clone(), ItemStack::EMPTY.clone()];
        let (remaining, placed) = plan_placement(&ingredients, &inventory, &grid, None).unwrap();
        assert!(remaining.iter().all(ItemStack::is_empty));
        assert_eq!(
            (placed[0].item.id, placed[0].item_count),
            (Item::STONE.id, 2)
        );
        assert_eq!(
            (placed[1].item.id, placed[1].item_count),
            (Item::DIAMOND.id, 2)
        );
    }

    #[test]
    fn full_inventory_cannot_clear_a_different_grid_stack() {
        let diamond = OwnedRecipeIngredient::Simple("minecraft:diamond".into());
        let ingredients = [Some(GenericIngredient::Dynamic(&diamond))];
        let inventory = vec![ItemStack::new(64, &Item::STONE); 36];
        let grid = [ItemStack::new(1, &Item::DIAMOND)];
        assert!(plan_placement(&ingredients, &inventory, &grid, Some(1)).is_none());
    }

    #[test]
    fn distinct_components_cannot_share_one_grid_stack() {
        let diamond = OwnedRecipeIngredient::Simple("minecraft:diamond".into());
        let ingredients = [Some(GenericIngredient::Dynamic(&diamond))];
        let plain = ItemStack::new(1, &Item::DIAMOND);
        let mut modified = plain.clone();
        modified.set_damage(1);
        let grid = [ItemStack::EMPTY.clone()];
        assert!(plan_placement(&ingredients, &[plain, modified], &grid, Some(2)).is_none());
    }

    #[test]
    fn named_enchanted_and_damaged_items_are_not_used() {
        let diamond = OwnedRecipeIngredient::Simple("minecraft:diamond".into());
        let shears = OwnedRecipeIngredient::Simple("minecraft:shears".into());
        let mut named = ItemStack::new(1, &Item::DIAMOND);
        named.set_custom_name("Kept".into());
        let mut enchanted = ItemStack::new(1, &Item::DIAMOND);
        enchanted.add_enchantment(&pumpkin_data::enchantment::Enchantment::SHARPNESS, 1);
        let mut damaged = ItemStack::new(1, &Item::SHEARS);
        damaged.set_damage(1);
        let empty = [ItemStack::EMPTY.clone()];
        for stack in [named, enchanted] {
            assert!(
                plan_placement(
                    &[Some(GenericIngredient::Dynamic(&diamond))],
                    &[stack],
                    &empty,
                    Some(1),
                )
                .is_none()
            );
        }
        assert!(
            plan_placement(
                &[Some(GenericIngredient::Dynamic(&shears))],
                &[damaged],
                &empty,
                Some(1),
            )
            .is_none()
        );
    }

    #[test]
    fn changed_grid_aborts_without_overwriting_either_inventory() {
        let inventory = PlayerInventory::new(
            Arc::new(Mutex::new(EntityEquipment::new())),
            Arc::new(pumpkin_inventory::build_equipment_slots()),
        );
        inventory.set_stack(0, ItemStack::new(3, &Item::DIAMOND));
        let grid = CraftingInventory::new(2, 2);
        let old_grid: Vec<_> = (0..4).map(|slot| grid.get_stack(slot)).collect();
        let old_inventory = inventory.main_inventory.read().unwrap().to_vec();
        let diamond = OwnedRecipeIngredient::Simple("minecraft:diamond".into());
        let ingredients = [Some(GenericIngredient::Dynamic(&diamond)), None, None, None];
        let (new_inventory, new_grid) =
            plan_placement(&ingredients, &old_inventory, &old_grid, Some(1)).unwrap();
        grid.set_stack(1, ItemStack::new(1, &Item::STONE));
        assert!(!commit_placement(
            &inventory,
            &grid,
            &old_inventory,
            &old_grid,
            &new_inventory,
            &new_grid,
        ));
        assert_eq!(inventory.get_stack(0).item_count, 3);
        assert_eq!(grid.get_stack(1).item.id, Item::STONE.id);
        assert!(grid.get_stack(0).is_empty());
    }
}
