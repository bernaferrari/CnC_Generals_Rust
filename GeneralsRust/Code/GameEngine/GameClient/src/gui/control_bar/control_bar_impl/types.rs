// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

/// Local display preference. Never part of a save or a recorded command.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NativeHudPosition {
    #[default]
    Bottom,
    Right,
    Left,
}

pub use generals_presentation::command::{
    MAX_PURCHASE_SCIENCE_RANK_1, MAX_PURCHASE_SCIENCE_RANK_3, MAX_PURCHASE_SCIENCE_RANK_8,
    ScienceButtonState,
};
pub const MAX_SPECIAL_POWER_SHORTCUTS: usize = 11;
const LOGICFRAMES_PER_SECOND: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlBarStage {
    #[default]
    Default,
    /// Squished just for experienced players (ControlBar.h:618).
    Squished,
    Low,
    Hidden,
}

#[derive(Debug, Clone, Default)]
pub struct PortraitDisplayState {
    pub portrait_image: String,
    pub veterancy_overlay: Option<String>,
    pub is_visible: bool,
    /// Selection health from PresentationFrame snapshot (not live OBJECT_REGISTRY).
    pub health_current: f32,
    pub health_maximum: f32,
    /// Number of selected objects reflected on the selection panel.
    pub selected_count: usize,
    /// First production queue item progress from PresentationFrame (0..1).
    pub production_progress: Option<f32>,
    /// First production queue template from PresentationFrame.
    pub production_template: Option<String>,
    /// Wave 986: production pause residual from PresentationFrame / host BuildingData.
    pub production_paused: bool,
    /// Special power ready residual from PresentationFrame.
    pub special_power_ready: bool,
    /// Special power cooldown remaining residual (seconds).
    pub special_power_cooldown_remaining: f32,
    /// Special power full cooldown residual (seconds). C++ getPercentReadyToFire.
    pub special_power_cooldown_total: f32,
    /// Structure rally point residual from PresentationFrame (xyz).
    pub rally_point: Option<[f32; 3]>,
}

#[derive(Debug, Clone)]
pub struct SciencePurchaseState {
    pub rank1_buttons: Vec<ScienceButtonState>,
    pub rank3_buttons: Vec<ScienceButtonState>,
    pub rank8_buttons: Vec<ScienceButtonState>,
    pub available_points: i32,
    pub rank_level: i32,
    pub experience_progress: f32,
    pub rank_title_label: String,
    pub is_visible: bool,
    /// Unlocked science names residual from PresentationFrame (not live player list).
    pub unlocked_sciences: Vec<String>,
    /// Live host rank bar 0..100 from PresentationFrame (not leftover PlayerList).
    pub live_rank_progress_percent: Option<i32>,
    pub live_skill_points: Option<i32>,
    pub live_science_purchase_points: Option<i32>,
    pub live_rank_level: Option<i32>,
}

/// Immutable facts for the selected object's controlling player.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectedPlayerFacts {
    pub science_ids: Vec<ScienceType>,
    pub purchase_command_sets: [String; 3],
    pub beacon_template: String,
}

/// Facts owned by the frame for its first selected object.
#[derive(Debug, Clone, Copy, Default)]
pub struct SelectedContextFacts {
    pub controllable: bool,
    pub beacon: bool,
    pub neutral_garrison: bool,
    pub garrisonable: bool,
    pub ocl_timer_kind: Option<super::control_bar_ocl_timer::OclTimerButtonKind>,
    pub disabled: bool,
    pub disabled_only_underpowered: bool,
}

/// Per-object inputs to the common-command availability pass.
#[derive(Debug, Clone)]
pub struct SelectedObjectCommandFacts {
    pub object_id: u32,
    pub context: SelectedContextFacts,
    pub availability: PresentationAvailabilityResidual,
    /// Cooldowns are per module. The object's aggregate cannot identify a
    /// particular command or distinguish two powers on one command center.
    pub special_power_module_states: Vec<generals_presentation::SpecialPowerModulePresentationState>,
    pub special_power_ready: bool,
    pub ignored_in_gui: bool,
}

/// Shortcut data captured from one session's local player and object roster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReceivingShortcutSnapshot {
    pub layout: String,
    pub button_count: usize,
    pub player_active: bool,
    pub has_any_power: bool,
    pub entries: Vec<ReceivingShortcutEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivingShortcutEntry {
    pub command_name: String,
    pub availability: CommandAvailability,
    pub ready_count: i32,
    pub ranked_purchase_command: Option<String>,
    pub selects_objects: bool,
    pub source_object_id: Option<u32>,
    pub inverse_clock_percent: Option<u8>,
}

impl Default for SciencePurchaseState {
    fn default() -> Self {
        Self {
            rank1_buttons: Vec::new(),
            rank3_buttons: Vec::new(),
            rank8_buttons: Vec::new(),
            available_points: 0,
            rank_level: 0,
            experience_progress: 0.0,
            rank_title_label: String::new(),
            is_visible: false,
            unlocked_sciences: Vec::new(),
            live_rank_progress_percent: None,
            live_skill_points: None,
            live_science_purchase_points: None,
            live_rank_level: None,
        }
    }
}

