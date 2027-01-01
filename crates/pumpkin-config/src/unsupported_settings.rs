/// Optional controls for unsupported vanilla mechanics.
/// Unspecified values retain Vantage's existing behavior.
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub struct UnsupportedSettings {
    /// Permit the piston block-state ordering used by vanilla duplication exploits.
    pub allow_piston_duplication: Option<bool>,
    /// Permit piston retraction with a missing or replaced head.
    pub allow_headless_pistons: Option<bool>,
    /// Permit piston events that can affect permanent blocks.
    pub allow_permanent_block_break_exploits: Option<bool>,
    /// Permit the unsafe falling-block tick after an End teleport.
    pub allow_unsafe_end_portal_teleportation: Option<bool>,
    /// Permit the tripwire disarming behavior that can duplicate hooks.
    #[serde(alias = "allow-tripwire-duplication")]
    pub allow_tripwire_disarming_exploits: Option<bool>,
}
