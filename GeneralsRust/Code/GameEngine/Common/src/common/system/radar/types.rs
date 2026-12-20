//! Core radar data types, enums, and entity structs.

use super::*;

/// Victim kind flags used by `tryUnderAttackEvent` / `tryInfiltrationEvent`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RadarVictimInfo {
    pub is_infantry: bool,
    pub is_vehicle: bool,
    pub is_harvester: bool,
    pub is_structure: bool,
    pub is_mp_count_for_victory: bool,
    pub is_local_player: bool,
    pub is_ally: bool,
    pub player_index: i32,
}

/// Radar event types (matches C++ RadarEventType)
/// Determines colors for radar events for consistent visual scheme
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RadarEventType {
    Invalid = 0,
    Construction,
    Upgrade,
    UnderAttack,
    Information,
    BeaconPulse,
    Infiltration, // Defection, hijacking, hacking, carbomb, etc.
    BattlePlan,
    StealthDiscovered,  // We discovered a stealth unit
    StealthNeutralized, // Our stealth unit has been revealed
    Fake,               // Internal event, doesn't notify player (for spacebar jump)
}

impl RadarEventType {
    pub fn from_ordinal(value: i32) -> Self {
        match value {
            1 => Self::Construction,
            2 => Self::Upgrade,
            3 => Self::UnderAttack,
            4 => Self::Information,
            5 => Self::BeaconPulse,
            6 => Self::Infiltration,
            7 => Self::BattlePlan,
            8 => Self::StealthDiscovered,
            9 => Self::StealthNeutralized,
            10 => Self::Fake,
            _ => Self::Invalid,
        }
    }

    /// Get color pair for this event type (matches C++ radarColorLookupTable)
    pub fn get_colors(&self) -> (RGBAColorInt, RGBAColorInt) {
        match self {
            RadarEventType::Construction => (
                RGBAColorInt {
                    r: 128,
                    g: 128,
                    b: 255,
                    a: 255,
                },
                RGBAColorInt {
                    r: 128,
                    g: 255,
                    b: 255,
                    a: 255,
                },
            ),
            RadarEventType::Upgrade => (
                RGBAColorInt {
                    r: 128,
                    g: 0,
                    b: 64,
                    a: 255,
                },
                RGBAColorInt {
                    r: 255,
                    g: 185,
                    b: 220,
                    a: 255,
                },
            ),
            RadarEventType::UnderAttack => (
                RGBAColorInt {
                    r: 255,
                    g: 0,
                    b: 0,
                    a: 255,
                },
                RGBAColorInt {
                    r: 255,
                    g: 128,
                    b: 128,
                    a: 255,
                },
            ),
            RadarEventType::Information => (
                RGBAColorInt {
                    r: 255,
                    g: 255,
                    b: 0,
                    a: 255,
                },
                RGBAColorInt {
                    r: 255,
                    g: 255,
                    b: 128,
                    a: 255,
                },
            ),
            RadarEventType::BeaconPulse => (
                RGBAColorInt {
                    r: 255,
                    g: 255,
                    b: 0,
                    a: 255,
                },
                RGBAColorInt {
                    r: 255,
                    g: 255,
                    b: 128,
                    a: 255,
                },
            ),
            RadarEventType::Infiltration => (
                RGBAColorInt {
                    r: 0,
                    g: 255,
                    b: 255,
                    a: 255,
                },
                RGBAColorInt {
                    r: 128,
                    g: 255,
                    b: 255,
                    a: 255,
                },
            ),
            RadarEventType::BattlePlan => (
                RGBAColorInt {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 255,
                },
                RGBAColorInt {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 255,
                },
            ),
            RadarEventType::StealthDiscovered => (
                RGBAColorInt {
                    r: 0,
                    g: 255,
                    b: 0,
                    a: 255,
                },
                RGBAColorInt {
                    r: 0,
                    g: 128,
                    b: 0,
                    a: 255,
                },
            ),
            RadarEventType::StealthNeutralized => (
                RGBAColorInt {
                    r: 0,
                    g: 255,
                    b: 0,
                    a: 255,
                },
                RGBAColorInt {
                    r: 0,
                    g: 128,
                    b: 0,
                    a: 255,
                },
            ),
            RadarEventType::Fake => (
                RGBAColorInt {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 0,
                },
                RGBAColorInt {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 0,
                },
            ),
            RadarEventType::Invalid => (
                RGBAColorInt {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 255,
                },
                RGBAColorInt {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 255,
                },
            ),
        }
    }
}

