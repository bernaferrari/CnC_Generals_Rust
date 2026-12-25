use super::*;
use generals_sim::crate_pickup::power_plant_sabotage::PowerPlantSabotageRule;
use std::sync::Arc;

mod core_methods;
mod draw_models;
mod receiving_client;
mod roles;
mod rules;
mod weapons;

pub(crate) use draw_models::ReceivingDrawModels;
pub(crate) use receiving_client::ReceivingClientTemplate;
pub(crate) use roles::Role;
pub(crate) use rules::{BodyKind, LegacyTemplateTraits};
pub use rules::{
    HordeUpdateRules, ModelConditionUpgradeRule, SubObjectsUpgradeRule, UpgradeMuxTriggers,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThingTemplate {
    pub name: String,
    #[serde(skip)]
    legacy_traits: std::sync::OnceLock<LegacyTemplateTraits>,
    #[serde(skip)]
    roles: roles::Roles,
    /// Material and size classified once from the template name. Contacts,
    /// debris and surface responses read properties, never names.
    #[serde(skip)]
    physical_class: std::sync::OnceLock<(generals_sim::material::Material, generals_sim::material::SizeClass)>,
    pub display_name: String,
    pub kind_of: crate::game_logic::KindOfSet,
    /// C++ PartitionData::attachToObject excludes authored W3DDefaultDraw.
    #[serde(default)]
    pub(crate) default_draw_without_fog_memory: bool,
    /// Precomputed at admission: true iff any DrawModule authors ParticleSysBone.
    #[serde(skip)]
    pub(crate) has_particle_sys_bones: bool,
    /// Precomputed at admission: true iff a zero-condition (default) DrawModule
    /// condition state authors any ParticleSysBone.
    #[serde(skip)]
    pub(crate) has_default_particle_sys_bones: bool,
    /// OR of condition-bit masks of every particle-bearing draw state;
    /// `(model_condition_bits & mask) == 0` proves no ParticleSysBone state
    /// can be selected. `u128::MAX` when any parse/default case is ambiguous.
    #[serde(skip)]
    pub(crate) particle_sys_bone_condition_mask: u128,
    /// Precomputed at admission: true iff any DrawModule authors an origin-bound
    /// (`NONE` or empty bone name) ParticleSysBone that can emit without bone pose data.
    #[serde(skip)]
    pub(crate) has_origin_particle_sys_bones: bool,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, avoiding per-frame `ThingFactory` lookups in `missile_launcher_ini`.
    #[serde(skip)]
    pub(crate) has_missile_launcher_behavior: Option<bool>,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, indicating whether any `PointDefenseLaserUpdate` behavior is authored.
    #[serde(skip)]
    pub(crate) has_point_defense_laser: Option<bool>,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, indicating whether any `PropagandaTowerBehavior` is authored.
    #[serde(skip)]
    pub(crate) has_propaganda_tower_behavior: Option<bool>,
    /// Precomputed at admission for `receiving_object_definition` templates:
    /// unconditional bits for `GameLogic::object_activity`.
    #[serde(skip)]
    pub(crate) static_frame_mask: Option<u64>,
    /// Precomputed at admission for `receiving_object_definition` templates:
    /// liveness-gated bits (`3`, `23`, `24`, `25`) for `GameLogic::object_activity`.
    #[serde(skip)]
    pub(crate) static_live_frame_mask: u64,
    /// Precomputed at admission: whether this template's name matches
    /// `is_bridge_span_template`.
    #[serde(skip)]
    pub(crate) is_bridge_span_name: Option<bool>,
    /// Precomputed at admission: whether this template's name matches the
    /// legacy `is_mobile()` name fallback (`dozer`/`worker`/`construction`).
    #[serde(skip)]
    pub(crate) is_mobile_name_fallback: Option<bool>,
    /// Effective immutable client module data; rebound from receiving content.
    /// Not serialized into the historical positional template wire format.
    #[serde(skip)]
    pub(crate) client_module_declarations: Option<Box<[crate::assets::ClientModuleDeclaration]>>,
    /// Complete effective source retained for receiving map overrides and rebind.
    #[serde(skip)]
    pub(crate) receiving_object_definition: Option<std::sync::Arc<crate::assets::ObjectDefinition>>,
    /// Turret configuration supplied with this template's effective definition.
    #[serde(skip)]
    pub(crate) turret_spawn_definition: Option<Box<crate::game_logic::object::TurretSpawnSpec>>,
    #[serde(skip)]
    pub(crate) receiving_client_template: Option<ReceivingClientTemplate>,
    /// SabotagePowerPlantCrateCollide rules in the template's behavior order.
    #[serde(skip)]
    pub(crate) power_plant_sabotage_rules: Box<[PowerPlantSabotageRule]>,
    /// Immutable transition-effect content rebound from the receiving catalog.
    #[serde(skip)]
    pub(crate) transition_damage_definition:
        Option<std::sync::Arc<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxData>>,
    #[serde(skip)]
    pub(crate) native_die_declarations:
        Option<Box<[crate::game_logic::native_die_definition::NativeDieDeclaration]>>,
    pub max_health: f32,
    /// Rebound from receiving content or validated saved module identity.
    /// Preserve the historical positional ThingTemplate serialization.
    #[serde(skip)]
    pub(crate) body_kind: Option<BodyKind>,
    /// C++ HighlanderBody is selected only by the authored Body module.
    #[serde(skip)]
    pub(crate) highlander_body: bool,
    /// Ordered receiving definitions; Some(empty) suppresses name inference.
    #[serde(skip)]
    pub(crate) native_lifecycle_definitions:
        Option<Box<[crate::game_logic::native_lifecycle_definition::NativeLifecycleDefinition]>>,
    #[serde(skip)]
    pub(crate) native_lifecycle_error: Option<String>,
    /// Immutable authored ActiveBody InitialHealth, bound before factory callbacks.
    /// Rebuild from receiving content; never change the historical template wire layout.
    #[serde(skip)]
    pub(crate) body_initial_health: Option<f32>,
    #[serde(skip)]
    pub(crate) body_definition_error: Option<String>,
    #[serde(skip)]
    pub(crate) selected_weapon_sets:
        Option<crate::game_logic::object::selected_weapon_set::BoundWeaponSets>,
    #[serde(skip)]
    pub(crate) mine_weapon_set_names: Option<[Option<String>; 3]>,
    #[serde(skip)]
    pub(crate) mine_weapon_set_shared: bool,
    pub armor: f32,
    /// C++ `ThingTemplate::m_visionRange` from Object INI `VisionRange`.
    /// Default 0 = reveal nothing (ThingTemplate.cpp:976).
    #[serde(default)]
    pub sight_range: f32,
    /// C++ `ThingTemplate::m_shroudClearingRange`. `-1` means use `sight_range`.
    #[serde(default = "default_template_shroud_clearing_range")]
    pub shroud_clearing_range: f32,
    /// C++ `ThingTemplate::m_shroudRevealToAllRange`. `-1` / `<= 0` means none.
    #[serde(default = "default_template_shroud_reveal_to_all_range")]
    pub shroud_reveal_to_all_range: f32,
    /// C++ `KINDOF_REVEAL_TO_ALL` — full ally-range looker for every player.
    #[serde(default)]
    pub reveal_to_all: bool,
    /// C++ `KINDOF_ALWAYS_VISIBLE` — never shrouded (UI feedback objects).
    #[serde(default)]
    pub always_visible: bool,
    pub build_cost: Resources,
    pub build_time: f32,
    /// C++ `ThingTemplate::m_buildable` (`BSTATUS_YES` = 0).
    #[serde(default)]
    pub buildable_status: u32,
    pub command_set_name: String,
    /// C++ `ThingTemplate::m_refundValue` from Object INI `RefundValue`.
    /// A zero value means "use BuildCost × GlobalData::SellPercentage";
    /// a non-zero value is an exact sale refund.
    #[serde(default)]
    pub refund_value: u16,
    /// C++ `ThingTemplate::m_threatValue` from Object INI `ThreatValue`.
    /// Object::addThreat stamps this, never BuildCost (Object.cpp:4873).
    #[serde(default)]
    pub threat_value: u16,
    pub model_name: Option<String>,
    /// Receiving effective content has resolved model presence, including an
    /// authored absence. Rebound on admission; never extends positional saves.
    #[serde(skip)]
    authored_draw_modules: Option<std::sync::Arc<ReceivingDrawModels>>,
    pub texture_name: Option<String>,
    /// C++ `ThingTemplate::m_assetScale` from Object INI `Scale`.
    #[serde(default = "default_asset_scale")]
    pub asset_scale: f32,
    /// Authored DockUpdate family.  Never infer this from a template name.
    #[serde(default)]
    pub dock_kind: DockKind,
    /// `DockUpdateModuleData::m_numberApproachPositionsData` from the
    /// receiving dock module. `None` means a test-built template with no
    /// authored module; admission always stores the effective C++ value.
    #[serde(default)]
    pub dock_number_approach_positions: Option<i32>,
    /// SupplyCenterDockUpdate::m_grantTemporaryStealthFrames.
    pub dock_temporary_stealth_frames: u32,
    /// `SupplyWarehouseDockUpdate::StartingBoxes`, when authored.  `Some(0)`
    /// is meaningful and must remain distinct from no warehouse module.
    #[serde(default)]
    pub dock_starting_boxes: Option<i32>,
    /// RepairDockUpdate module duration in real logic frames; absent means no module.
    /// The dock snapshot capsule preserves this immutable receiving definition.
    #[serde(skip)]
    pub(crate) repair_dock_frames_for_full_heal: Option<f32>,
    /// `SupplyWarehouseDockUpdate::DeleteWhenEmpty`.  It only applies to a
    /// warehouse dock; ordinary resource objects retain their own lifecycle.
    #[serde(default)]
    pub dock_delete_when_empty: bool,
    /// Exact `SupplyTruckAIUpdate` module data, when authored.
    #[serde(default)]
    pub supply_truck_metadata: Option<SupplyTruckMetadata>,
    /// C++ `SupplyTruckAIUpdateModuleData::m_suppliesDepletedVoice`.
    #[serde(default)]
    pub supplies_depleted_voice: String,
    /// Effective VoiceDefect content admitted by this session, not a global factory lookup.
    #[serde(skip)]
    pub voice_defect: Option<String>,
    /// Immutable per-template fear event admitted by the receiving session.
    #[serde(skip)]
    pub voice_fear: Option<String>,
    /// Effective receiving SoundPromotedVeteran/Elite/Hero cues; rebound on load.
    #[serde(skip)]
    pub sound_promoted: [Option<String>; 3],

    /// `RailedTransportContain::Slots`, when that exact contain module is
    /// present.  A railed dock with no contain module never gains synthetic
    /// transport capacity.
    #[serde(default)]
    pub railed_transport_slots: Option<usize>,
    /// C++ `RailedTransportAIUpdateModuleData::m_pathPrefixName`.
    /// Empty unless that exact AI module authored `PathPrefixName`.
    #[serde(default)]
    pub railed_path_prefix_name: String,

    /// Exact source containment behavior and capacity, parsed from the Object
    /// INI module rather than inferred from VEHICLE, dimensions, or a name.
    #[serde(default)]
    pub contain_module: ContainModuleMetadata,
    /// Effective authored or inherited `StealthUpdateModuleData`, selected
    /// by the receiving ThingTemplate's ordered module admission.
    #[serde(default)]
    pub stealth_update: Option<crate::game_logic::object::StealthUpdateData>,
    /// FX-list and EVA identities authored by the effective StealthUpdate.
    #[serde(default)]
    pub stealth_disguise_fx: Option<String>,
    #[serde(default)]
    pub stealth_disguise_reveal_fx: Option<String>,
    #[serde(default)]
    pub stealth_enemy_detection_eva: Option<String>,
    #[serde(default)]
    pub stealth_own_detection_eva: Option<String>,
    /// Exact `ParkingPlaceBehavior` data.  This remains absent when the
    /// source object has no such behavior, even if its KindOf is
    /// `FSAirfield`; physical aircraft landing then fails closed.
    #[serde(default)]
    pub parking_place: Option<ParkingPlaceMetadata>,
    /// Exact `FlightDeckBehavior` data.  Absent unless the source object
    /// declares that Behavior; a carrier KindOf never fabricates a deck.
    #[serde(default)]
    pub flight_deck: Option<FlightDeckMetadata>,
    /// Exact `DeployStyleAIUpdate` behavior.  It remains absent unless the
    /// source object actually declares that Behavior; a vehicle name or
    /// `CAN_ATTACK` KindOf never creates deploy authority.
    #[serde(default)]
    pub deploy_style_metadata: Option<DeployStyleMetadata>,
    #[serde(default)]
    pub(crate) slaved_update_metadata:
        Option<crate::game_logic::host_slave_drones::SlavedUpdateMetadata>,
    /// Exact `QueueProductionExitUpdate` or `DefaultProductionExitUpdate`
    /// module.  Missing data never grants a named producer a synthetic Queue
    /// delay, authored exit point, or batch-release policy.
    #[serde(default)]
    pub production_exit_metadata: Option<ProductionExitMetadata>,
    /// Exact authored StructureToppleUpdate interface. A Structure KindOf or
    /// building name never synthesizes this death animation module.
    #[serde(default)]
    pub authored_structure_topple: bool,
    /// Effective immutable module data belongs to the receiving definition
    /// catalog. It is reconstructed from Object INI, never appended to the
    /// historical positional raw Thing/ThingTemplate serde record.
    /// An authored parse error remains an explicit admission rejection.
    #[serde(skip)]
    pub(crate) structure_topple_definition: Option<
        Result<
            std::sync::Arc<
                crate::game_logic::host_structure_topple::definition::StructureToppleDefinition,
            >,
            String,
        >,
    >,
    /// Exact authored WaveGuideUpdate audio; absent modules have no audio authority.
    #[serde(default)]
    pub wave_guide_audio: Option<crate::game_logic::host_wave_guide::WaveGuideAudioMetadata>,
    /// Exact authored StructureCollapseUpdate interface, independent of name.
    #[serde(default)]
    pub authored_structure_collapse: bool,
    /// Exact `VeterancyCrateCollide IsPilot` data.  This remains absent for a
    /// pilot-named template unless its Object INI authors and parses the
    /// corresponding behavior module.
    #[serde(default)]
    pub veterancy_crate_collide: Option<VeterancyCrateCollideMetadata>,
    #[serde(default)]
    pub(crate) pilot_find_vehicle: Option<PilotFindVehicleMetadata>,
    /// Exact `EjectPilotDie` module data.  Presence records the C++ die
    /// interface for Hijacker behavior; active death spawning separately
    /// rejects unrepresentable filters or OCLs.
    #[serde(default)]
    pub eject_pilot_die: Option<EjectPilotDieMetadata>,
    /// Exact HijackerUpdate::ParachuteName; absence never selects a template fallback.
    #[serde(default)]
    pub hijacker_parachute_name: Option<String>,
    /// Exact `RebuildHoleExposeDie` module data. Presence, not a GLA/name
    /// heuristic, is the C++ hole-expose authority.
    #[serde(default)]
    pub rebuild_hole_expose: Option<RebuildHoleExposeDieMetadata>,
    /// Exact `HackInternetAIUpdate` module data.  This remains absent when a
    /// source unit is merely named like a hacker; active command and income
    /// authority require this typed behavior.
    #[serde(default)]
    pub hack_internet_ai_update: Option<HackInternetAIUpdateMetadata>,
    /// Exact paired `SpecialAbility` + `SpecialAbilityUpdate` data for the
    /// Hacker Disable Building channel.  No generic Hacker/template-name
    /// fallback may populate this capability.
    #[serde(default)]
    pub hacker_disable_building: Option<HackerDisableBuildingMetadata>,
    /// Authored `SpecialAbilityUpdate` rows for timed/remote C4 / TNT plants.
    #[serde(default)]
    pub charge_plant_abilities: Vec<ChargePlantAbilityMetadata>,

    /// Source-ordered SpecialPowerModule interfaces.  This is generic module
    /// identity, not a replacement for the HDB paired-channel metadata above.
    #[serde(default)]
    pub special_power_modules: Vec<SpecialPowerModuleMetadata>,
    /// Authored `CashHackSpecialPower` `MoneyAmount` and INI-ordered
    /// `UpgradeMoneyAmount` table (`CashHackSpecialPower.cpp:20-102`).
    #[serde(default)]
    pub cash_hack_module: Option<CashHackModuleMetadata>,
    /// Authored `DefectorSpecialPower`'s `SpecialPowerTemplate::DetectionTime`
    /// in logic frames (`DefectorSpecialPower.cpp:104-108`).
    #[serde(default)]
    pub defector_detection_frames: Option<u32>,
    /// Effective C++ Object INI `EnergyProduction` for receiving content,
    /// including the inherited or built-in default. Detached templates may
    /// leave this unset for the older building compatibility path.
    #[serde(default)]
    pub energy_production: Option<i32>,
    /// C++ Object INI `MaxSimultaneousLinkKey`; kept independently because a
    /// link-key object need not expose a player SpecialPowerModule.
    #[serde(default)]
    pub max_simultaneous_link_key: Option<String>,
    /// C++ Object INI `MaxSimultaneousOfType` numeric cap. `0` is unlimited
    /// unless `DeterminedBySuperweaponRestriction` overrides via GameLogic.
    #[serde(default)]
    pub max_simultaneous_of_type: u16,
    /// Exact `MaxSimultaneousOfType=DeterminedBySuperweaponRestriction`
    /// policy associated with this object template.
    #[serde(default)]
    pub max_simultaneous_determined_by_superweapon_restriction: bool,
    /// C++ Object INI `EnergyBonus`.  `None` is its constructor default of
    /// zero; a valid OverchargeBehavior therefore remains player-toggleable
    /// with no power delta.  The parser rejects a malformed *present* field
    /// before exposing the behavior as authority.
    #[serde(default)]
    pub energy_bonus: Option<i32>,
    /// Exact `OverchargeBehavior` data.  A missing or malformed behavior
    /// never receives a player-facing toggle merely because it is a China
    /// plant or has a PowerPlant KindOf.
    #[serde(default)]
    pub overcharge_behavior: Option<OverchargeBehaviorMetadata>,
    /// Exact `PowerPlantUpdate` data for visual rod state.  Its absence does
    /// not prevent an otherwise valid OverchargeBehavior from adding power.
    #[serde(default)]
    pub power_plant_update: Option<PowerPlantUpdateMetadata>,
    /// C++ Object INI `TransportSlotCount`: how much capacity this source
    /// consumes when boarding a normal transport.  `None` is intentionally
    /// unproven and fails closed in a player Enter command.
    #[serde(default)]
    pub transport_slot_count: Option<usize>,
    /// C++ `KINDOF_CAPTURABLE`, retained outside the packed KindOf bank so
    /// capture authorization is data-driven rather than inferred from a
    /// faction/building name.
    #[serde(default)]
    pub capturable: bool,
    /// C++ `KINDOF_IMMUNE_TO_CAPTURE`, likewise independent of targetability
    /// and ordinary structure classification.
    #[serde(default)]
    pub immune_to_capture: bool,
    /// Exact `GarrisonContain` module capacity.  `None` means this target is
    /// not garrisonable for the C++ capture legality check; `Some(0)` remains
    /// distinct and intentionally fail-closed.
    #[serde(default)]
    pub garrison_contain_max: Option<usize>,
    /// Exact `SpecialAbility` capture module on this source, if any.
    #[serde(default)]
    pub capture_power: CapturePowerKind,
    /// `SpecialAbility::StartsPaused` for the authored capture power.
    #[serde(default)]
    pub capture_starts_paused: bool,
    /// `UnpauseSpecialPowerUpgrade::TriggeredBy` for that same capture power.
    #[serde(default)]
    pub capture_upgrade_trigger: Option<String>,
    /// The template authors `WorkerAIUpdate` as its supply AI module (its
    /// `UpgradedSupplyBoost` is paid while the player has Worker Shoes).
    #[serde(default)]
    pub worker_ai_update: bool,
    /// UpgradeMux trigger rules of every authored `StealthUpgrade` module
    /// (StealthUpgrade.cpp sets CAN_STEALTH when one is satisfied).
    #[serde(default)]
    pub stealth_upgrades: Vec<UpgradeMuxTriggers>,
    /// The authored `HordeUpdate` module, if any (C++ `getHordeUpdateInterface`).
    #[serde(default)]
    pub horde_update: Option<HordeUpdateRules>,
    /// Every authored `ModelConditionUpgrade`, in declaration order.
    #[serde(default)]
    pub model_condition_upgrades: Vec<ModelConditionUpgradeRule>,
    /// Every authored `SubObjectsUpgrade`, in declaration order.
    #[serde(default)]
    pub sub_objects_upgrades: Vec<SubObjectsUpgradeRule>,
    /// `SpecialAbilityUpdate::StartAbilityRange`.  The authority state uses
    /// this rather than a hero/template-name range fallback.
    #[serde(default)]
    pub capture_start_ability_range: Option<f32>,
    /// `SpecialAbilityUpdate::UnpackTime` (milliseconds).  Capture cannot
    /// begin preparation until this authored animation phase has elapsed.
    #[serde(default)]
    pub capture_unpack_time_ms: Option<u32>,
    /// `SpecialAbilityUpdate::PreparationTime` (milliseconds).  This is the
    /// live channel duration after unpacking, not a click-time delay.
    #[serde(default)]
    pub capture_preparation_time_ms: Option<u32>,
    /// Authored SpecialAbilityUpdate::DoCaptureFX.
    #[serde(default)]
    pub capture_do_fx: bool,
    /// `SpecialAbilityUpdate::PackTime` (milliseconds).  C++ keeps the
    /// ability active through this post-trigger phase before returning idle.
    #[serde(default)]
    pub capture_pack_time_ms: Option<u32>,
    /// `SpecialAbilityUpdate::PackUnpackVariationFactor` for the capture pair.
    #[serde(default)]
    pub capture_pack_unpack_variation_factor: f32,
    /// `SpecialAbilityUpdate::UnpackSound` for the capture module.
    #[serde(default)]
    pub capture_unpack_sound: Option<String>,
    /// `SpecialAbilityUpdate::PackSound` for the capture module.
    #[serde(default)]
    pub capture_pack_sound: Option<String>,
    /// `SpecialAbilityUpdate::TriggerSound` for the capture module.
    #[serde(default)]
    pub capture_trigger_sound: Option<String>,
    /// `SpecialAbilityUpdate::TriggerSound` for leftover steal/disable modules.
    #[serde(default)]
    pub leftover_sa_trigger_sound: Option<String>,

    pub special_power_cooldown: f32,
    /// C++ parity: XP awarded to the killer when this object is destroyed.
    /// Rookie/Regular token; prefer `experience_values` when authored.
    pub experience_value: f32,
    /// C++ `ExperienceValue` 4-int list [Regular, Veteran, Elite, Heroic].
    #[serde(default)]
    pub experience_values: [f32; 4],
    /// C++ `SkillPointValue` 4-int list. `-999` (`USE_EXP_VALUE_FOR_SKILL_VALUE`)
    /// falls back to `ExperienceValue` for that level.
    #[serde(default = "default_template_skill_point_values")]
    pub skill_point_values: [i32; 4],
    /// C++ `ExperienceRequired` mapped to [Veteran, Elite, Heroic] thresholds.
    /// Defaults to [60, 150, 300] for unparsed templates.
    pub veterancy_xp_thresholds: [f32; 3],
    /// C++ ThingTemplate `IsTrainable` (default FALSE).
    #[serde(default)]
    pub is_trainable: bool,
    /// C++ ThingTemplate `EnterGuard` (default FALSE). Guard boards instead of shooting.
    #[serde(default)]
    pub enter_guard: bool,
    /// C++ ThingTemplate `HijackGuard` (default FALSE). Guard hijacks enemy vehicles.
    #[serde(default)]
    pub hijack_guard: bool,
    /// Authored `VeterancyGainCreate` modules (StartingLevel / ScienceRequired).
    #[serde(default)]
    pub veterancy_gain_creates: Vec<VeterancyGainCreateMetadata>,
    /// None is a synthesized seed adapter; Some(empty) is authored absence.
    #[serde(default)]
    pub radar_upgrade_rules: Option<Vec<crate::game_logic::host_radar::RadarUpgradeRules>>,
    /// Authored RadarUpdate duration in logic frames (C++ parseDurationReal).
    #[serde(default)]
    pub radar_extend_frames: Option<u32>,
    /// None denotes synthesized content; Some(empty) is authored absence.
    #[serde(default)]
    pub authored_instant_death:
        Option<Vec<crate::game_logic::host_instant_death::HostInstantDeathIni>>,
    /// Admitted SlowDeath modules; Some(empty) suppresses synthesized peels.
    #[serde(default)]
    pub authored_slow_death: Option<Vec<generals_sim::object::slow_death::HostSlowDeathIni>>,
    /// Authored `GrantUpgradeCreate` modules (UpgradeToGrant / ExemptStatus).
    #[serde(default)]
    pub grant_upgrade_creates: Vec<GrantUpgradeCreateMetadata>,
    /// Authored `LockWeaponCreate` slot (PRIMARY=0, SECONDARY=1, TERTIARY=2).
    #[serde(default)]
    pub lock_weapon_slot: Option<u8>,
    /// Authored `PreorderCreate` module presence (not a template-name heuristic).
    #[serde(default)]
    pub has_preorder_create: bool,
    /// Authored `SpecialPowerCreate` module presence.
    #[serde(default)]
    pub has_special_power_create: bool,
    /// Authored `SupplyCenterCreate` module presence.
    #[serde(default)]
    pub has_supply_center_create: bool,
    /// Authored `SupplyWarehouseCreate` module presence.
    #[serde(default)]
    pub has_supply_warehouse_create: bool,
    /// Host primary weapon stats when the template defines combat capability.
    /// Prefer this over ad-hoc `Weapon::default()` injection at create time.
    pub primary_weapon: Option<Weapon>,
    /// Weapon.ini / Object INI primary weapon template name (resolved via WeaponStore).
    pub primary_weapon_name: Option<String>,
    /// An authored no-flag `WeaponSet` explicitly contained `PRIMARY None`.
    /// This is distinct from a template with no retained WeaponSet at all:
    /// the latter may use legacy host fallback while the former must remain
    /// unarmed until a supported conditional set is selected.
    #[serde(default)]
    pub primary_weapon_explicitly_none: bool,
    /// Exact `WeaponSet Conditions = MINE_CLEARING_DETAIL` PRIMARY instance.
    /// It is separate from the ordinary primary so toggling the C++ detail bit
    /// cannot overwrite cooldown/ammo state of a normal combat weapon.
    #[serde(default)]
    pub mine_clearing_primary_weapon: Option<Weapon>,
    /// Source Weapon.ini name for the bounded mine-clearing conditional slot.
    #[serde(default)]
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
    #[serde(default)]
    pub tertiary_weapon: Option<Weapon>,
    /// Weapon.ini / Object INI tertiary weapon template name (resolved via WeaponStore).
    #[serde(default)]
    pub tertiary_weapon_name: Option<String>,
    /// C++ `WeaponTemplateSet::m_preferredAgainst` per slot (0=PRIMARY).
    /// Empty means the live chooser falls back to residual damage heuristics.
    #[serde(default)]
    pub preferred_against: [Vec<KindOf>; 3],
    /// C++ `WeaponTemplateSet::m_isReloadTimeShared`.
    #[serde(default)]
    pub share_weapon_reload_time: bool,
    /// C++ `WeaponTemplateSet::m_autoChooseMask` per slot. Default all-sources.
    #[serde(default = "default_auto_choose_masks")]
    pub auto_choose_masks: [u32; 3],
    /// C++ `WeaponTemplateSet::m_isWeaponLockSharedAcrossSets`.
    #[serde(default)]
    pub weapon_lock_shared_across_sets: bool,
    /// C++ `WeaponSet` `AutoChooseSources = PRIMARY NONE`.
    ///
    /// The authored PRIMARY still resolves from Weapon.ini when present, but
    /// Object construction must not invent a kind-based `Weapon::default`
    /// after a store miss (Strategy Center artillery starts turret-disabled).
    #[serde(default)]
    pub primary_auto_choose_none: bool,
    /// Source-ordered `FireWeaponWhenDamagedBehavior` module data.  This is
    /// retained separately from ordinary WeaponSet slots because C++ creates
    /// up to eight independent PRIMARY `Weapon` instances per module.  Main
    /// does not activate the records until Object snapshot persistence can
    /// carry each mutable Weapon state in C++ Xfer order.
    #[serde(default)]
    pub fire_weapon_when_damaged_behaviors:
        Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDamagedMetadata>,
    /// Source-ordered `FireWeaponWhenDeadBehavior` module data.  C++ creates
    /// a fresh ephemeral PRIMARY Weapon for each qualifying death, so these
    /// records retain source gates/references only and add no object snapshot
    /// state by themselves.
    #[serde(default)]
    pub fire_weapon_when_dead_behaviors:
        Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadMetadata>,
    /// Locomotor.ini SET_NORMAL template name (resolved via Common LocomotorStore).
    /// Primary member only; the full SET_* row lives in `locomotor_set_names`.
    pub locomotor_name: Option<String>,
    /// Authored SET_NORMAL (or current SET_*) members in declaration order.
    /// C++ `chooseGoodLocomotorFromCurrentSet` picks one by cell surface.
    #[serde(default)]
    pub locomotor_set_names: Vec<String>,
    /// None identifies legacy/catalog-less templates; Some retains authored rows,
    /// including an explicitly empty set, without consulting an ambient catalog.
    #[serde(default)]
    pub authored_locomotor_sets:
        Option<Vec<crate::game_logic::host_upgrade_module_residuals::AuthoredLocomotorSet>>,
    /// C++ CreateCrateDieModuleData::m_crateNameList residual (CrateData names).
    #[serde(default)]
    pub create_crate_data: Vec<String>,
    /// C++ `ThingTemplate::m_armorTemplateSets` from Object INI `ArmorSet`.
    #[serde(default)]
    pub armor_sets: Vec<HostArmorSet>,
    /// Receiving immutable Armor.ini definitions, rebound after historical Xfer.
    #[serde(skip)]
    pub(crate) armor_definitions:
        Option<std::sync::Arc<generals_sim::armor::ArmorDefinitions>>,
    /// C++ `ActiveBodyModuleData::m_subdualDamageCap`. Default 0 = immune.
    #[serde(default)]
    pub subdual_damage_cap: f32,
    /// C++ `SubdualDamageHealRate` converted to logic frames.
    #[serde(default)]
    pub subdual_heal_rate_frames: u32,
    /// C++ `SubdualDamageHealAmount`.
    #[serde(default)]
    pub subdual_heal_amount: f32,
    /// C++ PhysicsBehaviorModuleData::m_mass from Object INI `Mass`.
    #[serde(default = "default_template_physics_mass")]
    pub physics_mass: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockResistance from `ShockResistance`.
    #[serde(default)]
    pub shock_resistance: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxYaw (PhysicsUpdate.cpp:149).
    #[serde(default = "default_template_shock_max_yaw")]
    pub shock_max_yaw: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxPitch (PhysicsUpdate.cpp:150).
    #[serde(default = "default_template_shock_max_pitch")]
    pub shock_max_pitch: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxRoll (PhysicsUpdate.cpp:151).
    #[serde(default = "default_template_shock_max_roll")]
    pub shock_max_roll: f32,
    /// C++ PhysicsBehaviorModuleData::m_pitchRollYawFactor (default 2.0).
    #[serde(default = "default_template_pitch_roll_yaw_factor")]
    pub pitch_roll_yaw_factor: f32,
    /// C++ PhysicsBehaviorModuleData friction (per-frame after parseFrictionPerSec).
    #[serde(default = "default_template_forward_friction")]
    pub forward_friction: f32,
    #[serde(default = "default_template_lateral_friction")]
    pub lateral_friction: f32,
    #[serde(default = "default_template_z_friction")]
    pub z_friction: f32,
    #[serde(default)]
    pub aerodynamic_friction: f32,
    /// C++ PhysicsBehaviorModuleData::m_centerOfMassOffset.
    #[serde(default)]
    pub center_of_mass_offset: f32,
    /// C++ PhysicsBehaviorModuleData::m_allowBouncing.
    #[serde(default)]
    pub allow_bouncing: bool,
    /// C++ PhysicsBehaviorModuleData::m_allowCollideForce (default true).
    #[serde(default = "default_template_allow_collide_force")]
    pub allow_collide_force: bool,
    /// C++ PhysicsBehaviorModuleData::m_killWhenRestingOnGround.
    #[serde(default)]
    pub kill_when_resting_on_ground: bool,
    /// Authored height used to resolve the receiving Physics module definition.
    #[serde(skip, default = "default_template_min_fall_height")]
    pub min_fall_height_for_damage: Option<f32>,
    /// C++ m_minFallSpeedForDamage after parseHeightToSpeed.
    #[serde(default = "default_template_min_fall_speed")]
    pub min_fall_speed_for_damage: f32,
    /// C++ PhysicsBehaviorModuleData::m_fallHeightDamageFactor (default 1).
    #[serde(default = "default_template_fall_height_damage_factor")]
    pub fall_height_damage_factor: f32,
    /// C++ `ThingTemplate::m_crusherLevel` from Object INI `CrusherLevel`.
    /// Default 0 = cannot crush anything (ThingTemplate.cpp:1023).
    #[serde(default)]
    pub crusher_level: u8,
    /// C++ `ThingTemplate::m_crushableLevel` from Object INI `CrushableLevel`.
    /// Default 255 = cannot be crushed (ThingTemplate.cpp:1024).
    #[serde(default = "default_template_crushable_level")]
    pub crushable_level: u8,
    /// C++ `ThingTemplate::m_fenceWidth` from Object INI `FenceWidth`.
    #[serde(default)]
    pub fence_width: f32,
    /// C++ `ThingTemplate::m_fenceXOffset` from Object INI `FenceXOffset`.
    #[serde(default)]
    pub fence_x_offset: f32,
    /// C++ `ThingTemplate::m_shadowSizeX` (Object INI `ShadowSizeX`).
    #[serde(default)]
    pub shadow_size_x: f32,
    /// C++ `ThingTemplate::m_shadowSizeY` (Object INI `ShadowSizeY`).
    #[serde(default)]
    pub shadow_size_y: f32,
    /// C++ `ThingTemplate::m_shadowType` (Object INI `Shadow` bitstring).
    #[serde(default)]
    pub shadow_type: u32,
    /// C++ `ThingTemplate::m_shadowOffsetX` (Object INI `ShadowOffsetX`).
    #[serde(default)]
    pub shadow_offset_x: f32,
    /// C++ `ThingTemplate::m_shadowOffsetY` (Object INI `ShadowOffsetY`).
    #[serde(default)]
    pub shadow_offset_y: f32,
    /// C++ `ThingTemplate::m_shadowTextureName` (Object INI `ShadowTexture`).
    #[serde(default)]
    pub shadow_texture: Option<String>,

    /// C++ `ThingTemplate::m_radarPriority` (Object INI `RadarPriority`).
    /// 0=INVALID, 1=NOT_ON_RADAR, 2=STRUCTURE, 3=UNIT, 4=LOCAL_UNIT_ONLY.
    #[serde(default)]
    pub radar_priority: u8,
    /// C++ `TTAUDIO_soundMoveStart`.
    #[serde(default)]
    pub sound_move_start: Option<String>,
    /// C++ `TTAUDIO_soundMoveStartDamaged`.
    #[serde(default)]
    pub sound_move_start_damaged: Option<String>,
    /// C++ `TTAUDIO_soundMoveLoop`.
    #[serde(default)]
    pub sound_move_loop: Option<String>,
    /// C++ `TTAUDIO_soundMoveLoopDamaged`.
    #[serde(default)]
    pub sound_move_loop_damaged: Option<String>,
    /// C++ `TTAUDIO_soundAmbient`.
    #[serde(default)]
    pub sound_ambient: Option<String>,
    /// C++ `TTAUDIO_soundAmbientDamaged`.
    #[serde(default)]
    pub sound_ambient_damaged: Option<String>,
    /// C++ `TTAUDIO_soundAmbientReallyDamaged`.
    #[serde(default)]
    pub sound_ambient_really_damaged: Option<String>,
    /// C++ `TTAUDIO_soundAmbientRubble`.
    #[serde(default)]
    pub sound_ambient_rubble: Option<String>,
    /// C++ `ThingTemplate::m_upgradeCameoUpgradeNames` (`UpgradeCameo1..5`).
    #[serde(default)]
    pub upgrade_cameo_names: std::sync::Arc<[String; 5]>,

    /// C++ `ThingTemplate::m_geometryInfo` from Object INI Geometry*.
    #[serde(default)]
    pub geometry_info: HostGeometryInfo,
    /// C++ `ThingTemplate::m_structureRubbleHeight` (unsigned byte; 0 = GameData default).
    #[serde(default)]
    pub structure_rubble_height: u8,
    /// C++ `AIUpdateModuleData::m_autoAcquireEnemiesWhenIdle` from Object INI.
    #[serde(default)]
    pub auto_acquire_enemies_when_idle: u32,
    /// Exact authored module-interface metadata. `None` means unproven
    /// (hand-built rules or an unknown class), not absence. This belongs to
    /// the template; Object snapshots retain only the template identity.
    #[serde(default)]
    authored_ai_update_interface: Option<bool>,
    /// C++ `AIUpdateModuleData::m_forbidPlayerCommands` (Spectre gunship).
    #[serde(default)]
    pub forbid_player_commands: bool,
    /// C++ `AIUpdateModuleData::m_moodAttackCheckRate`, already converted to logic frames.
    #[serde(skip, default = "crate::game_logic::object::default_mood_attack_check_rate")]
    pub mood_attack_check_rate: u32,
    /// Leftover `ThingTemplate::m_prereqInfo` from Object INI `Prerequisites`.
    /// Template data, not instance state — re-parsed from leftover factory / INI.
    #[serde(skip)]
    pub production_prerequisites: Vec<game_engine::common::rts::ProductionPrerequisite>,
    /// Names admitted with the prerequisite definitions, never resolved from
    /// another match's factory or science store during a gameplay query.
    #[serde(skip)]
    pub(crate) prerequisite_definitions: super::build_prerequisites::PrerequisiteDefinitions,
    /// CPP isEquivalentTo: reskins and authored build variations.
    #[serde(default)]
    pub(crate) reskinned_from: Option<String>,
    #[serde(default)]
    pub(crate) build_variations: Vec<String>,
}

fn default_template_min_fall_height() -> Option<f32> {
    Some(40.0)
}

#[cfg(test)]
#[path = "template_ai_source_tests.rs"]
mod template_ai_source_tests;
