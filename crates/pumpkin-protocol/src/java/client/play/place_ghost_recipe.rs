use pumpkin_data::packet::clientbound::play::PLACE_GHOST_RECIPE;
use pumpkin_macros::java_packet;

use super::recipe_book_add::{RecipeDisplayRef, write_ghost_display};
use crate::{ClientPacket, ser::NetworkWriteExt};
use pumpkin_util::version::JavaMinecraftVersion;

#[java_packet(PLACE_GHOST_RECIPE)]
pub struct CPlaceGhostRecipe<'a> {
    pub window_id: u8,
    pub display: RecipeDisplayRef<'a>,
}

impl<'a> CPlaceGhostRecipe<'a> {
    #[must_use]
    pub const fn new(window_id: u8, display: RecipeDisplayRef<'a>) -> Self {
        Self { window_id, display }
    }
}

impl ClientPacket for CPlaceGhostRecipe<'_> {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        write.write_container_id(&crate::VarInt(i32::from(self.window_id)), version)?;
        write_ghost_display(&mut write, self.display, *version)
    }
}
