//! Orders, production, containment and specialized module updates.
use super::*;

/// Factory exits, production door timing and energy contribution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductionState {
    /// Per-exit door timing and hold state from C++ ProductionUpdate.
    #[serde(default)]
    pub production_doors: generals_sim::production::ProductionDoorState,
    /// QueueProductionExitUpdate continuation, owned by this object regardless of kind.
    #[serde(default)]
    pub production_exit_state: crate::game_logic::buildings::ProductionExitRuntimeState,
    /// Power provided/consumed
    pub power_provided: i32,
    pub power_consumed: i32,
    /// Toggleable weapon/overcharge state flags
    pub overcharge_enabled: bool,
}

impl ProductionState {
    pub(super) fn new(power_provided: i32, power_consumed: i32) -> Self {
        Self {
            production_doors: Default::default(),
            production_exit_state: Default::default(),
            power_provided,
            power_consumed,
            overcharge_enabled: false,
        }
    }
}

/// Capture, defection, hacking, hijacking and charge placement.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CaptureActions {
    /// Active C++ `SpecialAbilityUpdate` capture phase. The target remains in
    /// `target`; this stores only the authored unpack/preparation/pack timer
    /// so save/load cannot collapse a live channel into an instant transfer.
    #[serde(default)]
    pub capture_channel: Option<CaptureChannelState>,
    /// C++ SpecialAbilityUpdate::m_captureFlashPhase, retained across orders.
    /// The object save record carries it even when no capture channel is active.
    #[serde(skip)]
    pub(crate) capture_flash_phase: f32,
    /// Persistent C++ `SpecialAbilityUpdate` channel for
    /// `SPECIAL_HACKER_DISABLE_BUILDING`.  This is separate from capture and
    /// generic pending abilities because HDB repeatedly refreshes its target
    /// through `PersistentPrepTime` and starts its recharge at preparation.
    #[serde(default)]
    pub hacker_disable_channel: Option<HackerDisableChannelState>,
    /// C++ `SpecialAbilityUpdate::m_animFrames` while planting C4/TNT.
    #[serde(default)]
    pub charge_plant_unpack_remaining_seconds: Option<f32>,
    /// C++ `HijackerUpdate` continuation state owned by this object.
    #[serde(default)]
    pub hijacker: Rare<generals_sim::hijacker::HijackerState>,
    /// C++ ObjectDefectionHelper.
    #[serde(default)]
    pub defection_helper: Option<crate::game_logic::host_defection_helper::HostDefectionHelperData>,
}

