//! Clusters of state that most objects never need, each behind one pointer.
//! See [`Rare`](super::Rare).
use super::{AbsentState, DrawableOverlayIcon};
use crate::command_system::SpecialPowerType;
use crate::game_logic::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, DefaultHasher};

/// Unlike the standard hash map, one of these can be empty in a constant.
pub type ConstMap<K, V> = HashMap<K, V, BuildHasherDefault<DefaultHasher>>;
pub type ConstSet<K> = HashSet<K, BuildHasherDefault<DefaultHasher>>;

/// Declares a cluster together with the values a fresh object has.
macro_rules! rare_state {
    ($(#[$meta:meta])* pub struct $name:ident {
        $($(#[$field_meta:meta])* $vis:vis $field:ident : $ty:ty = $value:expr,)*
    }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name { $($(#[$field_meta])* $vis $field: $ty,)* }

        impl AbsentState for $name {
            const ABSENT: &'static Self = &Self { $($field: $value,)* };
        }

        impl Default for $name {
            fn default() -> Self { Self::ABSENT.clone() }
        }
    };
}

rare_state! {
    /// Bombs, shells, flares and charges, and the planes that carry them.
    pub struct PayloadState {
        /// C++ CarpetBomb payload HeightDie.
        pub carpet_bomb_payload: bool = false,
        /// C++ ChinaArtilleryBarrageShell HeightDie.
        pub artillery_barrage_shell: bool = false,
        /// C++ A10ThunderboltMissile HeightDie.
        pub a10_strike_missile: bool = false,
        /// C++ Leaflet AmericaJetB52 transport residual target.
        pub leaflet_transport_target: Option<Vec3> = None,
        /// C++ LeafletContainer payload (fall then disable).
        pub leaflet_container: bool = false,
        /// C++ AmericaJetCargoPlane paradrop transport residual target.
        pub paradrop_transport_target: Option<Vec3> = None,
        /// C++ AmericaParachute container (fall then infantry land).
        pub paradrop_parachute: bool = false,
        /// C++ DaisyCutterBomb HeightDie.
        pub daisy_cutter_bomb: bool = false,
        /// C++ AnthraxBomb payload HeightDie.
        pub anthrax_bomb_payload: bool = false,
        /// C++ ClusterMinesBomb HeightDie.
        pub cluster_mines_bomb: bool = false,
        /// C++ EMPPulseBomb HeightDie.
        pub emp_pulse_bomb: bool = false,
        /// C++ SpectreHowitzerShell residual projectile object.
        pub spectre_howitzer_shell: bool = false,
        /// Absolute frame when SpectreHowitzerShell HeightDie residual expires.
        pub spectre_howitzer_shell_expires_frame: Option<u32> = None,
        /// C++ BoobyTrap SpecialObject (GLA Rebel plant).
        pub booby_trap_special: bool = false,
        /// Structure this BoobyTrap SpecialObject is stuck to.
        pub booby_trap_attached_to: Option<ObjectId> = None,
        /// C++ CountermeasureFlare SpecialObject.
        pub countermeasure_flare: bool = false,
        /// Absolute frame when CountermeasureFlare Lifetime residual expires.
        pub countermeasure_flare_expires_frame: Option<u32> = None,
        /// C++ NapalmBomb SpecialObject (Helix drop).
        pub helix_napalm_bomb_projectile: bool = false,
        /// C++ AuroraBomb SpecialObject (dive bomb).
        pub aurora_bomb_projectile: bool = false,
        /// Aim point for AuroraBomb guided drop.
        pub aurora_bomb_aim: Option<[f32; 3]> = None,
        /// Host aurora mission id linked to this projectile.
        pub aurora_bomb_mission_id: Option<u32> = None,
    }
}

rare_state! {
    /// Short-lived objects that stand for a fire, a toxic cloud, a beam or a map marker.
    pub struct AreaEffectState {
        /// C++ EMPPulseEffectSpheroid residual object.
        pub emp_pulse_spheroid: bool = false,
        /// Absolute frame when EMPPulseEffectSpheroid Lifetime residual expires.
        pub emp_pulse_spheroid_expires_frame: Option<u32> = None,
        /// C++ ParticleUplinkCannonTrailRemnant residual object.
        pub particle_trail_remnant: bool = false,
        /// Absolute frame when TrailRemnant DeletionUpdate residual expires.
        pub particle_trail_remnant_expires_frame: Option<u32> = None,
        /// C++ NukeRadiationFieldWeapon residual object.
        pub nuke_radiation_field: bool = false,
        /// Absolute frame when NukeRadiationFieldWeapon Lifetime residual expires.
        pub nuke_radiation_field_expires_frame: Option<u32> = None,
        /// C++ PoisonFieldAnthraxBomb residual object.
        pub anthrax_toxin_field: bool = false,
        /// Absolute frame when PoisonFieldAnthraxBomb Lifetime residual expires.
        pub anthrax_toxin_field_expires_frame: Option<u32> = None,
        /// C++ ParticleUplinkCannon_OrbitalLaser residual object.
        pub particle_orbital_laser: bool = false,
        /// Absolute frame when OrbitalLaser residual expires.
        pub particle_orbital_laser_expires_frame: Option<u32> = None,
        /// C++ Medium/Intense ConnectorLaser residual object.
        pub particle_connector_laser: bool = false,
        /// Absolute frame when connector laser residual expires.
        pub particle_connector_laser_expires_frame: Option<u32> = None,
        /// Host residual: FireFieldSmall OCL object from Inferno shell impact.
        pub inferno_fire_field: bool = false,
        pub inferno_fire_field_upgraded: bool = false,
        pub inferno_fire_field_expires_frame: Option<u32> = None,
        pub inferno_fire_field_zone_id: Option<u32> = None,
        /// C++ Frenzy_InvisibleMarker DeletionUpdate.
        pub frenzy_invisible_marker: bool = false,
        /// C++ GPSScrambler_InvisibleMarker.
        pub gps_scrambler_marker: bool = false,
        /// C++ RepairVehiclesInArea_InvisibleMarker.
        pub emergency_repair_marker: bool = false,
        /// C++ SpySatellitePing residual object.
        pub spy_satellite_ping: bool = false,
        /// Absolute frame when SpySatellitePing DeletionUpdate residual expires.
        pub spy_satellite_ping_expires_frame: Option<u32> = None,
        /// C++ RadarVanPing residual object.
        pub radar_van_ping: bool = false,
        /// Absolute frame when RadarVanPing DeletionUpdate residual expires.
        pub radar_van_ping_expires_frame: Option<u32> = None,
        /// C++ FireWallSegment residual object.
        pub firewall_segment: bool = false,
        /// Absolute frame when FireWallSegment DeletionUpdate residual expires.
        pub firewall_segment_expires_frame: Option<u32> = None,
        /// Host residual: wall id for InchForward crawl direction lookup.
        pub firewall_segment_wall_id: Option<u32> = None,
        /// Host residual: InchForward crawl direction XZ.
        pub firewall_segment_dir: Option<[f32; 2]> = None,
        /// C++ GLASneakAttackTunnelNetworkStart residual marker.
        pub sneak_tunnel_start: bool = false,
    }
}

rare_state! {
    /// What a disguised unit looks like now, and what it is turning into.
    pub struct DisguiseState {
        /// C++ StealthUpdate disguise (Bomb Truck DisguisesAsTeam).
        /// Template the unit is currently disguised as (None when not disguised).
        pub shown_template: Option<String> = None,
        /// Pending disguise template while transition residual runs (pre-halfpoint).
        pub pending_template: Option<String> = None,
        /// Pending disguise team while transition residual runs.
        pub pending_team: Option<Team> = None,
        /// C++ pending StealthUpdate disguised-player index; None is explicit ownerless.
        pub pending_player_id: Option<u32> = None,
        /// Team residual the unit appears as to non-allied viewers while disguised.
        pub shown_team: Option<Team> = None,
        /// Exact copied player identity, independent of faction and original target lifetime.
        pub shown_player_id: Option<u32> = None,
    }
}

rare_state! {
    /// Things an object does once, when it dies.
    pub struct DeathEffects {
        /// EjectPilotDie onDie already fired (death-start residual).
        pub eject_pilot_die_applied: bool = false,
        /// C++ UpgradeDie (free producer upgrade on death).
        pub upgrade_die: Option<crate::game_logic::host_upgrade_die::HostUpgradeDieData> = None,
        /// C++ SpecialPowerCompletionDie (notify script on death).
        pub special_power_completion: Option<crate::game_logic::host_special_power_completion_die::HostSpecialPowerCompletionDieData> = None,
        /// C++ KeepObjectDie (leave rubble).
        pub keep_object_die: Option<crate::game_logic::host_keep_object_die::HostKeepObjectDieData> = None,
        /// C++ FireWeaponWhenDead residual once-fired flag.
        pub fire_weapon_when_dead_fired: bool = false,
        /// Pending transition FX events (drained by GameLogic / presentation).
        pub pending_transition_damage_fx: Vec<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent> = Vec::new(),
        /// Pending death FX name.
        pub pending_death_fx: Option<String> = None,
        /// Pending death audio.
        pub pending_death_audio: Option<String> = None,
        /// C++ `TheAudio->removeAudioEvent` for SoundDeathLoop on ground hit.
        pub pending_death_audio_stop: bool = false,
        /// Pending spawn templates from CreateObjectDie (drained by GameLogic).
        pub pending_create_object_die_spawns: Vec<String> = Vec::new(),
        /// C++ TransferPreviousHealth residual snapshot (max - previous health).
        pub create_object_die_transfer_damage: f32 = 0.0,
        /// C++ TransferPreviousHealth subdual.
        pub create_object_die_transfer_subdual: f32 = 0.0,
        /// C++ TransferPreviousHealth last damage source.
        pub create_object_die_transfer_source: Option<ObjectId> = None,
        /// C++ InstantDeathBehavior residual burst weapon name.
        pub pending_instant_death_weapon: Option<String> = None,
    }
}

rare_state! {
    /// Which one-time upgrade modules have already run.
    pub struct AppliedUpgradeModules {
        /// C++ UpgradeMux executed state for each authored RadarUpgrade, source order.
        pub(crate) radar_upgrade_executed: Vec<bool> = Vec::new(),
        /// C++ UpgradeMux::m_upgradeExecuted for each authored ObjectCreationUpgrade,
        /// in behavior-module order. Saved in the lifecycle Xfer suffix.
        pub(crate) object_creation_upgrade_executed: Vec<bool> = Vec::new(),
        /// C++ UpgradeMux execution latches for authored StatusBitsUpgrade modules.
        pub(crate) status_bits_upgrade_executed: Vec<bool> = Vec::new(),
        /// C++ CostModifierUpgrade::m_upgradeExecuted per authored module ordinal.
        pub(crate) cost_modifier_upgrade_executed: Vec<bool> = Vec::new(),
        /// Exact outstanding Player contribution per authored module. Disabled grants
        /// and disabled capture cannot be inferred from the executed flag alone.
        pub(crate) radar_upgrade_contributors: Vec<Vec<u32>> = Vec::new(),
        /// Object-local callbacks awaiting the driving owner's bounded admission.
        #[serde(skip)]
        pub(crate) pending_radar_disabled_edges: Vec<crate::game_logic::host_radar::RadarDisabledEdge> = Vec::new(),
    }
}

rare_state! {
    /// Recharge clocks and scripted targets of the special powers an object owns.
    pub struct SpecialPowerTimers {
        /// C++ SpecialPowerModule `m_pausedCount` (StartsPaused / pauseCountdown).
        /// Refcount, not a set: two pause() calls need two unpauses.
        pub paused: ConstMap<SpecialPowerType, u32> = ConstMap::with_hasher(BuildHasherDefault::new()),
        /// Per-power residual cooldown remaining (seconds). Independent timers so
        /// A10 vs SpySatellite do not share one charge (C++ SpecialPowerModule style).
        pub cooldowns: ConstMap<SpecialPowerType, f32> = ConstMap::with_hasher(BuildHasherDefault::new()),
        /// Live state for authored behavior modules, keyed by their declaration index.
        /// The tuple contains remaining seconds and the pause reference count.
        pub authored_special_power_timers: ConstMap<u32, (f32, u32)> = ConstMap::with_hasher(BuildHasherDefault::new()),
        /// Modules registered with the owning client's public superweapon strip.
        pub authored_public_timer_registered: ConstSet<u32> = ConstSet::with_hasher(BuildHasherDefault::new()),
        /// Registration-time science visibility, latched until the row is removed.
        pub authored_public_timer_hidden_by_science: ConstSet<u32> = ConstSet::with_hasher(BuildHasherDefault::new()),
        /// C++ `SuperweaponInfo::m_evaReadyPlayed` per authored special-power module
        /// (`InGameUI.cpp:3554-3617`), keyed by `module.source_index`.
        pub authored_superweapon_eva_ready_played: ConstSet<u32> = ConstSet::with_hasher(BuildHasherDefault::new()),
        /// C++ SpecialPowerUpdateInterface overridable destination.
        pub override_destination: Option<Vec3> = None,
        /// Which power currently accepts destination override (None = any/active).
        pub override_type: Option<SpecialPowerType> = None,
    }
}

rare_state! {
    /// The picture a script asked to show above the object.
    pub struct EmoticonState {
        /// C++ Drawable::setEmoticon residual — icon name (empty = none).
        pub name: String = String::new(),
        /// Remaining logic frames for emoticon (C++ duration frames).
        pub frames_left: i32 = 0,
    }
}

rare_state! {
    /// The last time the object hit the ground hard.
    pub struct LandingBounce {
        /// Host residual: bounce-land audio events (doBounceSound count).
        pub events: u32 = 0,
        /// Last bounce vertical displacement residual for volume (prevY - y).
        pub fall_dy: f32 = 0.0,
        /// C++ PhysicsBehavior bounce AudioEventRTS name.
        /// Empty unless OCL/SlowDeath authored BounceSound (doBounceSound no-ops).
        pub sound_name: String = String::new(),
        /// Last computed bounce volume residual [0.25, 1.0] (MuLaw path).
        pub volume: f32 = 0.0,
        pub audio_pending: u32 = 0,
    }
}

rare_state! {
    /// Drawing values carried from one save file to the next. The game itself never reads them.
    #[derive(PartialEq)]
    pub struct SavedDrawableState {
        /// C++ `Drawable::m_prevTintStatus`.
        pub prev_tint_status: u32 = 0,
        /// C++ `Drawable::m_expirationDate` (0 = never).
        pub expiration_date: u32 = 0,
        /// Base and pulsed opacity when they differ. DrawableXferPersist
        /// carries both values on the wire, including through a headless load.
        #[serde(skip)]
        pub restored_stealth_opacities: Option<(f32, f32)> = None,
        /// The client can allocate a motion block with all values still zero.
        /// Its wire flag belongs to DrawableXferPersist.
        #[serde(skip)]
        pub has_loco_info: bool = false,
        /// C++ `DrawableLocoInfo` pitch/roll/yaw.
        pub loco_pitch: f32 = 0.0,
        pub loco_pitch_rate: f32 = 0.0,
        pub loco_roll: f32 = 0.0,
        pub loco_roll_rate: f32 = 0.0,
        pub loco_yaw: f32 = 0.0,
        pub loco_accel_pitch: f32 = 0.0,
        pub loco_accel_pitch_rate: f32 = 0.0,
        pub loco_accel_roll: f32 = 0.0,
        pub loco_accel_roll_rate: f32 = 0.0,
        /// C++ overlay icon keepTillFrame + Anim2D snapshot residual.
        pub overlay_icons: Vec<DrawableOverlayIcon> = Vec::new(),
    }
}

impl AbsentState for generals_sim::railed_transport::RailedDockState {
    const ABSENT: &'static Self = &Self::INITIAL;
}

impl AbsentState for generals_sim::railed_transport::RailedTransitState {
    const ABSENT: &'static Self = &Self {
        in_transit: false,
        waypoint_data_loaded: false,
        current_path: generals_sim::railed_transport::RAILED_INVALID_PATH,
        paths: Vec::new(),
    };
}

impl AbsentState for generals_sim::rider_change::RiderChangeState {
    const ABSENT: &'static Self = &Self {
        active_slot: None,
        model_condition_mask: 0,
        object_status_mask: 0,
        weapon_set: None,
        locomotor_set: None,
        locomotor_name: None,
        scuttled_on_frame: 0,
    };
}

impl AbsentState for generals_sim::rebuild_hole::RebuildHoleState {
    const ABSENT: &'static Self = &Self {
        present: false,
        template_name: None,
        ready_frame: 0,
        spawner_id: None,
        worker_id: None,
        reconstructing_id: None,
    };
}

impl AbsentState for generals_sim::hijacker::HijackerState {
    const ABSENT: &'static Self = &Self {
        vehicle_id: None,
        in_vehicle: false,
        update_active: false,
        was_airborne: false,
        eject_pos: None,
    };
}

impl AbsentState for generals_sim::stealth_detector::DetectorState {
    const ABSENT: &'static Self = &Self {
        enabled: false,
        range: 0.0,
        rate_frames: 0,
        required_kinds: 0,
        forbidden_kinds: 0,
        next_scan_frame: 0,
    };
}

