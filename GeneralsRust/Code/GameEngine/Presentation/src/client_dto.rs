//! Pure presentation DTOs hoisted from `gamelogic` for client decoupling.
//!
//! Every field type here belongs to `generals_game_domain`, `generals_presentation`,
//! or standard Rust primitives so clients and adapters can share these records
//! without depending on `gamelogic`.

use generals_game_domain::primitives::{
    Color, Coord3D, Int, Matrix3D, ObjectID, PlayerIndex, ProductionType, Real, ScienceType,
    UnsignedInt,
};
use generals_game_domain::VeterancyLevel;

/// C++ `CommandAvailability` reduced to plain values for the client control bar.
///
/// The enum order and names mirror `ControlBarCommand.cpp`; presentation maps
/// `NotReady` plus the inverse-clock percent separately because C++ draws that
/// clock as a side effect of availability evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientControlBarCommandAvailability {
    Hidden,
    Restricted,
    NotReady,
    CantAfford,
    Available,
    Active,
}

/// Result of one owner-world `getCommandAvailability` evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientControlBarCommandAvailabilityResult {
    pub availability: ClientControlBarCommandAvailability,
    /// C++ `GadgetButtonDrawInverseClock` percent for fire-weapon and
    /// special-power `COMMAND_NOT_READY` results.
    pub inverse_clock_percent: Option<u8>,
}

/// Production queue entry snapshot for the client control bar.
///
/// C++ `ControlBar::populateBuildQueue` reads `ProductionUpdateInterface`
/// queue entries through the selected object. Only plain UI values cross the
/// logic/client boundary; the object, module, and production queue stay in
/// the owning world.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarProductionEntry {
    pub template_name: String,
    pub production_type: ProductionType,
    pub progress: Real,
    pub cost: Int,
    pub build_time: UnsignedInt,
    pub queue_index: usize,
}

/// Production-module scan for one object in one admitted logic world.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientControlBarProductionScan {
    /// C++ production interface presence. This is intentionally not "queue is
    /// nonempty": ControlBarCommand.cpp tests the interface before deciding
    /// whether the build-queue context owns the portrait.
    pub has_production_interface: bool,
    pub queue_size: usize,
    pub first_progress: Option<Real>,
    pub entries: Vec<ClientControlBarProductionEntry>,
}

/// Contain/garrison scan for one object in one admitted logic world.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientControlBarContainScan {
    pub displayed_on_control_bar: bool,
    pub garrisonable: bool,
    pub max_capacity: usize,
    pub contain_max: Int,
    pub contain_count: UnsignedInt,
    pub pip_max: Int,
    pub pip_full: Int,
    pub contained_object_ids: Vec<ObjectID>,
}

/// Selected-object scan used by the exact-world control bar.
///
/// C++ `ControlBar::evaluateContextUI`, `setPortraitByObject`,
/// `populateStructureInventory`, and `populateMultiSelect` inspect the same
/// selected object through the game instance that owns the UI. This snapshot
/// carries only the plain values those branches consume. `locally_controlled`
/// is evaluated by comparing the object's controlling player ID with this
/// world's local player index (Object.cpp:1667-1672), never by asking a
/// process-active player list.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObjectScan {
    pub object_id: ObjectID,
    pub template_name: String,
    pub command_set_name: String,
    pub controlling_player_id: Option<UnsignedInt>,
    pub locally_controlled: bool,
    pub neutral_to_local_player: bool,
    pub sold: bool,
    pub under_construction: bool,
    pub ignored_in_gui: bool,
    pub show_portrait_when_controlled: bool,
    pub disabled_unmanned: bool,
    pub veterancy_level: VeterancyLevel,
    pub contain: Option<ClientControlBarContainScan>,
}

/// Occupant scan for structure-inventory portraits.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarOccupantScan {
    pub object_id: ObjectID,
    pub template_name: String,
    pub button_image: String,
    pub veterancy_level: VeterancyLevel,
    pub can_rappel: bool,
}

/// Multi-select command-set scan for one selected object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientControlBarCommandSetScan {
    pub object_id: ObjectID,
    pub ignored_in_gui: bool,
    pub sold: bool,
    pub command_set_name: String,
}

