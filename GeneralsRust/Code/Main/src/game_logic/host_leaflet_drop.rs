//! Host USA Leaflet Drop special-power residual — temporary enemy disable.
//!
//! Residual slice (playability):
//! - `DoSpecialPower(LeafletDrop)` at a world location queues the retail
//!   SuperweaponLeafletDrop → SUPERWEAPON_LeafletDrop B52 delivery residual;
//!   LeafletContainer LeafletDropBehavior disables enemies when the container dies.
//! - Retail LeafletContainer also authors HeightDieUpdate TargetHeight 5.
//!   C++ LeafletDropBehavior::onDie applies one doDisableAttack pulse at the
//!   container death position. Its pre-start update returns UPDATE_SLEEP_FOREVER,
//!   so the Delay field never produces a later cloud or walk-in pulse in retail.
//!
//! Wave 70 residual pack (retail SpecialPower.ini / WeaponObjects.ini / OCL):
//! - Special power residual: SuperweaponLeafletDrop ReloadTime **300000**ms → **9000**f,
//!   RadiusCursor **110**, ViewObjectDuration **30000**ms → **900**f / Range **250**,
//!   RequiredScience **SCIENCE_LeafletDrop**, SharedSyncedTimer **Yes**.
//! - Container residual: Delay **2500**ms → **75**f, DisabledDuration **20000**ms → **600**f,
//!   AffectRadius **110**, MaxHealth **100**, Geometry radius **30**,
//!   LeafletFX **LeafletParticles1**.
//!
//! Fail-closed honesty:
//! - Not full OCL AmericaJetB52 / LeafletContainer drawable
//! - Not full relationship matrix beyond player ENEMIES (C++ getRelationship)
//! - Not EarlyLeafletDrop science shortcut timer matrix
//! - Not network leaflet replication (network deferred)

use super::ObjectId;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
use crate::command_system::SpecialPowerType;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Logic frames per second (host fixed step).
pub const LEAFLET_LOGIC_FPS: f32 = 30.0;

/// Retail SuperweaponLeafletDrop RadiusCursorRadius residual (= 110).
/// Also matches LeafletContainer LeafletDropBehavior AffectRadius = 110.0.
pub const HOST_LEAFLET_RADIUS: f32 = 110.0;

/// Retail LeafletContainer Delay = 2500 ms → 75 logic frames.
pub const LEAFLET_DELAY_MS: u32 = 2_500;
/// Delay residual in frames before disable applies.
pub const LEAFLET_DELAY_FRAMES: u32 = (LEAFLET_DELAY_MS * 30) / 1000;

/// Retail LeafletContainer DisabledDuration = 20000 ms → 600 logic frames.
pub const LEAFLET_DISABLED_DURATION_MS: u32 = 20_000;
/// DISABLED_EMP residual duration after leaflets hit.
pub const LEAFLET_DISABLED_DURATION_FRAMES: u32 = (LEAFLET_DISABLED_DURATION_MS * 30) / 1000;

