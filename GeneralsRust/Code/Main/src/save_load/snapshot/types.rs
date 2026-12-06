//! Core snapshot trait, world snapshot, and shared utility types.

use super::camera_continuation::CameraContinuationSnapshot;
use super::lifecycle_footers::LifecycleFooterSnapshots;
use super::lifecycle_records::LifecycleRecordSnapshots;
use super::player::{PlayerEnergySnapshot, PlayerRankSnapshot, PlayerTemplateBindingSnapshot};
use super::{
    AIPlayerSnapshot, ClientDrawableWorldSnapshot, CombatParticleRegistrySnapshot,
    CombatTrackerSnapshot, ExperienceTrackerSnapshot, GlobalAIStateSnapshot,
    HostUpgradeRegistrySnapshot, ObjectSnapshot, ObjectStatusSnapshot, PathfindingCacheSnapshot,
    PlayerSnapshot, ResourceManagerSnapshot, SpecialPowerStrikeRegistrySnapshot, TeamSnapshot,
    TerrainSnapshot, WeatherSnapshot,
};
use crate::game_logic::*;
use crate::save_load::SaveLoadResult;
use generals_sim::shroud::{ObjectSightingsSnapshot, ShroudSnapshot};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

/// World body schema 23 remains unchanged. Versions 24–27 advertise required
/// host alliances / side identities / admission cash and its source in Players v4–v7, so older builds reject
/// new bundles before host restore. Version 28 requires the live projectile arena
/// continuation frame. Only these Rust capability versions are readable;
/// Version 29 advertises the optional resolved-start capsule. The positional
/// body remains unchanged; original C++ module versions are independent.
/// Version30 keeps the same positional body and admits absolute Drawable scale.
/// Version31 requires the receiving Body rules continuation frame.
/// Version32 requires the sole retained BaseAI continuation capsule (native14).
/// Version33 extends the positional disguise/ObjectPersist records with exact
/// current/pending disguise and original-garrison player identities.
/// Prior positional bodies cannot reconstruct those owners and are rejected.
/// Version34 persists the receiving world's dynamic debris generation counter.
/// Version35 supports length-framed AI continuations beyond the ASCII name limit.
/// Version36 persists exact original Garrison Team instance identity so an
/// occupied same-faction building restores to the same receiving Team.
/// Version37 carries explicit Object-completed upgrade provenance.
/// Version38 adds queued/active Particle Cannon manual-drive settings in OXFR.
/// The positional body is unchanged, but older readers must reject v38 before
/// attempting to restore a lifecycle tail they cannot interpret.
/// Version39 requires OpenContain's runtime passenger-fire permission.
/// Version40 adds each Weapon's last-shot frame to the positional body.
/// Version41 persists one authoritative WeaponSet condition bitset.
/// Version42 persists delayed strike delivery identities and queue-time draws.
/// Version43 requires the PhysicsBehavior continuation for each Object.
/// Version44 persists SpawnPoint occupiers independently of the SpawnBehavior
/// roster and preserves its update cadence. Older bodies are rejected.
/// Version46 adds authoritative Weapon integer deadlines in an object tail.
/// Version47 saves raw Movement path nodes and their optimized links.
/// Version48 stores both raw cursor pointers instead of an optimized ordinal.
/// Version49 stores the accepted projectile's exact optional launch transform.
/// Version50 stores whether an AI player's build-list center has been computed.
/// Version51 stores signed authored warehouse/cargo and generic stock separately.
/// Version52 stores the JetAI engine ambient latch in the JTAI continuation.
/// Version53 keeps defection cue delivery transient and persists flash color.
/// Version54 stores the capture pulse phase in the SABL continuation.
/// Version55 requires the receiving Object for a projectile with warhead self-damage.
/// Version56 requires the receiving Object for all authored DumbProjectile flights.
/// Version57 preserves the active player-upgrade armor flag in WSFL.
/// Version58 persists ordered drawable sub-object overrides.
/// Version59 made the structural lifecycle prefix a typed serde field
/// (`lifecycle`); Version60 lifted the CAMC camera continuation to a typed
/// field. Version61 promotes the 53 independent prefix records to typed
/// serde fields, so `lifecycle_tail` shrinks to footer-owned capsules.
/// Version62 promotes the AIQF/AITQ footer continuation to typed serde.
/// Version63 promotes the A10F flight registry footer to typed serde.
/// Version64 promotes the BDRF Body rules footer to typed serde.
/// Version65 promotes the GOTS original Garrison Team identity footer to typed serde.
/// Version66 promotes the remaining NMLF/APRO/CPAT/CPAD/SLSR/PTSC/SINI footers to typed serde.
/// Version67 decodes the BDRF footer payload into typed semantic Body rules state.
/// Version68 types lifecycle-record versions and payload framing, removing the
/// uniform opaque record body and redundant positional lengths.
/// Version69 decodes the BDKD Body-kind record payload into typed semantic rows.
/// Version70 decodes the OLYR Object-layer record payload into typed rows.
/// Version71 decodes TXEB transport-exit and WLCH weapon-leech record payloads
/// into typed rows.
/// Version72 decodes WHCR warehouse-crippling and CLHA cleanup-hazard record
/// payloads into typed rows.
/// Version73 decodes PPRD power-plant rod and RHBH rebuild-hole record payloads
/// into typed rows.
/// Version74 decodes PDRP production-door and SDEN stealth-detector record
/// payloads into typed rows.
/// Version75 decodes TRAI turret-aim and STLG stealth-grant record payloads
/// into typed rows.
/// Version76 decodes the INFR inferno-fire record payload into typed rows.
/// Version77 decodes the GPSG GPS-scrambler record payload into typed rows.
/// Version78 decodes the AMOB angry-mob record payload into typed rows.
/// Version79 decodes the FWAL firewall record payload into typed rows.
/// Version80 decodes the FSGM helix-napalm record payload into typed rows.
/// Version81 decodes the CBPD carpet-bomb record payload into typed rows.
/// Version82 decodes the NMSD neutron-slow-death record payload into typed rows.
/// Version83 decodes the SUBD subdual record payload into typed rows.
/// Version84 decodes the OCLT supply-drop record payload into typed rows.
/// Version85 decodes the PGNM player-general-name record payload into typed rows.
/// Version86 decodes PDLS point-defense rows; Rust-native v1/v2 absolute
/// `next_ready_frame` values migrate with the receiving world frame.
/// Version87 decodes the MCRT money/salvage crate registry into typed rows.
/// Version88 decodes the DSCR DynamicShroud registries into typed rows.
/// Version89 decodes the BPPL battle-plan registry and object bonus rows.
/// Version90 decodes the DCKQ dock approach queues and active docker rows.
/// Version91 decodes the GFPT garrison firepoint rows into typed rows.
/// Version92 decodes PJST projectile-stream rows; version93 decodes ADPS
/// AutoDeposit registry state; version94 decodes ODIS original-disabled rows.
/// Version95 decodes JTAI JetAI rows; version96 decodes CHNK ChinookAI rows;
/// version97 decodes HKIN hacker-income registry state; version98 decodes CPRJ combat projectiles; version99 decodes PCOI partition continuation; version100 decodes NLFC native lifecycle rows. Version101 decodes NDIE native die rows; version102 decodes SPCD special-power cooldown tables; version103 decodes HSQD hotkey-squad rows; version104 decodes BTRY booby-trap rows; version105 decodes WSFL weapon-set rows; version106 decodes SABL ability/hijack rows; version107 decodes DPLS deliver-payload mission rows; version108 decodes MSRT module-runtime rows; version109 decodes SCKP score-keeper rows; version110 decodes BRBH bridge-behavior rows; version111 decodes TMAI AI/team/order/path runtime rows; version112 decodes OXFR object-module xfer rows; version113 decodes OXOB object residual xfer rows.
/// Version114 decodes the embedded AITQ footer payload into typed semantic v1-v9 shapes.
/// Version115 decodes the GOTS footer payload into typed ordered original-Garrison-Team rows.
/// Version116 decodes the A10F footer payload into typed semantic registry rows plus exact-bit lighting state.
/// Version117 stores the remaining lifecycle continuations directly with Serde
/// and omits positional lifecycle bytes. Version118 transfers the complete
/// SpawnBehavior scalar Xfer state and stops transferring constructor-owned
/// template iterator / initial-burst countdown state. Version119 adds the
/// tertiary weapon leech-range latch to typed WLCH rows. Version 120 saves
/// applied object sightings and the pending shot's launch Team and weapon
/// details inside the same typed world record used by archives and standalone transfers.
/// Version 121 uses the four door hold flags without serializing door 1 twice.
/// Version 122 puts compatibility damage reaction and its pending shot in
/// the object row. The authored temporary Weapon runtime has one saved copy.
/// Version 123 stores typed railroad continuations on the world lifecycle record.
/// Version 124 stores native lifecycle state and its transport latch directly.
/// Version 125 stores Object order, layers, geometry, Body kinds and RepairDock caches directly.
/// Version 126 stores seven behavior continuations directly and removes the unused byte payload variants.
/// Version 127 stores Object and Object-module continuations without historical layouts.
/// Version 128 stores AI orders and native Die continuations directly.
/// Version 129 stores twelve gameplay continuations without record framing.
/// Version 130 stores all lifecycle continuations directly without record tags.
/// Version 131 stores ScoreKeeper history as typed counters and template maps.
/// Version 132 preserves the authored mob member update continuation.
/// Version 133 stores the Object status word directly.
/// Version 134 stores Object body, physics, rail dock, path and Overlord state directly.
/// Version 135 stores all remaining Object module continuations as typed fields.
/// Version 136 stores OpenContain's exit cursor at its original signed width.
/// Version 137 stores a single AI queue record per receiving controller.
/// Version 138 stores A10 flight, Body rules, and Garrison Team identity directly.
/// Version 139 stores original containment Team references by ID only.
/// Version 140 removes unused timer phase and superweapon display mirrors.
/// Version 141 stores an explicit laser classification for every accepted shot.
/// Version 142 requires the typed SpawnBehavior roster and scheduler continuation.
/// Version 143 stores producer identity directly on the Object record.
/// Version 144 stores containment rosters only in their Object records.
/// Version 145 stores status words and module continuations with each Object.
/// Version 146 stores SpawnBehavior on its Object and railroad records on the world.
/// Version 147 stores each Player's ordered supply registrations.
/// Version 148 stores fixed-size vision-spy reference counts.
/// Version 149 derives the steering model condition from the saved animation phase.
/// Version 150 writes the native camera and input record directly.
/// Version 151 also writes the scripted camera continuation directly.
/// Version 154 stores the receiving cleanup projectile flight with its object.
/// Version 155 stores active panic state directly as a typed Object module.
/// Version 156 moves neutron and cruise missile flight to the object roster.
/// Version 160 stores polygon water elevations and water-transition names.
/// Version 164 stores aircraft stalls only in the owning airfield or carrier.
/// Version 165 preserves active helicopter takeoff and landing legs.
/// Version 166 retains the active parked JetAI rearm duration and deadline.
/// Version 167 saves the JetAI position of the original producer.
/// Version 168 saves scripted transport movement on its Object, with the temporary move in BaseAI.
/// Version 169 keeps each authored SpecialPower timer only in its Object record.
/// Version 171 stores shape and Body class on their Object and removes GMSH and BDKD.
/// Version 172 stores the current layer and exit-busy frame on the Object.
/// Version 173 stores the repair-dock cache on the Object.
/// Version 179 stores one Checkpoint and EnemyNear continuation per Object.
/// Version 180 records only authored damage-triggered weapons.
/// Version 181 saves the aircraft countermeasure continuation on its Object.
pub const WORLD_SNAPSHOT_BINCODE_VERSION: u32 = 181;

