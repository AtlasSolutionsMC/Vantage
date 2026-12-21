#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    #[allow(clippy::too_many_lines)]
    pub fn handle_place_recipe(
        &self,
        server: &Arc<Server>,
        player: &Arc<Player>,
        packet: &SPlaceRecipe,
    ) {
        use crate::net::java::recipe_helper::{
            GenericIngredient, commit_placement, plan_placement, return_grid_to_inventory,
        };
        use crate::server::recipe::{DynamicRecipe, recipe_book_displays};
        use pumpkin_data::recipes::{
            CookingRecipeType, CraftingRecipeTypes, RECIPES_COOKING, RECIPES_CRAFTING,
            RECIPES_SMITHING_TRANSFORM, RECIPES_SMITHING_TRIM, RECIPES_STONECUTTING,
        };
        use pumpkin_data::screen::WindowType;
        use pumpkin_inventory::crafting::recipe_provider::RecipeProvider;
        use pumpkin_protocol::java::client::play::{RecipeDisplayRef, crafting_display_count};

        if player.gamemode.load() == GameMode::Spectator {
            return;
        }
        let Ok(container_id) = u8::try_from(packet.container_id) else {
            return;
        };
        let screen_handler_arc = player
            .current_screen_handler
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        {
            let handler = screen_handler_arc
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if handler.sync_id() != container_id || !handler.can_use(player.as_ref()) {
                return;
            }
        }
        let Ok(target_id) = usize::try_from(packet.recipe_display_id.0) else {
            return;
        };
        let dynamic_recipes = server.recipe_manager.get_dynamic_recipes();
        let displays = recipe_book_displays(&dynamic_recipes);
        let Some(display) = displays
            .iter()
            .find(|display| display.id == packet.recipe_display_id.0)
        else {
            return;
        };
        if !player.has_recipe(display.recipe_id) {
            return;
        }
        let use_max = packet.use_max_items;

        let mut click_event = crate::plugin::api::events::player::player_recipe_book_click::PlayerRecipeBookClickEvent::new(
            player.clone(),
            display.recipe_id.to_string(),
            use_max,
        );
        click_event = server.plugin_manager.fire_blocking(server, click_event);
        if click_event.cancelled
            || player.gamemode.load() == GameMode::Spectator
            || !player.has_recipe(display.recipe_id)
        {
            return;
        }
        let use_max = click_event.make_all;

        // Count crafting display IDs.
        let crafting_display_count = RECIPES_CRAFTING
            .iter()
            .map(crafting_display_count)
            .sum::<usize>();
        let cooking_display_count = RECIPES_COOKING.len();
        let static_display_count = crafting_display_count
            + cooking_display_count
            + RECIPES_STONECUTTING.len()
            + RECIPES_SMITHING_TRIM.len()
            + RECIPES_SMITHING_TRANSFORM.len();

        let (window_type, grid_width, crafting_inv) = {
            let handler = screen_handler_arc
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if handler.sync_id() != container_id || !handler.can_use(player.as_ref()) {
                return;
            }
            let win_type = handler.window_type();
            match win_type {
                Some(WindowType::Crafting) => (
                    win_type,
                    3usize,
                    handler.get_behaviour().slots[1].get_inventory(),
                ),
                None => (
                    win_type,
                    2usize,
                    handler.get_behaviour().slots[1].get_inventory(),
                ),
                Some(WindowType::Furnace | WindowType::BlastFurnace | WindowType::Smoker) => (
                    win_type,
                    1usize,
                    handler.get_behaviour().slots[0].get_inventory(),
                ),
                _ => return,
            }
        };

        let is_cooking_window = matches!(
            window_type,
            Some(WindowType::Furnace | WindowType::BlastFurnace | WindowType::Smoker)
        );
        let grid_size = if is_cooking_window {
            1
        } else {
            grid_width * grid_width
        };
        let mut ingredient_slots: Vec<Option<GenericIngredient<'_>>> = vec![None; grid_size];

        if is_cooking_window {
            if target_id < crafting_display_count {
                return;
            }
            let cooking_id = target_id - crafting_display_count;
            if cooking_id < cooking_display_count {
                let ingredient = match (window_type, &RECIPES_COOKING[cooking_id]) {
                    (Some(WindowType::Furnace), CookingRecipeType::Smelting(r))
                    | (Some(WindowType::BlastFurnace), CookingRecipeType::Blasting(r))
                    | (Some(WindowType::Smoker), CookingRecipeType::Smoking(r)) => &r.ingredient,
                    _ => return,
                };
                ingredient_slots[0] = Some(GenericIngredient::Vanilla(ingredient));
            } else {
                use pumpkin_protocol::codec::recipe::OwnedCookingRecipeType;
                let Some(dynamic_id) = target_id.checked_sub(static_display_count) else {
                    return;
                };
                let Some(DynamicRecipe::Cooking(recipe)) = dynamic_recipes
                    .iter()
                    .filter(|r| {
                        !matches!(
                            r,
                            DynamicRecipe::Brewing(_) | DynamicRecipe::SpecialCrafting(_)
                        )
                    })
                    .nth(dynamic_id)
                else {
                    return;
                };
                let ingredient = match (window_type, recipe) {
                    (Some(WindowType::Furnace), OwnedCookingRecipeType::Smelting(r))
                    | (Some(WindowType::BlastFurnace), OwnedCookingRecipeType::Blasting(r))
                    | (Some(WindowType::Smoker), OwnedCookingRecipeType::Smoking(r)) => {
                        &r.ingredient
                    }
                    _ => return,
                };
                ingredient_slots[0] = Some(GenericIngredient::Dynamic(ingredient));
            }
        } else if target_id < crafting_display_count {
            // Crafting recipe
            let (recipe, transmute_count) = match display.display {
                RecipeDisplayRef::Crafting(recipe) => (recipe, None),
                RecipeDisplayRef::Transmute(recipe, count) => (recipe, Some(count)),
                _ => return,
            };

            match recipe {
                CraftingRecipeTypes::CraftingShaped { pattern, key, .. } => {
                    if pattern.len() > grid_width
                        || pattern.iter().any(|row| row.chars().count() > grid_width)
                    {
                        return;
                    }
                    for (row, row_str) in pattern.iter().enumerate() {
                        for (col, ch) in row_str.chars().enumerate() {
                            if ch != ' '
                                && let Some(ing) =
                                    key.iter().find_map(|(k, v)| (*k == ch).then_some(v))
                                && row * grid_width + col < grid_size
                            {
                                ingredient_slots[row * grid_width + col] =
                                    Some(GenericIngredient::Vanilla(ing));
                            }
                        }
                    }
                }
                CraftingRecipeTypes::CraftingShapeless { ingredients, .. } => {
                    if ingredients.len() > grid_size {
                        return;
                    }
                    for (i, ing) in ingredients.iter().enumerate().take(grid_size) {
                        ingredient_slots[i] = Some(GenericIngredient::Vanilla(ing));
                    }
                }
                CraftingRecipeTypes::CraftingTransmute {
                    input, material, ..
                } => {
                    let needed_materials = usize::from(transmute_count.unwrap_or(1));
                    if grid_size <= needed_materials {
                        return;
                    }
                    ingredient_slots[0] = Some(GenericIngredient::Vanilla(input));
                    for slot in ingredient_slots.iter_mut().skip(1).take(needed_materials) {
                        *slot = Some(GenericIngredient::Vanilla(material));
                    }
                }
                _ => return,
            }
        } else {
            let Some(dynamic_id) = target_id.checked_sub(static_display_count) else {
                return;
            };
            let Some(DynamicRecipe::Crafting(crafting)) = dynamic_recipes
                .iter()
                .filter(|r| {
                    !matches!(
                        r,
                        DynamicRecipe::Brewing(_) | DynamicRecipe::SpecialCrafting(_)
                    )
                })
                .nth(dynamic_id)
            else {
                return;
            };

            match crafting {
                pumpkin_protocol::codec::recipe::OwnedCraftingRecipe::Shaped {
                    pattern,
                    key,
                    ..
                } => {
                    if pattern.len() > grid_width
                        || pattern.iter().any(|row| row.chars().count() > grid_width)
                    {
                        return;
                    }
                    for (row, row_str) in pattern.iter().enumerate() {
                        for (col, ch) in row_str.chars().enumerate() {
                            if ch != ' '
                                && let Some((_, ing)) = key.iter().find(|(k, _)| *k == ch)
                                && row * grid_width + col < grid_size
                            {
                                ingredient_slots[row * grid_width + col] =
                                    Some(GenericIngredient::Dynamic(ing));
                            }
                        }
                    }
                }

                pumpkin_protocol::codec::recipe::OwnedCraftingRecipe::Shapeless {
                    ingredients,
                    ..
                } => {
                    if ingredients.len() > grid_size {
                        return;
                    }
                    for (i, ing) in ingredients.iter().enumerate().take(grid_size) {
                        ingredient_slots[i] = Some(GenericIngredient::Dynamic(ing));
                    }
                }
            }
        }

        let grid: Vec<_> = (0..grid_size)
            .map(|slot| crafting_inv.get_stack(slot))
            .collect();
        // Check if this exact recipe is already placed (determines stacking vs fresh fill).
        let recipe_matches = {
            let mut ok = true;
            for (idx, ing) in ingredient_slots.iter().enumerate() {
                let stack = &grid[idx];
                match ing {
                    None => {
                        if !stack.is_empty() {
                            ok = false;
                            break;
                        }
                    }
                    Some(ingredient) => {
                        if stack.is_empty() || !ingredient.match_item(stack.item) {
                            ok = false;
                            break;
                        }
                    }
                }
            }
            ok
        };

        // Read minimum count from occupied slots before clearing (needed for stacking).
        let current_min = if recipe_matches && !use_max {
            let mut min = u8::MAX;
            for (idx, ing) in ingredient_slots.iter().enumerate() {
                if ing.is_some() {
                    let stack = &grid[idx];
                    if !stack.is_empty() {
                        min = min.min(stack.item_count);
                    }
                }
            }
            if min == u8::MAX { 0 } else { min }
        } else {
            0
        };

        let inventory = player
            .inventory
            .main_inventory
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .to_vec();
        let requested = if use_max {
            None
        } else {
            Some(current_min.saturating_add(1))
        };
        let Some((new_inventory, new_grid)) =
            plan_placement(&ingredient_slots, &inventory, &grid, requested)
        else {
            let Some(cleared_inventory) = return_grid_to_inventory(&inventory, &grid) else {
                return;
            };
            let mut available = inventory.clone();
            available.extend(grid.iter().cloned());
            if plan_placement(&ingredient_slots, &available, &[], Some(1)).is_some() {
                return;
            }
            let current_handler = player
                .current_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !Arc::ptr_eq(&screen_handler_arc, &current_handler) {
                return;
            }
            let empty_grid = vec![pumpkin_data::item_stack::ItemStack::EMPTY.clone(); grid_size];
            if !commit_placement(
                &player.inventory,
                crafting_inv.as_ref(),
                &inventory,
                &grid,
                &cleared_inventory,
                &empty_grid,
            ) {
                return;
            }
            drop(current_handler);
            screen_handler_arc
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .send_content_updates();
            player.try_send_client_packet(
                &pumpkin_protocol::java::client::play::CPlaceGhostRecipe::new(
                    container_id,
                    display.display,
                ),
            );
            return;
        };

        let current_handler = player
            .current_screen_handler
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !Arc::ptr_eq(&screen_handler_arc, &current_handler) {
            return;
        }
        if !commit_placement(
            &player.inventory,
            crafting_inv.as_ref(),
            &inventory,
            &grid,
            &new_inventory,
            &new_grid,
        ) {
            return;
        }
        drop(current_handler);

        screen_handler_arc
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .send_content_updates();
    }
}
