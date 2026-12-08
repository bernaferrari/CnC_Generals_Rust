/// C++ `CommandAvailability` residual on the live GameHUD strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnitCommandAvailability {
    Hidden,
    Restricted,
    NotReady,
    CantAfford,
    Active,
    #[default]
    Available,
}

/// Frozen readiness of one exact Object INI SpecialPower behavior module.
///
/// `percent_ready` follows C++ `SpecialPowerModule::getPercentReady`
/// (`1.0 - remaining/reload`), including the near-complete paused case.  It is
/// module-template keyed because multiple behaviors on one object may share a
/// command family but have independent timers and pause refcounts.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpecialPowerModulePresentationState {
    pub template_name: String,
    pub ready: bool,
    pub percent_ready: f32,
}

/// Frozen command-strip slot passed from presentation state to the HUD.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnitCommandButton {
    pub command_name: String,
    pub enabled: bool,
    pub exit_object_id: Option<u32>,
    pub button_image: String,
    pub overlay_image: Option<String>,
    pub availability: UnitCommandAvailability,
}
