#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_recipe_book_seen_recipe(
        &self,
        _server: &Arc<Server>,
        player: &Arc<Player>,
        packet: &SRecipeBookSeenRecipe,
    ) {
        player.mark_recipe_seen(packet.recipe_display_id.0);
    }
}