/// Containment rules and pending entry, exit and rider operations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassengerHandling {
    /// C++ OpenContain::m_playerEnteredMask — last rider's controlling player.
    /// One-frame pulse: stamped on enter, cleared by OpenContain::update next frame.
    #[serde(default)]
    pub player_who_entered: Option<u32>,
    /// Residual transport slot capacity (vehicles).
    /// `0` = use footprint heuristic (existing host residual default).
    /// Explicit value (e.g. Humvee/Chinook slots) hard-caps occupants.
    pub max_transport: usize,
    /// Host residual: C++ OpenContain `m_passengersAllowedToFire`.
    /// When true, Docked infantry may residual-fire from the container origin
    /// (GLA Battle Bus / Humvee-style fire-from-transport).
    pub passengers_allowed_to_fire: bool,
    /// Host residual: C++ TransportContain `m_armedRidersUpgradeWeaponSet`.
    /// When true, the bus sets WEAPONSET_PLAYER_UPGRADE while an armed
    /// infantry rider is loaded.
    pub armed_riders_upgrade_weapon_set: bool,
    /// Host residual: Battle Bus style transport (capacity 8 + fire + armed-riders).
    pub is_battle_bus_transport: bool,
    /// Host residual: GLA Technical transport (capacity 5, infantry only, no passenger fire).
    pub is_technical_transport: bool,
    /// Host residual: GLA Combat Cycle / Combat Bike RiderChangeContain (capacity 1).
    /// Rider weapon switch residual; passengers do not fire from bed (bike fires).
    pub is_combat_cycle_transport: bool,
    /// Host residual: active Combat Cycle rider class (0=none … 7=saboteur).
    /// Mirrors RiderChangeContain WEAPON_RIDER* residual selection.
    pub combat_cycle_rider: u8,
    /// Host residual: GLA Tunnel Network structure (`TunnelContain`).
    /// Shared per-team capacity via `HostTunnelNetworkRegistry` (MaxTunnelCapacity=10).
    pub is_tunnel_network: bool,
    /// C++ CaveContain CaveIndex + CaveSystem registration.
    #[serde(default)]
    pub cave_index: i32,
    /// C++ CaveContain::m_needToRunOnBuildComplete.
    #[serde(default = "default_true")]
    pub cave_needs_build_complete: bool,
    /// Host residual: this object is a CaveContain entrance.
    #[serde(default)]
    pub is_cave_contain: bool,
    /// Host residual: AirF Combat Chinook style transport (capacity 8 + fire +
    /// armed-riders + ListeningOutpost dummy). Distinct from vanilla Chinook
    /// (no PassengersAllowedToFire).
    pub is_combat_chinook_transport: bool,
    /// C++ TransportContain::m_frameExitNotBusy — next logic frame a rider may exit.
    #[serde(default)]
    pub frame_exit_not_busy: u32,
    /// C++ OpenContain::m_whichExitPath (1-based ExitStart/End cycle).
    #[serde(default)]
    pub exit_path_cursor: generals_sim::containment_exit::ExitPathCursor,
    /// C++ OpenContain::m_rallyPoint / m_rallyPointExists. This belongs to
    /// the object's containment exit interface, including mobile containers
    /// that have no ProductionUpdate/BuildingData owner.
    #[serde(default)]
    pub open_contain_rally_point: Option<glam::Vec3>,
    /// C++ `OpenContain::m_doorCloseCountdown` — frames until DOOR_1_CLOSING.
    #[serde(default)]
    pub containment_door: generals_sim::containment_door::OpenContainDoor,
    /// Host residual: America Humvee TransportContain (Slots=5 + passengers fire).
    #[serde(default)]
    pub is_humvee_transport: bool,
    /// Host residual: China Listening Outpost TransportContain (Slots=2 + fire +
    /// armed-riders dummy + stealth detector 300 + InnateStealth).
    #[serde(default)]
    pub is_listening_outpost_transport: bool,
    /// Host residual: China Troop Crawler TransportContain (Slots=8 + assault deploy).
    /// Passengers exit to fight (do not fire from inside).
    #[serde(default)]
    pub is_troop_crawler_transport: bool,
    /// C++ TransportContain::m_payloadCreated. Initial passengers are admitted
    /// on the first module update, not by Object/Drawable construction.
    #[serde(default)]
    pub initial_transport_payload_created: bool,
    /// C++ AssaultTransportAIUpdate residual state (designated target + members).
    pub assault_transport:
        Option<Box<crate::game_logic::host_troop_crawler::HostAssaultTransportState>>,
    /// CPP OverlordContain redirection phase, saved independently of occupancy.
    #[serde(default)]
    pub overlord_redirection_active: bool,
    /// Spawned portable payload object (gattling / speaker / bunker).
    #[serde(default)]
    pub overlord_portable_occupant: Option<ObjectId>,
    /// Host residual: HelixContain transport (Slots=5, infantry/vehicle/portable).
    /// Fail-closed: not multi-exit / napalm bomb special ability matrix.
    #[serde(default)]
    pub is_helix_transport: bool,
}

impl PassengerHandling {
    pub(super) fn new(
        authored_transport_slots: usize,
        authored_passengers_allowed_to_fire: bool,
        authored_helix_contain: bool,
    ) -> Self {
        Self {
            player_who_entered: None,
            max_transport: authored_transport_slots,
            passengers_allowed_to_fire: authored_passengers_allowed_to_fire,
            armed_riders_upgrade_weapon_set: false,
            is_battle_bus_transport: false,
            is_technical_transport: false,
            is_combat_cycle_transport: false,
            combat_cycle_rider: 0,
            is_tunnel_network: false,
            cave_index: 0,
            cave_needs_build_complete: true,
            is_cave_contain: false,
            is_combat_chinook_transport: false,
            frame_exit_not_busy: 0,
            exit_path_cursor: Default::default(),
            open_contain_rally_point: None,
            containment_door: Default::default(),
            is_humvee_transport: false,
            is_listening_outpost_transport: false,
            is_troop_crawler_transport: false,
            initial_transport_payload_created: false,
            assault_transport: None,
            overlord_redirection_active: false,
            overlord_portable_occupant: None,
            is_helix_transport: authored_helix_contain,
        }
    }
}