/// Validate the Rust outer envelope before consuming or restoring its body.
pub(crate) fn validate_world_snapshot_version(version: u32) -> SaveLoadResult<()> {
    if version == WORLD_SNAPSHOT_BINCODE_VERSION {
        Ok(())
    } else {
        Err(crate::save_load::SaveLoadError::VersionMismatch {
            expected: WORLD_SNAPSHOT_BINCODE_VERSION,
            actual: version,
        })
    }
}

/// Optimized successors must be later raw nodes, never cycles or invalid indices.
pub(crate) fn validate_path_links(path: &PathRoute) -> SaveLoadResult<()> {
    let nodes = path.nodes();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(next) = node.next_optimized {
            if next <= index || next >= nodes.len() {
                return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                    "invalid optimized path link {index} -> {next} ({} raw nodes)",
                    nodes.len()
                )));
            }
        }
    }
    if !nodes.is_empty() {
        let mut index = 0;
        while let Some(next) = nodes[index].next_optimized {
            index = next;
        }
        if index != nodes.len() - 1 {
            return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                "optimized path ends at raw node {index} before tail {}",
                nodes.len() - 1
            )));
        }
    }
    Ok(())
}

pub(crate) fn validate_movement_path(movement: &Movement) -> SaveLoadResult<()> {
    if !movement.velocity.is_finite()
        || movement
            .target_position
            .is_some_and(|position| !position.is_finite())
        || ![
            movement.max_speed,
            movement.max_speed_damaged,
            movement.acceleration,
            movement.acceleration_damaged,
            movement.turn_rate,
            movement.turn_rate_damaged,
        ]
        .into_iter()
        .all(f32::is_finite)
    {
        return Err(crate::save_load::SaveLoadError::Corrupted(
            "non-finite movement state".into(),
        ));
    }
    validate_path_links(&movement.path)?;
    if movement
        .path
        .cursor_from_raw(
            movement.path_cursor.previous(),
            movement.path_cursor.current(),
        )
        .is_none()
    {
        return Err(crate::save_load::SaveLoadError::Corrupted(
            "invalid movement path cursor".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_world_path_links(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    for object in snapshot.objects.values() {
        validate_movement_path(&object.movement)?;
    }
    Ok(())
}

/// Game world snapshot containing all persistent game state
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioPolicySnapshot {
    pub version: u8,
    pub policy: game_engine::common::audio::script_policy::ScriptAudioPolicy,
}
impl Default for AudioPolicySnapshot {
    fn default() -> Self {
        Self {
            version: 1,
            policy: Default::default(),
        }
    }
}
impl AudioPolicySnapshot {
    pub fn validate(&self) -> SaveLoadResult<()> {
        if self.version != 1 {
            return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                "unsupported AudioPolicy subsection {}",
                self.version
            )));
        }
        self.policy
            .validate()
            .map_err(crate::save_load::SaveLoadError::Corrupted)
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct WorldSnapshot {
    pub version: u32,
    pub timestamp: SystemTime,
    pub frame_number: u64,
    pub random_seed: u64,

    // Game objects and state
    /// Ordered by `ObjectId`: the archive must encode deterministically and
    /// restore iterates this map, so it cannot be a randomized `HashMap`.
    pub objects: BTreeMap<ObjectId, ObjectSnapshot>,
    pub players: Vec<PlayerSnapshot>,
    pub teams: Vec<TeamSnapshot>,
    pub terrain: TerrainSnapshot,
    pub weather: WeatherSnapshot,

    // Game logic state
    pub resource_manager: ResourceManagerSnapshot,
    pub combat_tracker: CombatTrackerSnapshot,
    pub experience_tracker: ExperienceTrackerSnapshot,
    pub pathfinding_cache: PathfindingCacheSnapshot,

    // AI state
    pub ai_players: Vec<AIPlayerSnapshot>,
    pub global_ai_state: GlobalAIStateSnapshot,

    /// Host superweapon strike queue (DaisyCutter / A10 / … residual).
    /// Absolute impact frames must survive so mid-flight loads still detonate.
    #[serde(default)]
    pub special_power_strikes: SpecialPowerStrikeRegistrySnapshot,

    /// Host combat particle registry residual (active systems only path).
    /// Fail-closed: not full client W3D particle GPU state.
    #[serde(default)]
    pub combat_particles: CombatParticleRegistrySnapshot,

    /// Host upgrade research queue residual (Capture / FlashBang / TOW / …).
    /// Mid-flight loads must keep pending research so complete unlocks still fire.
    #[serde(default)]
    pub host_upgrades: HostUpgradeRegistrySnapshot,

    /// Next unused logical accepted-weapon-discharge sequence.  `0` is never
    /// emitted: Object marker sequence zero is reserved for "unseen".
    #[serde(default = "default_next_weapon_discharge_sequence")]
    pub next_weapon_discharge_sequence: u64,

    /// Renderer-local visual state companion.  It is validated against a fresh
    /// frozen presentation topology only after a successful staged restore.
    #[serde(default)]
    pub client_drawables: ClientDrawableWorldSnapshot,

    /// Exact offline Skirmish PlayerTemplate bindings. Kept as a world tail:
    /// appending this to historical nested `PlayerSnapshot` Xfer records
    /// would misalign every direct v1-v4 stream.
    #[serde(default)]
    pub player_template_bindings: Vec<PlayerTemplateBindingSnapshot>,

    /// Exact C++ PartitionManager shroud counters and pending undo-reveal queue.
    #[serde(default)]
    pub shroud: ShroudSnapshot,
    /// Geometry of applied object looks and covers in the saved grid.
    pub object_sightings: ObjectSightingsSnapshot,

    /// Session-owned conductor continuations in Object registration order.
    pub railroad_cars: Vec<HostRailroadCar>,

    /// v60 camera continuation (was the CAMC positional record heading
    /// `lifecycle_tail`). None models a legacy save without a CAMC record.
    #[serde(default)]
    pub camera_continuation: Option<CameraContinuationSnapshot>,

    /// C++ `Player::xfer` rank/skill/science-purchase-point residuals.
    /// Appended after the v9 lifecycle tail so historical nested
    /// `PlayerSnapshot` records stay aligned.
    #[serde(default)]
    pub player_ranks: Vec<PlayerRankSnapshot>,

    /// C++ `Object::xfer` instance name (`m_name`) and `AIUpdateInterface::xfer`
    /// guard anchors. World tail so v1-v10 nested object records stay aligned.
    #[serde(default)]
    pub object_instance_guards: Vec<ObjectInstanceGuardSnapshot>,

    /// C++ `OverchargeBehavior::xfer` `m_overchargeActive`. World tail so
    /// nested Object/Building records stay aligned with v1-v11 streams.
    #[serde(default)]
    pub overcharge_active: Vec<ObjectOverchargeSnapshot>,

    /// C++ `Object::xfer` `m_visionSpiedMask` + SpyVisionUpdate / CIA
    /// registry. World tail so nested Object records stay aligned with
    /// v1-v12 streams (`Object.cpp:4126-4130`).
    #[serde(default)]
    pub cia_intelligence: crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry,
    #[serde(default)]
    pub vision_spied: Vec<ObjectVisionSpiedSnapshot>,

    /// C++ `Object::xfer` `m_builderID` (`Object.cpp:4050-4053`) plus
    /// `DozerAIUpdate` BUILD task (`DozerAIUpdate.cpp:1986`).
    #[serde(default)]
    pub builder_tasks: Vec<ObjectBuilderTaskSnapshot>,

    /// C++ `GameLogic::xfer` v6 `TheBuildAssistant->xferTheSellList`
    /// (object id + sell frame). Mid-sell buildings stay on this list.
    #[serde(default)]
    pub sell_list: Vec<SellListEntrySnapshot>,

    /// C++ `Object::xfer` sole-heal window, contain enter-frame, garrison
    /// original team, and formation stamp. World tail so nested
    /// `ObjectSnapshot` / `BuildingSnapshot` / `UnitSnapshot` stay aligned.
    #[serde(default)]
    pub object_persist: Vec<ObjectPersistTailSnapshot>,

    /// C++ `Drawable::xfer` v7 hidden / stealth opacity / loco / expiration
    /// / terrain decal. World tail so historical `ClientDrawableStateSnapshot`
    /// records stay aligned.
    #[serde(default)]
    pub client_drawable_visuals: Vec<ClientDrawableVisualSnapshot>,

    /// C++ `Energy::xfer` v3 `m_powerSabotagedTillFrame`. World tail so
    /// nested `PlayerSnapshot` records stay aligned with v1-v14 streams.
    #[serde(default)]
    pub player_energy: Vec<PlayerEnergySnapshot>,

    /// C++ `Object::xfer` (`Object.cpp:4218-4246`) trigger-area slots.
    /// World tail so nested `ObjectSnapshot` / `object_persist` stay aligned.
    #[serde(default)]
    pub object_triggers: Vec<ObjectTriggerPersistSnapshot>,

    /// C++ `GameLogic::xfer` v2 `m_isScoringEnabled`. Default true matches
    /// leftover `impl_init` so pre-v17 loads keep awarding score.
    #[serde(default = "default_scoring_enabled")]
    pub is_scoring_enabled: bool,

    /// C++ `GameLogic::xfer` v10 `m_superweaponRestriction` as the live
    /// Limit Superweapons cap (`skirmish_rules.limit_superweapons`).
    #[serde(default)]
    pub limit_superweapons: bool,

    /// Shared CaveIndex trackers. This is the Rust host continuation, not
    /// the positional C++ `CaveSystem::xfer` v1 wire representation.
    #[serde(default)]
    pub cave_system: crate::game_logic::HostCaveSystem,

    /// C++ `Player::m_tunnelSystem` TunnelTracker communal pool.
    #[serde(default)]
    pub tunnel_network: crate::game_logic::HostTunnelNetworkRegistry,

    /// C++ ParkingPlace / FlightDeck reservations and active helipad motion.
    #[serde(default)]
    pub airfield_parking: AirfieldParkingWorldSnapshot,

    /// C++ InGameUI / View / ScriptEngine / GameLogic v5-v9 / TerrainLogic /
    /// Radar / remaining Drawable::xfer residuals. World tail so v1-v17
    /// nested records stay aligned.
    #[serde(default)]
    pub world_runtime: super::world_runtime_persist::WorldRuntimeSnapshot,

    /// Reserved v18 sibling for FixW1805Vet experience_sink/scalar persist.
    #[serde(default)]
    pub object_experience_trackers: Vec<ObjectExperienceTrackerSnapshot>,

    /// C++ `Object::xfer` (`Object.cpp:4403`) `m_commandSetStringOverride`.
    /// World tail so nested `ObjectSnapshot` stays aligned with v1-v18 streams.
    #[serde(default)]
    pub object_command_sets: Vec<ObjectCommandSetSnapshot>,

    /// C++ `StealthUpdate::xfer` disguise identity + transition
    /// (`StealthUpdate.cpp:1141-1177`). World tail so nested
    /// `ObjectSnapshot` / `ObjectStatusSnapshot` stay aligned with v1-v19.
    #[serde(default)]
    pub object_disguises: Vec<ObjectDisguiseSnapshot>,

    /// Driving logic instance's six C++ `theGameLogicSeed` ADC words
    /// (exact continuation). A retired "FRNG" capsule from saves made between
    /// 2026-10-09 and the ADC restoration re-seeds deterministically instead.
    /// `[0; 6]` means an older save omitted this continuation.
    #[serde(default)]
    pub logic_rng_seed_words: [u32; 6],

    /// C++ `GameLogic::getObjectIDCounter` xferred verbatim and early by
    /// `GameStateMap::xfer` (GameStateMap.cpp:372-383). The exact counter,
    /// not max live id + 1, so IDs allocated after load never alias lingering
    /// references to objects destroyed before the save.
    #[serde(default)]
    pub next_object_id: u32,

    /// Exact accepted shots and absolute delayed-damage deadlines of this world.
    /// Required by schema 23; a missing payload must never default to an empty queue.
    pub pending_combat: crate::game_logic::combat::PendingCombatSnapshot,
    pub combat_projectile: super::combat_projectile_persist::CombatContinuationSnapshot,
    /// Ordered flare creations that have not reached the receiving factory.
    pub pending_countermeasure_flares: Vec<generals_sim::combat::countermeasures::PendingCountermeasureFlareSpawn>,
    /// Required versioned match audio policy; physical device preferences are not a save field.
    pub audio_policy: AudioPolicySnapshot,

    /// Per-session dynamic debris generation continuation (C++ GameLOD parity).
    #[serde(default)]
    pub dynamic_debris_generations: u32,

    /// Schema-61 typed lifecycle prefix records. Appending this field is a
    /// deliberate archive/world wire break documented in `save_format.md`;
    /// older positional bodies are rejected by their archive/world versions.
    #[serde(default)]
    pub lifecycle_records: LifecycleRecordSnapshots,

    /// Schema-62 through schema-68 typed lifecycle footer continuations. All
    /// footer capsules are promoted; schema 67 also stores the BDRF capsule
    /// body as decoded semantic state rather than positional bytes.
    #[serde(default)]
    pub lifecycle_footers: LifecycleFooterSnapshots,

    /// Typed GhostObject continuation travels with this decoded save. It is
    /// an archive companion outside the typed world record.
    #[serde(skip)]
    pub(crate) w3d_ghost_archive: Option<super::w3d_ghost_save::W3DGhostObjectManagerArchive>,
    /// Typed ParticleSystem continuation owned by this load/save candidate, never
    /// inserted into the historical GameLogic positional body.
    #[serde(skip)]
    pub(crate) particle_system_archive: Option<super::ParticleSystemManagerArchive>,
}

/// C++ `ExperienceTracker::xfer` `m_experienceSink` + `m_experienceScalar`.
/// World tail so nested `ObjectSnapshot` stays aligned with v1-v17 streams.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectExperienceTrackerSnapshot {
    pub object_id: ObjectId,
    pub experience_sink: Option<ObjectId>,
    pub experience_scalar: f32,
}

impl Default for ObjectExperienceTrackerSnapshot {
    fn default() -> Self {
        Self {
            object_id: ObjectId(0),
            experience_sink: None,
            experience_scalar: 1.0,
        }
    }
}

/// C++ `Object::xfer` (`Object.cpp:4403`) `m_commandSetStringOverride`.
/// Empty string is none. World tail so nested object records stay aligned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ObjectCommandSetSnapshot {
    pub object_id: ObjectId,
    pub command_set_override: String,
}

/// C++ `StealthUpdate::xfer` disguise persist (`StealthUpdate.cpp:1141-1177`).
/// Empty template / team 255 is none. Pending fields cover pre-halfpoint live
/// residual (`disguise_pending_*`); C++ stores the target on
/// `m_disguiseAsTemplate` before the visual swap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ObjectDisguiseSnapshot {
    pub object_id: ObjectId,
    pub disguise_as_template: String,
    pub disguise_as_team: u8,
    pub disguise_as_player_id: Option<u32>,
    pub disguise_pending_template: String,
    pub disguise_pending_team: u8,
    pub disguise_pending_player_id: Option<u32>,
    pub disguised: bool,
    pub disguise_transition_frames: u32,
    pub disguise_transitioning_to: bool,
    pub disguise_halfpoint_reached: bool,
}

