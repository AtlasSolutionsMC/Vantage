use std::collections::BTreeSet;
use std::sync::Arc;

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_protocol::java::client::play::{
    CRecipeBookAdd, CRecipeBookRemove, CRecipeBookSettings,
};

use super::Player;
use crate::server::recipe::{DynamicRecipe, recipe_book_displays};

#[derive(Default)]
pub struct PlayerRecipeBook {
    known: BTreeSet<String>,
    highlighted: BTreeSet<String>,
    settings: [(bool, bool); 4],
}

impl PlayerRecipeBook {
    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.known.contains(id)
    }

    pub fn read_nbt(&mut self, nbt: &NbtCompound) {
        let Some(book) = nbt.get_compound("recipeBook") else {
            return;
        };
        let read = |name| -> BTreeSet<String> {
            book.get_list(name)
                .into_iter()
                .flatten()
                .filter_map(|tag| match tag {
                    NbtTag::String(id) => Some(id.to_string()),
                    _ => None,
                })
                .collect()
        };
        self.known = read("recipes");
        self.highlighted = read("toBeDisplayed");
        self.highlighted.retain(|id| self.known.contains(id));
        for (index, (open, filtering)) in SETTINGS_KEYS.iter().enumerate() {
            self.settings[index] = (
                book.get_bool(open).unwrap_or(false),
                book.get_bool(filtering).unwrap_or(false),
            );
        }
    }

    pub fn write_nbt(&self, nbt: &mut NbtCompound) {
        let mut book = NbtCompound::new();
        for (name, ids) in [
            ("recipes", &self.known),
            ("toBeDisplayed", &self.highlighted),
        ] {
            book.put(
                name,
                NbtTag::List(
                    ids.iter()
                        .map(|id| NbtTag::String(id.as_str().into()))
                        .collect(),
                ),
            );
        }
        for ((open, filtering), (is_open, is_filtering)) in SETTINGS_KEYS.iter().zip(self.settings)
        {
            book.put_bool(open, is_open);
            book.put_bool(filtering, is_filtering);
        }
        nbt.put_compound("recipeBook", book);
    }

    #[must_use]
    pub const fn settings_packet(&self) -> CRecipeBookSettings {
        let [
            (crafting_open, crafting_filtering),
            (furnace_open, furnace_filtering),
            (blast_furnace_open, blast_furnace_filtering),
            (smoker_open, smoker_filtering),
        ] = self.settings;
        CRecipeBookSettings {
            crafting_open,
            crafting_filtering,
            furnace_open,
            furnace_filtering,
            blast_furnace_open,
            blast_furnace_filtering,
            smoker_open,
            smoker_filtering,
        }
    }
}

const SETTINGS_KEYS: [(&str, &str); 4] = [
    ("isGuiOpen", "isFilteringCraftable"),
    ("isFurnaceGuiOpen", "isFurnaceFilteringCraftable"),
    (
        "isBlastingFurnaceGuiOpen",
        "isBlastingFurnaceFilteringCraftable",
    ),
    ("isSmokerGuiOpen", "isSmokerFilteringCraftable"),
];

impl Player {
    pub fn set_recipe_book_settings(&self, book_type: i32, open: bool, filtering: bool) {
        if let Ok(index) = usize::try_from(book_type)
            && let Some(settings) = self
                .recipe_book
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .settings
                .get_mut(index)
        {
            *settings = (open, filtering);
        }
    }

    pub fn recipe_book_settings_packet(&self) -> CRecipeBookSettings {
        self.recipe_book
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .settings_packet()
    }

    pub fn has_recipe(&self, id: &str) -> bool {
        self.recipe_book
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(id)
    }

    pub fn recipe_book_display_ids(&self, dynamic: &[DynamicRecipe]) -> (Vec<i32>, Vec<i32>) {
        let displays = recipe_book_displays(dynamic);
        let book = self
            .recipe_book
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut known = Vec::new();
        let mut highlighted = Vec::new();
        for display in displays {
            if book.known.contains(display.recipe_id) {
                known.push(display.id);
                if book.highlighted.contains(display.recipe_id) {
                    highlighted.push(display.id);
                }
            }
        }
        (known, highlighted)
    }

