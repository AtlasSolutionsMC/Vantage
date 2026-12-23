use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::packet::clientbound::play::RECIPE_BOOK_ADD;
use pumpkin_data::recipes::{
    CookingRecipeType, CraftingRecipeTypes, RECIPES_COOKING, RECIPES_CRAFTING,
    RECIPES_SMITHING_TRANSFORM, RECIPES_SMITHING_TRIM, RECIPES_STONECUTTING, RecipeCategoryTypes,
    RecipeIngredientTypes, RecipeResultStruct, SmithingTransformRecipe, SmithingTrimRecipe,
    StonecutterRecipe,
};
use pumpkin_macros::java_packet;
use pumpkin_util::version::JavaMinecraftVersion;
use std::borrow::Cow;
use std::{
    collections::{HashMap, HashSet},
    io::Write,
};

use crate::codec::item_stack_seralizer::ItemStackTemplateSerializer;
use crate::{ClientPacket, VarInt, WritingError, ser::NetworkWriteExt};

// Recipe Display type IDs
const RECIPE_DISPLAY_SHAPELESS: i32 = 0;
const RECIPE_DISPLAY_SHAPED: i32 = 1;
const RECIPE_DISPLAY_FURNACE: i32 = 2;
const RECIPE_DISPLAY_STONECUTTER: i32 = 3;
const RECIPE_DISPLAY_SMITHING: i32 = 4;

// Slot Display base type IDs (26.2)
const SLOT_DISPLAY_EMPTY: u32 = 0;
const SLOT_DISPLAY_ANY_FUEL: u32 = 1;
const SLOT_DISPLAY_ITEM: u32 = 4;
const SLOT_DISPLAY_ITEM_STACK: u32 = 5;
const SLOT_DISPLAY_COMPOSITE: u32 = 10;

const ENTRY_FLAG_NOTIFICATION: u8 = 0x01;
const ENTRY_FLAG_HIGHLIGHT: u8 = 0x02;

// RecipeBookCategory IDs
const CATEGORY_CRAFTING_BUILDING: i32 = 0;
const CATEGORY_CRAFTING_REDSTONE: i32 = 1;
const CATEGORY_CRAFTING_EQUIPMENT: i32 = 2;
const CATEGORY_CRAFTING_MISC: i32 = 3;
const CATEGORY_FURNACE_FOOD: i32 = 4;
const CATEGORY_FURNACE_BLOCKS: i32 = 5;
const CATEGORY_FURNACE_MISC: i32 = 6;
const CATEGORY_BLAST_FURNACE_BLOCKS: i32 = 7;
const CATEGORY_BLAST_FURNACE_MISC: i32 = 8;
const CATEGORY_SMOKER_FOOD: i32 = 9;
const CATEGORY_CAMPFIRE: i32 = 12;

use crate::codec::recipe::DynamicRecipe;

/// Clientbound packet that adds recipes to the client's recipe book.
/// `replace = true` means the client replaces its current recipe list.
#[java_packet(RECIPE_BOOK_ADD)]
pub struct CRecipeBookAdd<'a> {
    pub replace: bool,
    pub dynamic_recipes: &'a [DynamicRecipe],
    /// Global display IDs to send. `None` sends the entire display table.
    pub display_ids: Option<&'a [i32]>,
    pub highlight_ids: Option<&'a [i32]>,
}

impl<'a> CRecipeBookAdd<'a> {
    #[must_use]
    pub const fn new(replace: bool, dynamic_recipes: &'a [DynamicRecipe]) -> Self {
        Self {
            replace,
            dynamic_recipes,
            display_ids: None,
            highlight_ids: None,
        }
    }

    #[must_use]
    pub const fn selected(
        replace: bool,
        dynamic_recipes: &'a [DynamicRecipe],
        display_ids: &'a [i32],
    ) -> Self {
        Self {
            replace,
            dynamic_recipes,
            display_ids: Some(display_ids),
            highlight_ids: None,
        }
    }

    #[must_use]
    pub const fn with_highlights(mut self, highlights: &'a [i32]) -> Self {
        self.highlight_ids = Some(highlights);
        self
    }
}