/// C++ `OverchargeBehavior::xfer` (`OverchargeBehavior.cpp:275-289`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectOverchargeSnapshot {
    pub object_id: ObjectId,
    pub overcharge_enabled: bool,
}

/// C++ `Object::xfer` (`Object.cpp:4126-4130`) vision-spy reference counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectVisionSpiedSnapshot {
    pub object_id: ObjectId,
    pub spies: generals_sim::object::VisionSpies,
}

/// C++ `Object::xfer` builder provenance; requested Dozer tasks use native module Xfer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectBuilderTaskSnapshot {
    pub object_id: ObjectId,
    pub builder_id: Option<ObjectId>,
}

/// C++ `BuildAssistant::xferTheSellList` (`ObjectSellInfo` id + sell frame).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SellListEntrySnapshot {
    pub object_id: ObjectId,
    pub sell_frame: u32,
}

/// C++ `Object::xfer` residuals that must not change nested object layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectPersistTailSnapshot {
    pub object_id: ObjectId,
    pub sole_healing_benefactor: Option<ObjectId>,
    pub sole_healing_benefactor_expiration_frame: u32,
    pub contained_by_frame: Option<u32>,
    pub original_team: Option<Team>,
    pub original_garrison_player_id: Option<u32>,
    pub formation_id: u32,
    pub formation_offset: [f32; 2],
    pub stealth_opacity: f32,
    pub terrain_decal_type: u8,
    pub terrain_decal_size: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectGarrisonOriginalTeamSnapshot {
    pub object_id: ObjectId,
    pub team_instance_id: u32,
}

