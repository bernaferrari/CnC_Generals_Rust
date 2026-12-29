#[derive(Debug, Clone)]
pub(crate) struct TemplateClassification {
    legacy_traits: std::sync::OnceLock<LegacyTemplateTraits>,
    roles: roles::Roles,
    /// Material and size classified once from the template name. Contacts,
    /// debris and surface responses read properties, never names.
    physical_class: std::sync::OnceLock<(
        generals_sim::material::Material,
        generals_sim::material::SizeClass,
    )>,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, avoiding per-frame `ThingFactory` lookups in `missile_launcher_ini`.
    pub(crate) has_missile_launcher_behavior: Option<bool>,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, indicating whether any `PointDefenseLaserUpdate` behavior is authored.
    pub(crate) has_point_defense_laser: Option<bool>,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, indicating whether any `PropagandaTowerBehavior` is authored.
    pub(crate) has_propaganda_tower_behavior: Option<bool>,
    /// Precomputed at admission for `receiving_object_definition` templates:
    /// unconditional bits for `GameLogic::object_activity`.
    pub(crate) static_frame_mask: Option<u64>,
    /// Precomputed at admission for `receiving_object_definition` templates:
    /// liveness-gated bits (`3`, `23`, `24`, `25`) for `GameLogic::object_activity`.
    pub(crate) static_live_frame_mask: u64,
    /// Precomputed at admission: whether this template's name matches
    /// `is_bridge_span_template`.
    pub(crate) is_bridge_span_name: Option<bool>,
    /// Precomputed at admission: whether this template's name matches the
    /// legacy `is_mobile()` name fallback (`dozer`/`worker`/`construction`).
    pub(crate) is_mobile_name_fallback: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct TemplateDraw {
    /// C++ PartitionData::attachToObject excludes authored W3DDefaultDraw.
    pub(crate) default_draw_without_fog_memory: bool,
    /// Precomputed at admission: true iff any DrawModule authors ParticleSysBone.
    pub(crate) has_particle_sys_bones: bool,
    /// Precomputed at admission: true iff a zero-condition (default) DrawModule
    /// condition state authors any ParticleSysBone.
    pub(crate) has_default_particle_sys_bones: bool,
    /// OR of condition-bit masks of every particle-bearing draw state;
    /// `(model_condition_bits & mask) == 0` proves no ParticleSysBone state
    /// can be selected. `u128::MAX` when any parse/default case is ambiguous.
    pub(crate) particle_sys_bone_condition_mask: u128,
    /// Precomputed at admission: true iff any DrawModule authors an origin-bound
    /// (`NONE` or empty bone name) ParticleSysBone that can emit without bone pose data.
    pub(crate) has_origin_particle_sys_bones: bool,
    /// Effective immutable client module data; rebound from receiving content.
    /// Not serialized into the historical positional template wire format.
    pub(crate) client_module_declarations: Option<Box<[crate::assets::ClientModuleDeclaration]>>,
    pub(crate) receiving_client_template: Option<ReceivingClientTemplate>,
    /// Receiving effective content has resolved model presence, including an
    /// authored absence. Rebound on admission; never extends positional saves.
    authored_draw_modules: Option<std::sync::Arc<ReceivingDrawModels>>,
    pub texture_name: Option<String>,
    /// C++ `ThingTemplate::m_shadowSizeX` (Object INI `ShadowSizeX`).
    pub shadow_size_x: f32,
    /// C++ `ThingTemplate::m_shadowSizeY` (Object INI `ShadowSizeY`).
    pub shadow_size_y: f32,
    /// C++ `ThingTemplate::m_shadowType` (Object INI `Shadow` bitstring).
    pub shadow_type: u32,
    /// C++ `ThingTemplate::m_shadowOffsetX` (Object INI `ShadowOffsetX`).
    pub shadow_offset_x: f32,
    /// C++ `ThingTemplate::m_shadowOffsetY` (Object INI `ShadowOffsetY`).
    pub shadow_offset_y: f32,
    /// C++ `ThingTemplate::m_shadowTextureName` (Object INI `ShadowTexture`).
    pub shadow_texture: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TemplateModules {
    /// Complete effective source retained for receiving map overrides and rebind.
    pub(crate) receiving_object_definition: Option<std::sync::Arc<crate::assets::ObjectDefinition>>,
    /// Turret configuration supplied with this template's effective definition.
    pub(crate) turret_spawn_definition: Option<Box<crate::game_logic::object::TurretSpawnSpec>>,
    pub(crate) native_die_declarations:
        Option<Box<[crate::game_logic::native_die_definition::NativeDieDeclaration]>>,
    /// Ordered receiving definitions; Some(empty) suppresses name inference.
    pub(crate) native_lifecycle_definitions:
        Option<Box<[crate::game_logic::native_lifecycle_definition::NativeLifecycleDefinition]>>,
    pub(crate) native_lifecycle_error: Option<String>,
    /// Authored `PreorderCreate` module presence (not a template-name heuristic).
    pub has_preorder_create: bool,
    /// Authored `SpecialPowerCreate` module presence.
    pub has_special_power_create: bool,
    /// Authored `SupplyCenterCreate` module presence.
    pub has_supply_center_create: bool,
    /// Authored `SupplyWarehouseCreate` module presence.
    pub has_supply_warehouse_create: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PowerPlantRules {
    /// SabotagePowerPlantCrateCollide rules in the template's behavior order.
    pub(crate) power_plant_sabotage_rules: Box<[PowerPlantSabotageRule]>,
    /// Effective C++ Object INI `EnergyProduction` for receiving content,
    /// including the inherited or built-in default. Detached templates may
    /// leave this unset for the older building compatibility path.
    pub energy_production: Option<i32>,
    /// C++ Object INI `EnergyBonus`.  `None` is its constructor default of
    /// zero; a valid OverchargeBehavior therefore remains player-toggleable
    /// with no power delta.  The parser rejects a malformed *present* field
    /// before exposing the behavior as authority.
    pub energy_bonus: Option<i32>,
    /// Exact `OverchargeBehavior` data.  A missing or malformed behavior
    /// never receives a player-facing toggle merely because it is a China
    /// plant or has a PowerPlant KindOf.
    pub overcharge_behavior: Option<OverchargeBehaviorMetadata>,
    /// Exact `PowerPlantUpdate` data for visual rod state.  Its absence does
    /// not prevent an otherwise valid OverchargeBehavior from adding power.
    pub power_plant_update: Option<PowerPlantUpdateMetadata>,
}

#[derive(Debug, Clone)]
pub struct TemplateBody {
    /// Immutable transition-effect content rebound from the receiving catalog.
    pub(crate) transition_damage_definition: Option<
        std::sync::Arc<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxData>,
    >,
    pub max_health: f32,
    /// Rebound from receiving content or validated saved module identity.
    /// Preserve the historical positional ThingTemplate serialization.
    pub(crate) body_kind: Option<BodyKind>,
    /// C++ HighlanderBody is selected only by the authored Body module.
    pub(crate) highlander_body: bool,
    /// Immutable authored ActiveBody InitialHealth, bound before factory callbacks.
    /// Rebuild from receiving content; never change the historical template wire layout.
    pub(crate) body_initial_health: Option<f32>,
    pub(crate) body_definition_error: Option<String>,
    pub armor: f32,
    /// C++ `ThingTemplate::m_armorTemplateSets` from Object INI `ArmorSet`.
    pub armor_sets: Vec<HostArmorSet>,
    /// Receiving immutable Armor.ini definitions, rebound after historical Xfer.
    pub(crate) armor_definitions: Option<std::sync::Arc<generals_sim::armor::ArmorDefinitions>>,
    /// C++ `ActiveBodyModuleData::m_subdualDamageCap`. Default 0 = immune.
    pub subdual_damage_cap: f32,
    /// C++ `SubdualDamageHealRate` converted to logic frames.
    pub subdual_heal_rate_frames: u32,
    /// C++ `SubdualDamageHealAmount`.
    pub subdual_heal_amount: f32,
}

#[derive(Debug, Clone)]
pub struct TemplateWeapons {
    pub(crate) selected_weapon_sets:
        Option<crate::game_logic::object::selected_weapon_set::BoundWeaponSets>,
    pub(crate) mine_weapon_set_names: Option<[Option<String>; 3]>,
    pub(crate) mine_weapon_set_shared: bool,
    /// Authored `LockWeaponCreate` slot (PRIMARY=0, SECONDARY=1, TERTIARY=2).
    pub lock_weapon_slot: Option<u8>,
    /// Host primary weapon stats when the template defines combat capability.
    /// Prefer this over ad-hoc `Weapon::default()` injection at create time.
    pub primary_weapon: Option<Weapon>,
    /// Weapon.ini / Object INI primary weapon template name (resolved via WeaponStore).
    pub primary_weapon_name: Option<String>,
    /// An authored no-flag `WeaponSet` explicitly contained `PRIMARY None`.
    /// This is distinct from a template with no retained WeaponSet at all:
    /// the latter may use legacy host fallback while the former must remain
    /// unarmed until a supported conditional set is selected.
    pub primary_weapon_explicitly_none: bool,
    /// Exact `WeaponSet Conditions = MINE_CLEARING_DETAIL` PRIMARY instance.
    /// It is separate from the ordinary primary so toggling the C++ detail bit
    /// cannot overwrite cooldown/ammo state of a normal combat weapon.
    pub mine_clearing_primary_weapon: Option<Weapon>,
    /// Source Weapon.ini name for the bounded mine-clearing conditional slot.
    pub mine_clearing_primary_weapon_name: Option<String>,
    /// Host secondary weapon stats (Weapon = SECONDARY Name). Optional; no kind fallback.
    pub secondary_weapon: Option<Weapon>,
    /// Weapon.ini / Object INI secondary weapon template name (resolved via WeaponStore).
    pub secondary_weapon_name: Option<String>,
    /// Host tertiary weapon stats (`Weapon = TERTIARY Name`).
    ///
    /// Kept separate from SECONDARY because C++ WeaponSet has three concrete
    /// slots. In particular, Comanche rocket pods must not replace its
    /// anti-tank SECONDARY weapon.
    pub tertiary_weapon: Option<Weapon>,
    /// Weapon.ini / Object INI tertiary weapon template name (resolved via WeaponStore).
    pub tertiary_weapon_name: Option<String>,
    /// C++ `WeaponTemplateSet::m_preferredAgainst` per slot (0=PRIMARY).
    /// Empty means the live chooser falls back to residual damage heuristics.
    pub preferred_against: [Vec<KindOf>; 3],
    /// C++ `WeaponTemplateSet::m_isReloadTimeShared`.
    pub share_weapon_reload_time: bool,
    /// C++ `WeaponTemplateSet::m_autoChooseMask` per slot. Default all-sources.
    pub auto_choose_masks: [u32; 3],
    /// C++ `WeaponTemplateSet::m_isWeaponLockSharedAcrossSets`.
    pub weapon_lock_shared_across_sets: bool,
    /// C++ `WeaponSet` `AutoChooseSources = PRIMARY NONE`.
    ///
    /// The authored PRIMARY still resolves from Weapon.ini when present, but
    /// Object construction must not invent a kind-based `Weapon::default`
    /// after a store miss (Strategy Center artillery starts turret-disabled).
    pub primary_auto_choose_none: bool,
    /// Source-ordered `FireWeaponWhenDamagedBehavior` module data.  This is
    /// retained separately from ordinary WeaponSet slots because C++ creates
    /// up to eight independent PRIMARY `Weapon` instances per module.  Main
    /// does not activate the records until Object snapshot persistence can
    /// carry each mutable Weapon state in C++ Xfer order.
    pub fire_weapon_when_damaged_behaviors:
        Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDamagedMetadata>,
    /// Source-ordered `FireWeaponWhenDeadBehavior` module data.  C++ creates
    /// a fresh ephemeral PRIMARY Weapon for each qualifying death, so these
    /// records retain source gates/references only and add no object snapshot
    /// state by themselves.
    pub fire_weapon_when_dead_behaviors:
        Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadMetadata>,
}

#[derive(Debug, Clone)]
pub struct TemplateVision {
    /// C++ `ThingTemplate::m_visionRange` from Object INI `VisionRange`.
    /// Default 0 = reveal nothing (ThingTemplate.cpp:976).
    pub sight_range: f32,
    /// C++ `ThingTemplate::m_shroudClearingRange`. `-1` means use `sight_range`.
    pub shroud_clearing_range: f32,
    /// C++ `ThingTemplate::m_shroudRevealToAllRange`. `-1` / `<= 0` means none.
    pub shroud_reveal_to_all_range: f32,
    /// C++ `KINDOF_REVEAL_TO_ALL` — full ally-range looker for every player.
    pub reveal_to_all: bool,
    /// C++ `KINDOF_ALWAYS_VISIBLE` — never shrouded (UI feedback objects).
    pub always_visible: bool,
    /// None is a synthesized seed adapter; Some(empty) is authored absence.
    pub radar_upgrade_rules: Option<Vec<crate::game_logic::host_radar::RadarUpgradeRules>>,
    /// Authored RadarUpdate duration in logic frames (C++ parseDurationReal).
    pub radar_extend_frames: Option<u32>,
    /// C++ `ThingTemplate::m_radarPriority` (Object INI `RadarPriority`).
    /// 0=INVALID, 1=NOT_ON_RADAR, 2=STRUCTURE, 3=UNIT, 4=LOCAL_UNIT_ONLY.
    pub radar_priority: u8,
}

#[derive(Debug, Clone)]
pub struct TemplateConstruction {
    pub build_cost: Resources,
    pub build_time: f32,
    /// C++ `ThingTemplate::m_buildable` (`BSTATUS_YES` = 0).
    pub buildable_status: u32,
    pub command_set_name: String,
    /// C++ `ThingTemplate::m_refundValue` from Object INI `RefundValue`.
    /// A zero value means "use BuildCost × GlobalData::SellPercentage";
    /// a non-zero value is an exact sale refund.
    pub refund_value: u16,
    /// C++ `ThingTemplate::m_threatValue` from Object INI `ThreatValue`.
    /// Object::addThreat stamps this, never BuildCost (Object.cpp:4873).
    pub threat_value: u16,
    /// Exact `QueueProductionExitUpdate` or `DefaultProductionExitUpdate`
    /// module.  Missing data never grants a named producer a synthetic Queue
    /// delay, authored exit point, or batch-release policy.
    pub production_exit_metadata: Option<ProductionExitMetadata>,
    /// C++ Object INI `MaxSimultaneousLinkKey`; kept independently because a
    /// link-key object need not expose a player SpecialPowerModule.
    pub max_simultaneous_link_key: Option<String>,
    /// C++ Object INI `MaxSimultaneousOfType` numeric cap. `0` is unlimited
    /// unless `DeterminedBySuperweaponRestriction` overrides via GameLogic.
    pub max_simultaneous_of_type: u16,
    /// Exact `MaxSimultaneousOfType=DeterminedBySuperweaponRestriction`
    /// policy associated with this object template.
    pub max_simultaneous_determined_by_superweapon_restriction: bool,
    /// C++ `ThingTemplate::m_upgradeCameoUpgradeNames` (`UpgradeCameo1..5`).
    pub upgrade_cameo_names: std::sync::Arc<[String; 5]>,
    /// Leftover `ThingTemplate::m_prereqInfo` from Object INI `Prerequisites`.
    /// Template data, not instance state — re-parsed from leftover factory / INI.
    pub production_prerequisites: Vec<game_engine::common::rts::ProductionPrerequisite>,
    /// Names admitted with the prerequisite definitions, never resolved from
    /// another match's factory or science store during a gameplay query.
    pub(crate) prerequisite_definitions: super::build_prerequisites::PrerequisiteDefinitions,
    pub(crate) build_variations: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TemplateDocking {
    /// Authored DockUpdate family.  Never infer this from a template name.
    pub dock_kind: DockKind,
    /// `DockUpdateModuleData::m_numberApproachPositionsData` from the
    /// receiving dock module. `None` means a test-built template with no
    /// authored module; admission always stores the effective C++ value.
    pub dock_number_approach_positions: Option<i32>,
    /// SupplyCenterDockUpdate::m_grantTemporaryStealthFrames.
    pub dock_temporary_stealth_frames: u32,
    /// `SupplyWarehouseDockUpdate::StartingBoxes`, when authored.  `Some(0)`
    /// is meaningful and must remain distinct from no warehouse module.
    pub dock_starting_boxes: Option<i32>,
    /// RepairDockUpdate module duration in real logic frames; absent means no module.
    /// The dock snapshot capsule preserves this immutable receiving definition.
    pub(crate) repair_dock_frames_for_full_heal: Option<f32>,
    /// `SupplyWarehouseDockUpdate::DeleteWhenEmpty`.  It only applies to a
    /// warehouse dock; ordinary resource objects retain their own lifecycle.
    pub dock_delete_when_empty: bool,
    /// Exact `SupplyTruckAIUpdate` module data, when authored.
    pub supply_truck_metadata: Option<SupplyTruckMetadata>,
    /// Exact `ParkingPlaceBehavior` data.  This remains absent when the
    /// source object has no such behavior, even if its KindOf is
    /// `FSAirfield`; physical aircraft landing then fails closed.
    pub parking_place: Option<ParkingPlaceMetadata>,
    /// Exact `FlightDeckBehavior` data.  Absent unless the source object
    /// declares that Behavior; a carrier KindOf never fabricates a deck.
    pub flight_deck: Option<FlightDeckMetadata>,
}

#[derive(Debug, Clone)]
pub struct TemplateAudio {
    /// C++ `SupplyTruckAIUpdateModuleData::m_suppliesDepletedVoice`.
    pub supplies_depleted_voice: String,
    /// Effective VoiceDefect content admitted by this session, not a global factory lookup.
    pub voice_defect: Option<String>,
    /// Immutable per-template fear event admitted by the receiving session.
    pub voice_fear: Option<String>,
    /// Effective receiving SoundPromotedVeteran/Elite/Hero cues; rebound on load.
    pub sound_promoted: [Option<String>; 3],
    /// Exact authored WaveGuideUpdate audio; absent modules have no audio authority.
    pub wave_guide_audio: Option<crate::game_logic::host_wave_guide::WaveGuideAudioMetadata>,
    /// C++ `TTAUDIO_soundMoveStart`.
    pub sound_move_start: Option<Box<str>>,
    /// C++ `TTAUDIO_soundMoveStartDamaged`.
    pub sound_move_start_damaged: Option<Box<str>>,
    /// C++ `TTAUDIO_soundMoveLoop`.
    pub sound_move_loop: Option<Box<str>>,
    /// C++ `TTAUDIO_soundMoveLoopDamaged`.
    pub sound_move_loop_damaged: Option<Box<str>>,
    /// C++ `TTAUDIO_soundAmbient`.
    pub sound_ambient: Option<Box<str>>,
    /// C++ `TTAUDIO_soundAmbientDamaged`.
    pub sound_ambient_damaged: Option<Box<str>>,
    /// C++ `TTAUDIO_soundAmbientReallyDamaged`.
    pub sound_ambient_really_damaged: Option<Box<str>>,
    /// C++ `TTAUDIO_soundAmbientRubble`.
    pub sound_ambient_rubble: Option<Box<str>>,
}

#[derive(Debug, Clone)]
pub struct TemplateTransport {
    /// `RailedTransportContain::Slots`, when that exact contain module is
    /// present.  A railed dock with no contain module never gains synthetic
    /// transport capacity.
    pub railed_transport_slots: Option<usize>,
    /// C++ `RailedTransportAIUpdateModuleData::m_pathPrefixName`.
    /// Empty unless that exact AI module authored `PathPrefixName`.
    pub railed_path_prefix_name: String,
    /// Exact source containment behavior and capacity, parsed from the Object
    /// INI module rather than inferred from VEHICLE, dimensions, or a name.
    pub contain_module: ContainModuleMetadata,
    /// C++ Object INI `TransportSlotCount`: how much capacity this source
    /// consumes when boarding a normal transport.  `None` is intentionally
    /// unproven and fails closed in a player Enter command.
    pub transport_slot_count: Option<usize>,
    /// Exact `GarrisonContain` module capacity.  `None` means this target is
    /// not garrisonable for the C++ capture legality check; `Some(0)` remains
    /// distinct and intentionally fail-closed.
    pub garrison_contain_max: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct TemplateStealth {
    /// Effective authored or inherited `StealthUpdateModuleData`, selected
    /// by the receiving ThingTemplate's ordered module admission.
    pub stealth_update: Option<crate::game_logic::object::StealthUpdateData>,
    /// FX-list and EVA identities authored by the effective StealthUpdate.
    pub stealth_disguise_fx: Option<String>,
    pub stealth_disguise_reveal_fx: Option<String>,
    pub stealth_enemy_detection_eva: Option<String>,
    pub stealth_own_detection_eva: Option<String>,
    /// UpgradeMux trigger rules of every authored `StealthUpgrade` module
    /// (StealthUpgrade.cpp sets CAN_STEALTH when one is satisfied).
    pub stealth_upgrades: Vec<UpgradeMuxTriggers>,
}

#[derive(Debug, Clone)]
pub struct TemplateAi {
    /// Exact `DeployStyleAIUpdate` behavior.  It remains absent unless the
    /// source object actually declares that Behavior; a vehicle name or
    /// `CAN_ATTACK` KindOf never creates deploy authority.
    pub deploy_style_metadata: Option<DeployStyleMetadata>,
    pub(crate) slaved_update_metadata:
        Option<crate::game_logic::host_slave_drones::SlavedUpdateMetadata>,
    /// The template authors `WorkerAIUpdate` as its supply AI module (its
    /// `UpgradedSupplyBoost` is paid while the player has Worker Shoes).
    pub worker_ai_update: bool,
    /// C++ ThingTemplate `EnterGuard` (default FALSE). Guard boards instead of shooting.
    pub enter_guard: bool,
    /// C++ ThingTemplate `HijackGuard` (default FALSE). Guard hijacks enemy vehicles.
    pub hijack_guard: bool,
    /// C++ `AIUpdateModuleData::m_autoAcquireEnemiesWhenIdle` from Object INI.
    pub auto_acquire_enemies_when_idle: u32,
    /// Exact authored module-interface metadata. `None` means unproven
    /// (hand-built rules or an unknown class), not absence. This belongs to
    /// the template; Object snapshots retain only the template identity.
    authored_ai_update_interface: Option<bool>,
    /// C++ `AIUpdateModuleData::m_forbidPlayerCommands` (Spectre gunship).
    pub forbid_player_commands: bool,
    /// C++ `AIUpdateModuleData::m_moodAttackCheckRate`, already converted to logic frames.
    pub mood_attack_check_rate: u32,
}

#[derive(Debug, Clone, Default)]
pub struct TemplateDestruction {
    /// Exact authored StructureToppleUpdate interface. A Structure KindOf or
    /// building name never synthesizes this death animation module.
    pub authored_structure_topple: bool,
    /// Effective immutable module data belongs to the receiving definition
    /// catalog. It is reconstructed from Object INI, never appended to the
    /// historical positional raw Thing/ThingTemplate serde record.
    /// An authored parse error remains an explicit admission rejection.
    pub(crate) structure_topple_definition: Option<
        Result<
            std::sync::Arc<
                crate::game_logic::host_structure_topple::definition::StructureToppleDefinition,
            >,
            String,
        >,
    >,
    /// Exact authored StructureCollapseUpdate interface, independent of name.
    pub authored_structure_collapse: bool,
    /// Exact `VeterancyCrateCollide IsPilot` data.  This remains absent for a
    /// pilot-named template unless its Object INI authors and parses the
    /// corresponding behavior module.
    pub veterancy_crate_collide: Option<VeterancyCrateCollideMetadata>,
    pub(crate) pilot_find_vehicle: Option<PilotFindVehicleMetadata>,
    /// Exact `EjectPilotDie` module data.  Presence records the C++ die
    /// interface for Hijacker behavior; active death spawning separately
    /// rejects unrepresentable filters or OCLs.
    pub eject_pilot_die: Option<EjectPilotDieMetadata>,
    /// Exact HijackerUpdate::ParachuteName; absence never selects a template fallback.
    pub hijacker_parachute_name: Option<String>,
    /// Exact `RebuildHoleExposeDie` module data. Presence, not a GLA/name
    /// heuristic, is the C++ hole-expose authority.
    pub rebuild_hole_expose: Option<RebuildHoleExposeDieMetadata>,
    /// None denotes synthesized content; Some(empty) is authored absence.
    pub authored_instant_death:
        Option<Vec<crate::game_logic::host_instant_death::HostInstantDeathIni>>,
    /// Admitted SlowDeath modules; Some(empty) suppresses synthesized peels.
    pub authored_slow_death: Option<Vec<generals_sim::object::slow_death::HostSlowDeathIni>>,
    /// C++ CreateCrateDieModuleData::m_crateNameList (CrateData names).
    pub create_crate_data: Vec<String>,
    /// C++ `ThingTemplate::m_structureRubbleHeight` (unsigned byte; 0 = GameData default).
    pub structure_rubble_height: u8,
}

#[derive(Debug, Clone)]
pub struct TemplatePowers {
    /// Exact `HackInternetAIUpdate` module data.  This remains absent when a
    /// source unit is merely named like a hacker; active command and income
    /// authority require this typed behavior.
    pub hack_internet_ai_update: Option<HackInternetAIUpdateMetadata>,
    /// Exact paired `SpecialAbility` + `SpecialAbilityUpdate` data for the
    /// Hacker Disable Building channel.  No generic Hacker/template-name
    /// fallback may populate this capability.
    pub hacker_disable_building: Option<HackerDisableBuildingMetadata>,
    /// Authored `SpecialAbilityUpdate` rows for timed/remote C4 / TNT plants.
    pub charge_plant_abilities: Vec<ChargePlantAbilityMetadata>,
    /// Source-ordered SpecialPowerModule interfaces.  This is generic module
    /// identity, not a replacement for the HDB paired-channel metadata above.
    pub special_power_modules: Vec<SpecialPowerModuleMetadata>,
    /// Authored `CashHackSpecialPower` `MoneyAmount` and INI-ordered
    /// `UpgradeMoneyAmount` table (`CashHackSpecialPower.cpp:20-102`).
    pub cash_hack_module: Option<CashHackModuleMetadata>,
    /// Authored `DefectorSpecialPower`'s `SpecialPowerTemplate::DetectionTime`
    /// in logic frames (`DefectorSpecialPower.cpp:104-108`).
    pub defector_detection_frames: Option<u32>,
    /// `SpecialAbilityUpdate::TriggerSound` for leftover steal/disable modules.
    pub leftover_sa_trigger_sound: Option<String>,
    pub special_power_cooldown: f32,
}

#[derive(Debug, Clone)]
pub struct TemplateCapture {
    /// C++ `KINDOF_CAPTURABLE`, retained outside the packed KindOf bank so
    /// capture authorization is data-driven rather than inferred from a
    /// faction/building name.
    pub capturable: bool,
    /// C++ `KINDOF_IMMUNE_TO_CAPTURE`, likewise independent of targetability
    /// and ordinary structure classification.
    pub immune_to_capture: bool,
    /// Exact `SpecialAbility` capture module on this source, if any.
    pub power: CapturePowerKind,
    /// `SpecialAbility::StartsPaused` for the authored capture power.
    pub starts_paused: bool,
    /// `UnpauseSpecialPowerUpgrade::TriggeredBy` for that same capture power.
    pub upgrade_trigger: Option<String>,
    /// `SpecialAbilityUpdate::StartAbilityRange`.  The authority state uses
    /// this rather than a hero/template-name range fallback.
    pub start_ability_range: Option<f32>,
    /// `SpecialAbilityUpdate::UnpackTime` (milliseconds).  Capture cannot
    /// begin preparation until this authored animation phase has elapsed.
    pub unpack_time_ms: Option<u32>,
    /// `SpecialAbilityUpdate::PreparationTime` (milliseconds).  This is the
    /// live channel duration after unpacking, not a click-time delay.
    pub preparation_time_ms: Option<u32>,
    /// Authored SpecialAbilityUpdate::DoCaptureFX.
    pub do_fx: bool,
    /// `SpecialAbilityUpdate::PackTime` (milliseconds).  C++ keeps the
    /// ability active through this post-trigger phase before returning idle.
    pub pack_time_ms: Option<u32>,
    /// `SpecialAbilityUpdate::PackUnpackVariationFactor` for the capture pair.
    pub pack_unpack_variation_factor: f32,
    /// `SpecialAbilityUpdate::UnpackSound` for the capture module.
    pub unpack_sound: Option<String>,
    /// `SpecialAbilityUpdate::PackSound` for the capture module.
    pub pack_sound: Option<String>,
    /// `SpecialAbilityUpdate::TriggerSound` for the capture module.
    pub trigger_sound: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TemplateUpgrades {
    /// The authored `HordeUpdate` module, if any (C++ `getHordeUpdateInterface`).
    pub horde_update: Option<HordeUpdateRules>,
    /// Every authored `ModelConditionUpgrade`, in declaration order.
    pub model_condition_upgrades: Vec<ModelConditionUpgradeRule>,
    /// Every authored `SubObjectsUpgrade`, in declaration order.
    pub sub_objects_upgrades: Vec<SubObjectsUpgradeRule>,
    /// Authored `VeterancyGainCreate` modules (StartingLevel / ScienceRequired).
    pub veterancy_gain_creates: Vec<VeterancyGainCreateMetadata>,
    /// Authored `GrantUpgradeCreate` modules (UpgradeToGrant / ExemptStatus).
    pub grant_upgrade_creates: Vec<GrantUpgradeCreateMetadata>,
}

#[derive(Debug, Clone)]
pub struct TemplateVeterancy {
    /// C++ parity: XP awarded to the killer when this object is destroyed.
    /// Rookie/Regular token; prefer `experience_values` when authored.
    pub experience_value: f32,
    /// C++ `ExperienceValue` 4-int list [Regular, Veteran, Elite, Heroic].
    pub experience_values: [f32; 4],
    /// C++ `SkillPointValue` 4-int list. `-999` (`USE_EXP_VALUE_FOR_SKILL_VALUE`)
    /// falls back to `ExperienceValue` for that level.
    pub skill_point_values: [i32; 4],
    /// C++ `ExperienceRequired` mapped to [Veteran, Elite, Heroic] thresholds.
    /// Defaults to [60, 150, 300] for unparsed templates.
    pub veterancy_xp_thresholds: [f32; 3],
    /// C++ ThingTemplate `IsTrainable` (default FALSE).
    pub is_trainable: bool,
}

#[derive(Debug, Clone, Default)]
pub struct TemplateLocomotion {
    /// Locomotor.ini SET_NORMAL template name (resolved via Common LocomotorStore).
    /// Primary member only; the full SET_* row lives in `locomotor_set_names`.
    pub locomotor_name: Option<String>,
    /// Authored SET_NORMAL (or current SET_*) members in declaration order.
    /// C++ `chooseGoodLocomotorFromCurrentSet` picks one by cell surface.
    pub locomotor_set_names: Vec<String>,
    /// None identifies legacy/catalog-less templates; Some retains authored rows,
    /// including an explicitly empty set, without consulting an ambient catalog.
    pub authored_locomotor_sets:
        Option<Vec<crate::game_logic::host_upgrade_module::AuthoredLocomotorSet>>,
}

#[derive(Debug, Clone)]
pub struct TemplatePhysics {
    /// C++ PhysicsBehaviorModuleData::m_mass from Object INI `Mass`.
    pub physics_mass: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockResistance from `ShockResistance`.
    pub shock_resistance: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxYaw (PhysicsUpdate.cpp:149).
    pub shock_max_yaw: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxPitch (PhysicsUpdate.cpp:150).
    pub shock_max_pitch: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxRoll (PhysicsUpdate.cpp:151).
    pub shock_max_roll: f32,
    /// C++ PhysicsBehaviorModuleData::m_pitchRollYawFactor (default 2.0).
    pub pitch_roll_yaw_factor: f32,
    /// C++ PhysicsBehaviorModuleData friction (per-frame after parseFrictionPerSec).
    pub forward_friction: f32,
    pub lateral_friction: f32,
    pub z_friction: f32,
    pub aerodynamic_friction: f32,
    /// C++ PhysicsBehaviorModuleData::m_centerOfMassOffset.
    pub center_of_mass_offset: f32,
    /// C++ PhysicsBehaviorModuleData::m_allowBouncing.
    pub allow_bouncing: bool,
    /// C++ PhysicsBehaviorModuleData::m_allowCollideForce (default true).
    pub allow_collide_force: bool,
    /// C++ PhysicsBehaviorModuleData::m_killWhenRestingOnGround.
    pub kill_when_resting_on_ground: bool,
    /// Authored height used to resolve the receiving Physics module definition.
    pub min_fall_height_for_damage: Option<f32>,
    /// C++ m_minFallSpeedForDamage after parseHeightToSpeed.
    pub min_fall_speed_for_damage: f32,
    /// C++ PhysicsBehaviorModuleData::m_fallHeightDamageFactor (default 1).
    pub fall_height_damage_factor: f32,
    /// C++ `ThingTemplate::m_crusherLevel` from Object INI `CrusherLevel`.
    /// Default 0 = cannot crush anything (ThingTemplate.cpp:1023).
    pub crusher_level: u8,
    /// C++ `ThingTemplate::m_crushableLevel` from Object INI `CrushableLevel`.
    /// Default 255 = cannot be crushed (ThingTemplate.cpp:1024).
    pub crushable_level: u8,
}

#[derive(Debug, Clone)]
pub struct TemplateGeometry {
    /// C++ `ThingTemplate::m_fenceWidth` from Object INI `FenceWidth`.
    pub fence_width: f32,
    /// C++ `ThingTemplate::m_fenceXOffset` from Object INI `FenceXOffset`.
    pub fence_x_offset: f32,
    /// C++ `ThingTemplate::m_geometryInfo` from Object INI Geometry*.
    pub geometry_info: HostGeometryInfo,
}
