use crate::weapon_visual_dispatch::FrozenWeaponVisualDispatchPlan;
use crate::{CombatParticleKind, ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Runtime identity shared by one match's immutable movement observations.
/// It is never serialized and has no mutable or process-global state.
#[derive(Debug, Clone)]
pub struct MovementSessionId(Arc<()>);

impl Default for MovementSessionId {
    fn default() -> Self {
        Self(Arc::new(()))
    }
}

impl PartialEq for MovementSessionId {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for MovementSessionId {}

/// `UnicodeString::format` argument of a GameText label message; the
/// receiving client resolves labels through its own catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextArg {
    /// Final text (player names, numbers).
    Literal(String),
    /// Authored label such as a `DisplayName` (`OBJECT:Barracks`).
    Label(String),
    /// Nested `format(fetch(label), args)` (e.g. `INI:MissingDisplayName`).
    Format(String, Vec<TextArg>),
}

/// Ordered gameplay event for audio/FX/UI (presentation side only).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PresentationEvent {
    ObjectDestroyed {
        id: ObjectId,
        team: Team,
    },
    ConstructionComplete {
        id: ObjectId,
        template: String,
    },
    UpgradeComplete {
        name: String,
        player_id: u32,
        team: Team,
        units_affected: u32,
    },
    ProductionComplete {
        producer: ObjectId,
        template: String,
        spawned: ObjectId,
    },
    OwnerChanged {
        id: ObjectId,
        team: Team,
    },
    AttackTargeted {
        attacker: ObjectId,
        target: Option<ObjectId>,
    },
    MoveOrdered {
        unit: ObjectId,
        destination: [f32; 3],
        #[serde(skip)]
        session: MovementSessionId,
        logic_frame: u32,
        sequence: u64,
    },
    DamageApplied {
        target: ObjectId,
        amount: f32,
        source: Option<ObjectId>,
        destroyed: bool,
    },
    HealApplied {
        target: ObjectId,
        health: f32,
    },
    EconomyChanged {
        player_id: u32,
        supplies: u32,
        power_available: i32,
    },
    Victory {
        winner_player: Option<u32>,
    },
    RadarMessage {
        team: Team,
        /// Retail GameText label (e.g. `GUI:BeaconPlaced`) or already-final text;
        /// the receiving HUD translates labels through its client's catalog.
        text: String,
        /// C++ `UnicodeString::format` arguments for a label's `%s`/`%d`.
        #[serde(default)]
        args: Vec<TextArg>,
        position: Vec3,
        kind: u8,
    },
    EvaAlert {
        name: String,
    },
    ParticleSystemSpawned {
        id: u32,
        kind: CombatParticleKind,
        template_name: String,
        position: Vec3,
    },
    WeaponFireLoopStarted {
        unit: ObjectId,
        sound: String,
    },
    WeaponFireLoopStopped {
        unit: ObjectId,
        sound: String,
    },
    WeaponDischarged {
        source: ObjectId,
        weapon_slot: u8,
        fired_barrel: u8,
        sequence: u64,
        logic_frame: u32,
        visual_plan: Option<FrozenWeaponVisualDispatchPlan>,
    },
}

/// Map high-level UI/gameplay cues to concrete EVA/GUI audio event names.
pub fn translate_audio_event(event: &str) -> &str {
    match event {
        "Mission_Victory" => "GUI_Victory",
        "Mission_Defeat" => "GUI_Defeat",
        "Mission_Warning" => "GUI_Warning",
        "Mission_Failure" => "GUI_Defeat",
        "Mission_Success" => "GUI_Victory",
        "Mission_Message" => "GUIMessageReceived",
        "Beacon_Placed" => "UI_BeaconPlaced",
        "Beacon_Removed" => "UI_BeaconRemoved",
        // C++ authored radar event: SoundEffects.ini `RadarEvent` has an empty
        // Sounds list (authentic silent chirp); audible cues are the
        // RadarNotify*UnderAttack family dispatched by the radar/EVA lane.
        "Radar_Event" => "RadarEvent",
        "Radar_Attack" => "RadarEvent",
        "Radar_Ally" => "RadarEvent",
        "Radar_BaseAttacked" => "RadarEvent",
        "Radar_EnemyDetected" => "RadarEvent",
        "Radar_UnitCreated" => "RadarEvent",
        "Radar_UnitDestroyed" => "RadarEvent",
        "Radar_Event_Beacon" => "RadarEvent",
        _ => event,
    }
}

#[cfg(test)]
mod audio_tests {
    use super::translate_audio_event;

    #[test]
    fn script_aliases_preserve_authored_names_and_radar_routing() {
        for (cue, authored) in [
            ("Mission_Victory", "GUI_Victory"),
            ("Mission_Failure", "GUI_Defeat"),
            ("Mission_Message", "GUIMessageReceived"),
            ("Beacon_Placed", "UI_BeaconPlaced"),
            ("Radar_BaseAttacked", "RadarEvent"),
            ("Radar_Event_Beacon", "RadarEvent"),
            ("BeaconPlaced", "BeaconPlaced"),
            ("BeaconPlacementFailed", "BeaconPlacementFailed"),
            ("PlaceBuilding", "PlaceBuilding"),
            ("Modded_CustomCue", "Modded_CustomCue"),
        ] {
            assert_eq!(translate_audio_event(cue), authored);
        }
    }
}