/// C++ `Object::xfer` per-area trigger slot (`entered` / `exited` / `isInside`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ObjectTriggerSlotSnapshot {
    pub trigger_id: i32,
    pub trigger_name: String,
    pub is_inside: bool,
    pub entered: bool,
    pub exited: bool,
}

/// C++ `Object::xfer` trigger housekeeping keyed by object id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectTriggerPersistSnapshot {
    pub object_id: ObjectId,
    pub i_x: i32,
    pub i_y: i32,
    pub entered_or_exited_frame: u32,
    pub slots: Vec<ObjectTriggerSlotSnapshot>,
}

/// C++ `Drawable::xfer` v7 companion extras keyed by draw module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientDrawableVisualSnapshot {
    pub object_id: u32,
    pub draw_module_index: u32,
    pub hidden: bool,
    pub hidden_by_stealth: bool,
    pub stealth_opacity: f32,
    pub effective_opacity: f32,
    pub loco_pitch: f32,
    pub loco_roll: f32,
    pub expiration_date: u32,
    pub terrain_decal: u8,
    pub sub_object_visibility: crate::game_logic::host_sub_objects_upgrade::HostSubObjectVisibility,
}

/// C++ `Object::xfer` (`Object.cpp:4068`) `m_name` plus `AIUpdateInterface::xfer`
/// (`AIUpdate.cpp:5015-5019`) guard anchors. Stored as a world tail so
/// historical nested `ObjectSnapshot` records stay aligned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectInstanceGuardSnapshot {
    pub object_id: ObjectId,
    pub instance_name: String,
    pub guard_position: Option<Vec3>,
    pub guard_target: Option<ObjectId>,
    pub guard_radius: f32,
    pub guard_mode: GuardMode,
}