impl AbsentState for generals_sim::object::VisionSpies {
    const ABSENT: &'static Self = &Self::NONE;
}

impl AbsentState for generals_sim::object::spawn_behavior::SpawnBehaviorState {
    const ABSENT: &'static Self = &Self::NONE;
}

impl AbsentState for super::dozer_tasks::DozerTasks {
    const ABSENT: &'static Self = &Self {
        requests: [const {
            super::dozer_tasks::DozerRequest {
                target: None,
                order_frame: 0,
            }
        }; 3],
        docks: [[generals_sim::dozer::DozerDockPointInfo {
            valid: false,
            location: Vec3::ZERO,
        }; 3]; 3],
        current: generals_sim::dozer::DozerTask::Invalid,
        primary: generals_sim::dozer::PrimaryMachine::new(),
        build_sub_task: generals_sim::dozer::DozerBuildSubTask::SelectBuildDockLocation,
        construct_is_rebuild: false,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::object::jets::HostJetAi;

    /// An object without a state must read the same values as one holding a
    /// freshly made state.
    #[test]
    fn absent_state_equals_the_default() {
        fn check<T: AbsentState + std::fmt::Debug>() {
            assert_eq!(format!("{:?}", T::ABSENT), format!("{:?}", T::default()));
        }
        check::<HostJetAi>();
        check::<generals_sim::railed_transport::RailedDockState>();
        check::<generals_sim::railed_transport::RailedTransitState>();
        check::<generals_sim::rider_change::RiderChangeState>();
        check::<generals_sim::rebuild_hole::RebuildHoleState>();
        check::<generals_sim::hijacker::HijackerState>();
        check::<generals_sim::stealth_detector::DetectorState>();
        check::<generals_sim::object::VisionSpies>();
        check::<generals_sim::object::spawn_behavior::SpawnBehaviorState>();
        check::<super::super::dozer_tasks::DozerTasks>();
    }

    /// Every unit on the map pays for this. Put state only some kinds of unit
    /// need behind `Rare` or an optional box.
    #[test]
    fn object_stays_small() {
        assert!(std::mem::size_of::<super::super::Object>() <= 4096);
    }
}