    /// Grants displayable recipes and sends their global display IDs to the client.
    pub fn grant_recipes(self: &Arc<Self>, ids: &[&str]) -> usize {
        let Some(server) = self.world().server.upgrade() else {
            return 0;
        };
        let dynamic = server.recipe_manager.get_dynamic_recipes_internal();
        let displays = recipe_book_displays(&dynamic);
        let mut granted = BTreeSet::new();
        let mut display_ids = Vec::new();
        for requested in ids {
            let normalized = if requested.contains(':') {
                (*requested).to_string()
            } else {
                format!("minecraft:{requested}")
            };
            let Some(display) = displays
                .iter()
                .find(|display| display.recipe_id == normalized)
            else {
                continue;
            };
            if self.has_recipe(display.recipe_id) || granted.contains(display.recipe_id) {
                continue;
            }
            let mut event = crate::plugin::api::events::player::player_recipe_discover::PlayerRecipeDiscoverEvent::new(self.clone(), normalized.clone());
            event = server.plugin_manager.fire_blocking(&server, event);
            if event.cancelled {
                continue;
            }
            let mut book = self
                .recipe_book
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if book.known.insert(normalized.clone()) {
                book.highlighted.insert(normalized.clone());
                display_ids.extend(
                    displays
                        .iter()
                        .filter(|d| d.recipe_id == display.recipe_id)
                        .map(|d| d.id),
                );
                granted.insert(normalized);
            }
        }
        if !display_ids.is_empty() {
            self.try_send_client_packet(&CRecipeBookAdd::selected(false, &dynamic, &display_ids));
            for id in &granted {
                self.trigger_advancement(crate::entity::player::advancement::trigger::AdvancementTrigger::RecipeUnlocked { recipe_id: id.clone() });
            }
        }
        granted.len()
    }

    pub fn revoke_recipes(&self, ids: &[&str]) -> usize {
        let Some(server) = self.world().server.upgrade() else {
            return 0;
        };
        let dynamic = server.recipe_manager.get_dynamic_recipes_internal();
        let displays = recipe_book_displays(&dynamic);
        let mut removed = BTreeSet::new();
        {
            let mut book = self
                .recipe_book
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for requested in ids {
                let id = if requested.contains(':') {
                    (*requested).to_string()
                } else {
                    format!("minecraft:{requested}")
                };
                if book.known.remove(&id) {
                    book.highlighted.remove(&id);
                    removed.insert(id);
                }
            }
        }
        let display_ids: Vec<_> = displays
            .iter()
            .filter(|d| removed.contains(d.recipe_id))
            .map(|d| VarInt(d.id))
            .collect();
        if !display_ids.is_empty() {
            self.try_send_client_packet(&CRecipeBookRemove::new(&display_ids));
        }
        removed.len()
    }

    pub fn mark_recipe_seen(&self, display_id: i32) {
        let Some(server) = self.world().server.upgrade() else {
            return;
        };
        let dynamic = server.recipe_manager.get_dynamic_recipes_internal();
        let displays = recipe_book_displays(&dynamic);
        if let Some(display) = displays.iter().find(|display| display.id == display_id) {
            self.recipe_book
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .highlighted
                .remove(display.recipe_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        entity::ai::test_support::{
            java_sound_recipient, read_java_packets_through_marker, server,
        },
        plugin::api::events::player::{
            player_recipe_book_click::PlayerRecipeBookClickEvent,
            player_recipe_discover::PlayerRecipeDiscoverEvent,
        },
        plugin::{BoxFuture, EventRwHandler, api::events::EventPriority},
        server::Server,
    };
    use pumpkin_data::{
        dimension::Dimension, item::Item, item_stack::ItemStack, packet::CURRENT_MC_VERSION,
    };
    use pumpkin_inventory::Inventory;
    use pumpkin_protocol::{
        ClientPacket, MultiVersionJavaPacket, VarInt,
        java::{
            client::play::{CKeepAlive, CPlaceGhostRecipe, CRecipeBookAdd, CRecipeBookRemove},
            packet_decoder::TCPNetworkDecoder,
            server::play::SPlaceRecipe,
        },
        ser::NetworkReadExt,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    struct RecipeEvents {
        cancel_discovery: AtomicBool,
        cancel_click: AtomicBool,
    }

    impl EventRwHandler<PlayerRecipeDiscoverEvent> for RecipeEvents {
        fn handle<'a>(
            &'a self,
            _: &'a Arc<Server>,
            event: &'a mut PlayerRecipeDiscoverEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                event.cancelled = self.cancel_discovery.load(Ordering::Relaxed);
            })
        }
    }