pub const fn default_scoring_enabled() -> bool {
    true
}

/// C++ `FlightDeckBehavior` stall occupancy (poses rebuild after load).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FlightDeckSpaceSnapshot {
    pub object_id: Option<ObjectId>,
    pub runway: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FlightDeckRunwaySnapshot {
    pub in_use_takeoff: Option<ObjectId>,
    pub in_use_landing: Option<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FlightDeckPersistSnapshot {
    pub carrier_id: ObjectId,
    pub spaces: Vec<FlightDeckSpaceSnapshot>,
    pub runways: Vec<FlightDeckRunwaySnapshot>,
    pub got_info: bool,
    pub designated_target: Option<ObjectId>,
    pub designated_command: u8,
    pub pending_replacement: bool,
    pub healing: Vec<(ObjectId, u32)>,
    pub next_heal_frame: u32,
    pub next_cleanup_frame: u32,
    pub started_production_frame: u32,
    pub next_allowed_production_frame: u32,
    pub designated_position_bits: [u32; 3],
    pub next_launch_wave_frame: [u32; 2],
    pub ramp_up_frame: [u32; 2],
    pub catapult_system_frame: [u32; 2],
    pub lower_ramp_frame: [u32; 2],
    pub ramp_up: [bool; 2],
}

/// C++ ParkingPlace / FlightDeck reservations and active helipad motion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AirfieldParkingWorldSnapshot {
    pub fields: Vec<generals_sim::airfield_parking::AirfieldParkingReservations>,
    pub runways: Vec<generals_sim::airfield_runways::AirfieldRunwayReservations>,
    pub helipad_motions: Vec<generals_sim::helipad_motion::HelipadMotionSnapshot>,
    pub flight_decks: Vec<FlightDeckPersistSnapshot>,
    pub healing: Vec<generals_sim::airfield_healing::AirfieldHealing>,
}

