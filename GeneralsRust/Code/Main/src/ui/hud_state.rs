use crate::game_logic::{
    ObjectId,
    victory::{PlayerOutcome, VictorySummary},
};
use generals_presentation::minimap::MinimapCoordinates;
use crate::localization;
use crate::ui::objectives::ObjectiveDisplay;
use glam::Vec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl UiColor {
    pub const fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
}

pub fn color_for_player(index: u8) -> UiColor {
    const COLORS: [UiColor; 8] = [
        UiColor::from_rgb(255, 0, 0),
        UiColor::from_rgb(50, 160, 255),
        UiColor::from_rgb(80, 200, 120),
        UiColor::from_rgb(255, 255, 0),
        UiColor::from_rgb(255, 120, 0),
        UiColor::from_rgb(200, 80, 255),
        UiColor::from_rgb(255, 255, 255),
        UiColor::from_rgb(120, 120, 120),
    ];
    COLORS[(index as usize) % COLORS.len()]
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UiPos2 {
    pub x: f32,
    pub y: f32,
}

impl UiPos2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UiVec2 {
    pub x: f32,
    pub y: f32,
}

impl UiVec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub const fn splat(value: f32) -> Self {
        Self { x: value, y: value }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UiRect {
    pub min: UiPos2,
    pub max: UiPos2,
}

impl UiRect {
    pub const fn from_min_max(min: UiPos2, max: UiPos2) -> Self {
        Self { min, max }
    }

    pub fn from_min_size(min: UiPos2, size: UiVec2) -> Self {
        Self {
            min,
            max: UiPos2::new(min.x + size.x, min.y + size.y),
        }
    }

    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTextureId {
    Managed(u64),
    User(u64),
}

pub use crate::game_logic::radar_notifications::RadarKind as RadarPingKind;
pub use crate::presentation_frame::PresentationCanMakeCameo as CanMakeCameoUi;
pub use generals_presentation::PresentationSuperweaponTimer as UiSuperweaponTimer;

/// The HUD and control bar share the same frozen rows until a display option masks health.
pub type SelectionRows = std::sync::Arc<[UnitDisplayInfo]>;

/// UI State extracted from game logic.
#[derive(Debug, Clone)]
pub struct GameUIState {
    pub credits: i32,
    pub power_generated: i32,
    pub power_used: i32,
    pub max_power: i32,
    pub credits_per_second: f32,
    pub player_id: u32,
    pub player_name: String,
    /// Generals rank (1-based).
    pub rank_level: u32,
    /// GeneralsExperience skill points.
    pub skill_points: i32,
    /// Remaining science purchase points.
    pub science_purchase_points: i32,
    /// ControlBar rank bar 0..100.
    pub rank_progress_percent: i32,
    pub can_make_cameos: Vec<CanMakeCameoUi>,
    pub can_make_producer_id: Option<u32>,
    pub superweapon_timers: Vec<UiSuperweaponTimer>,
    pub selected_units: Vec<ObjectId>,
    pub selected_unit_infos: SelectionRows,
    /// ControlBar/WND selection panel (health/name) from PresentationFrame when available.
    pub selection_panel: ControlBarSelectionPanelState,
    pub build_queue: Vec<BuildQueueEntry>,
    pub is_game_paused: bool,
    pub current_game_time: f32,
    pub fps: f32,
    pub match_over: bool,
    pub player_outcome: Option<PlayerOutcome>,
    pub victory_summary: Option<VictorySummary>,
    pub minimap_unit_dots: Vec<MinimapDot>,
    pub minimap_beacons: Vec<MinimapDot>,
    pub minimap_viewport: UiRect,
    /// C++ W3DRadar view box: four projected tactical corners (UL, UR, LR, LL)
    /// in normalized minimap space so the box rotates with the camera.
    pub minimap_view_box: [UiPos2; 4],
    pub minimap_texture_id: Option<UiTextureId>,
    pub minimap_coordinates: Option<MinimapCoordinates>,
    pub radar_messages: Vec<String>,
    pub radar_events: Vec<RadarMessageEntry>,
    pub radar_pings: Vec<RadarPing>,
    pub last_radar_ping: Option<Vec3>,
    pub new_beacons: Vec<Vec3>,
    pub script_messages: Vec<String>,
    pub cinematic_letterbox: bool,
    pub cinematic_text: Option<String>,
    pub military_caption: Option<String>,
    pub radar_enabled: bool,
    pub radar_forced: bool,
    pub objectives: Vec<ObjectiveDisplay>,
}

impl Default for GameUIState {
    fn default() -> Self {
        Self {
            credits: 10000,
            power_generated: 100,
            power_used: 60,
            max_power: 100,
            credits_per_second: 5.0,
            player_id: 0,
            player_name: localization::localize("hud.commander", "Commander"),
            rank_level: 1,
            skill_points: 0,
            science_purchase_points: 0,
            rank_progress_percent: 0,
            can_make_cameos: Vec::new(),
            can_make_producer_id: None,
            superweapon_timers: Vec::new(),
            selected_units: Vec::new(),
            selected_unit_infos: SelectionRows::default(),
            selection_panel: ControlBarSelectionPanelState::default(),
            build_queue: Vec::new(),
            is_game_paused: false,
            current_game_time: 0.0,
            fps: 60.0,
            match_over: false,
            player_outcome: None,
            victory_summary: None,
            minimap_unit_dots: Vec::new(),
            minimap_beacons: Vec::new(),
            minimap_viewport: default_minimap_viewport(),
            minimap_view_box: default_minimap_view_box(),
            minimap_texture_id: None,
            minimap_coordinates: None,
            radar_messages: Vec::new(),
            radar_events: Vec::new(),
            radar_pings: Vec::new(),
            last_radar_ping: None,
            new_beacons: Vec::new(),
            script_messages: Vec::new(),
            cinematic_letterbox: false,
            cinematic_text: None,
            military_caption: None,
            radar_enabled: true,
            radar_forced: false,
            objectives: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RadarPing {
    pub position: Vec3,
    pub intensity: f32,
    pub age_seconds: f32,
    pub kind: RadarPingKind,
}

#[derive(Debug, Clone, Default)]
pub struct RadarMessageEntry {
    pub text: String,
    pub position: Option<Vec3>,
    pub kind: RadarPingKind,
}

impl GameUIState {
    pub(crate) fn push_radar_message(&mut self, text: &str, position: Vec3, kind: RadarPingKind) {
        self.radar_messages.push(text.to_owned());
        self.radar_events.push(RadarMessageEntry {
            text: text.to_owned(),
            position: Some(position),
            kind,
        });
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitDisplayInfo {
    pub object_id: ObjectId,
    pub name: String,
    pub health_current: f32,
    pub health_maximum: f32,
    pub unit_type: String,
    pub current_order: String,
    /// C++ SSChevron* residual from presentation veterancy.
    pub veterancy_overlay: Option<String>,
    /// First production queue item progress 0..1 (structures).
    pub production_progress: Option<f32>,
    /// First production queue template name (structures).
    pub production_template: Option<String>,
    /// Head queue entry is PRODUCTION_UPGRADE residual.
    pub production_is_upgrade: bool,
    /// Host/presentation command_set_override (empty = template default).
    pub command_set_override: String,
    /// Structure can enqueue production.
    pub can_produce: bool,
    /// Production pause.
    pub production_paused: bool,
}

/// ControlBar / WND selection panel display (portrait + health strip).
///
/// Filled from `PresentationFrame` only — never re-reads live GameLogic.
/// Maps to the retail right-HUD selection region (`WinUnitSelected` / cameo + health).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ControlBarSelectionPanelState {
    pub visible: bool,
    /// Primary (first) selected unit template / display name.
    pub primary_name: String,
    pub health_current: f32,
    pub health_maximum: f32,
    pub selected_count: usize,
    pub primary_object_id: Option<ObjectId>,
    pub unit_infos: SelectionRows,
    /// Primary selection C++ SSChevron*.
    pub veterancy_overlay: Option<String>,
    /// Primary production progress (first queue item).
    pub production_progress: Option<f32>,
    /// Primary production template (first queue item).
    pub production_template: Option<String>,
    /// Full production queue residual for selected structure (capped).
    pub production_queue: Vec<(String, f32, bool)>,
    /// Max garrison slots (0 = not a container).
    pub max_garrison: usize,
    /// OCL timer residual seconds for ControlBar OclTimer.
    pub ocl_timer_seconds: u32,
    /// Sold residual for ControlBar clear.
    pub sold: bool,
    /// Contained unit count.
    pub garrisoned_count: usize,
    /// Under-construction residual for CancelConstruction command.
    pub under_construction: bool,
    /// Construction progress 0..1.
    pub construction_percent: f32,
    /// Applied upgrade tags residual from primary selection.
    pub applied_upgrades: Vec<String>,
    /// C++ authored `UpgradeCameo1..5` from the primary template.
    pub upgrade_cameo_names: [String; 5],

    /// Structure rally point (presentation-only).
    pub rally_point: Option<[f32; 3]>,
    /// Special power ready residual on primary selection.
    pub special_power_ready: bool,
    /// Special power cooldown remaining (seconds).
    pub special_power_cooldown_remaining: f32,
    /// Special power full cooldown (seconds).
    pub special_power_cooldown: f32,
    /// Head queue entry is PRODUCTION_UPGRADE residual.
    pub production_is_upgrade: bool,
    /// Production pause.
    pub production_paused: bool,
}

impl ControlBarSelectionPanelState {
    /// Build selection panel state from presentation-owned unit infos.
    pub fn from_unit_infos(infos: impl Into<SelectionRows>) -> Self {
        let infos = infos.into();
        let mut panel = Self::from_primary(&infos);
        panel.unit_infos = infos;
        panel
    }

    /// Build the primary display fields while the caller retains the selection.
    pub(crate) fn from_primary(infos: &[UnitDisplayInfo]) -> Self {
        let Some(primary) = infos.first() else {
            return Self::default();
        };
        Self {
            visible: true,
            primary_name: primary.name.clone(),
            health_current: primary.health_current,
            health_maximum: primary.health_maximum.max(1.0),
            selected_count: infos.len(),
            primary_object_id: Some(primary.object_id),
            unit_infos: SelectionRows::default(),
            veterancy_overlay: primary.veterancy_overlay.clone(),
            production_progress: primary.production_progress,
            production_template: primary.production_template.clone(),
            production_queue: primary
                .production_template
                .as_ref()
                .zip(primary.production_progress)
                .map(|(t, p)| vec![(t.clone(), p, primary.production_is_upgrade)])
                .unwrap_or_default(),
            max_garrison: 0,
            ocl_timer_seconds: 0,
            sold: false,
            garrisoned_count: 0,
            under_construction: false,
            construction_percent: 0.0,
            applied_upgrades: Vec::new(),
            upgrade_cameo_names: Default::default(),
            rally_point: None,
            special_power_ready: false,
            special_power_cooldown_remaining: 0.0,
            special_power_cooldown: 0.0,
            production_is_upgrade: primary.production_is_upgrade,
            production_paused: primary.production_paused,
        }
    }

    pub fn health_ratio(&self) -> f32 {
        if self.health_maximum <= 0.0 {
            0.0
        } else {
            (self.health_current / self.health_maximum).clamp(0.0, 1.0)
        }
    }

    /// Non-zero positive health suitable for "panel is showing real selection HP".
    pub fn has_positive_health(&self) -> bool {
        self.visible && self.health_current > 0.0 && self.health_maximum >= self.health_current
    }
}

#[derive(Debug, Clone)]
pub struct BuildQueueEntry {
    pub template_name: String,
    pub percent_complete: f32,
    pub time_remaining: f32,
}

#[derive(Debug, Clone)]
pub struct MinimapDot {
    pub position: UiPos2,
    pub color: UiColor,
    pub size: f32,
}

impl MinimapDot {
    pub(crate) fn from_world(map: &MinimapCoordinates, position: Vec3, color: UiColor, size: f32) -> Self {
        let point = map.world_to_minimap(position);
        Self::normalized(point.x, point.y, color, size)
    }

    pub(crate) fn team_index(team: generals_game_domain::Team) -> u8 {
        use generals_game_domain::Team;
        match team {
            Team::USA => 1,
            Team::China => 0,
            Team::GLA => 4,
            Team::Neutral => 7,
        }
    }

    pub fn normalized(normalized_x: f32, normalized_y: f32, color: UiColor, size: f32) -> Self {
        Self {
            position: UiPos2::new(normalized_x, normalized_y),
            color,
            size,
        }
    }
}

pub fn normalized_minimap_rect(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> UiRect {
    UiRect::from_min_max(
        UiPos2::new(min_x.clamp(0.0, 1.0), min_y.clamp(0.0, 1.0)),
        UiPos2::new(max_x.clamp(0.0, 1.0), max_y.clamp(0.0, 1.0)),
    )
}

pub fn default_minimap_viewport() -> UiRect {
    UiRect::from_min_size(UiPos2::ZERO, UiVec2::new(1.0, 1.0))
}

pub fn default_minimap_view_box() -> [UiPos2; 4] {
    [
        UiPos2::new(0.0, 0.0),
        UiPos2::new(1.0, 0.0),
        UiPos2::new(1.0, 1.0),
        UiPos2::new(0.0, 1.0),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimapActionKind {
    LeftClick,
    LeftDrag,
    RightClick,
}

#[derive(Debug, Clone, Copy)]
pub struct MinimapInteraction {
    pub screen_position: UiPos2,
    pub kind: MinimapActionKind,
}