/// Retail SuperweaponLeafletDrop ReloadTime residual (msec).
pub const LEAFLET_RELOAD_MS: u32 = 300_000;
/// ReloadTime 300000ms → 9000 frames @ 30 FPS.
pub const LEAFLET_RELOAD_FRAMES: u32 = 9_000;
/// Retail SuperweaponLeafletDrop Enum residual.
pub const LEAFLET_SPECIAL_POWER: &str = "SuperweaponLeafletDrop";
/// Retail Enum SPECIAL_LEAFLET_DROP residual.
pub const LEAFLET_SPECIAL_ENUM: &str = "SPECIAL_LEAFLET_DROP";
/// Retail RequiredScience residual.
pub const LEAFLET_REQUIRED_SCIENCE: &str = "SCIENCE_LeafletDrop";
/// Retail Early_SuperweaponLeafletDrop RequiredScience residual.
pub const EARLY_LEAFLET_REQUIRED_SCIENCE: &str = "Early_SCIENCE_LeafletDrop";
/// Retail Early_SuperweaponLeafletDrop Enum residual.
pub const EARLY_LEAFLET_SPECIAL_ENUM: &str = "EARLY_SPECIAL_LEAFLET_DROP";
/// Retail Early_SuperweaponLeafletDrop special power name residual.
pub const EARLY_LEAFLET_SPECIAL_POWER: &str = "Early_SuperweaponLeafletDrop";
/// Retail Early leaflet ReloadTime residual (same 300000ms as baseline).
pub const EARLY_LEAFLET_RELOAD_MS: u32 = 300_000;
/// Early ReloadTime frames residual.
pub const EARLY_LEAFLET_RELOAD_FRAMES: u32 = 9_000;
/// Retail ViewObjectDuration residual (msec).
pub const LEAFLET_VIEW_OBJECT_DURATION_MS: u32 = 30_000;
/// ViewObjectDuration 30000ms → 900 frames.
pub const LEAFLET_VIEW_OBJECT_DURATION_FRAMES: u32 = 900;
/// Retail ViewObjectRange residual.
pub const LEAFLET_VIEW_OBJECT_RANGE: f32 = 250.0;
/// Retail SharedSyncedTimer residual.
pub const LEAFLET_SHARED_SYNCED_TIMER: bool = true;
/// Retail ShortcutPower residual.
pub const LEAFLET_SHORTCUT_POWER: bool = true;
/// Retail LeafletContainer MaxHealth residual.
pub const LEAFLET_CONTAINER_MAX_HEALTH: f32 = 100.0;
/// Retail LeafletContainer GeometryMajorRadius residual.
pub const LEAFLET_CONTAINER_GEOMETRY_RADIUS: f32 = 30.0;
/// Retail SUPERWEAPON_LeafletDrop OCL residual.
pub const LEAFLET_OCL: &str = "SUPERWEAPON_LeafletDrop";
/// Retail AmericaJetB52 transport residual.
pub const LEAFLET_TRANSPORT: &str = "AmericaJetB52";
/// Retail OCL Payload residual.
pub const LEAFLET_CONTAINER_OBJECT: &str = "LeafletContainer";
/// Retail DeliveryDistance residual.
pub const LEAFLET_DELIVERY_DISTANCE: f32 = 160.0;
/// Retail SUPERWEAPON_LeafletDrop DeliveryDecalRadius residual (America B52 peel).
pub const LEAFLET_DECAL_RADIUS: f32 = 100.0;
/// Retail LeafletDropBehavior LeafletFXParticleSystem residual.
pub const LEAFLET_FX_PARTICLE: &str = "LeafletParticles1";

/// Resolve LeafletDropBehavior's particle from this Object's admitted content.
/// A missing module or particle template has no effect in C++.
pub(crate) fn leaflet_fx_particle_name(
    template: &crate::game_logic::ThingTemplate,
) -> Option<String> {
    let receiving = template.receiving_client_template.as_ref()?;
    let entry = receiving.behavior_modules().iter().find(|entry| {
        entry
            .name
            .as_str()
            .eq_ignore_ascii_case("LeafletDropBehavior")
    })?;
    let module_data = entry.data.read();
    if let Some(data) = module_data
        .downcast_ref::<gamelogic::object::behavior::LeafletDropBehaviorModuleData>()
    {
        return data
            .leaflet_fx_particle_system
            .as_ref()
            .map(|name| name.as_str().trim())
            .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("NONE"))
            .map(str::to_owned);
    }
    module_data
        .get_ini_field("LeafletFXParticleSystem")
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("NONE"))
        .map(str::to_owned)
}

/// Activate audio residual (SoundEffects.ini LeafletDrop).
pub const LEAFLET_ACTIVATE_AUDIO: &str = "LeafletDrop";

/// Runtime tuning read from the admitted LeafletDropBehavior module.
///
/// Frames are already converted by the INI duration parser for typed module
/// data. This is behavior data, not a power-system cooldown constant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LeafletDropBehaviorTuning {
    pub delay_frames: u32,
    pub disabled_duration_frames: u32,
    pub radius: f32,
}

/// Retail LeafletContainer values, used only when the host residual constructs
/// the missing transport payload fallback without admitted INI module data.
pub(crate) fn retail_leaflet_container_tuning() -> LeafletDropBehaviorTuning {
    LeafletDropBehaviorTuning {
        delay_frames: LEAFLET_DELAY_FRAMES,
        disabled_duration_frames: LEAFLET_DISABLED_DURATION_FRAMES,
        radius: HOST_LEAFLET_RADIUS,
    }
}