/// Command source, recruitability, Guard and idle acquisition state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderPolicy {
    /// C++ DozerPrimaryIdleState m_idleTooLongTimestamp.
    pub idle_since_frame: u32,
    /// C++ AI panic state (AI_PANIC → bounce force allowed).
    #[serde(default)]
    pub is_panicking: bool,
    /// C++ KINDOF_DOZER (skip fixInvalidPosition).
    #[serde(default)]
    pub is_dozer: bool,
    /// True when the template's AI behavior is WorkerAIUpdate, not DozerAIUpdate.
    #[serde(default)]
    pub worker_ai_update: bool,
    /// C++ AIUpdateInterface::m_crateCreated (notifyCrate).
    #[serde(default)]
    pub crate_created: Option<ObjectId>,
    /// C++ `AIUpdateInterface::m_isRecruitable` (default true).
    #[serde(default = "default_true")]
    pub is_recruitable: bool,
    /// C++ AIUpdateInterface::setSurrendered.
    #[serde(default)]
    pub is_surrendered: bool,
    /// Stored guard radius for pathing/AI persistence
    pub guard_radius: f32,
    /// C++ GuardMode (Normal / WithoutPursuit / FlyingUnitsOnly).
    pub guard_mode: GuardMode,
    /// C++ CommandButtonHuntUpdate (special-button hunt).
    pub command_button_hunt:
        Option<crate::game_logic::host_command_button_hunt::HostCommandButtonHuntData>,
    /// C++ AIUpdateInterface::getLastCommandSource.
    /// CommandButtonHuntUpdate quits unless this is CMD_FROM_AI.
    #[serde(default = "crate::game_logic::host_command_button_hunt::default_last_command_source")]
    pub last_command_source: u32,
    /// C++ `AIAttackMoveToState::m_commandSrc`. Saved on engage, restored
    /// when the nested attack goes idle.
    #[serde(default)]
    pub attack_move_command_src: Option<u32>,
    /// Host residual: C++ Object::m_commandSetStringOverride (CommandSetUpgrade).
    /// Demo SuicideBomb residual swaps to `*CommandSetUpgrade` including
    /// `Demo_Command_TertiarySuicide`.
    #[serde(default)]
    pub command_set_override: Option<String>,
    /// C++ AIUpdateInterface AttitudeType (AI_SLEEP..AI_AGGRESSIVE).
    /// Host residual for TurretAI mood matrix Sleep/Passive gates.
    /// Ordinals: -2=Sleep, -1=Passive, 0=Normal, 1=Alert, 2=Aggressive.
    #[serde(default)]
    pub ai_attitude: i8,
    /// C++ AIUpdateInterface::m_nextMoodCheckTime.
    #[serde(default)]
    pub next_mood_check_time: u32,
    /// C++ `m_randomlyOffsetMoodCheck`. The next AI mood check jitters once.
    #[serde(default)]
    pub randomly_offset_mood_check: bool,
    /// Set on the transition into Idle. The idle tick applies `resetNextMoodCheckTime`.
    #[serde(default)]
    pub idle_mood_reset_pending: bool,
    /// C++ m_moodAttackCheckRate (logic frames between mood checks).
    #[serde(default = "default_mood_attack_check_rate")]
    pub mood_attack_check_rate: u32,
    /// C++ AutoAcquireEnemiesWhenIdle (AAS_Idle bit).
    /// C++ `AIUpdateModuleData::m_autoAcquireEnemiesWhenIdle` bitfield.
    #[serde(default)]
    pub auto_acquire_idle_bits: u32,
    /// C++ `AIUpdateModuleData::m_forbidPlayerCommands`.
    #[serde(default)]
    pub forbid_player_commands: bool,
    /// C++ AIUpdateInterface attack priority set name.
    #[serde(default)]
    pub attack_priority_set: Option<String>,
}

