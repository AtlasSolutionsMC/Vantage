use pumpkin_core::server::recipe::recipe_book_displays;
use pumpkin_protocol::{
    codec::recipe::DynamicRecipe,
    java::client::play::{CPlaceGhostRecipe, RecipeDisplayRef},
};

pub(crate) fn ghost_packet<'a>(
    window_id: u8,
    recipe_id: &str,
    recipes: &'a [DynamicRecipe],
) -> Option<CPlaceGhostRecipe<'a>> {
    let displays = recipe_book_displays(recipes);
    let mut matches = displays.iter().filter(|entry| entry.recipe_id == recipe_id);
    let display = matches.next()?.display;
    // A recipe key can name several transmute displays in the current protocol.
    if matches.next().is_some() {
        return None;
    }
    Some(CPlaceGhostRecipe::new(window_id, display))
}

fn same_static_display(left: RecipeDisplayRef<'_>, right: RecipeDisplayRef<'_>) -> bool {
    match (left, right) {
        (RecipeDisplayRef::Crafting(a), RecipeDisplayRef::Crafting(b)) => std::ptr::eq(a, b),
        (RecipeDisplayRef::Transmute(a, x), RecipeDisplayRef::Transmute(b, y)) => {
            std::ptr::eq(a, b) && x == y
        }
        (RecipeDisplayRef::Cooking(a), RecipeDisplayRef::Cooking(b)) => std::ptr::eq(a, b),
        (RecipeDisplayRef::Stonecutting(a), RecipeDisplayRef::Stonecutting(b)) => {
            std::ptr::eq(a, b)
        }
        (RecipeDisplayRef::SmithingTrim(a), RecipeDisplayRef::SmithingTrim(b)) => {
            std::ptr::eq(a, b)
        }
        (RecipeDisplayRef::SmithingTransform(a), RecipeDisplayRef::SmithingTransform(b)) => {
            std::ptr::eq(a, b)
        }
        _ => false,
    }
}