pub fn clear_host_production_pause_requests(ui: &mut crate::core::subsystems::InGameUISubsystem) {
    ui.legacy_production_pause_requests.clear();
}

pub struct ControlBar {
    /// Immutable presentation content from this receiving engine, never purchase state.
    receiving_upgrade_catalog: Option<UpgradeCenter>,
    receiving_cameo_images: Option<game_engine::common::ini::ini_mapped_image::OwnedMappedImages>,
    receiving_upgrade_actions: Option<
        Arc<game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions>,
    >,
    /// This client's CommandButton/CommandSet catalog (C++ its engine's
    /// `TheControlBar` m_commandButtons/m_commandSets). Unbound bars resolve
    /// nothing rather than reading a published peer.
    pub(crate) command_definitions: Option<game_engine::common::ini::command_definitions::CommandDefinitions>,
    /// The owning world's resolved ControlBar catalog (C++ that engine's
    /// TheControlBar command buttons/sets with resolved templates).
    pub(crate) control_bar_bridge: Option<std::sync::Arc<gamelogic::control_bar::ControlBarBridge>>,
    /// The world whose logic drives this bar (C++ its engine's TheGameLogic);
    /// an unbound bar receives no radar glow from any world.
    pub(crate) logic_world: Option<std::sync::Weak<gamelogic::system::engine_stores::WorldServices>>,

    context: ControlBarContext,
    button_states: HashMap<String, ButtonState>,
    observer_mode: bool,
    ui_dirty: bool,
    build_queue_data: Vec<BuildQueueEntry>,
    presentation_production_images: HashMap<String, String>,
    displayed_queue_count: usize,
    current_frame: u32,
    /// Canonical client-side flash counts keyed by CommandButton name. This is
    /// the mutable state C++ stores directly on the shared CommandButton object.
    command_button_flash_counts: HashMap<String, i32>,
    flash_active: bool,
    control_bar_stage: ControlBarStage,
    portrait_state: PortraitDisplayState,
    science_state: SciencePurchaseState,
    /// Frozen purchase buttons supplied by this bar's driving match.
    receiving_purchase_sciences: Option<[Vec<ScienceButtonState>; 3]>,
    native_position: NativeHudPosition,
    rally_point_drawable_id: u32,
    receiving_shortcuts: Option<ReceivingShortcutSnapshot>,
    /// Radar provider count residual from PresentationFrame.
    presentation_radar_count: i32,
    /// Radar disabled residual from PresentationFrame.
    presentation_radar_disabled: bool,
    /// Queued upgrade names residual from PresentationFrame.
    presentation_queued_upgrades: Vec<String>,
    /// Primary selection command-set name residual from PresentationFrame.
    presentation_primary_command_set: String,
    presentation_command_overrides: generals_sim::command::ControlBarOverrides,
    /// Multi-select command-set names residual from PresentationFrame (ordered).
    presentation_command_set_names: Vec<String>,
    shared_unit_production: bool,
    /// Structure inventory residual from PresentationFrame.
    presentation_max_garrison: usize,
    presentation_garrisoned_count: usize,
    /// Occupant portraits residual from PresentationFrame garrisoned_units.
    presentation_occupants: Vec<super::control_bar_structure_inventory::StructureInventoryOccupant>,
    /// Under-construction residual from PresentationFrame.
    presentation_under_construction: bool,
    /// Wave 1033: sold residual from PresentationFrame.
    presentation_sold: bool,
    /// C++ areSelectedObjectsControllable residual from PresentationFrame.
    presentation_selection_controllable: bool,
    presentation_selected_context: Option<SelectedContextFacts>,
    presentation_selected_objects: HashMap<u32, SelectedObjectCommandFacts>,
    /// Construction percent residual from PresentationFrame (0..1).
    presentation_construction_percent: f32,
    /// OCL timer seconds residual from PresentationFrame.
    presentation_ocl_timer_seconds: u32,
    /// This frame's local cash, for prices on command buttons.
    presentation_money: Option<i32>,
    /// Presentation CanMake residual (template → CANMAKE_* ordinal).
    presentation_can_make: Vec<(String, u32)>,
    // Same slot order as presentation_can_make. No duplicate template strings.
    presentation_build_costs: Vec<Option<u32>>,
    presentation_buildable_hidden: Vec<String>,
    /// Frozen science ownership used when the live host has no crate Player.
    presentation_unlocked_sciences: Vec<String>,
    /// Native frame membership; Some(empty) is an authoritative empty set.
    presentation_science_ids: Option<Box<[ScienceType]>>,
    presentation_selected_player: Option<SelectedPlayerFacts>,
    /// Live-host getCommandAvailability residual (OBJECT_REGISTRY empty).
    presentation_availability: PresentationAvailabilityResidual,

}

#[derive(Debug, Clone)]
struct ButtonState {
    enabled: bool,
    visible: bool,
    progress: f32,
    availability: CommandAvailability,
    check_like_active: bool,
}