/// Plain rank/experience facts for the client control bar. No Player,
/// ScienceStore, CommandSet, or catalog object crosses the GameClient boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPlayerRankExperience {
    pub skill_points: i32,
    pub skill_points_level_down: i32,
    pub skill_points_level_up: i32,
    pub rank_level: i32,
    pub science_purchase_points: i32,
    /// C++ `((skill - levelDown) * 100) / (levelUp - levelDown)` from
    /// ControlBar::updateContextPurchaseScience. A degenerate empty rank
    /// catalog reports 0 rather than dividing by zero in Rust.
    pub progress_percent: i32,
}

/// One evaluated purchase-science command row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPurchaseScienceButton {
    pub command_name: String,
    pub science_type: ScienceType,
    pub is_hidden: bool,
    pub is_enabled: bool,
    pub is_purchased: bool,
}

/// C++ `ControlBar::populatePurchaseScience` reduced to rows and scalar facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPurchaseSciencePresentation {
    pub available_points: i32,
    pub rank1_buttons: Vec<ClientPurchaseScienceButton>,
    pub rank3_buttons: Vec<ClientPurchaseScienceButton>,
    pub rank8_buttons: Vec<ClientPurchaseScienceButton>,
}

/// One observer-roster player scanned inside one admitted logic world.
///
/// C++ `ControlBar::populateObserverList` and
/// `ControlBar::populateObserverInfoWindow` read Player display/template,
/// money/energy, ScoreKeeper, and `Player::countObjects` values directly
/// (`ControlBarObserver.cpp:186-319`). This scan keeps Player and Object
/// access inside the owning world; only plain presentation values cross into
/// GameClient.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObserverPlayerScan {
    pub index: PlayerIndex,
    pub observer: bool,
    pub human: bool,
    pub display_name: String,
    pub color: Color,
    pub enabled_image: String,
    pub flag_water_mark: String,
    pub money: Int,
    pub power_produced: Int,
    pub power_consumed: Int,
    pub num_units: Int,
    pub num_buildings: Int,
    pub units_killed: Int,
    pub units_lost: Int,
}

/// Observer roster/plain scalar input scanned from one admitted logic world.
///
/// `multiplayer` preserves the legacy Rust fallback's `GameLogic` game-mode
/// input for ownerless/headless clients. The fully admitted native Main path
/// separately supplies Recorder/GameInfo metadata through its receiving
/// roster; no such metadata is invented here.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObserverRosterScan {
    pub players: Vec<ClientControlBarObserverPlayerScan>,
    pub multiplayer: bool,
    pub frame: UnsignedInt,
}

/// Frozen selection-candidate facts for one object in one admitted logic world.
///
/// C++ selection enumerates drawables and immediately reads their backing
/// objects (`SelectionXlat.cpp:104-189` and `453-516`; `InGameUI.cpp:95-140`
/// and `4671-4745`). Rust keeps the
/// object inside the logic world and crosses only the plain values those UI
/// branches consume. `locally_controlled` and `hidden_for_player` are evaluated
/// for the explicit player supplied by the receiving UI; no active player list,
/// object handle, drawable handle, or template handle is consulted or exposed.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientSelectionObjectFact {
    pub object_id: ObjectID,
    pub position: Coord3D,
    pub template_name: String,
    pub controlling_player_id: Option<Int>,
    pub locally_controlled: bool,
    pub selectable: bool,
    pub kind_selectable: bool,
    pub force_attackable: bool,
    pub always_selectable: bool,
    pub mine: bool,
    pub shrubbery: bool,
    pub infantry: bool,
    pub vehicle: bool,
    pub aircraft: bool,
    pub structure: bool,
    pub crate_object: bool,
    pub garrisonable: bool,
    pub destroyed: bool,
    pub effectively_dead: bool,
    pub unselectable: bool,
    pub masked: bool,
    pub hidden_for_player: bool,
    pub mobile: bool,
    pub contained: bool,
    pub no_select: bool,
    pub dozer: bool,
    pub mass_selectable: bool,
    pub off_map: bool,
    /// C++ `OBJECT_STATUS_IS_CARBOMB` for the `similarUnitSelection` override.
    pub car_bomb: bool,
}