/// Resolve LeafletDropBehavior gameplay data from this Object's admitted
/// behavior declaration. A missing module means the object has no behavior.
pub(crate) fn leaflet_behavior_tuning(
    template: &crate::game_logic::ThingTemplate,
) -> Option<LeafletDropBehaviorTuning> {
    let receiving = template.receiving_client_template.as_ref()?;
    let entry = receiving.behavior_modules().iter().find(|entry| {
        entry
            .name
            .as_str()
            .eq_ignore_ascii_case("LeafletDropBehavior")
    })?;
    let module_data = entry.data.read();
    if let Some(data) = module_data
        .downcast_ref::<gamelogic::object::behavior::LeafletDropBehaviorModuleData>()
    {
        return Some(LeafletDropBehaviorTuning {
            delay_frames: data.delay_frames,
            disabled_duration_frames: data.disabled_duration,
            radius: data.radius,
        });
    }

    let duration = |key, default_ms| {
        module_data
            .get_ini_field(key)
            .and_then(|value| game_engine::common::ini::INI::parse_duration_unsigned_int(value).ok())
            .unwrap_or_else(|| leaflet_ms_to_frames(default_ms))
    };
    let radius = module_data
        .get_ini_field("AffectRadius")
        .and_then(|value| game_engine::common::ini::INI::parse_real(value).ok())
        .unwrap_or(60.0);
    Some(LeafletDropBehaviorTuning {
        delay_frames: duration("Delay", 0),
        disabled_duration_frames: duration("DisabledDuration", 0),
        radius,
    })
}

/// Impact / disable audio residual (SoundEffects.ini LeafletDropEffect).
pub const LEAFLET_IMPACT_AUDIO: &str = "LeafletDropEffect";

/// Host residual leaflet-drop kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HostLeafletDropKind {
    /// USA SPECIAL_LEAFLET_DROP / SuperweaponLeafletDrop residual.
    UsaLeafletDrop,
    /// USA Airforce Early EARLY_SPECIAL_LEAFLET_DROP residual (same delay/radius/reload).
    UsaEarlyLeafletDrop,
}

impl HostLeafletDropKind {
    /// Map a command-system power type to a host residual leaflet drop, if supported.
    pub fn from_command_power(power: &SpecialPowerType) -> Option<Self> {
        match power {
            SpecialPowerType::LeafletDrop => Some(HostLeafletDropKind::UsaLeafletDrop),
            SpecialPowerType::EarlyLeafletDrop => Some(HostLeafletDropKind::UsaEarlyLeafletDrop),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HostLeafletDropKind::UsaLeafletDrop => "UsaLeafletDrop",
            HostLeafletDropKind::UsaEarlyLeafletDrop => "UsaEarlyLeafletDrop",
        }
    }

    /// Delay frames before disable residual applies.
    pub fn delay_frames(self) -> u32 {
        match self {
            HostLeafletDropKind::UsaLeafletDrop | HostLeafletDropKind::UsaEarlyLeafletDrop => {
                LEAFLET_DELAY_FRAMES
            }
        }
    }

    /// Affect radius residual.
    pub fn radius(self) -> f32 {
        match self {
            HostLeafletDropKind::UsaLeafletDrop | HostLeafletDropKind::UsaEarlyLeafletDrop => {
                HOST_LEAFLET_RADIUS
            }
        }
    }

    /// DISABLED_EMP duration frames residual.
    pub fn disabled_duration_frames(self) -> u32 {
        match self {
            HostLeafletDropKind::UsaLeafletDrop | HostLeafletDropKind::UsaEarlyLeafletDrop => {
                LEAFLET_DISABLED_DURATION_FRAMES
            }
        }
    }

    pub fn activate_audio(self) -> &'static str {
        match self {
            HostLeafletDropKind::UsaLeafletDrop | HostLeafletDropKind::UsaEarlyLeafletDrop => {
                LEAFLET_ACTIVATE_AUDIO
            }
        }
    }

    pub fn impact_audio(self) -> &'static str {
        match self {
            HostLeafletDropKind::UsaLeafletDrop | HostLeafletDropKind::UsaEarlyLeafletDrop => {
                LEAFLET_IMPACT_AUDIO
            }
        }
    }
}

/// Lifecycle of a queued host leaflet drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostLeafletDropPhase {
    /// Queued after DoSpecialPower; the behavior start frame is retained for
    /// save compatibility even though retail HeightDie normally fires first.
    Queued,
    /// The single `onDie` disable pulse has been recorded. There is no later
    /// cloud or repeated pulse.
    Completed,
    /// Cancelled (source died / invalid) before impact.
    Cancelled,
}