impl OrderPolicy {
    /// True when a button hunt, attack priority override, or pending idle mood
    /// reset prevents settling.
    pub fn prevents_sleep(&self) -> bool {
        self.command_button_hunt.is_some()
            || self.attack_priority_set.is_some()
            || self.idle_mood_reset_pending
    }

    pub(super) fn new(
        worker_ai_update: bool,
        mood_attack_check_rate: u32,
        auto_acquire_idle_bits: u32,
        forbid_player_commands: bool,
    ) -> Self {
        Self {
            idle_since_frame: 0,
            is_panicking: false,
            is_dozer: false,
            worker_ai_update,
            crate_created: None,
            is_recruitable: true,
            is_surrendered: false,
            guard_radius: 0.0,
            guard_mode: GuardMode::Normal,
            command_button_hunt: None,
            last_command_source: crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
            attack_move_command_src: None,
            command_set_override: None,
            ai_attitude: 0, // HostAiAttitude::Normal
            next_mood_check_time: 0,
            randomly_offset_mood_check: false,
            idle_mood_reset_pending: true,
            mood_attack_check_rate,
            auto_acquire_idle_bits,
            forbid_player_commands,
            attack_priority_set: None,
        }
    }
}

/// Update modules for moving, falling and collapsing scenery.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StructuralMotion {
    /// C++ ToppleUpdate (trees / crushable props).
    #[serde(default)]
    pub topple_data: Option<Box<crate::game_logic::host_topple::HostToppleData>>,
    /// C++ StructureToppleUpdate (buildings fall after HP death).
    #[serde(default)]
    pub structure_topple_data:
        Option<Box<crate::game_logic::host_structure_topple::HostStructureToppleData>>,
    /// C++ StructureCollapseUpdate (civilian buildings sink on death).
    #[serde(default)]
    pub structure_collapse_data:
        Option<Box<crate::game_logic::host_structure_collapse::HostStructureCollapseData>>,
    /// C++ WaveGuideUpdate.
    #[serde(default)]
    pub wave_guide_data: Option<Box<crate::game_logic::host_wave_guide::HostWaveGuideData>>,
    /// C++ AnimationSteeringUpdate (Battle Bus turn anims).
    #[serde(default)]
    pub animation_steering: Option<generals_sim::object::animation_steering::AnimationSteering>,
    /// C++ FloatUpdate (boat sway / water snap).
    #[serde(default)]
    pub float_update: Option<generals_sim::object::float_update::FloatUpdateState>,
    /// C++ ProneUpdate (infantry cower).
    #[serde(default)]
    pub prone_update: Option<generals_sim::object::prone_update::ProneUpdateState>,
}

/// Airborne delivery, homing and return orders.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FlightMission {
    /// C++ ScudStormMissile MissileAIUpdate ballistic.
    #[serde(default)]
    pub scud_storm_missile_flight: Option<
        Box<crate::game_logic::host_scud_storm_missile_flight::HostScudStormMissileFlightData>,
    >,
    /// Active DeliverPayload cargo, with one flight per object.
    pub(crate) cargo_delivery: Option<Box<crate::game_logic::host_deliver_payload::CargoDelivery>>,
    /// C++ ChinaArtilleryCannon transport.
    #[serde(default)]
    pub artillery_barrage_transport: Option<
        Box<crate::game_logic::host_artillery_barrage_flight::HostArtilleryBarrageFlightData>,
    >,
    /// C++ AmericaJetA10Thunderbolt transport.
    #[serde(default)]
    pub a10_strike_transport: Option<Box<generals_sim::a10_flight::A10Flight>>,
    /// Source ParachuteContain attachment fields; mutable state belongs to this Object.
    #[serde(default)]
    pub(crate) parachute_attachments: Option<Box<parachute_contain::ParachuteAttachments>>,
    /// A player-issued `ReturnToBase` is distinct from an empty
    /// ReturnToBase-reload clip.  While it is live, the authoritative
    /// airfield path keeps the C++ ParkingPlace reservation and completes the
    /// landing even if there is no weapon clip to rearm.
    #[serde(default)]
    pub return_to_base_requested: bool,
    /// C++ SmartBombTargetHomingUpdate (MOAB course fudge).
    #[serde(default)]
    pub smart_bomb_target_homing:
        Option<crate::game_logic::host_smart_bomb_target_homing::HostSmartBombTargetHomingData>,
}