pub(crate) fn ghost_recipe_id(display: RecipeDisplayRef<'_>) -> Option<String> {
    let displays = recipe_book_displays(&[]);
    let id = match display {
        RecipeDisplayRef::Dynamic(recipe) => recipe.recipe_id()?,
        _ => {
            displays
                .iter()
                .find(|entry| same_static_display(entry.display, display))?
                .recipe_id
        }
    };
    let mut matches = displays.iter().filter(|entry| entry.recipe_id == id);
    if matches.next().is_some()
        && (matches.next().is_some() || matches!(display, RecipeDisplayRef::Dynamic(_)))
    {
        return None;
    }
    Some(id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{ghost_packet, ghost_recipe_id};
    use crate::{
        generated_packets::{
            ToWitClientboundJava, serialize_java_packet, serialize_java_packet_with_recipes,
        },
        pumpkin::plugin::java_packets::{
            CPlaceGhostRecipe as WitGhost, CRecipeBookAdd as WitBook, ClientboundPacket,
        },
    };
    use pumpkin_core::{net::java::JavaClient, server::recipe::recipe_book_displays};
    use pumpkin_data::recipes::RecipeCategoryTypes;
    use pumpkin_protocol::{
        codec::recipe::{
            DynamicRecipe, OwnedCraftingRecipe, OwnedRecipeIngredient, OwnedRecipeResult,
        },
        java::client::play::{CRecipeBookAdd, RecipeDisplayRef, crafting_display_count},
    };
    use pumpkin_util::version::JavaMinecraftVersion;

    #[test]
    fn ghost_keys_resolve_without_substituting_displays() {
        let version = JavaMinecraftVersion::V_26_4;
        let key = "minecraft:oak_planks";
        let native = ghost_packet(7, key, &[]).expect("vanilla recipe");
        assert_eq!(ghost_recipe_id(native.display).as_deref(), Some(key));
        let packet = ClientboundPacket::CPlaceGhostRecipe(WitGhost {
            window_id: 7,
            recipe_id: key.into(),
        });
        let mut expected = Vec::new();
        JavaClient::write_packet_for_version(&native, version, &mut expected).expect("serialize");
        assert_eq!(
            serialize_java_packet(&packet, version).as_deref(),
            Some(expected.as_slice())
        );

        let missing = ClientboundPacket::CPlaceGhostRecipe(WitGhost {
            window_id: 7,
            recipe_id: "test:missing".into(),
        });
        assert!(serialize_java_packet(&missing, version).is_none());

        let displays = recipe_book_displays(&[]);
        let transmute = displays
            .iter()
            .find(|entry| matches!(entry.display, RecipeDisplayRef::Transmute(recipe, _) if crafting_display_count(recipe) > 1))
            .expect("transmute recipe");
        assert!(ghost_recipe_id(transmute.display).is_none());
        assert!(ghost_packet(7, transmute.recipe_id, &[]).is_none());
    }

    #[test]
    fn ghost_keys_resolve_registered_recipes_and_reject_collisions() {
        let recipe = DynamicRecipe::Crafting(OwnedCraftingRecipe::Shapeless {
            recipe_id: Some("test:custom".into()),
            category: RecipeCategoryTypes::Misc,
            group: None,
            ingredients: vec![OwnedRecipeIngredient::Simple("minecraft:stone".into())],
            result: OwnedRecipeResult {
                item_id: "minecraft:dirt".into(),
                count: 1,
            },
        });
        let version = JavaMinecraftVersion::V_26_4;
        let packet = ClientboundPacket::CPlaceGhostRecipe(WitGhost {
            window_id: 2,
            recipe_id: "test:custom".into(),
        });
        let recipes = [recipe.clone()];
        let native = ghost_packet(2, "test:custom", &recipes).expect("registered recipe");
        assert_eq!(
            ghost_recipe_id(native.display).as_deref(),
            Some("test:custom")
        );
        let mut expected = Vec::new();
        JavaClient::write_packet_for_version(&native, version, &mut expected).expect("serialize");
        assert_eq!(
            serialize_java_packet_with_recipes(&packet, version, &recipes).as_deref(),
            Some(expected.as_slice())
        );
        assert!(
            serialize_java_packet_with_recipes(&packet, version, &[recipe.clone(), recipe])
                .is_none()
        );
    }

    #[test]
    fn recipe_book_selections_are_never_exposed_as_full_books() {
        use crate::generated_packets::clientbound_java_any_to_wit;
        use crate::pumpkin::plugin::common::InexpressibleHostType;
        let highlighted = CRecipeBookAdd::new(false, &[]).with_highlights(&[3]);
        assert!(matches!(
            clientbound_java_any_to_wit(&highlighted),
            Some(ClientboundPacket::Unknown)
        ));
        assert!(matches!(
            clientbound_java_any_to_wit(&CRecipeBookAdd::new(true, &[])),
            Some(ClientboundPacket::CRecipeBookAdd(WitBook {
                replace: true,
                ..
            }))
        ));
        let selected = CRecipeBookAdd::selected(false, &[], &[0, 3]);
        assert!(matches!(selected.to_wit(), ClientboundPacket::Unknown));
        let version = JavaMinecraftVersion::V_26_4;
        let unsupported = ClientboundPacket::CRecipeBookAdd(WitBook {
            replace: false,
            dynamic_recipes: vec![InexpressibleHostType::Setinel],
        });
        assert!(serialize_java_packet(&unsupported, version).is_none());
        let legacy = ClientboundPacket::CRecipeBookAdd(WitBook {
            replace: true,
            dynamic_recipes: Vec::new(),
        });
        let mut expected = Vec::new();
        JavaClient::write_packet_for_version(
            &CRecipeBookAdd::new(true, &[]),
            version,
            &mut expected,
        )
        .expect("serialize");
        assert_eq!(
            serialize_java_packet(&legacy, version).as_deref(),
            Some(expected.as_slice())
        );
    }
}