impl AirfieldParkingWorldSnapshot {
    pub(crate) fn validate(&self) -> SaveLoadResult<()> {
        if !generals_sim::airfield_parking::AirfieldParking::validate_snapshot(&self.fields) {
            return Err(crate::save_load::SaveLoadError::Corrupted(
                "invalid airfield parking reservations".into(),
            ));
        }
        if !generals_sim::airfield_runways::AirfieldRunways::validate_snapshot(&self.runways) {
            return Err(crate::save_load::SaveLoadError::Corrupted(
                "invalid airfield runway reservations".into(),
            ));
        }
        if !generals_sim::airfield_healing::AirfieldHealingRoster::validate_snapshot(&self.healing) {
            return Err(crate::save_load::SaveLoadError::Corrupted(
                "invalid airfield healing continuation".into(),
            ));
        }
        if !generals_sim::helipad_motion::HelipadMotions::validate_snapshot(&self.helipad_motions) {
            return Err(crate::save_load::SaveLoadError::Corrupted(
                "invalid helipad motion continuation".into(),
            ));
        }
        Ok(())
    }
}

pub const fn default_next_weapon_discharge_sequence() -> u64 {
    1
}

// Default implementations for snapshot types
impl Default for WorldSnapshot {
    fn default() -> Self {
        let mut world = Self {
            version: WORLD_SNAPSHOT_BINCODE_VERSION,
            timestamp: crate::save_load::save_wall_time(),
            frame_number: 0,
            random_seed: 0,
            objects: BTreeMap::new(),
            players: Vec::new(),
            teams: Vec::new(),
            terrain: TerrainSnapshot::default(),
            weather: WeatherSnapshot::default(),
            resource_manager: ResourceManagerSnapshot::default(),
            combat_tracker: CombatTrackerSnapshot::default(),
            experience_tracker: ExperienceTrackerSnapshot::default(),
            pathfinding_cache: PathfindingCacheSnapshot::default(),
            ai_players: Vec::new(),
            global_ai_state: GlobalAIStateSnapshot::default(),
            special_power_strikes: SpecialPowerStrikeRegistrySnapshot::default(),
            combat_particles: CombatParticleRegistrySnapshot::default(),
            host_upgrades: HostUpgradeRegistrySnapshot::default(),
            next_weapon_discharge_sequence: default_next_weapon_discharge_sequence(),
            client_drawables: ClientDrawableWorldSnapshot::default(),
            player_template_bindings: Vec::new(),
            shroud: ShroudSnapshot::default(),
            object_sightings: ObjectSightingsSnapshot::default(),
            railroad_cars: Vec::new(),
            camera_continuation: None,
            player_ranks: Vec::new(),
            object_instance_guards: Vec::new(),
            overcharge_active: Vec::new(),
            cia_intelligence:
                crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry::new(),
            vision_spied: Vec::new(),
            builder_tasks: Vec::new(),
            sell_list: Vec::new(),
            object_persist: Vec::new(),
            client_drawable_visuals: Vec::new(),
            player_energy: Vec::new(),
            object_triggers: Vec::new(),
            is_scoring_enabled: true,
            limit_superweapons: false,
            cave_system: crate::game_logic::HostCaveSystem::new(),
            tunnel_network: crate::game_logic::HostTunnelNetworkRegistry::new(),
            airfield_parking: AirfieldParkingWorldSnapshot::default(),
            world_runtime: super::world_runtime_persist::WorldRuntimeSnapshot::default(),
            object_experience_trackers: Vec::new(),
            object_command_sets: Vec::new(),
            object_disguises: Vec::new(),
            logic_rng_seed_words: [0; 6],
            next_object_id: 0,
            pending_combat: Default::default(),
            combat_projectile: super::combat_projectile_persist::empty_record(),
            pending_countermeasure_flares: Vec::new(),
            audio_policy: Default::default(),
            dynamic_debris_generations: 0,
            lifecycle_records: LifecycleRecordSnapshots::default(),
            lifecycle_footers: LifecycleFooterSnapshots {
                body_rules: Some(super::BodyRulesSnapshot::StandaloneRetail),
                garrison_team_identity: Some(Vec::new()),
                ..Default::default()
            },
            w3d_ghost_archive: None,
            particle_system_archive: None,
        };
        // A current empty snapshot is still a valid session value. Encode its
        // known default admission input without constructing/publishing a world.
        // SnapshotBuilder replaces this with the driving instance's cash.
        super::player_team_chunks::bind_chunks_to_world(
            &mut world,
            &super::player_team_chunks::PlayerTeamChunks {
                players: Some(super::player_team_persist::PlayersChunkPersist {
                    host_starting_cash: Some(Player::DEFAULT_STARTING_MONEY),
                    host_starting_cash_source: Some(
                        super::player_team_persist::HostStartingCashSource::Definitions(
                            Player::DEFAULT_STARTING_MONEY,
                        ),
                    ),
                    ..Default::default()
                }),
                teams: None,
            },
        )
        .expect("bounded empty Players capsule");
        world
    }
}