/// One pending or completed host leaflet drop mission.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostLeafletDropMission {
    pub id: u32,
    pub kind: HostLeafletDropKind,
    pub source_object: ObjectId,
    pub source_team: super::Team,
    pub target_position: Vec3,
    pub activate_frame: u32,
    pub impact_frame: u32,
    pub phase: HostLeafletDropPhase,
    /// Enemy infantry/vehicles that received DISABLED_EMP this impact.
    pub disables: u32,
}

/// Whether a victim passes the explicit LeafletDropBehavior target gates.
///
/// Retail `LeafletDropBehavior::doDisableAttack` has exactly three victim
/// gates after the partition query: not self, INFANTRY or VEHICLE, and
/// relationship ENEMIES. It has no alive/dead test and no under-construction
/// test (EMPUpdate.cpp:486-503).
pub fn is_legal_leaflet_disable_target(
    is_infantry: bool,
    is_vehicle: bool,
    is_enemy: bool,
) -> bool {
    is_enemy && (is_infantry || is_vehicle)
}

/// C++ `FROM_BOUNDINGSPHERE_3D` for a point query against one victim.
///
/// `center` is the LeafletContainer Object position (a point, so no source
/// radius). The victim position is lifted to its geometry center and the
/// victim bounding-sphere radius is subtracted. C++ accepts only strictly
/// smaller than the squared query radius (`PartitionManager.cpp:825-918`).
pub fn in_leaflet_radius_bounding_sphere_3d(
    center: Vec3,
    victim_position: Vec3,
    victim_center_height: f32,
    victim_bounding_sphere_radius: f32,
    radius: f32,
) -> bool {
    let dx = victim_position.x - center.x;
    let dy = (victim_position.y + victim_center_height) - center.y;
    let dz = victim_position.z - center.z;
    let center_distance = (dx * dx + dy * dy + dz * dz).sqrt();
    let boundary_distance = (center_distance - victim_bounding_sphere_radius.max(0.0)).max(0.0);
    boundary_distance * boundary_distance < radius * radius
}

/// Host residual registry for LeafletDrop special power missions.
#[derive(Debug, Clone, Default)]
pub struct HostLeafletDropRegistry {
    next_id: u32,
    missions: HashMap<u32, HostLeafletDropMission>,
    completed_this_frame: Vec<u32>,
    activated_this_frame: Vec<u32>,
    /// Total activations (honesty).
    pub activation_count: u32,
    /// Total DISABLED_EMP grants applied across all impacts.
    pub disable_count: u32,
    /// C++ AmericaJetB52 DeliverPayload residual counters.
    pub transports_spawned: u32,
    /// C++ LeafletContainer payload drops residual.
    pub containers_dropped: u32,
    /// C++ `LeafletDropBehavior::m_fxFired` — attach LeafletFX once per container.
    fx_attached: HashSet<u32>,
}