    impl EventRwHandler<PlayerRecipeBookClickEvent> for RecipeEvents {
        fn handle<'a>(
            &'a self,
            _: &'a Arc<Server>,
            event: &'a mut PlayerRecipeBookClickEvent,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                event.cancelled = self.cancel_click.load(Ordering::Relaxed);
            })
        }
    }

    #[test]
    fn recipe_book_nbt_preserves_known_and_highlighted_recipes() {
        let mut book = PlayerRecipeBook::default();
        book.known
            .extend(["minecraft:oak_planks".into(), "minecraft:stick".into()]);
        book.highlighted.insert("minecraft:stick".into());
        book.settings = [(true, false), (false, true), (true, true), (false, false)];
        let mut nbt = NbtCompound::new();
        book.write_nbt(&mut nbt);
        let mut loaded = PlayerRecipeBook::default();
        loaded.read_nbt(&nbt);
        assert_eq!(loaded.known, book.known);
        assert_eq!(loaded.highlighted, book.highlighted);
        assert_eq!(loaded.settings, book.settings);
    }

    fn recipe_grid(player: &Player) -> ItemStack {
        player
            .current_screen_handler
            .lock()
            .unwrap()
            .lock()
            .unwrap()
            .get_behaviour()
            .slots[1]
            .get_stack()
    }

    fn check_recipe_discovery(
        player: &Arc<Player>,
        events: &RecipeEvents,
        dynamic: &[crate::server::recipe::DynamicRecipe],
        id: i32,
    ) {
        events.cancel_discovery.store(true, Ordering::Relaxed);
        assert_eq!(player.grant_recipes(&["minecraft:oak_planks"]), 0);
        assert!(!player.has_recipe("minecraft:oak_planks"));
        events.cancel_discovery.store(false, Ordering::Relaxed);
        assert_eq!(
            player.grant_recipes(&["minecraft:oak_planks", "minecraft:oak_planks"]),
            1
        );
        assert!(player.has_recipe("minecraft:oak_planks"));
        assert_eq!(
            player.recipe_book_display_ids(dynamic),
            (vec![id], vec![id])
        );
        player.mark_recipe_seen(id);
        assert_eq!(player.recipe_book_display_ids(dynamic), (vec![id], vec![]));
    }

    fn check_station_and_multiple_displays(
        player: &Arc<Player>,
        dynamic: &[crate::server::recipe::DynamicRecipe],
        displays: &[crate::server::recipe::RecipeBookDisplay<'_>],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let station_key = pumpkin_data::recipes::STONECUTTING_RECIPE_IDS[0];
        let station_id = displays
            .iter()
            .find(|d| d.recipe_id == station_key)
            .ok_or("missing stonecutting display")?
            .id;
        assert_eq!(player.grant_recipes(&[station_key]), 1);
        assert!(
            player
                .recipe_book_display_ids(dynamic)
                .0
                .contains(&station_id)
        );
        assert_eq!(player.revoke_recipes(&[station_key]), 1);
        let map_displays: Vec<_> = displays
            .iter()
            .filter(|d| d.recipe_id == "minecraft:map_cloning")
            .map(|d| d.id)
            .collect();
        assert_eq!(map_displays.len(), 8);
        assert_eq!(player.grant_recipes(&["minecraft:map_cloning"]), 1);
        let (known, highlighted) = player.recipe_book_display_ids(dynamic);
        assert_eq!(known, map_displays);
        assert_eq!(highlighted, map_displays);
        assert_eq!(player.revoke_recipes(&["minecraft:map_cloning"]), 1);
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn recipe_book_unlocks_gate_placement_and_send_ghosts()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = server(&folder).await?;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let (player, peer) = java_sound_recipient(&server, &world, "RecipeTester")?;
        let client = player.client.java().ok_or("missing Java client")?;
        let mut decoder = TCPNetworkDecoder::new(tokio::io::BufReader::new(peer));
        let events = Arc::new(RecipeEvents::default());
        server
            .plugin_manager
            .register_blocking::<PlayerRecipeDiscoverEvent, _>(
                events.clone(),
                EventPriority::Normal,
                None,
            );
        server
            .plugin_manager
            .register_blocking::<PlayerRecipeBookClickEvent, _>(
                events.clone(),
                EventPriority::Normal,
                None,
            );
        let dynamic = server.recipe_manager.get_dynamic_recipes_internal();
        let displays = recipe_book_displays(&dynamic);
        let id = displays
            .iter()
            .find(|d| d.recipe_id == "minecraft:oak_planks")
            .ok_or("missing recipe")?
            .id;
        let packet = SPlaceRecipe {
            container_id: 0,
            recipe_display_id: VarInt(id),
            use_max_items: false,
        };
        player
            .inventory
            .set_stack(0, ItemStack::new(3, &Item::OAK_LOG));
        client.handle_place_recipe(&server, &player, &packet);
        assert!(recipe_grid(&player).is_empty());
        assert_eq!(player.inventory.get_stack(0).item_count, 3);

        check_recipe_discovery(&player, &events, &dynamic, id);

        events.cancel_click.store(true, Ordering::Relaxed);
        client.handle_place_recipe(&server, &player, &packet);
        assert!(recipe_grid(&player).is_empty());
        events.cancel_click.store(false, Ordering::Relaxed);
        player.inventory.set_stack(0, ItemStack::EMPTY.clone());
        client.handle_place_recipe(&server, &player, &packet);
        let marker = 4312;
        assert!(client.try_send_packet(&CKeepAlive::new(marker)));
        let packets =
            read_java_packets_through_marker(&mut decoder, CURRENT_MC_VERSION, marker).await?;
        assert_eq!(
            packets
                .iter()
                .filter(|p| p.id == CRecipeBookAdd::to_id(CURRENT_MC_VERSION))
                .count(),
            1
        );
        let ghosts: Vec<_> = packets
            .iter()
            .filter(|p| p.id == CPlaceGhostRecipe::to_id(CURRENT_MC_VERSION))
            .collect();
        assert_eq!(ghosts.len(), 1);
        let mut expected = Vec::new();
        CPlaceGhostRecipe::new(0, displays.iter().find(|d| d.id == id).unwrap().display)
            .write_packet_data(&mut expected, &CURRENT_MC_VERSION)?;
        assert_eq!(ghosts[0].payload.as_ref(), expected);
        let mut payload = ghosts[0].payload.as_ref();
        assert_eq!(payload.get_u8()?, 0);

        player
            .inventory
            .set_stack(0, ItemStack::new(3, &Item::OAK_LOG));
        client.handle_place_recipe(&server, &player, &packet);
        assert_eq!(
            (
                recipe_grid(&player).item.id,
                recipe_grid(&player).item_count
            ),
            (Item::OAK_LOG.id, 1)
        );
        assert_eq!(player.inventory.get_stack(0).item_count, 2);
        assert_eq!(player.revoke_recipes(&["minecraft:oak_planks"]), 1);
        assert!(!player.has_recipe("minecraft:oak_planks"));
        let marker = 4313;
        assert!(client.try_send_packet(&CKeepAlive::new(marker)));
        let packets =
            read_java_packets_through_marker(&mut decoder, CURRENT_MC_VERSION, marker).await?;
        let removed = packets
            .iter()
            .find(|p| p.id == CRecipeBookRemove::to_id(CURRENT_MC_VERSION))
            .ok_or("missing remove")?;
        let mut payload = removed.payload.as_ref();
        assert_eq!(payload.get_var_int()?.0, 1);
        assert_eq!(payload.get_var_int()?.0, id);
        check_station_and_multiple_displays(&player, &dynamic, &displays)?;
        server.stop();
        server.shutdown().await;
        Ok(())
    }
}
