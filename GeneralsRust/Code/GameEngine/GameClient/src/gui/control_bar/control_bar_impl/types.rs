// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

/// Local display preference. Never part of a save or a recorded command.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NativeHudPosition {
    #[default]
    Bottom,
    Right,
    Left,
}

pub const MAX_PURCHASE_SCIENCE_RANK_1: usize = 4;
pub const MAX_PURCHASE_SCIENCE_RANK_3: usize = 15;
pub const MAX_PURCHASE_SCIENCE_RANK_8: usize = 4;
pub const MAX_SPECIAL_POWER_SHORTCUTS: usize = 11;
pub const MAX_RIGHT_HUD_UPGRADE_CAMEOS: usize = 5;
const RADAR_ATTACK_GLOW_FRAMES: u32 = 150;
const RADAR_ATTACK_GLOW_NUM_TIMES: u32 = 15;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandButtonMappedBorderType {
    None,
    Build,
    Upgrade,
    Action,
    System,
}

#[derive(Debug, Clone, Default)]
pub struct PortraitDisplayState {
    pub portrait_image: String,
    pub veterancy_overlay: Option<String>,
    pub upgrade_cameos: Vec<UpgradeCameoState>,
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
pub struct UpgradeCameoState {
    pub upgrade_name: String,
    pub button_image: String,
    pub is_completed: bool,
    pub is_visible: bool,
}

/// Resolve portrait upgrade-cameo art.
///
/// C++ `ControlBar.cpp` `setPortraitByObject`:
/// ```
/// const UpgradeTemplate *ut = TheUpgradeCenter->findUpgrade(upgradeName);
/// m_rightHUDUpgradeCameos[i]->winSetEnabledImage(0, ut->getButtonImage());
/// ```
/// `UpgradeTemplate::ButtonImage` is the mapped-image name. CommandButton
/// `ButtonImage` with matching `Upgrade=` is the shipped CommandSet fallback
/// when the template image was not registered. Unknown upgrades keep the
/// upgrade name as a fail-closed placeholder.
fn resolve_upgrade_cameo_button_image(
    upgrade_name: &str,
    context_commands: Option<&[CommandButton]>,
    receiving_catalog: Option<&UpgradeCenter>,
    receiving_actions: Option<
        &game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
    >,
    definitions: Option<&game_engine::common::ini::command_definitions::CommandDefinitions>,
) -> String {
    let trimmed = upgrade_name.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    // 1) C++ TheUpgradeCenter->findUpgrade + getButtonImage()
    //    (cacheButtonImage clears the name once the image is resolved).
    let image = |center: &UpgradeCenter| {
        center
            .find_upgrade(trimmed)
            .map(|template| match template.get_button_image() {
                Some(image) => image.get_name().trim().to_string(),
                None => template.get_button_image_name().as_str().trim().to_string(),
            })
    };
    let logic_image = match receiving_catalog {
        Some(catalog) => image(catalog),
        None => with_upgrade_center(image),
    };
    if let Some(image) = logic_image {
        if !image.is_empty() {
            return image;
        }
    }

    // Receiving content never falls back to a peer's registered button store.
    let button_image = |bar: &game_engine::common::ini::ini_command_button::ControlBar| {
        bar.iter_resolved_buttons()
            .into_iter()
            .find_map(|(_, button)| {
                (button.upgrade.eq_ignore_ascii_case(trimmed)
                    && !button.button_image.trim().is_empty())
                .then(|| button.button_image.clone())
            })
    };
    if let Some(actions) = receiving_actions {
        if let Some(image) = button_image(&actions.buttons) {
            return image;
        }
    } else if receiving_catalog.is_none() {
        if let Some(bar) = definitions.map(|definitions| definitions.buttons()) {
            if let Some(image) = button_image(&bar) {
                return image;
            }
        }
    }

    // 3) Presentation-synced CommandSet buttons already on the bar
    if let Some(commands) = context_commands {
        for button in commands {
            if button.upgrade.eq_ignore_ascii_case(trimmed)
                && !button.button_image.trim().is_empty()
            {
                return button.button_image.clone();
            }
        }
    }

    // Fail-closed: keep the upgrade name when no shipped art is registered.
    trimmed.to_string()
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

#[derive(Debug, Clone, PartialEq)]
pub struct ScienceButtonState {
    pub command_name: String,
    pub science_type: ScienceType,
    pub is_hidden: bool,
    pub is_enabled: bool,
    pub is_purchased: bool,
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

#[derive(Debug, Clone)]
pub struct SpecialPowerShortcutState {
    pub command_name: String,
    pub availability: CommandAvailability,
    pub multiplier_count: i32,
    pub is_hidden: bool,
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

/// Standalone producer-less presentation requests belong to the receiving UI.
/// Native commands return through the typed transport before this fallback.
pub fn queue_host_production_pause(
    producer_id: u32,
    paused: bool,
    ui: &mut crate::core::subsystems::InGameUISubsystem,
) {
    ui.legacy_production_pause_requests
        .retain(|(id, _)| *id != producer_id);
    ui.legacy_production_pause_requests
        .push((producer_id, paused));
}
pub fn take_host_production_pause_requests(
    ui: &mut crate::core::subsystems::InGameUISubsystem,
) -> Vec<(u32, bool)> {
    std::mem::take(&mut ui.legacy_production_pause_requests)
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

    pub(crate) tooltip: crate::gui::gui_callbacks::control_bar_popup_description::TooltipState,
    context: ControlBarContext,
    shortcut_animation: crate::gui::AnimateWindowManager,
    button_states: HashMap<String, ButtonState>,
    observer_mode: bool,
    /// C++ `ControlBar::m_genArrow` (`getArrowImage`/`setArrowImage`).
    gen_arrow: Option<crate::gui::game_window::Image>,
    multi_select_mode: bool,
    ui_dirty: bool,
    /// Button clicks captured by this receiving ControlBar and replayed at its original update phase.
    pub(crate) pending_command_clicks: Vec<crate::helpers::LiveControlBarClick>,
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
    /// ControlBarScheme.cpp:413 supplies the normal and highlighted images.
    general_button_images: Option<[crate::gui::game_window::Image; 2]>,
    slot_exit_image: Option<crate::gui::game_window::Image>,
    gen_star_flash: bool,
    last_flashed_at_point_value: i32,
    radar_attack_glow_on: bool,
    remaining_radar_attack_glow_frames: u32,
    native_hud: bool,
    native_position: NativeHudPosition,
    science_layout_loaded: bool,
    rally_point_drawable_id: u32,
    default_control_bar_x: i32,
    default_control_bar_y: i32,
    default_control_bar_captured: bool,
    special_power_shortcut_layout: String,
    radar_glow_window_enabled: bool,
    special_power_shortcuts: Vec<SpecialPowerShortcutState>,
    special_power_shortcut_count: usize,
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
    /// Caption frozen by the receiving Main presentation frame for its beacon.
    presentation_beacon_caption: String,
    presentation_selected_objects: HashMap<u32, SelectedObjectCommandFacts>,
    /// Construction percent residual from PresentationFrame (0..1).
    presentation_construction_percent: f32,
    /// OCL timer seconds residual from PresentationFrame.
    presentation_ocl_timer_seconds: u32,
    displayed_construct_percent: f32,
    displayed_ocl_timer_seconds: u32,
    /// Host freeze cash waiting for the next MoneyDisplay WND update.
    presentation_money: Option<i32>,
    /// Frozen receiving-world beacon limit; None means no local player/template.
    presentation_beacon_limit: Option<bool>,
    /// This bar's frozen local/observer player Energy (produced, consumed).
    presentation_power: (i32, i32),
    /// C++ InGameUI.cpp lastMoney — cash successfully written to MoneyDisplay.
    last_displayed_money: i32,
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
    #[cfg(test)]
    last_science_transition_group: Option<&'static str>,
    /// C++ ControlBar::init runs switchToContext(CB_CONTEXT_NONE) once
    /// (ControlBar.cpp:1262); the port latches the same one-shot entry
    /// evaluation for the first live update tick after reset.
    ingame_entry_context_applied: bool,
    /// Live-host getCommandAvailability residual (OBJECT_REGISTRY empty).
    presentation_availability: PresentationAvailabilityResidual,

    build_up_clock_color: crate::gui::gadgets::Color,
    border_colors: CommandBarBorderColors,
}

#[derive(Debug, Clone, Default)]
struct CommandBarBorderColors {
    build: Option<u32>,
    action: Option<u32>,
    upgrade: Option<u32>,
    system: Option<u32>,
}

#[derive(Debug, Clone)]
struct ButtonState {
    enabled: bool,
    visible: bool,
    pressed: bool,
    progress: f32,
    flash_time: Option<Instant>,
    availability: CommandAvailability,
    check_like_active: bool,
}