#[derive(Clone, Copy)]
pub enum RecipeDisplayRef<'a> {
    Crafting(&'a CraftingRecipeTypes),
    Transmute(&'a CraftingRecipeTypes, u8),
    Cooking(&'a CookingRecipeType),
    Stonecutting(&'a StonecutterRecipe),
    SmithingTrim(&'a SmithingTrimRecipe),
    SmithingTransform(&'a SmithingTransformRecipe),
    Dynamic(&'a DynamicRecipe),
}

/// A transmute recipe can have one display per permitted material count.
#[must_use]
pub fn crafting_display_count(recipe: &CraftingRecipeTypes) -> usize {
    match recipe {
        CraftingRecipeTypes::CraftingSpecial(_)
        | CraftingRecipeTypes::CraftingDecoratedPot { .. } => 0,
        CraftingRecipeTypes::CraftingTransmute {
            material_count: (min, max),
            ..
        } => usize::from(max.saturating_sub(*min)) + 1,
        _ => 1,
    }
}

/// Writes the `RecipeDisplay` itself, without its book entry metadata or ID.
pub(super) fn write_ghost_display(
    write: &mut impl Write,
    display: RecipeDisplayRef<'_>,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    let table = &Item::CRAFTING_TABLE;
    let furnace = &Item::FURNACE;
    let blast = &Item::BLAST_FURNACE;
    let smoker = &Item::SMOKER;
    let campfire = &Item::CAMPFIRE;
    let result = match display {
        RecipeDisplayRef::Crafting(recipe) => write_entry(
            write,
            0,
            version,
            None,
            0,
            table,
            furnace,
            blast,
            smoker,
            campfire,
            Some(recipe),
            None,
            true,
            None,
        )?,
        RecipeDisplayRef::Transmute(recipe, count) => write_entry(
            write,
            0,
            version,
            None,
            0,
            table,
            furnace,
            blast,
            smoker,
            campfire,
            Some(recipe),
            None,
            true,
            Some(count),
        )?,
        RecipeDisplayRef::Cooking(recipe) => write_entry(
            write,
            0,
            version,
            None,
            0,
            table,
            furnace,
            blast,
            smoker,
            campfire,
            None,
            Some((recipe, 0)),
            true,
            None,
        )?,
        RecipeDisplayRef::Dynamic(DynamicRecipe::Crafting(recipe)) => {
            write_dynamic_crafting_entry(
                write,
                version,
                DynamicCraftingEntry {
                    display_id: 0,
                    group_id: None,
                    flags: 0,
                    crafting_table: table,
                    recipe,
                    ghost: true,
                },
            )?;
            true
        }
        RecipeDisplayRef::Dynamic(DynamicRecipe::Cooking(recipe)) => {
            use crate::codec::recipe::OwnedCookingRecipeType;
            let (recipe, station) = match recipe {
                OwnedCookingRecipeType::Smelting(r) => (r, furnace),
                OwnedCookingRecipeType::Blasting(r) => (r, blast),
                OwnedCookingRecipeType::Smoking(r) => (r, smoker),
                OwnedCookingRecipeType::CampfireCooking(r) => (r, campfire),
            };
            write_dynamic_cooking_entry(write, 0, version, None, 0, station, recipe, 0, true)?;
            true
        }
        station => {
            write_station_display(write, station, version)?;
            true
        }
    };
    if result {
        Ok(())
    } else {
        Err(WritingError::Message("Recipe has no book display".into()))
    }
}

fn write_trim_result_display_parts(
    write: &mut impl Write,
    base: &RecipeIngredientTypes,
    addition: &RecipeIngredientTypes,
    pattern: &str,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    write.write_var_int(&VarInt(7))?; // smithing_trim slot display
    write_ingredient_slot_display(write, base, version)?;
    write_ingredient_slot_display(write, addition, version)?;
    write_trim_pattern(write, pattern)
}

fn write_dynamic_trim_result_display_parts(
    write: &mut impl Write,
    base: &crate::codec::recipe::OwnedRecipeIngredient,
    addition: &crate::codec::recipe::OwnedRecipeIngredient,
    pattern: &str,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    write.write_var_int(&VarInt(7))?;
    write_dynamic_ingredient_slot_display(write, base, version)?;
    write_dynamic_ingredient_slot_display(write, addition, version)?;
    write_trim_pattern(write, pattern)
}

fn write_trim_pattern(write: &mut impl Write, pattern: &str) -> Result<(), WritingError> {
    let pattern = pumpkin_data::trim_pattern::TrimPattern::from_name(pattern)
        .ok_or_else(|| WritingError::Message(format!("Unknown trim pattern {pattern}")))?;
    write.write_var_int(&VarInt(pattern.id() as i32 + 1))
}

fn write_station_display(
    write: &mut impl Write,
    display: RecipeDisplayRef<'_>,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    let (station, kind) = match display {
        RecipeDisplayRef::Stonecutting(_)
        | RecipeDisplayRef::Dynamic(DynamicRecipe::Stonecutting(_)) => {
            (&Item::STONECUTTER, RECIPE_DISPLAY_STONECUTTER)
        }
        RecipeDisplayRef::SmithingTrim(_)
        | RecipeDisplayRef::SmithingTransform(_)
        | RecipeDisplayRef::Dynamic(
            DynamicRecipe::SmithingTrim(_) | DynamicRecipe::SmithingTransform(_),
        ) => (&Item::SMITHING_TABLE, RECIPE_DISPLAY_SMITHING),
        _ => {
            return Err(WritingError::Message(
                "Recipe has no station display".into(),
            ));
        }
    };
    write.write_var_int(&VarInt(kind))?;
    match display {
        RecipeDisplayRef::Stonecutting(r) => {
            write_ingredient_slot_display(write, &r.ingredient, version)?;
            write_result_slot_display(write, &r.result, version)?;
        }
        RecipeDisplayRef::SmithingTransform(r) => {
            for ingredient in [&r.template, &r.base, &r.addition] {
                write_ingredient_slot_display(write, ingredient, version)?;
            }
            write_result_slot_display(write, &r.result, version)?;
        }
        RecipeDisplayRef::SmithingTrim(r) => {
            write_ingredient_slot_display(write, &r.template, version)?;
            write_trim_result_display_parts(write, &r.base, &r.addition, r.pattern, version)?;
        }
        RecipeDisplayRef::Dynamic(DynamicRecipe::Stonecutting(r)) => {
            write_dynamic_ingredient_slot_display(write, &r.ingredient, version)?;
            write_dynamic_result_slot_display(write, &r.result, version)?;
        }
        RecipeDisplayRef::Dynamic(DynamicRecipe::SmithingTransform(r)) => {
            for ingredient in [&r.template, &r.base, &r.addition] {
                write_dynamic_ingredient_slot_display(write, ingredient, version)?;
            }
            write_dynamic_result_slot_display(write, &r.result, version)?;
        }
        RecipeDisplayRef::Dynamic(DynamicRecipe::SmithingTrim(r)) => {
            write_dynamic_ingredient_slot_display(write, &r.template, version)?;
            write_dynamic_trim_result_display_parts(
                write,
                &r.base,
                &r.addition,
                &r.pattern,
                version,
            )?;
        }
        _ => {
            return Err(WritingError::Message(
                "Recipe has no station display".into(),
            ));
        }
    }
    write_item_slot_display(write, station, version)
}

#[allow(clippy::too_many_arguments)]
fn write_station_entry(
    write: &mut impl Write,
    display_id: i32,
    version: JavaMinecraftVersion,
    group_id: Option<i32>,
    flags: u8,
    display: RecipeDisplayRef<'_>,
) -> Result<(), WritingError> {
    write.write_var_int(&VarInt(display_id))?;
    write_station_display(write, display, version)?;
    write_optional_var_int(write, group_id)?;
    let stonecutting = matches!(
        display,
        RecipeDisplayRef::Stonecutting(_)
            | RecipeDisplayRef::Dynamic(DynamicRecipe::Stonecutting(_))
    );
    write.write_var_int(&VarInt(if stonecutting { 10 } else { 11 }))?;
    match display {
        RecipeDisplayRef::Stonecutting(r) => {
            write_crafting_requirements(write, &[&r.ingredient], version)?;
        }
        RecipeDisplayRef::SmithingTrim(r) => {
            write_crafting_requirements(write, &[&r.template, &r.base, &r.addition], version)?;
        }
        RecipeDisplayRef::SmithingTransform(r) => {
            write_crafting_requirements(write, &[&r.template, &r.base, &r.addition], version)?;
        }
        RecipeDisplayRef::Dynamic(DynamicRecipe::Stonecutting(r)) => {
            write.write_bool(true)?;
            write.write_var_int(&VarInt(1))?;
            write_dynamic_ingredient_holderset(write, &r.ingredient, version)?;
        }
        RecipeDisplayRef::Dynamic(DynamicRecipe::SmithingTrim(r)) => {
            write.write_bool(true)?;
            write.write_var_int(&VarInt(3))?;
            for ingredient in [&r.template, &r.base, &r.addition] {
                write_dynamic_ingredient_holderset(write, ingredient, version)?;
            }
        }
        RecipeDisplayRef::Dynamic(DynamicRecipe::SmithingTransform(r)) => {
            write.write_bool(true)?;
            write.write_var_int(&VarInt(3))?;
            for ingredient in [&r.template, &r.base, &r.addition] {
                write_dynamic_ingredient_holderset(write, ingredient, version)?;
            }
        }
        _ => {
            return Err(WritingError::Message(
                "Recipe has no station display".into(),
            ));
        }
    }
    write.write_u8(flags)?;
    Ok(())
}

fn write_item_slot_display(
    write: &mut impl Write,
    item: &Item,
    _version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    write.write_var_int(&VarInt(SLOT_DISPLAY_ITEM as i32))?;
    write.write_var_int(&VarInt(item.id as i32))?;
    Ok(())
}

fn write_item_stack_slot_display(
    write: &mut impl Write,
    item: &Item,
    count: u8,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    let static_item = Item::from_id(item.id)
        .ok_or_else(|| WritingError::Message(format!("item id {} must exist", item.id)))?;
    let stack = ItemStack::new(count, static_item);
    // A result without an `id` lowers to air, which vanilla rejects as an item stack
    if stack.is_empty() {
        return write_empty_slot_display(write, version);
    }
    write.write_var_int(&VarInt(SLOT_DISPLAY_ITEM_STACK as i32))?;
    ItemStackTemplateSerializer::from(stack).write_with_version(write, &version)
}

fn write_empty_slot_display(
    write: &mut impl Write,
    _version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    write.write_var_int(&VarInt(SLOT_DISPLAY_EMPTY as i32))?;
    Ok(())
}

fn write_any_fuel_slot_display(
    write: &mut impl Write,
    _version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    write.write_var_int(&VarInt(SLOT_DISPLAY_ANY_FUEL as i32))?;
    Ok(())
}

fn resolve_item_tag(tag: &str, version: JavaMinecraftVersion) -> Option<Vec<&'static Item>> {
    let tag = tag.strip_prefix('#').unwrap_or(tag);
    let full_tag = if tag.contains(':') {
        Cow::Borrowed(tag)
    } else {
        Cow::Owned(format!("minecraft:{tag}"))
    };

    let item_names =
        pumpkin_data::tag::get_registry_key_tags(version, pumpkin_data::tag::RegistryKey::Item)
            .and_then(|map| map.get(full_tag.as_ref()))
            .map(|t| t.0)
            .or_else(|| {
                pumpkin_data::tag::get_tag_values(
                    pumpkin_data::tag::RegistryKey::Item,
                    full_tag.as_ref(),
                )
            })?;

    let mut items = Vec::new();
    for name in item_names {
        let key = name.strip_prefix("minecraft:").unwrap_or(name);
        if let Some(item) = Item::from_registry_key(key) {
            items.push(item);
        }
    }
    if items.is_empty() { None } else { Some(items) }
}

fn write_ingredient_slot_display(
    write: &mut impl Write,
    ingredient: &RecipeIngredientTypes,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    match ingredient {
        RecipeIngredientTypes::Simple(id) => {
            let key = id.strip_prefix("minecraft:").unwrap_or(id);
            if let Some(item) = Item::from_registry_key(key) {
                write_item_slot_display(write, item, version)?;
            } else {
                write_empty_slot_display(write, version)?;
            }
        }
        RecipeIngredientTypes::Tagged(tag) => {
            if let Some(items) = resolve_item_tag(tag, version) {
                if items.len() == 1 {
                    write_item_slot_display(write, items[0], version)?;
                } else {
                    write.write_var_int(&VarInt(SLOT_DISPLAY_COMPOSITE as i32))?;
                    write.write_var_int(&VarInt(items.len() as i32))?;
                    for item in &items {
                        write_item_slot_display(write, item, version)?;
                    }
                }
            } else {
                write_empty_slot_display(write, version)?;
            }
        }
        RecipeIngredientTypes::OneOf(ids) => {
            let mut items: Vec<&Item> = Vec::new();
            for id in *ids {
                let key = id.strip_prefix("minecraft:").unwrap_or(id);
                if let Some(item) = Item::from_registry_key(key) {
                    items.push(item);
                }
            }
            if items.is_empty() {
                write_empty_slot_display(write, version)?;
            } else if items.len() == 1 {
                write_item_slot_display(write, items[0], version)?;
            } else {
                write.write_var_int(&VarInt(SLOT_DISPLAY_COMPOSITE as i32))?;
                write.write_var_int(&VarInt(items.len() as i32))?;
                for item in &items {
                    write_item_slot_display(write, item, version)?;
                }
            }
        }
    }
    Ok(())
}

/// Write a single Ingredient as a `HolderSet`<Item> for craftingRequirements.
///
/// Vanilla wire format for `ByteBufCodecs.holderSet(Registries.ITEM)`:
///   VarInt(0)     -> named tag reference (followed by `ResourceLocation`)
///   VarInt(n + 1) -> direct list of n item IDs
fn write_ingredient_holderset(
    write: &mut impl Write,
    ingredient: &RecipeIngredientTypes,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    match ingredient {
        RecipeIngredientTypes::Simple(id) => {
            let key = id.strip_prefix("minecraft:").unwrap_or(id);
            // 1 item -> VarInt(1 + 1) = VarInt(2)
            write.write_var_int(&VarInt(2))?;
            if let Some(item) = Item::from_registry_key(key) {
                write.write_var_int(&VarInt(item.id as i32))?;
            } else {
                // Non-empty fallback item to prevent client UnsupportedOperationException
                write.write_var_int(&VarInt(0))?;
            }
        }
        RecipeIngredientTypes::Tagged(tag) => {
            if let Some(items) = resolve_item_tag(tag, version) {
                write.write_var_int(&VarInt(items.len() as i32 + 1))?;
                for item in &items {
                    write.write_var_int(&VarInt(item.id as i32))?;
                }
            } else {
                let tag = tag.strip_prefix('#').unwrap_or(tag);
                let full_tag = if tag.contains(':') {
                    tag.to_string()
                } else {
                    format!("minecraft:{tag}")
                };
                write.write_var_int(&VarInt(0))?;
                write.write_string(&full_tag)?;
            }
        }
        RecipeIngredientTypes::OneOf(ids) => {
            let items: Vec<i32> = ids
                .iter()
                .filter_map(|id| {
                    let key = id.strip_prefix("minecraft:").unwrap_or(id);
                    Item::from_registry_key(key).map(|item| item.id as i32)
                })
                .collect();
            if items.is_empty() {
                write.write_var_int(&VarInt(2))?;
                write.write_var_int(&VarInt(0))?;
            } else {
                write.write_var_int(&VarInt(items.len() as i32 + 1))?;
                for id in &items {
                    write.write_var_int(&VarInt(*id))?;
                }
            }
        }
    }
    Ok(())
}

/// Write the `craftingRequirements: Option<List<Ingredient>>` field (present).
fn write_crafting_requirements(
    write: &mut impl Write,
    slots: &[&RecipeIngredientTypes],
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    write.write_bool(true)?; // present
    write.write_var_int(&VarInt(slots.len() as i32))?;
    for slot in slots {
        write_ingredient_holderset(write, slot, version)?;
    }
    Ok(())
}

fn write_result_slot_display(
    write: &mut impl Write,
    result: &RecipeResultStruct,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    let key = result.id.strip_prefix("minecraft:").unwrap_or(result.id);
    if let Some(item) = Item::from_registry_key(key) {
        let mut stack = ItemStack::new(result.count, item);
        if stack.is_empty() {
            return write_empty_slot_display(write, version);
        }
        for (component, value) in result.components {
            stack.patch.push((*component, Some(value.clone_dyn())));
        }
        write.write_var_int(&VarInt(SLOT_DISPLAY_ITEM_STACK as i32))?;
        ItemStackTemplateSerializer::from(stack).write_with_version(write, &version)?;
    } else {
        write_empty_slot_display(write, version)?;
    }
    Ok(())
}

fn write_transmute_input_result(
    write: &mut impl Write,
    input: &RecipeIngredientTypes,
    count: u8,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    let items: Vec<&Item> = match input {
        RecipeIngredientTypes::Simple(id) => {
            Item::from_registry_key(id.strip_prefix("minecraft:").unwrap_or(id))
                .into_iter()
                .collect()
        }
        RecipeIngredientTypes::Tagged(tag) => resolve_item_tag(tag, version).unwrap_or_default(),
        RecipeIngredientTypes::OneOf(ids) => ids
            .iter()
            .filter_map(|id| Item::from_registry_key(id.strip_prefix("minecraft:").unwrap_or(id)))
            .collect(),
    };
    if items.is_empty() {
        return write_empty_slot_display(write, version);
    }
    write.write_var_int(&VarInt(SLOT_DISPLAY_COMPOSITE as i32))?;
    write.write_var_int(&VarInt(items.len() as i32))?;
    for item in items {
        write_item_stack_slot_display(write, item, count, version)?;
    }
    Ok(())
}

fn write_optional_var_int(write: &mut impl Write, value: Option<i32>) -> Result<(), WritingError> {
    let encoded = value.map_or(Ok(0), |v| {
        v.checked_add(1)
            .ok_or_else(|| WritingError::Message(format!("group id {v} overflow")))
    })?;
    write.write_var_int(&VarInt(encoded))?;
    Ok(())
}
const fn entry_flags(replace: bool, notification: bool, highlight: bool) -> u8 {
    (if notification && !replace {
        ENTRY_FLAG_NOTIFICATION
    } else {
        0
    }) | (if highlight { ENTRY_FLAG_HIGHLIGHT } else { 0 })
}

const fn crafting_category(cat: &RecipeCategoryTypes) -> i32 {
    match cat {
        RecipeCategoryTypes::Equipment => CATEGORY_CRAFTING_EQUIPMENT,
        RecipeCategoryTypes::Building | RecipeCategoryTypes::Blocks => CATEGORY_CRAFTING_BUILDING,
        RecipeCategoryTypes::Restone => CATEGORY_CRAFTING_REDSTONE,
        RecipeCategoryTypes::Food | RecipeCategoryTypes::Misc => CATEGORY_CRAFTING_MISC,
    }
}

/// Write a single `RecipeDisplayEntry` + flags byte.
/// Returns `Ok(true)` if written, `Ok(false)` if skipped (special recipe).
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn write_entry(
    write: &mut impl Write,
    display_id: i32,
    version: JavaMinecraftVersion,
    group_id: Option<i32>,
    flags: u8,
    crafting_table: &Item,
    furnace: &Item,
    blast_furnace: &Item,
    smoker: &Item,
    campfire: &Item,
    crafting_recipe: Option<&CraftingRecipeTypes>,
    cooking_recipe: Option<(&CookingRecipeType, i32)>,
    ghost: bool,
    transmute_count: Option<u8>,
) -> Result<bool, WritingError> {
    if let Some(recipe) = crafting_recipe {
        match recipe {
            CraftingRecipeTypes::CraftingShaped {
                category,
                pattern,
                key,
                result,
                ..
            } => {
                // Compute width and height from pattern
                let height = pattern.len() as i32;
                let width = pattern.first().map_or(0, |r| r.len()) as i32;

                // RecipeDisplayId
                if !ghost {
                    write.write_var_int(&VarInt(display_id))?;
                }
                // RecipeDisplay type = shaped (1)
                write.write_var_int(&VarInt(RECIPE_DISPLAY_SHAPED))?;
                // width, height
                write.write_var_int(&VarInt(width))?;
                write.write_var_int(&VarInt(height))?;
                // ingredients: flat list, row by row
                write.write_var_int(&VarInt(width * height))?;
                for row in *pattern {
                    for ch in row.chars() {
                        if ch == ' ' {
                            write_empty_slot_display(write, version)?;
                        } else if let Some((_, ingredient)) = key.iter().find(|(k, _)| *k == ch) {
                            write_ingredient_slot_display(write, ingredient, version)?;
                        } else {
                            write_empty_slot_display(write, version)?;
                        }
                    }
                }
                // result
                write_result_slot_display(write, result, version)?;
                // craftingStation
                write_item_slot_display(write, crafting_table, version)?;
                if ghost {
                    return Ok(true);
                }
                // group: OptionalVarInt
                write_optional_var_int(write, group_id)?;
                // category
                write.write_var_int(&VarInt(crafting_category(category)))?;
                // craftingRequirements: one HolderSet per non-empty grid slot
                // (Ingredient cannot be empty, so empty slots must be excluded)
                {
                    let mut slots: Vec<&RecipeIngredientTypes> = Vec::new();
                    for row in *pattern {
                        for ch in row.chars() {
                            if ch != ' '
                                && let Some((_, ing)) = key.iter().find(|(k, _)| *k == ch)
                            {
                                slots.push(ing);
                            }
                        }
                    }
                    write_crafting_requirements(write, &slots, version)?;
                };
                write.write_u8(flags)?;
            }
            CraftingRecipeTypes::CraftingShapeless {
                category,
                ingredients,
                result,
                ..
            } => {
                // RecipeDisplayId
                if !ghost {
                    write.write_var_int(&VarInt(display_id))?;
                }
                // RecipeDisplay type = shapeless (0)
                write.write_var_int(&VarInt(RECIPE_DISPLAY_SHAPELESS))?;
                // ingredients list
                write.write_var_int(&VarInt(ingredients.len() as i32))?;
                for ing in *ingredients {
                    write_ingredient_slot_display(write, ing, version)?;
                }
                // result
                write_result_slot_display(write, result, version)?;
                // craftingStation
                write_item_slot_display(write, crafting_table, version)?;
                if ghost {
                    return Ok(true);
                }
                // group: OptionalVarInt
                write_optional_var_int(write, group_id)?;
                // category
                write.write_var_int(&VarInt(crafting_category(category)))?;
                // craftingRequirements: one HolderSet per ingredient
                {
                    let slots: Vec<&RecipeIngredientTypes> = ingredients.iter().collect();
                    write_crafting_requirements(write, &slots, version)?;
                };
                write.write_u8(flags)?;
            }
            CraftingRecipeTypes::CraftingTransmute {
                category,
                input,
                material,
                add_material_count_to_result,
                result,
                ..
            } => {
                let count = transmute_count.unwrap_or(1);
                if !ghost {
                    write.write_var_int(&VarInt(display_id))?;
                }
                write.write_var_int(&VarInt(RECIPE_DISPLAY_SHAPELESS))?;
                write.write_var_int(&VarInt(1 + i32::from(count)))?;
                write_ingredient_slot_display(write, input, version)?;
                for _ in 0..count {
                    write_ingredient_slot_display(write, material, version)?;
                }
                let result_count = result
                    .count
                    .saturating_add(if *add_material_count_to_result {
                        count
                    } else {
                        0
                    });
                if result.id == "minecraft:air" {
                    write_transmute_input_result(write, input, result_count, version)?;
                } else {
                    write_result_slot_display(
                        write,
                        &RecipeResultStruct {
                            id: result.id,
                            count: result_count,
                            components: result.components,
                        },
                        version,
                    )?;
                }
                write_item_slot_display(write, crafting_table, version)?;
                if ghost {
                    return Ok(true);
                }
                write_optional_var_int(write, group_id)?;
                write.write_var_int(&VarInt(crafting_category(category)))?;
                let mut requirements = vec![input];
                requirements.extend(std::iter::repeat_n(material, usize::from(count)));
                write_crafting_requirements(write, &requirements, version)?;
                write.write_u8(flags)?;
            }
            // Skip special/decorated_pot recipes as they have no useful display
            CraftingRecipeTypes::CraftingDecoratedPot { .. }
            | CraftingRecipeTypes::CraftingSpecial(_) => {
                return Ok(false);
            }
        }
        return Ok(true);
    }

    if let Some((recipe, book_category)) = cooking_recipe {
        let (cooking, station) = match recipe {
            CookingRecipeType::Smelting(r) => (r, furnace),
            CookingRecipeType::Blasting(r) => (r, blast_furnace),
            CookingRecipeType::Smoking(r) => (r, smoker),
            CookingRecipeType::CampfireCooking(r) => (r, campfire),
        };

        if !ghost {
            write.write_var_int(&VarInt(display_id))?;
        }
        // RecipeDisplay type = furnace (2)
        write.write_var_int(&VarInt(RECIPE_DISPLAY_FURNACE))?;
        // ingredient
        write_ingredient_slot_display(write, &cooking.ingredient, version)?;
        // fuel: AnyFuel
        write_any_fuel_slot_display(write, version)?;
        // result
        write_result_slot_display(write, &cooking.result, version)?;
        // craftingStation
        write_item_slot_display(write, station, version)?;
        // duration
        write.write_var_int(&VarInt(cooking.cookingtime))?;
        // experience
        write.write_f32_be(cooking.experience)?;
        if ghost {
            return Ok(true);
        }
        // group: OptionalVarInt
        write_optional_var_int(write, group_id)?;
        // category
        write.write_var_int(&VarInt(book_category))?;
        // craftingRequirements: the single ingredient
        write_crafting_requirements(write, &[&cooking.ingredient], version)?;
        write.write_u8(flags)?;
        return Ok(true);
    }

    Ok(false)
}

#[allow(clippy::too_many_lines)]
impl ClientPacket for CRecipeBookAdd<'_> {
    fn write_packet_data(
        &self,
        write: impl Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        let mut write = write;

        // Station items (these IDs are stable across all versions we support)
        let crafting_table = Item::from_registry_key("crafting_table")
            .ok_or_else(|| WritingError::Message("crafting_table item must exist".into()))?;
        let furnace = Item::from_registry_key("furnace")
            .ok_or_else(|| WritingError::Message("furnace item must exist".into()))?;
        let blast_furnace = Item::from_registry_key("blast_furnace")
            .ok_or_else(|| WritingError::Message("blast_furnace item must exist".into()))?;
        let smoker = Item::from_registry_key("smoker")
            .ok_or_else(|| WritingError::Message("smoker item must exist".into()))?;
        let campfire = Item::from_registry_key("campfire")
            .ok_or_else(|| WritingError::Message("campfire item must exist".into()))?;

        let crafting_count: usize = RECIPES_CRAFTING.iter().map(crafting_display_count).sum();
        let dynamic_count = self
            .dynamic_recipes
            .iter()
            .filter(|r| {
                !matches!(
                    r,
                    DynamicRecipe::Brewing(_) | DynamicRecipe::SpecialCrafting(_)
                )
            })
            .count();
        let total = crafting_count
            + RECIPES_COOKING.len()
            + RECIPES_STONECUTTING.len()
            + RECIPES_SMITHING_TRIM.len()
            + RECIPES_SMITHING_TRANSFORM.len()
            + dynamic_count;
        let selected: Option<HashSet<i32>> =
            self.display_ids.map(|ids| ids.iter().copied().collect());
        let includes = |id: i32| selected.as_ref().is_none_or(|ids| ids.contains(&id));
        let count = (0..total).filter(|&id| includes(id as i32)).count();

        // Entry count (VarInt)
        write.write_var_int(&VarInt(count as i32))?;

        let mut display_id: i32 = 0;
        let mut group_ids: HashMap<Cow<'_, str>, i32> = HashMap::new();
        let mut next_group_id: i32 = 0;
        let highlighted = |id: i32| {
            self.highlight_ids
                .map_or(!self.replace, |ids| ids.contains(&id))
        };

        // Write crafting recipes
        for recipe in RECIPES_CRAFTING {
            if matches!(
                recipe,
                CraftingRecipeTypes::CraftingSpecial(_)
                    | CraftingRecipeTypes::CraftingDecoratedPot { .. }
            ) {
                continue;
            }
            let (group, notification) = match recipe {
                CraftingRecipeTypes::CraftingShaped {
                    group,
                    show_notification,
                    ..
                } => (group.map(Cow::Borrowed), *show_notification),
                CraftingRecipeTypes::CraftingShapeless { group, .. }
                | CraftingRecipeTypes::CraftingTransmute { group, .. } => {
                    (group.map(Cow::Borrowed), true)
                }
                CraftingRecipeTypes::CraftingDecoratedPot { .. }
                | CraftingRecipeTypes::CraftingSpecial(_) => (None, true),
            };
            let group_id = resolve_group_id_owned(&mut group_ids, &mut next_group_id, group);
            let min_count = match recipe {
                CraftingRecipeTypes::CraftingTransmute { material_count, .. } => material_count.0,
                _ => 0,
            };
            for offset in 0..crafting_display_count(recipe) {
                if includes(display_id) {
                    let flags = entry_flags(self.replace, notification, highlighted(display_id));
                    let count = matches!(recipe, CraftingRecipeTypes::CraftingTransmute { .. })
                        .then_some(min_count.saturating_add(offset as u8));
                    write_entry(
                        &mut write,
                        display_id,
                        *version,
                        group_id,
                        flags,
                        crafting_table,
                        furnace,
                        blast_furnace,
                        smoker,
                        campfire,
                        Some(recipe),
                        None,
                        false,
                        count,
                    )?;
                }
                display_id += 1;
            }
        }

        // Write cooking recipes
        for recipe in RECIPES_COOKING {
            let (book_category, group) = match recipe {
                CookingRecipeType::Smelting(r) => (
                    match r.category {
                        RecipeCategoryTypes::Food => CATEGORY_FURNACE_FOOD,
                        RecipeCategoryTypes::Blocks => CATEGORY_FURNACE_BLOCKS,
                        _ => CATEGORY_FURNACE_MISC,
                    },
                    r.group,
                ),
                CookingRecipeType::Blasting(r) => (
                    match r.category {
                        RecipeCategoryTypes::Blocks => CATEGORY_BLAST_FURNACE_BLOCKS,
                        _ => CATEGORY_BLAST_FURNACE_MISC,
                    },
                    r.group,
                ),
                CookingRecipeType::Smoking(r) => (CATEGORY_SMOKER_FOOD, r.group),
                CookingRecipeType::CampfireCooking(r) => (CATEGORY_CAMPFIRE, r.group),
            };
            let group_id = resolve_group_id_owned(
                &mut group_ids,
                &mut next_group_id,
                group.map(Cow::Borrowed),
            );
            if !includes(display_id) {
                display_id += 1;
                continue;
            }
            let flags = entry_flags(self.replace, true, highlighted(display_id));
            write_entry(
                &mut write,
                display_id,
                *version,
                group_id,
                flags,
                crafting_table,
                furnace,
                blast_furnace,
                smoker,
                campfire,
                None,
                Some((recipe, book_category)),
                false,
                None,
            )?;
            display_id += 1;
        }

        for recipe in RECIPES_STONECUTTING {
            let group_id = resolve_group_id_owned(
                &mut group_ids,
                &mut next_group_id,
                recipe.group.map(Cow::Borrowed),
            );
            if includes(display_id) {
                write_station_entry(
                    &mut write,
                    display_id,
                    *version,
                    group_id,
                    entry_flags(self.replace, true, highlighted(display_id)),
                    RecipeDisplayRef::Stonecutting(recipe),
                )?;
            }
            display_id += 1;
        }
        for display in RECIPES_SMITHING_TRIM
            .iter()
            .map(RecipeDisplayRef::SmithingTrim)
            .chain(
                RECIPES_SMITHING_TRANSFORM
                    .iter()
                    .map(RecipeDisplayRef::SmithingTransform),
            )
        {
            if includes(display_id) {
                write_station_entry(
                    &mut write,
                    display_id,
                    *version,
                    None,
                    entry_flags(self.replace, true, highlighted(display_id)),
                    display,
                )?;
            }
            display_id += 1;
        }

        // Write dynamic recipes
        for recipe in self.dynamic_recipes {
            match recipe {
                DynamicRecipe::Crafting(crafting) => {
                    let (group, flags) = match crafting {
                        crate::codec::recipe::OwnedCraftingRecipe::Shaped {
                            group,
                            show_notification,
                            ..
                        } => (
                            group.as_deref().map(Cow::Borrowed),
                            entry_flags(self.replace, *show_notification, highlighted(display_id)),
                        ),
                        crate::codec::recipe::OwnedCraftingRecipe::Shapeless { group, .. } => (
                            group.as_deref().map(Cow::Borrowed),
                            entry_flags(self.replace, true, highlighted(display_id)),
                        ),
                    };
                    let group_id =
                        resolve_group_id_owned(&mut group_ids, &mut next_group_id, group);
                    if !includes(display_id) {
                        display_id += 1;
                        continue;
                    }
                    write_dynamic_crafting_entry(
                        &mut write,
                        *version,
                        DynamicCraftingEntry {
                            display_id,
                            group_id,
                            flags,
                            crafting_table,
                            recipe: crafting,
                            ghost: false,
                        },
                    )?;
                }
                DynamicRecipe::Cooking(cooking) => {
                    let (book_category, group, owned_cooking) = match cooking {
                        crate::codec::recipe::OwnedCookingRecipeType::Smelting(r) => (
                            match r.category {
                                RecipeCategoryTypes::Food => CATEGORY_FURNACE_FOOD,
                                RecipeCategoryTypes::Blocks => CATEGORY_FURNACE_BLOCKS,
                                _ => CATEGORY_FURNACE_MISC,
                            },
                            r.group.as_deref().map(Cow::Borrowed),
                            r,
                        ),
                        crate::codec::recipe::OwnedCookingRecipeType::Blasting(r) => (
                            match r.category {
                                RecipeCategoryTypes::Blocks => CATEGORY_BLAST_FURNACE_BLOCKS,
                                _ => CATEGORY_BLAST_FURNACE_MISC,
                            },
                            r.group.as_deref().map(Cow::Borrowed),
                            r,
                        ),
                        crate::codec::recipe::OwnedCookingRecipeType::Smoking(r) => (
                            CATEGORY_SMOKER_FOOD,
                            r.group.as_deref().map(Cow::Borrowed),
                            r,
                        ),
                        crate::codec::recipe::OwnedCookingRecipeType::CampfireCooking(r) => {
                            (CATEGORY_CAMPFIRE, r.group.as_deref().map(Cow::Borrowed), r)
                        }
                    };
                    let station = match cooking {
                        crate::codec::recipe::OwnedCookingRecipeType::Smelting(_) => furnace,
                        crate::codec::recipe::OwnedCookingRecipeType::Blasting(_) => blast_furnace,
                        crate::codec::recipe::OwnedCookingRecipeType::Smoking(_) => smoker,
                        crate::codec::recipe::OwnedCookingRecipeType::CampfireCooking(_) => {
                            campfire
                        }
                    };

                    let group_id =
                        resolve_group_id_owned(&mut group_ids, &mut next_group_id, group);
                    if !includes(display_id) {
                        display_id += 1;
                        continue;
                    }
                    let flags = entry_flags(self.replace, true, highlighted(display_id));
                    write_dynamic_cooking_entry(
                        &mut write,
                        display_id,
                        *version,
                        group_id,
                        flags,
                        station,
                        owned_cooking,
                        book_category,
                        false,
                    )?;
                }
                DynamicRecipe::Stonecutting(stonecutting) => {
                    let group_id = resolve_group_id_owned(
                        &mut group_ids,
                        &mut next_group_id,
                        stonecutting.group.as_deref().map(Cow::Borrowed),
                    );
                    if includes(display_id) {
                        write_station_entry(
                            &mut write,
                            display_id,
                            *version,
                            group_id,
                            entry_flags(self.replace, true, highlighted(display_id)),
                            RecipeDisplayRef::Dynamic(recipe),
                        )?;
                    }
                }
                DynamicRecipe::SmithingTransform(_) | DynamicRecipe::SmithingTrim(_) => {
                    if includes(display_id) {
                        write_station_entry(
                            &mut write,
                            display_id,
                            *version,
                            None,
                            entry_flags(self.replace, true, highlighted(display_id)),
                            RecipeDisplayRef::Dynamic(recipe),
                        )?;
                    }
                }
                DynamicRecipe::Brewing(_) | DynamicRecipe::SpecialCrafting(_) => {
                    continue;
                }
            }
            display_id += 1;
        }

        // replace flag
        write.write_bool(self.replace)?;
        Ok(())
    }
}

fn resolve_group_id_owned<'a>(
    group_ids: &mut HashMap<Cow<'a, str>, i32>,
    next_group_id: &mut i32,
    group: Option<Cow<'a, str>>,
) -> Option<i32> {
    let key = group?;
    Some(*group_ids.entry(key).or_insert_with(|| {
        let id = *next_group_id;
        *next_group_id += 1;
        id
    }))
}

fn write_dynamic_ingredient_slot_display(
    write: &mut impl Write,
    ingredient: &crate::codec::recipe::OwnedRecipeIngredient,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    match ingredient {
        crate::codec::recipe::OwnedRecipeIngredient::Simple(id) => {
            let key = id.strip_prefix("minecraft:").unwrap_or(id);
            if let Some(item) = Item::from_registry_key(key) {
                write_item_slot_display(write, item, version)?;
            } else {
                write_empty_slot_display(write, version)?;
            }
        }
        crate::codec::recipe::OwnedRecipeIngredient::Tagged(tag) => {
            if let Some(items) = resolve_item_tag(tag, version) {
                if items.len() == 1 {
                    write_item_slot_display(write, items[0], version)?;
                } else {
                    write.write_var_int(&VarInt(SLOT_DISPLAY_COMPOSITE as i32))?;
                    write.write_var_int(&VarInt(items.len() as i32))?;
                    for item in &items {
                        write_item_slot_display(write, item, version)?;
                    }
                }
            } else {
                write_empty_slot_display(write, version)?;
            }
        }
        crate::codec::recipe::OwnedRecipeIngredient::OneOf(ids) => {
            let items: Vec<&Item> = ids
                .iter()
                .filter_map(|id| {
                    let key = id.strip_prefix("minecraft:").unwrap_or(id);
                    Item::from_registry_key(key)
                })
                .collect();

            if items.is_empty() {
                write_empty_slot_display(write, version)?;
            } else if items.len() == 1 {
                write_item_slot_display(write, items[0], version)?;
            } else {
                write.write_var_int(&VarInt(SLOT_DISPLAY_COMPOSITE as i32))?;
                write.write_var_int(&VarInt(items.len() as i32))?;
                for item in &items {
                    write_item_slot_display(write, item, version)?;
                }
            }
        }
    }
    Ok(())
}

fn write_dynamic_ingredient_holderset(
    write: &mut impl Write,
    ingredient: &crate::codec::recipe::OwnedRecipeIngredient,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    match ingredient {
        crate::codec::recipe::OwnedRecipeIngredient::Simple(id) => {
            let key = id.strip_prefix("minecraft:").unwrap_or(id);
            write.write_var_int(&VarInt(2))?;
            if let Some(item) = Item::from_registry_key(key) {
                write.write_var_int(&VarInt(item.id as i32))?;
            } else {
                write.write_var_int(&VarInt(0))?;
            }
        }
        crate::codec::recipe::OwnedRecipeIngredient::Tagged(tag) => {
            if let Some(items) = resolve_item_tag(tag, version) {
                write.write_var_int(&VarInt(items.len() as i32 + 1))?;
                for item in &items {
                    write.write_var_int(&VarInt(item.id as i32))?;
                }
            } else {
                let tag = tag.strip_prefix('#').unwrap_or(tag);
                let full_tag = if tag.contains(':') {
                    tag.to_string()
                } else {
                    format!("minecraft:{tag}")
                };
                write.write_var_int(&VarInt(0))?;
                write.write_string(&full_tag)?;
            }
        }
        crate::codec::recipe::OwnedRecipeIngredient::OneOf(ids) => {
            let items: Vec<i32> = ids
                .iter()
                .filter_map(|id| {
                    let key = id.strip_prefix("minecraft:").unwrap_or(id);
                    Item::from_registry_key(key).map(|item| item.id as i32)
                })
                .collect();
            if items.is_empty() {
                write.write_var_int(&VarInt(2))?;
                write.write_var_int(&VarInt(0))?;
            } else {
                write.write_var_int(&VarInt(items.len() as i32 + 1))?;
                for id in &items {
                    write.write_var_int(&VarInt(*id))?;
                }
            }
        }
    }
    Ok(())
}

fn write_dynamic_result_slot_display(
    write: &mut impl Write,
    result: &crate::codec::recipe::OwnedRecipeResult,
    version: JavaMinecraftVersion,
) -> Result<(), WritingError> {
    let key = result
        .item_id
        .strip_prefix("minecraft:")
        .unwrap_or(&result.item_id);
    if let Some(item) = Item::from_registry_key(key) {
        write_item_stack_slot_display(write, item, result.count, version)?;
    } else {
        write_empty_slot_display(write, version)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct DynamicCraftingEntry<'a> {
    display_id: i32,
    group_id: Option<i32>,
    flags: u8,
    crafting_table: &'a Item,
    recipe: &'a crate::codec::recipe::OwnedCraftingRecipe,
    ghost: bool,
}

fn write_dynamic_crafting_entry(
    write: &mut impl Write,
    version: JavaMinecraftVersion,
    entry: DynamicCraftingEntry<'_>,
) -> Result<(), WritingError> {
    let DynamicCraftingEntry {
        display_id,
        group_id,
        flags,
        crafting_table,
        recipe,
        ghost,
    } = entry;
    match recipe {
        crate::codec::recipe::OwnedCraftingRecipe::Shaped {
            category,
            pattern,
            key,
            result,
            ..
        } => {
            let height = pattern.len() as i32;
            let width = pattern.first().map_or(0, String::len) as i32;

            if !ghost {
                write.write_var_int(&VarInt(display_id))?;
            }
            write.write_var_int(&VarInt(RECIPE_DISPLAY_SHAPED))?;
            write.write_var_int(&VarInt(width))?;
            write.write_var_int(&VarInt(height))?;
            write.write_var_int(&VarInt(width * height))?;
            for row in pattern {
                for ch in row.chars() {
                    if ch == ' ' {
                        write_empty_slot_display(write, version)?;
                    } else if let Some((_, ingredient)) = key.iter().find(|(k, _)| *k == ch) {
                        write_dynamic_ingredient_slot_display(write, ingredient, version)?;
                    } else {
                        write_empty_slot_display(write, version)?;
                    }
                }
            }
            write_dynamic_result_slot_display(write, result, version)?;
            write_item_slot_display(write, crafting_table, version)?;
            if ghost {
                return Ok(());
            }
            write_optional_var_int(write, group_id)?;
            write.write_var_int(&VarInt(crafting_category(category)))?;

            let mut slots: Vec<&crate::codec::recipe::OwnedRecipeIngredient> = Vec::new();
            for row in pattern {
                for ch in row.chars() {
                    if ch != ' '
                        && let Some((_, ing)) = key.iter().find(|(k, _)| *k == ch)
                    {
                        slots.push(ing);
                    }
                }
            }
            write.write_bool(true)?; // present
            write.write_var_int(&VarInt(slots.len() as i32))?;
            for ing in slots {
                write_dynamic_ingredient_holderset(write, ing, version)?;
            }
            write.write_u8(flags)?;
        }
        crate::codec::recipe::OwnedCraftingRecipe::Shapeless {
            category,
            ingredients,
            result,
            ..
        } => {
            if !ghost {
                write.write_var_int(&VarInt(display_id))?;
            }
            write.write_var_int(&VarInt(RECIPE_DISPLAY_SHAPELESS))?;
            write.write_var_int(&VarInt(ingredients.len() as i32))?;
            for ing in ingredients {
                write_dynamic_ingredient_slot_display(write, ing, version)?;
            }
            write_dynamic_result_slot_display(write, result, version)?;
            write_item_slot_display(write, crafting_table, version)?;
            if ghost {
                return Ok(());
            }
            write_optional_var_int(write, group_id)?;
            write.write_var_int(&VarInt(crafting_category(category)))?;

            write.write_bool(true)?;
            write.write_var_int(&VarInt(ingredients.len() as i32))?;
            for ing in ingredients {
                write_dynamic_ingredient_holderset(write, ing, version)?;
            }
            write.write_u8(flags)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_dynamic_cooking_entry(
    write: &mut impl Write,
    display_id: i32,
    version: JavaMinecraftVersion,
    group_id: Option<i32>,
    flags: u8,
    station: &Item,
    cooking: &crate::codec::recipe::OwnedCookingRecipe,
    book_category: i32,
    ghost: bool,
) -> Result<(), WritingError> {
    if !ghost {
        write.write_var_int(&VarInt(display_id))?;
    }
    write.write_var_int(&VarInt(RECIPE_DISPLAY_FURNACE))?;
    write_dynamic_ingredient_slot_display(write, &cooking.ingredient, version)?;
    write_any_fuel_slot_display(write, version)?;
    write_dynamic_result_slot_display(write, &cooking.result, version)?;
    write_item_slot_display(write, station, version)?;
    write.write_var_int(&VarInt(cooking.cooking_time))?;
    write.write_f32_be(cooking.experience)?;
    if ghost {
        return Ok(());
    }
    write_optional_var_int(write, group_id)?;
    write.write_var_int(&VarInt(book_category))?;
    write.write_bool(true)?;
    write.write_var_int(&VarInt(1))?;
    write_dynamic_ingredient_holderset(write, &cooking.ingredient, version)?;
    write.write_u8(flags)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ser::NetworkReadExt;

    #[test]
    fn air_result_writes_the_empty_slot_display() {
        let result = RecipeResultStruct {
            id: "minecraft:air",
            count: 1,
            components: &[],
        };
        for version in [JavaMinecraftVersion::V_1_21_2, JavaMinecraftVersion::V_26_4] {
            let mut bytes = Vec::new();
            write_result_slot_display(&mut bytes, &result, version).unwrap();
            assert_eq!(bytes, [SLOT_DISPLAY_EMPTY as u8]);
        }
    }

    #[test]
    fn vanilla_recipes_serialize_for_every_recipe_book_version() {
        let packet = CRecipeBookAdd::new(true, &[]);
        for version in [JavaMinecraftVersion::V_1_21_2, JavaMinecraftVersion::V_26_4] {
            packet.write_packet_data(Vec::new(), &version).unwrap();
        }
    }

    #[test]
    fn selected_entries_keep_global_ids_and_ghosts_contain_only_the_display() {
        use crate::java::client::play::CPlaceGhostRecipe;

        let version = JavaMinecraftVersion::V_26_4;
        let recipe = RECIPES_CRAFTING
            .iter()
            .find(|recipe| matches!(recipe, CraftingRecipeTypes::CraftingShapeless { .. }))
            .unwrap();
        let mut ghost = Vec::new();
        CPlaceGhostRecipe::new(7, RecipeDisplayRef::Crafting(recipe))
            .write_packet_data(&mut ghost, &version)
            .unwrap();
        // Container ID followed by the shapeless RecipeDisplay type and its ingredients.
        assert_eq!(&ghost[..2], &[7, RECIPE_DISPLAY_SHAPELESS as u8]);

        let dynamic =
            DynamicRecipe::Crafting(crate::codec::recipe::OwnedCraftingRecipe::Shapeless {
                recipe_id: Some("test:recipe".into()),
                category: RecipeCategoryTypes::Misc,
                group: None,
                ingredients: vec![crate::codec::recipe::OwnedRecipeIngredient::Simple(
                    "minecraft:stone".into(),
                )],
                result: crate::codec::recipe::OwnedRecipeResult {
                    item_id: "minecraft:stone".into(),
                    count: 1,
                },
            });
        let id = RECIPES_CRAFTING
            .iter()
            .map(crafting_display_count)
            .sum::<usize>()
            + RECIPES_COOKING.len()
            + RECIPES_STONECUTTING.len()
            + RECIPES_SMITHING_TRIM.len()
            + RECIPES_SMITHING_TRANSFORM.len();
        let selected = [id as i32];
        let mut bytes = Vec::new();
        CRecipeBookAdd::selected(false, std::slice::from_ref(&dynamic), &selected)
            .write_packet_data(&mut bytes, &version)
            .unwrap();
        let mut input = bytes.as_slice();
        assert_eq!(input.get_var_int().unwrap().0, 1);
        assert_eq!(input.get_var_int().unwrap().0, id as i32);
        let mut dynamic_ghost = Vec::new();
        write_ghost_display(
            &mut dynamic_ghost,
            RecipeDisplayRef::Dynamic(&dynamic),
            version,
        )
        .unwrap();
        assert!(input.starts_with(&dynamic_ghost));
        input = &input[dynamic_ghost.len()..];
        assert_eq!(input.get_var_int().unwrap().0, 0); // no group
        assert_eq!(input.get_var_int().unwrap().0, CATEGORY_CRAFTING_MISC);
        assert!(input.get_bool().unwrap()); // requirements present
        assert_eq!(input.get_var_int().unwrap().0, 1); // one ingredient
        assert_eq!(input.get_var_int().unwrap().0, 2); // one direct item
        assert_eq!(input.get_var_int().unwrap().0, i32::from(Item::STONE.id));
        assert_eq!(
            input.get_u8().unwrap(),
            ENTRY_FLAG_NOTIFICATION | ENTRY_FLAG_HIGHLIGHT
        );
        assert!(!input.get_bool().unwrap()); // incremental update
        assert!(input.is_empty());
    }

    #[test]
    fn station_ghosts_use_vanilla_display_types() {
        let version = JavaMinecraftVersion::V_26_4;
        let displays = [
            (
                RecipeDisplayRef::Stonecutting(&RECIPES_STONECUTTING[0]),
                RECIPE_DISPLAY_STONECUTTER,
            ),
            (
                RecipeDisplayRef::SmithingTrim(&RECIPES_SMITHING_TRIM[0]),
                RECIPE_DISPLAY_SMITHING,
            ),
            (
                RecipeDisplayRef::SmithingTransform(&RECIPES_SMITHING_TRANSFORM[0]),
                RECIPE_DISPLAY_SMITHING,
            ),
        ];
        for (display, kind) in displays {
            let mut bytes = Vec::new();
            write_ghost_display(&mut bytes, display, version).unwrap();
            assert_eq!(bytes[0], kind as u8);
            assert!(bytes.len() > 4);
        }
    }

    #[test]
    fn transmute_displays_include_each_material_count_and_result() {
        let recipe = RECIPES_CRAFTING
            .iter()
            .find(|r| {
                matches!(
                    r,
                    CraftingRecipeTypes::CraftingTransmute {
                        material_count: (1, 8),
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(crafting_display_count(recipe), 8);
        for count in [1, 8] {
            let mut bytes = Vec::new();
            write_ghost_display(
                &mut bytes,
                RecipeDisplayRef::Transmute(recipe, count),
                JavaMinecraftVersion::V_26_4,
            )
            .unwrap();
            assert_eq!(&bytes[..2], &[RECIPE_DISPLAY_SHAPELESS as u8, count + 1]);
            assert!(bytes.contains(&(SLOT_DISPLAY_COMPOSITE as u8)));
        }
    }

    #[test]
    fn recipe_results_keep_their_component_patch() {
        let result = RECIPES_CRAFTING
            .iter()
            .find_map(|recipe| match recipe {
                CraftingRecipeTypes::CraftingShapeless { result, .. }
                    if !result.components.is_empty() =>
                {
                    Some(result)
                }
                _ => None,
            })
            .unwrap();
        let plain = RecipeResultStruct {
            id: result.id,
            count: result.count,
            components: &[],
        };
        let mut with_components = Vec::new();
        let mut without_components = Vec::new();
        write_result_slot_display(&mut with_components, result, JavaMinecraftVersion::V_26_4)
            .unwrap();
        write_result_slot_display(
            &mut without_components,
            &plain,
            JavaMinecraftVersion::V_26_4,
        )
        .unwrap();
        assert_ne!(with_components, without_components);
    }
}