impl HostLeafletDropRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            missions: HashMap::new(),
            completed_this_frame: Vec::new(),
            activated_this_frame: Vec::new(),
            activation_count: 0,
            disable_count: 0,
            transports_spawned: 0,
            containers_dropped: 0,
            fx_attached: HashSet::new(),
        }
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    /// C++ `LeafletDropBehavior::update` first tick (`m_fxFired`).
    /// Returns true the first time this container is seen (even if create fails).
    pub fn try_mark_leaflet_fx_started(&mut self, object_id: u32) -> bool {
        // C++ m_fxFired belongs to this container. The receiving caller owns
        // actual particle creation; marking must not publish a second Core FX.
        self.fx_attached.insert(object_id)
    }

    pub fn clear_frame_events(&mut self) {
        self.completed_this_frame.clear();
        self.activated_this_frame.clear();
    }

    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    pub fn restore_from_snapshot(
        &mut self,
        next_id: u32,
        missions: impl IntoIterator<Item = HostLeafletDropMission>,
    ) {
        self.clear();
        let mut max_id = 0_u32;
        for mission in missions {
            max_id = max_id.max(mission.id);
            self.missions.insert(mission.id, mission);
        }
        self.next_id = next_id.max(max_id.saturating_add(1)).max(1);
    }

    pub fn activation_count(&self) -> u32 {
        self.activation_count
    }

    pub fn disable_count(&self) -> u32 {
        self.disable_count
    }

    pub fn mission_count(&self) -> usize {
        self.missions.len()
    }

    pub fn pending_count(&self) -> usize {
        self.missions
            .values()
            .filter(|m| m.phase == HostLeafletDropPhase::Queued)
            .count()
    }

    pub fn get(&self, id: u32) -> Option<&HostLeafletDropMission> {
        self.missions.get(&id)
    }

    pub fn missions_snapshot(&self) -> Vec<HostLeafletDropMission> {
        let mut v: Vec<_> = self.missions.values().cloned().collect();
        v.sort_by_key(|m| m.id);
        v
    }

    pub fn pending_of_kind(&self, kind: HostLeafletDropKind) -> Vec<&HostLeafletDropMission> {
        self.missions
            .values()
            .filter(|m| m.phase == HostLeafletDropPhase::Queued && m.kind == kind)
            .collect()
    }

    pub fn completed_of_kind(&self, kind: HostLeafletDropKind) -> Vec<&HostLeafletDropMission> {
        self.missions
            .values()
            .filter(|m| m.phase == HostLeafletDropPhase::Completed && m.kind == kind)
            .collect()
    }

    /// Queue a leaflet drop mission. Returns host mission id.
    pub fn queue(
        &mut self,
        kind: HostLeafletDropKind,
        source_object: ObjectId,
        source_team: super::Team,
        target_position: Vec3,
        activate_frame: u32,
    ) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        let impact_frame = activate_frame.saturating_add(kind.delay_frames());
        let mission = HostLeafletDropMission {
            id,
            kind,
            source_object,
            source_team,
            target_position,
            activate_frame,
            impact_frame,
            phase: HostLeafletDropPhase::Queued,
            disables: 0,
        };
        self.missions.insert(id, mission);
        self.activated_this_frame.push(id);
        self.activation_count = self.activation_count.saturating_add(1);
        id
    }

    /// Record impact results after GameLogic applied disables.
    pub fn record_impact_complete(&mut self, mission_id: u32, disables: u32) {
        if let Some(mission) = self.missions.get_mut(&mission_id) {
            if mission.phase == HostLeafletDropPhase::Queued {
                mission.phase = HostLeafletDropPhase::Completed;
                mission.disables = disables;
                self.disable_count = self.disable_count.saturating_add(disables);
                self.completed_this_frame.push(mission_id);
            }
        }
    }

    /// Cancel pending missions owned by a destroyed source object.
    pub fn cancel_for_source(&mut self, source: ObjectId) {
        for mission in self.missions.values_mut() {
            if mission.source_object == source && mission.phase == HostLeafletDropPhase::Queued {
                mission.phase = HostLeafletDropPhase::Cancelled;
            }
        }
    }
}

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
pub fn leaflet_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * LEAFLET_LOGIC_FPS / 1000.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::Team;

    #[test]
    fn leaflet_constants_match_retail_residual() {
        assert!((HOST_LEAFLET_RADIUS - 110.0).abs() < 0.01);
        assert_eq!(LEAFLET_DELAY_FRAMES, 75);
        assert_eq!(LEAFLET_DISABLED_DURATION_FRAMES, 600);
        assert!(!LEAFLET_ACTIVATE_AUDIO.is_empty());
    }

    #[test]
    fn leaflet_maps_from_command_power() {
        assert_eq!(
            HostLeafletDropKind::from_command_power(&SpecialPowerType::LeafletDrop),
            Some(HostLeafletDropKind::UsaLeafletDrop)
        );
        assert_eq!(
            HostLeafletDropKind::from_command_power(&SpecialPowerType::EmpPulse),
            None
        );
        assert_eq!(
            HostLeafletDropKind::from_command_power(&SpecialPowerType::Ambush),
            None
        );
    }

    #[test]
    fn legal_leaflet_disable_target_matrix() {
        assert!(is_legal_leaflet_disable_target(true, false, true));
        assert!(is_legal_leaflet_disable_target(false, true, true));
        assert!(!is_legal_leaflet_disable_target(false, false, true));
        assert!(!is_legal_leaflet_disable_target(true, false, false));
    }

    #[test]
    fn queue_and_complete_leaflet_mission_bookkeeping() {
        let mut reg = HostLeafletDropRegistry::new();
        let id = reg.queue(
            HostLeafletDropKind::UsaLeafletDrop,
            ObjectId(1),
            Team::USA,
            Vec3::new(100.0, 0.0, 50.0),
            0,
        );
        assert_eq!(reg.activation_count(), 1);
        assert_eq!(reg.disable_count(), 0);
        assert_eq!(reg.pending_count(), 1);
        assert_eq!(reg.get(id).unwrap().impact_frame, LEAFLET_DELAY_FRAMES);

        reg.record_impact_complete(id, 3);
        assert_eq!(reg.disable_count(), 3);
        assert_eq!(reg.pending_count(), 0);
        assert_eq!(reg.get(id).unwrap().phase, HostLeafletDropPhase::Completed);
    }

    #[test]
    fn leaflet_completion_is_bookkept_once_without_repeating_events() {
        let mut reg = HostLeafletDropRegistry::new();
        let id = reg.queue(
            HostLeafletDropKind::UsaLeafletDrop,
            ObjectId(1),
            Team::USA,
            Vec3::new(100.0, 0.0, 50.0),
            0,
        );
        reg.clear_frame_events();
        reg.record_impact_complete(id, 1);
        assert_eq!(reg.pending_count(), 0);
        assert_eq!(reg.get(id).unwrap().phase, HostLeafletDropPhase::Completed);
        reg.record_impact_complete(id, 99);
        assert_eq!(reg.disable_count(), 1, "one onDie pulse is recorded once");
    }

    #[test]
    fn radius_filter_uses_bounding_sphere_slack() {
        assert!(in_leaflet_radius_bounding_sphere_3d(
            Vec3::ZERO,
            Vec3::new(110.0, 0.0, 0.0),
            0.0,
            1.0,
            110.0,
        ));
        assert!(!in_leaflet_radius_bounding_sphere_3d(
            Vec3::ZERO,
            Vec3::new(111.0, 0.0, 0.0),
            0.0,
            0.0,
            110.0,
        ));
    }

    #[test]
    fn leaflet_radius_uses_bounding_sphere_3d_strictly() {
        assert!(in_leaflet_radius_bounding_sphere_3d(
            Vec3::ZERO,
            Vec3::new(0.0, 109.0, 0.0),
            0.0,
            0.0,
            110.0,
        ));
        assert!(!in_leaflet_radius_bounding_sphere_3d(
            Vec3::ZERO,
            Vec3::new(0.0, 110.0, 0.0),
            0.0,
            0.0,
            110.0,
        ));
        assert!(in_leaflet_radius_bounding_sphere_3d(
            Vec3::ZERO,
            Vec3::new(0.0, 110.5, 0.0),
            0.0,
            1.0,
            110.0,
        ));
        // The victim center-height lift counts toward the 3D distance: 108+2
        // lands exactly on AffectRadius, and strict `<` excludes the edge.
        assert!(!in_leaflet_radius_bounding_sphere_3d(
            Vec3::ZERO,
            Vec3::new(0.0, 108.0, 0.0),
            2.0,
            0.0,
            110.0,
        ));
        // One unit inside that same lifted edge is admitted.
        assert!(in_leaflet_radius_bounding_sphere_3d(
            Vec3::ZERO,
            Vec3::new(0.0, 107.9, 0.0),
            2.0,
            0.0,
            110.0,
        ));
    }

    #[test]
    fn early_leaflet_kind_maps_and_matches_baseline_timers() {
        assert_eq!(
            HostLeafletDropKind::UsaEarlyLeafletDrop.delay_frames(),
            LEAFLET_DELAY_FRAMES
        );
        assert_eq!(
            HostLeafletDropKind::UsaEarlyLeafletDrop.disabled_duration_frames(),
            LEAFLET_DISABLED_DURATION_FRAMES
        );
    }

    #[test]
    fn leaflet_fx_name_is_authored_leaflet_particles() {
        assert_eq!(LEAFLET_FX_PARTICLE, "LeafletParticles1");
        assert_eq!(
            leaflet_fx_particle_name(&crate::game_logic::ThingTemplate::new("LeafletContainer")),
            None
        );
    }

    #[test]
    fn leaflet_fx_attaches_once_like_cpp_fx_fired() {
        let mut reg = HostLeafletDropRegistry::new();
        assert!(reg.try_mark_leaflet_fx_started(7));
        assert!(!reg.try_mark_leaflet_fx_started(7));
        assert!(reg.try_mark_leaflet_fx_started(8));
    }
}