/// Specialized formation and controller relationships.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GroupMembership {
    /// C++ AngryMob SpawnBehavior member.
    #[serde(default)]
    pub angry_mob_member: bool,
    /// C++ MobMemberSlavedUpdate::m_isSelfTasking runtime flag. Persistence is
    /// part of the separate save lane and intentionally not admitted here.
    #[serde(skip, default)]
    pub(crate) mob_member_self_tasking: bool,
    /// Nexus owner for AngryMob member.
    #[serde(default)]
    pub angry_mob_nexus_id: Option<ObjectId>,
    /// C++ TensileFormationUpdate (avalanche chunks).
    #[serde(default)]
    pub tensile_formation:
        Option<Box<crate::game_logic::host_tensile_formation::HostTensileFormationData>>,
    /// C++ SlavedUpdate instance fields, saved by its lifecycle payload.
    #[serde(default)]
    pub(crate) slaved_update: Option<crate::game_logic::host_slave_drones::SlavedUpdateState>,
    /// C++ DeployStyleAIUpdate pack/unpack.
    #[serde(default)]
    pub deploy_style: Option<crate::game_logic::host_deploy_style::HostDeployStyleData>,
}

impl GroupMembership {
    /// True when deploy-style pack/unpack state prevents settling.
    pub fn prevents_sleep(&self) -> bool {
        self.deploy_style.is_some()
    }
}

/// Stealth eligibility, update scheduling and vision spy registrations.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StealthAccess {
    /// C++ `OBJECT_STATUS_CAN_STEALTH`: set by StealthUpdate `InnateStealth`,
    /// `StealthUpgrade` and `receiveGrant`; the StealthUpdate cloaks only while set.
    pub innate_stealth: bool,
    /// Whether the module scheduler has woken this StealthUpdate.
    #[serde(default)]
    pub stealth_update_awake: bool,
    /// C++ Object::m_visionSpiedBy. Persisted by the world's sparse spy rows.
    #[serde(skip)]
    pub(crate) vision_spies: Rare<generals_sim::object::VisionSpies>,
}

/// Radar, range and shroud contributions to the partition grid.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SightProjection {
    /// Live continuation of the installed C++ RadarUpdate.
    pub(crate) radar_extension: generals_sim::object::radar_extension::RadarExtension,
    /// C++ LocomotorTemplate::m_airborneTargetingHeight (INT_MAX if omitted).
    #[serde(default = "default_airborne_targeting_height")]
    pub airborne_targeting_height: i32,
    /// C++ vision range residual for mood acquire (world units).
    #[serde(default = "default_vision_range")]
    pub vision_range: f32,
    /// C++ Object::m_shroudClearingRange (CarBomb endow path).
    #[serde(default = "default_vision_range")]
    pub shroud_clearing_range: f32,
    /// C++ Object::m_shroudRange (active enemy fogging radius).
    #[serde(default)]
    pub shroud_range: f32,
    /// C++ ThingTemplate::friend_getBuildCost residual for value-map stamp.
    #[serde(default)]
    pub partition_cash_value: u32,
    /// C++ ThingTemplate::getThreatValue residual for threat-map stamp.
    #[serde(default)]
    pub partition_threat_value: u32,
    /// Last live doValueAffect/doThreatAffect payload (C++ SightingInfo).
    #[serde(default)]
    pub partition_last_affect:
        Option<crate::game_logic::partition_manager::HostPartitionAffectStamp>,
    /// A cached payload is not an applied cell receipt before map-grid admission.
    #[serde(skip)]
    pub(crate) partition_last_affect_applied: bool,
}

impl SightProjection {
    pub(super) fn new(vision_range: f32, shroud_clearing_range: f32) -> Self {
        Self {
            radar_extension: Default::default(),
            airborne_targeting_height: i32::MAX,
            vision_range,
            shroud_clearing_range,
            shroud_range: 0.0,
            partition_cash_value: 0,
            partition_threat_value: 0,
            partition_last_affect: None,
            partition_last_affect_applied: false,
        }
    }
}
