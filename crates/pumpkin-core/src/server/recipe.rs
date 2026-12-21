use std::sync::RwLock;

use pumpkin_data::recipes::{
    CRAFTING_RECIPE_IDS, CookingRecipeType, CraftingRecipeTypes, RECIPES_COOKING, RECIPES_CRAFTING,
    RECIPES_SMITHING_TRANSFORM, RECIPES_SMITHING_TRIM, RECIPES_STONECUTTING,
    SMITHING_TRANSFORM_RECIPE_IDS, SMITHING_TRIM_RECIPE_IDS, STONECUTTING_RECIPE_IDS,
};
use pumpkin_inventory::crafting::recipe_provider::RecipeProvider;
pub use pumpkin_protocol::codec::recipe::DynamicRecipe;
use pumpkin_protocol::java::client::play::RecipeDisplayRef;
use pumpkin_protocol::java::client::play::crafting_display_count;

/// A recipe-book display and its stable recipe key. Display IDs are scoped to the
/// current recipe table and are shared by packets and placement requests.
pub struct RecipeBookDisplay<'a> {
    pub id: i32,
    pub recipe_id: &'a str,
    pub display: RecipeDisplayRef<'a>,
}

#[must_use]
pub fn recipe_book_displays(dynamic: &[DynamicRecipe]) -> Vec<RecipeBookDisplay<'_>> {
    let mut displays = Vec::new();
    let mut id = 0;
    for (recipe, key) in RECIPES_CRAFTING.iter().zip(CRAFTING_RECIPE_IDS) {
        for offset in 0..crafting_display_count(recipe) {
            let display = match recipe {
                CraftingRecipeTypes::CraftingTransmute { material_count, .. } => {
                    RecipeDisplayRef::Transmute(
                        recipe,
                        material_count.0.saturating_add(offset as u8),
                    )
                }
                _ => RecipeDisplayRef::Crafting(recipe),
            };
            displays.push(RecipeBookDisplay {
                id,
                recipe_id: key,
                display,
            });
            id += 1;
        }
    }
    for recipe in RECIPES_COOKING {
        let (CookingRecipeType::Blasting(r)
        | CookingRecipeType::Smelting(r)
        | CookingRecipeType::Smoking(r)
        | CookingRecipeType::CampfireCooking(r)) = recipe;
        displays.push(RecipeBookDisplay {
            id,
            recipe_id: r.recipe_id,
            display: RecipeDisplayRef::Cooking(recipe),
        });
        id += 1;
    }
    for (recipe, key) in RECIPES_STONECUTTING.iter().zip(STONECUTTING_RECIPE_IDS) {
        displays.push(RecipeBookDisplay {
            id,
            recipe_id: key,
            display: RecipeDisplayRef::Stonecutting(recipe),
        });
        id += 1;
    }
    for (recipe, key) in RECIPES_SMITHING_TRIM.iter().zip(SMITHING_TRIM_RECIPE_IDS) {
        displays.push(RecipeBookDisplay {
            id,
            recipe_id: key,
            display: RecipeDisplayRef::SmithingTrim(recipe),
        });
        id += 1;
    }
    for (recipe, key) in RECIPES_SMITHING_TRANSFORM
        .iter()
        .zip(SMITHING_TRANSFORM_RECIPE_IDS)
    {
        displays.push(RecipeBookDisplay {
            id,
            recipe_id: key,
            display: RecipeDisplayRef::SmithingTransform(recipe),
        });
        id += 1;
    }
    for recipe in dynamic {
        if matches!(
            recipe,
            DynamicRecipe::Brewing(_) | DynamicRecipe::SpecialCrafting(_)
        ) {
            continue;
        }
        if let Some(key) = recipe.recipe_id() {
            displays.push(RecipeBookDisplay {
                id,
                recipe_id: key,
                display: RecipeDisplayRef::Dynamic(recipe),
            });
        }
        id += 1;
    }
    displays
}

pub struct RecipeManager {
    dynamic_recipes: RwLock<Vec<DynamicRecipe>>,
}

impl Default for RecipeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl RecipeManager {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            dynamic_recipes: RwLock::new(Vec::new()),
        }
    }

    pub fn add_recipe(&self, recipe: DynamicRecipe) {
        let mut recipes = self
            .dynamic_recipes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        recipes.push(recipe);
    }

    pub fn add_recipes(&self, new_recipes: impl IntoIterator<Item = DynamicRecipe>) {
        let mut recipes = self
            .dynamic_recipes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        recipes.extend(new_recipes);
    }

    pub fn set_recipes(&self, new_recipes: Vec<DynamicRecipe>) {
        let mut recipes = self
            .dynamic_recipes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *recipes = new_recipes;
    }

    pub fn clear(&self) {
        let mut recipes = self
            .dynamic_recipes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        recipes.clear();
    }

    pub fn get_dynamic_recipes_internal(&self) -> Vec<DynamicRecipe> {
        self.dynamic_recipes
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl RecipeProvider for RecipeManager {
    fn get_dynamic_recipes(&self) -> Vec<DynamicRecipe> {
        self.dynamic_recipes
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}