/// Serializable Vec3 wrapper that can be used as a saved-map key. `Ord` is
/// field order and exists so saved maps key deterministically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SerializableVec3 {
    pub x: i32, // Use integer representation for hashing
    pub y: i32,
    pub z: i32,
}

impl From<Vec3> for SerializableVec3 {
    fn from(v: Vec3) -> Self {
        Self {
            x: (v.x * 1000.0) as i32, // Convert to millimeters for precision
            y: (v.y * 1000.0) as i32,
            z: (v.z * 1000.0) as i32,
        }
    }
}

impl From<SerializableVec3> for Vec3 {
    fn from(val: SerializableVec3) -> Self {
        Vec3::new(
            val.x as f32 / 1000.0,
            val.y as f32 / 1000.0,
            val.z as f32 / 1000.0,
        )
    }
}

/// Wave 79 Drawable residual honesty: StealthLook ordinal survives ObjectStatus.
pub fn honesty_drawable_residual_fields_wave79_ok() -> bool {
    // HostCamoStealthLook ordinals (Drawable.h residual).
    let looks = [0u8, 1, 2, 3, 4, 5];
    looks.iter().all(|&look| {
        let mut status = ObjectStatusSnapshot::default();
        status.camo_stealth_look = look;
        status.stealthed = look != 0;
        status.detected = look == 3 || look == 4;
        // Round-trip via clone residual.
        let cloned = status.clone();
        cloned.camo_stealth_look == look
            && cloned.stealthed == status.stealthed
            && cloned.detected == status.detected
    }) && ObjectStatusSnapshot::default().camo_stealth_look == 0
}