/// Plain target chosen by select-next/previous cycling in one logic world.
///
/// Only the object ID and frozen position cross into GameClient. The object,
/// selection object, player, and drawable remain inside the owning world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientSelectionCycleTarget {
    pub object_id: ObjectID,
    pub position: Coord3D,
}

/// Semantic voice command input for one exact logic world.
///
/// GameClient owns `GameMessageType`; GameLogic must not depend on that client
/// type. These variants preserve the branches already present in the Rust port
/// of C++ `pickAndPlayUnitVoiceResponse` (`CommandXlat.cpp:271-731`). Only
/// strings and object IDs cross back into GameClient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientVoiceCommand {
    Supply,
    Select,
    Unload,
    Repair,
    CombatDrop,
    Enter,
    Move,
    Salvage,
    Build,
    ForceAttackGround,
    Attack,
    Guard,
    HackInternet,
    SwitchWeapons(u32),
    SpecialPower,
    Unsupported,
}

/// Frozen tactical-view inputs consumed by gameplay audio for one world.
///
/// C++ `AudioManager::update` reads `TheTacticalView` directly. The receiving
/// GameClient owns that view in Rust, so it publishes these plain values into
/// its admitted world; no view or client object crosses the gameplay boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ObserverAudioViewState {
    pub tactical_view_position: [Real; 3],
    pub tactical_view_angle: Real,
    pub camera_position: [Real; 3],
}

/// Frozen owner inputs consumed by GameClient radius decals.
///
/// C++ `RadiusDecalTemplate::createRadiusDecal` reads exactly these two facts
/// from the owning `Player*` at creation time: `getPlayerIndex()` for the
/// visibility gate and `getPlayerColor()` when the template color is zero. It
/// never re-reads the mutable player after creation, so the client boundary
/// carries the frozen pair rather than lending a live `Player`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerOwnershipFacts {
    pub player_index: PlayerIndex,
    pub player_color: Color,
}

/// C++ `W3DGameClient::notifyTerrainObjectMoved` → `unitMoved` payload.
#[derive(Clone, Copy, Debug)]
pub struct TerrainUnitMovedInfo {
    pub object_id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub dir_x: f32,
    pub dir_y: f32,
    pub major_radius: f32,
    pub minor_radius: f32,
    pub is_box: bool,
    pub crusher_level: i32,
    pub immobile: bool,
    pub frame: u32,
}

/// W3D clip metadata mirrored from the client asset layer. `num_frames` is
/// the real HAnimClass::Get_Num_Frames() of the clip; `duration_ms` is the
/// natural playback duration. Both come from the same chunk header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationMetadata {
    pub duration_ms: Real,
    pub num_frames: i32,
}

/// C++ `W3DTruckDraw.cpp:380-614` emitter/audio inputs.
#[derive(Debug, Clone, Copy, Default)]
pub struct TruckDrawLivePhysics {
    pub speed: Real,
    pub vel_x: Real,
    pub vel_y: Real,
    pub accel_x: Real,
    pub accel_y: Real,
    pub is_motive: bool,
    pub airborne: bool,
    pub frames_airborne: i32,
    pub turning: Real,
}

/// One HLOD child after this frame's live hierarchy walk.
///
/// `uv_animations_disabled` is ghost-route state only (C++ `disableUVAnimations`
/// `MAPPER_ID_LINEAR_OFFSET` pin). It must not mutate the shared live asset.
#[derive(Clone, Debug, PartialEq)]
pub struct HlodLiveChildState {
    pub name: String,
    pub hidden: bool,
    pub local_transform: Matrix3D,
    pub uv_animations_disabled: bool,
}

/// Frozen attachment pose for a client particle system bound to a drawable.
///
/// Preserves the optional `Matrix3D` transform alongside the yaw-fallback
/// position/orientation so callers match `ParticleSystem`'s attachment phase
/// without lending a `Drawable` across the client boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientDrawableAttachmentPose {
    pub transform: Option<Matrix3D>,
    pub position: Coord3D,
    pub orientation: Real,
    pub is_shrouded: bool,
}