/// RGBA color integer (matches C++ RGBAColorInt)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RGBAColorInt {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RGBAColorInt {
    pub fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn to_u32(&self) -> u32 {
        ((self.a as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    pub fn from_u32(color: u32) -> Self {
        Self {
            a: ((color >> 24) & 0xFF) as u8,
            r: ((color >> 16) & 0xFF) as u8,
            g: ((color >> 8) & 0xFF) as u8,
            b: (color & 0xFF) as u8,
        }
    }
}

/// Radar priority types (matches C++ RadarPriorityType)
/// Determines drawing order and visibility on radar
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum RadarPriorityType {
    Invalid = 0,   // Not set, won't show on radar
    NotOnRadar,    // Specifically forbidden from radar
    Structure,     // Structure drawing priority
    Unit,          // Unit drawing priority
    LocalUnitOnly, // Unit priority, only if controlled by local player
}

impl RadarPriorityType {
    /// Check if this priority is visible on radar
    pub fn is_visible(&self) -> bool {
        !matches!(
            self,
            RadarPriorityType::Invalid | RadarPriorityType::NotOnRadar
        )
    }
}

/// Cell shroud status (matches C++ CellShroudStatus from GameCommon.h)
/// Determines visibility state for fog of war
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CellShroudStatus {
    Clear = 0, // Fully visible
    Fogged,    // Previously seen, now in fog of war
    Shrouded,  // Never seen, completely dark
}

impl CellShroudStatus {
    /// Check if cell is visible (not shrouded)
    pub fn is_visible(&self) -> bool {
        matches!(self, CellShroudStatus::Clear | CellShroudStatus::Fogged)
    }

    /// Check if cell has been explored (fogged or clear)
    pub fn is_explored(&self) -> bool {
        !matches!(self, CellShroudStatus::Shrouded)
    }
}

/// Radar event data (matches C++ Radar::RadarEvent)
#[derive(Debug, Clone)]
pub struct RadarEvent {
    pub event_type: RadarEventType,
    pub active: bool,
    pub create_frame: u32,
    pub die_frame: u32,
    pub fade_frame: u32,
    pub color1: RGBAColorInt,
    pub color2: RGBAColorInt,
    pub world_loc: Coord3D,
    pub radar_loc: ICoord2D,
    pub sound_played: bool,
}

impl Default for RadarEvent {
    fn default() -> Self {
        Self {
            event_type: RadarEventType::Invalid,
            active: false,
            create_frame: 0,
            die_frame: 0,
            fade_frame: 0,
            color1: RGBAColorInt::new(0, 0, 0, 0),
            color2: RGBAColorInt::new(0, 0, 0, 0),
            world_loc: Coord3D::new(0.0, 0.0, 0.0),
            radar_loc: ICoord2D::new(0, 0),
            sound_played: false,
        }
    }
}

/// Radar scan area (temporary vision reveal from special power)
#[derive(Debug, Clone)]
pub struct RadarScan {
    pub world_location: Coord3D,
    pub radius: f32,
    pub expires_frame: u32,
    pub player_id: u32,
}

impl RadarScan {
    pub fn new(
        location: Coord3D,
        radius: f32,
        duration_frames: u32,
        player_id: u32,
        current_frame: u32,
    ) -> Self {
        Self {
            world_location: location,
            radius,
            expires_frame: current_frame + duration_frames,
            player_id,
        }
    }

    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn contains_position(&self, position: &Coord3D) -> bool {
        let dx = position.x - self.world_location.x;
        let dy = position.y - self.world_location.y;
        let dist_sq = dx * dx + dy * dy;
        dist_sq <= self.radius * self.radius
    }
}

/// Radar jamming source (prevents radar detection in an area)
#[derive(Debug, Clone)]
pub struct JammingSource {
    pub object_id: u32,
    pub world_location: Coord3D,
    pub jamming_radius: f32,
    pub player_id: u32,
    pub is_active: bool,
}

impl JammingSource {
    pub fn new(object_id: u32, location: Coord3D, radius: f32, player_id: u32) -> Self {
        Self {
            object_id,
            world_location: location,
            jamming_radius: radius,
            player_id,
            is_active: true,
        }
    }

    pub fn is_position_jammed(&self, position: &Coord3D) -> bool {
        if !self.is_active {
            return false;
        }
        let dx = position.x - self.world_location.x;
        let dy = position.y - self.world_location.y;
        let dist_sq = dx * dx + dy * dy;
        dist_sq <= self.jamming_radius * self.jamming_radius
    }

    pub fn set_active(&mut self, active: bool) {
        self.is_active = active;
    }

    pub fn update_position(&mut self, location: Coord3D) {
        self.world_location = location;
    }
}

/// Radar object information (matches C++ RadarObject)
#[derive(Debug, Clone)]
pub struct RadarObject {
    pub object_id: u32,
    pub color: u32,
    pub world_pos: Coord3D,
    pub radar_pos: ICoord2D,
    pub priority: RadarPriorityType,
    pub is_local: bool,
    pub is_stealth: bool,
    pub is_detected: bool,
    pub is_disguised: bool,
    pub is_enemy: bool,
    pub is_jammed: bool,
    pub stealth_revealed: bool,   // For stealth detection radar
    pub radar_range: f32,         // Radar detection range (0 = no radar capability)
    pub can_detect_stealth: bool, // Can this radar detect stealth units
    pub is_radar_provider: bool,  // This object provides radar coverage
    pub is_powered: bool,         // Is this radar powered on (for power-dependent radars)
    pub is_disabled: bool,        // Is this radar disabled (by EMP, power loss, etc.)
    pub is_hero: bool,            // Draw HeroReticle in W3D radar icon layer
    pub drawable_hidden: bool,    // C++ Drawable::m_hidden
    pub hidden_by_stealth: bool,  // C++ Drawable::m_hiddenByStealth
    /// C++ `Object::getShroudedStatus`. `Invalid` falls back to cell Clear.
    pub object_shroud: ObjectShroudStatus,
}

impl RadarObject {
    pub fn new(object_id: u32) -> Self {
        Self {
            object_id,
            color: 0xFFFFFFFF,
            world_pos: Coord3D::new(0.0, 0.0, 0.0),
            radar_pos: ICoord2D::new(0, 0),
            priority: RadarPriorityType::Invalid,
            is_local: false,
            is_stealth: false,
            is_detected: false,
            is_disguised: false,
            is_enemy: false,
            is_jammed: false,
            stealth_revealed: false,
            radar_range: 0.0,
            can_detect_stealth: false,
            is_radar_provider: false,
            is_powered: true,
            is_disabled: false,
            is_hero: false,
            drawable_hidden: false,
            hidden_by_stealth: false,
            object_shroud: ObjectShroudStatus::Invalid,
        }
    }

    /// Matches C++ `RadarObject::isTemporarilyHidden` (Radar.cpp:118-125).
    /// Hidden when `STEALTHLOOK_INVISIBLE` (enemy + stealthed + undetected
    /// + undisguised) **or** `Drawable::isDrawableEffectivelyHidden`
    /// (`m_hidden || m_hiddenByStealth`). Own stealth (`VISIBLE_FRIENDLY`)
    /// and DETECTED / `DISGUISED_ENEMY` still blip unless the drawable is
    /// script-hidden / hijacker-hidden.
    pub fn is_temporarily_hidden(&self) -> bool {
        self.is_temporarily_hidden_for_player(true)
    }

    pub(super) fn is_temporarily_hidden_for_player(&self, local_player_active: bool) -> bool {
        if self.drawable_hidden || self.hidden_by_stealth {
            return true;
        }
        local_player_active
            && self.is_stealth
            && self.is_enemy
            && !self.is_detected
            && !self.is_disguised
            && !self.stealth_revealed
    }

    /// Check if this radar provider is operational
    /// Radar must be powered and not disabled to provide coverage
    pub fn is_radar_operational(&self) -> bool {
        self.is_radar_provider && self.is_powered && !self.is_disabled
    }

    /// Disable this radar (e.g., from EMP effect)
    pub fn disable_radar(&mut self) {
        self.is_disabled = true;
    }

    /// Enable this radar (e.g., EMP effect expired)
    pub fn enable_radar(&mut self) {
        self.is_disabled = false;
    }

    /// Set power state for this radar
    pub fn set_powered(&mut self, powered: bool) {
        self.is_powered = powered;
    }
}
