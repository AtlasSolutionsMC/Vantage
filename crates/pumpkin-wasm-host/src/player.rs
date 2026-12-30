use crate::{
    pumpkin::plugin::{
        bedrock_packets::ClientboundPacket as WitBedrockPacket,
        java_packets::ClientboundPacket as WitJavaPacket,
        player::BedrockMinecraftVersion as WitBedrockMinecraftVersion,
    },
    state::PluginHostState,
};
use pumpkin_plugin_host::player::{
    BedrockMinecraftVersion as HostBedrockMinecraftVersion, BedrockPacket, JavaPacket,
};
use pumpkin_util::version::BedrockMinecraftVersion as CoreBedrockMinecraftVersion;

// Needed by event_types::BedrockMinecraftVersion because the v0.2 WIT keeps `v-1-26-30`.
impl From<CoreBedrockMinecraftVersion> for WitBedrockMinecraftVersion {
    fn from(value: CoreBedrockMinecraftVersion) -> Self {
        HostBedrockMinecraftVersion::from(value).into()
    }
}

impl WitJavaPacket {
    #[expect(
        clippy::unnecessary_wraps,
        reason = "Mapped adapter signature required by generated api_host.rs"
    )]
    pub(crate) fn into_host(self, _state: &mut PluginHostState) -> wasmtime::Result<JavaPacket> {
        Ok(Box::new(move |player| {
            let client = player.client.java().ok_or("Not a java player")?;
            match &self {
                Self::CPlaceGhostRecipe(_) => {
                    let recipes = player
                        .world()
                        .server
                        .upgrade()
                        .ok_or("Server unavailable for recipe lookup")?
                        .recipe_manager
                        .get_dynamic_recipes_internal();
                    crate::generated_packets::serialize_java_packet_with_recipes(
                        &self,
                        client.version.load(),
                        &recipes,
                    )
                    .map(Some)
                    .ok_or("Unknown, ambiguous or invalid ghost recipe")
                }
                Self::CRecipeBookAdd(_) => {
                    crate::generated_packets::serialize_java_packet(&self, client.version.load())
                        .map(Some)
                        .ok_or("Unsupported recipe book data for WIT 0.2")
                }
                _ => Ok(crate::generated_packets::serialize_java_packet(
                    &self,
                    client.version.load(),
                )),
            }
        }))
    }
}

impl WitBedrockPacket {
    #[expect(
        clippy::unnecessary_wraps,
        reason = "Mapped adapter signature required by generated api_host.rs"
    )]
    pub(crate) fn into_host(self, _state: &mut PluginHostState) -> wasmtime::Result<BedrockPacket> {
        Ok(crate::generated_packets::serialize_bedrock_packet(&self))
    }
}
