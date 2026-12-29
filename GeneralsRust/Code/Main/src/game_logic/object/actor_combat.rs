//! Weapons, upgrades and the consequences of damage.
use super::barrels::WEAPON_BARREL_SLOT_COUNT;
use super::*;

/// One-time module effects, armor sets and upgrade modifiers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppliedUpgrades {
    /// C++ ARMORSET_CRATE_UPGRADE_ONE/TWO (0/1/2).
    #[serde(default)]
    pub armor_crate_upgrade: u8,
    /// Native WeaponSetType-indexed condition bits.
    #[serde(default)]
    pub(crate) weapon_condition_flags: u32,
    /// C++ WEAPONBONUSCONDITION_PLAYER_UPGRADE (WeaponBonusUpgrade).
    #[serde(default)]
    pub weapon_bonus_player_upgrade: bool,
    /// C++ ARMORSET_PLAYER_UPGRADE (ArmorUpgrade).
    #[serde(default)]
    pub armor_set_player_upgrade: bool,
    /// C++ ARMORSET_VETERAN.
    #[serde(default)]
    pub armor_set_veteran: bool,
    /// C++ ARMORSET_ELITE.
    #[serde(default)]
    pub armor_set_elite: bool,
    /// C++ ARMORSET_HERO.
    #[serde(default)]
    pub armor_set_hero: bool,
    /// C++ WEAPONBONUSCONDITION_VETERAN.
    #[serde(default)]
    pub weapon_bonus_veteran: bool,
    /// C++ WEAPONBONUSCONDITION_ELITE.
    #[serde(default)]
    pub weapon_bonus_elite: bool,
    /// C++ WEAPONBONUSCONDITION_HERO.
    #[serde(default)]
    pub weapon_bonus_hero: bool,
    /// C++ AIUpdate::m_locomotorUpgrade (LocomotorSetUpgrade).
    #[serde(default)]
    pub locomotor_upgrade: bool,
    /// C++ BodyModule ARMORSET_SECOND_LIFE.
    pub armor_set_second_life: bool,
    /// Which one-time upgrade modules have already run.
    #[serde(default)]
    pub applied_modules: Rare<AppliedUpgradeModules>,
    /// Applied upgrades keyed by upgrade template/tag name.
    /// Effect/tag history consumed by existing modules and combat.
    pub applied_upgrades: HashSet<String>,
    /// C++ `m_objectUpgradesCompleted` represented by upgrade names so the
    /// receiving UpgradeCenter resolves the correct masks after load.
    pub completed_object_upgrades: HashSet<String>,
    /// Residual sight-range scale currently applied for SearchAndDestroy (1.0 = none).
    #[serde(default = "default_one_f32")]
    pub battle_plan_sight_scalar_applied: f32,
    /// C++ BodyModule::m_damageScalar (BodyModule.h:278). Runtime-only in the
    /// legacy host wire; BattlePlan object rows reconstruct the owning plan contribution.
    #[serde(skip, default = "default_one_f32")]
    pub body_damage_scalar: f32,
}

impl Default for AppliedUpgrades {
    fn default() -> Self {
        Self {
            armor_crate_upgrade: 0,
            weapon_condition_flags: 0,
            weapon_bonus_player_upgrade: false,
            armor_set_player_upgrade: false,
            armor_set_veteran: false,
            armor_set_elite: false,
            armor_set_hero: false,
            weapon_bonus_veteran: false,
            weapon_bonus_elite: false,
            weapon_bonus_hero: false,
            locomotor_upgrade: false,
            armor_set_second_life: false,
            applied_modules: Default::default(),
            applied_upgrades: HashSet::new(),
            completed_object_upgrades: HashSet::new(),
            battle_plan_sight_scalar_applied: 1.0,
            body_damage_scalar: 1.0,
        }
    }
}

/// Weapon slot selection, locks, targeting wind-up and firing cadence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeaponControl {
    /// C++ Weapon maxShotCount (-1 = unlimited).
    #[serde(default = "default_max_shots")]
    pub max_shots_to_fire: i32,
    pub active_weapon_slot: u8,
    /// C++ WeaponSet lock.
    #[serde(default)]
    pub weapon_lock_type: WeaponLockType,
    /// Slot held by the lock (PRIMARY=0, SECONDARY=1, TERTIARY=2).
    #[serde(default)]
    pub weapon_lock_slot: u8,
    /// C++ Weapon::m_status (active slot).
    pub weapon_fire_status: WeaponFireStatus,
    /// Independent barrel cadence and scatter sequence for each WeaponSet slot.
    #[serde(default, deserialize_with = "Rare::deserialize_sparse")]
    pub weapon_instances: Rare<[WeaponInstanceState; WEAPON_BARREL_SLOT_COUNT]>,
    /// Replacing a slot invalidates pending shots even before its first cursor exists.
    #[serde(skip)]
    pub(super) weapon_revisions: [u64; WEAPON_BARREL_SLOT_COUNT],
    /// C++ Weapon PRE_ATTACK: target being wound up against.
    #[serde(default)]
    pub pre_attack_target: Option<ObjectId>,
    /// Absolute sim time when pre-attack delay elapses (ready to discharge).
    #[serde(default)]
    pub pre_attack_ready_at: f32,
    /// C++ Object consecutive-shot residual for PreAttackType PER_ATTACK.
    #[serde(default)]
    pub consecutive_shot_target: Option<ObjectId>,
    #[serde(default)]
    pub consecutive_shots_at_target: u32,
    /// C++ Weapon::m_leechWeaponRangeActive (primary).
    #[serde(default)]
    pub leech_range_active_primary: bool,
    /// C++ Weapon::m_leechWeaponRangeActive (secondary).
    #[serde(default)]
    pub leech_range_active_secondary: bool,
    /// C++ Weapon::m_leechWeaponRangeActive (tertiary).
    #[serde(default)]
    pub leech_range_active_tertiary: bool,
    /// Host residual: weapon slot used on last successful fire_at.
    #[serde(default)]
    pub last_fire_slot: u8,
    /// Host residual: damage snapshot on last successful fire_at.
    #[serde(default)]
    pub last_fire_damage: f32,
    /// Host residual: sim time of last successful fire_at.
    #[serde(default)]
    pub last_fire_sim_time: f32,
    /// Host residual: logic frame of last successful fire_at.
    #[serde(default)]
    pub last_fire_frame: u32,
    /// Host residual: cumulative successful fire_at discharges this match.
    #[serde(default)]
    pub fire_intent_count: u32,
    /// AssistedTargetingUpdate clip shots committed while TEMP-locked on the
    /// assist slot (Object::fireCurrentWeapon --m_maxShotCount residual).
    #[serde(default)]
    pub assist_clip_fire_commits: u32,
    /// C++ Weapon.cpp2617–2669 ammo/timer commit deferred until after FireFX/FireOCL.
    /// Set by GameLogic-owned prepare paths; applied after deliver_owned_weapon_shot.
    #[serde(skip)]
    pub(crate) pending_weapon_fire_commit: Option<Box<PendingWeaponFireCommit>>,
    /// Programmatically constructed weapon fixtures have no receiving INI.
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) fixture_assisted_targeting: Option<generals_sim::weapon::AssistedTargeting>,
}

impl Default for WeaponControl {
    fn default() -> Self {
        Self {
            max_shots_to_fire: -1,
            active_weapon_slot: 0,
            weapon_lock_type: WeaponLockType::NotLocked,
            weapon_lock_slot: 0,
            weapon_fire_status: WeaponFireStatus::ReadyToFire,
            weapon_instances: Rare::default(),
            weapon_revisions: [0; WEAPON_BARREL_SLOT_COUNT],
            pre_attack_target: None,
            pre_attack_ready_at: 0.0,
            consecutive_shot_target: None,
            consecutive_shots_at_target: 0,
            leech_range_active_primary: false,
            leech_range_active_secondary: false,
            leech_range_active_tertiary: false,
            last_fire_slot: 0,
            last_fire_damage: 0.0,
            last_fire_sim_time: 0.0,
            last_fire_frame: 0,
            fire_intent_count: 0,
            assist_clip_fire_commits: 0,
            pending_weapon_fire_commit: None,
            #[cfg(test)]
            fixture_assisted_targeting: None,
        }
    }
}

/// Accepted barrel discharge and the continuous-fire tracker.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DischargeHistory {
    /// Last real accepted WeaponSet discharge. This survives save/load as a
    /// tail of the object snapshot; it must never be reconstructed from AI intent.
    #[serde(default)]
    pub last_weapon_discharge_sequence: u64,
    #[serde(default)]
    pub last_weapon_discharge_slot: u8,
    #[serde(default)]
    pub last_weapon_discharge_barrel: u8,
    #[serde(default)]
    pub last_weapon_discharge_frame: u32,
    /// 0=base/slow, 1=mean (200% RoF), 2=fast (300% RoF).
    #[serde(default)]
    pub continuous_fire_level: u8,
    /// C++ WeaponTemplate::m_continuousFireOneShotsNeeded (u32::MAX = off).
    pub continuous_fire_one_shots: u32,
    /// C++ WeaponTemplate::m_continuousFireTwoShotsNeeded.
    pub continuous_fire_two_shots: u32,
    /// C++ ContinuousFireCoast (logic frames; 0 = no auto cool-down timer).
    pub continuous_fire_coast_frames: u32,
    /// C++ AutoReloadWhenIdle (logic frames; 0 = disabled).
    pub auto_reload_when_idle_frames: u32,
    /// C++ FiringTracker::m_frameToForceReload (0 = none).
    pub frame_to_force_reload: u32,
    /// Absolute host frame until which coast keeps spin-up (0 = none).
    #[serde(default)]
    pub continuous_fire_coast_until_frame: u32,
}

impl DischargeHistory {
    pub(super) fn new(tracker: generals_sim::weapon::WeaponTrackerBind) -> Self {
        Self {
            last_weapon_discharge_sequence: 0,
            last_weapon_discharge_slot: 0,
            last_weapon_discharge_barrel: 0,
            last_weapon_discharge_frame: 0,
            continuous_fire_level: 0,
            continuous_fire_one_shots: tracker.continuous_fire_one_shots,
            continuous_fire_two_shots: tracker.continuous_fire_two_shots,
            continuous_fire_coast_frames: tracker.continuous_fire_coast_frames,
            auto_reload_when_idle_frames: tracker.auto_reload_when_idle_frames,
            frame_to_force_reload: 0,
            continuous_fire_coast_until_frame: 0,
        }
    }
}

/// Readiness and armed effects for special and temporary weapons.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerActivation {
    /// Special power availability/cooldown state.
    ///
    /// Legacy aggregate (HUD/presentation): ready when **all** tracked
    /// per-power cooldowns are clear, remaining = max remaining among them.
    pub special_power_ready: bool,
    /// C++ InGameUI.cpp:3531-3536, 3554-3617: when a superweapon becomes ready
    /// while `status.under_construction` is still true, defer the ready EVA
    /// edge until the first tick after construction completes.
    #[serde(default)]
    pub eva_superweapon_ready_pending: bool,
    pub special_power_cooldown: f32,
    pub special_power_cooldown_remaining: f32,
    /// C++ FireWeaponPower residual pending attack.
    #[serde(default)]
    pub fire_weapon_power:
        Option<crate::game_logic::host_fire_weapon_power::HostFireWeaponPowerRequest>,
    /// Object-owned source-keyed C++ temporary Weapon allocations for the
    /// parsed FireWeaponWhenDamaged/Dead behavior modules. Live damage/death
    /// execution is in `world_combat/temporary_weapon_fire.rs`.
    #[serde(default)]
    pub temporary_weapon_runtime:
        generals_sim::weapon::temporary::TemporaryWeaponRuntimeBundle,
    /// C++ MissileLauncherBuildingUpdate door state (Scud Storm / Nuke silo).
    #[serde(default)]
    pub missile_launcher_building: Option<Box<crate::game_logic::host_missile_launcher_building_update::HostMissileLauncherBuildingUpdateData>>,
    /// C++ SpectreGunshipDeploymentUpdate (CC spawns gunship).
    #[serde(default)]
    pub spectre_gunship_deployment: Option<Box<crate::game_logic::host_spectre_gunship_deployment::HostSpectreGunshipDeploymentData>>,
    /// C++ SpectreGunshipUpdate (insertion / doors / afterburner / depart).
    #[serde(default)]
    pub spectre_gunship_update: Option<Box<crate::game_logic::host_spectre_gunship_update::HostSpectreGunshipUpdateData>>,
}

impl PowerActivation {
    pub(super) fn new(
        special_power_cooldown: f32,
        temporary_weapon_runtime: generals_sim::weapon::temporary::TemporaryWeaponRuntimeBundle,
    ) -> Self {
        Self {
            fire_weapon_power: None,
            temporary_weapon_runtime,
            missile_launcher_building: None,
            spectre_gunship_deployment: None,
            spectre_gunship_update: None,
            special_power_ready: true,
            eva_superweapon_ready_pending: false,
            special_power_cooldown,
            special_power_cooldown_remaining: 0.0,
        }
    }
}

/// Damage classification, recent attacker and active damage effects.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DamageResponse {
    /// Immutable classification policy; wire/clone admission is rebound explicitly.
    #[serde(skip)]
    pub(super) body_damage_policy: crate::game_logic::body_damage_rules::BodyDamagePolicy,
    /// C++ HighlanderBody (cannot die from normal damage).
    pub highlander_body: bool,
    /// C++ UndeadBody + BattleBusSlowDeathBehavior.
    pub battle_bus_body: Option<crate::game_logic::host_battle_bus::HostBattleBusBodyData>,
    /// C++ BoneFXDamage residual, allocated only for objects with that module.
    #[serde(default)]
    pub bone_fx_damage: Option<Box<crate::game_logic::host_bone_fx_damage::HostBoneFxDamageData>>,
    /// C++ PoisonedBehavior.
    #[serde(default)]
    pub poisoned_behavior:
        Option<crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData>,
    /// C++ TransitionDamageFX.
    #[serde(default)]
    pub transition_damage_fx:
        Option<Box<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxData>>,
    /// C++ FireSpreadUpdate + FlammableUpdate.
    #[serde(default)]
    pub fire_spread: Option<Box<crate::game_logic::host_fire_spread::HostFireSpreadData>>,
    /// Absolute host logic frame when FAERIE_FIRE residual expires (0 = none).
    /// C++ StatusDamageHelper m_frameToHeal (Avenger paint).
    #[serde(default)]
    pub faerie_fire_until_frame: u32,
    /// C++ StatusDamageHelper::m_statusToHeal: uppercase OBJECT_STATUS
    /// bit name currently timed to clear ("" = none). One tracked status per
    /// object; a different incoming status clears the previous one.
    #[serde(default)]
    pub status_damage_tracked: String,
    /// C++ StatusDamageHelper::m_frameToHeal: absolute logic frame
    /// when the tracked damage status is cleared (0 = inactive).
    #[serde(default)]
    pub status_damage_heal_frame: u32,
    /// C++ BodyModule last damage source (Passive WaitForAttack).
    /// Set when damage is applied with a known attacker id.
    #[serde(default)]
    pub last_damage_source: Option<ObjectId>,
    /// C++ DamageInfoInput::m_sourceTemplate frozen at impact (ActiveBody.cpp:341-346).
    /// Scripts evaluate AttackedByType from this even after the shooter dies.
    #[serde(default)]
    pub last_damage_source_template: String,
    /// C++ DamageInfoInput::m_sourcePlayerMask captured at impact. For
    /// projectile radius hits this is the projectile controller mask and must
    /// stay independent of a later launcher rewrite of last_damage_source.
    pub last_damage_source_player_mask: u32,
    /// Enhanced localized damage: health lost on each side of a structure
    /// (+X, -X, +Z, -Z from its centre). The weakest side gives way first.
    #[serde(default)]
    pub section_damage: [f32; 4],
    /// C++ InactiveBody templates (FireField / PoisonField / RadiationField).
    #[serde(default)]
    pub uses_inactive_body: bool,
    /// C++ InactiveBody `m_dieCalled` (UNRESISTABLE onDie once).
    #[serde(default)]
    pub inactive_body_die_called: bool,
}

impl DamageResponse {
    pub(super) fn new(
        body_damage_policy: crate::game_logic::body_damage_rules::BodyDamagePolicy,
        bone_fx_damage: Option<Box<crate::game_logic::host_bone_fx_damage::HostBoneFxDamageData>>,
    ) -> Self {
        Self {
            highlander_body: false,
            body_damage_policy,
            bone_fx_damage,
            poisoned_behavior: None,
            transition_damage_fx: None,
            fire_spread: None,
            battle_bus_body: None,
            faerie_fire_until_frame: 0,
            status_damage_tracked: String::new(),
            status_damage_heal_frame: 0,
            last_damage_source: None,
            last_damage_source_template: String::new(),
            last_damage_source_player_mask: 0,
            section_damage: [0.0; 4],
            uses_inactive_body: false,
            inactive_body_die_called: false,
        }
    }
}

/// Death callbacks, expiry timers, and deferred score admission.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DeathSequence {
    /// C++ FXListDie.
    #[serde(default)]
    pub fx_list_die: Option<Box<crate::game_logic::host_fx_list_die::HostFxListDieData>>,
    /// C++ CreateObjectDie.
    #[serde(default)]
    pub create_object_die:
        Option<Box<crate::game_logic::host_create_object_die::HostCreateObjectDieData>>,
    /// C++ CrushDie.
    #[serde(default)]
    pub crush_die: Option<Box<crate::game_logic::host_crush_die::HostCrushDieData>>,
    /// C++ LifetimeUpdate.
    #[serde(default)]
    pub lifetime_update: Option<generals_sim::object::lifetime::LifetimeTimer>,
    /// C++ HeightDieUpdate.
    #[serde(default)]
    pub height_die: Option<crate::game_logic::host_height_die::HostHeightDieData>,
    /// C++ SlowDeathBehavior residual on FuelAir gas clouds.
    #[serde(default)]
    pub fuel_air_gas_slow_death:
        Option<crate::game_logic::host_fuel_air_gas_slow_death::HostFuelAirGasSlowDeathData>,
    /// C++ HelicopterSlowDeathBehavior.
    #[serde(default)]
    pub helicopter_slow_death:
        Option<Box<crate::game_logic::host_helicopter_slow_death::HostHelicopterSlowDeathData>>,
    /// C++ JetSlowDeathBehavior.
    #[serde(default)]
    pub jet_slow_death: Option<Box<crate::game_logic::host_jet_slow_death::HostJetSlowDeathData>>,
    /// Host residual: intentional SUICIDED death already applied PlusFire blast.
    /// Suppresses Demo_DestroyedWeapon double-fire on process_destroy_list.
    #[serde(default)]
    pub demo_suicided_detonating: bool,
    /// Team admitted at lethal onDie for Slow/Jet/Heli final destroyObject credit.
    /// C++ destroyObject itself carries no killer; Main's DestructionEvent does.
    #[serde(default)]
    pub deferred_destruction_credit: Option<crate::game_logic::Team>,
    /// Full score admission, distinct from the historical XP-only receipt.
    #[serde(skip)]
    pub(crate) kill_score_phase: crate::game_logic::kill_credit::KillScorePhase,
}

/// Exclusive healing claim and active regeneration modules.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HealingSources {
    /// C++ Object::m_soleHealingBenefactorID.
    pub sole_healing_benefactor: Option<ObjectId>,
    /// C++ Object::m_soleHealingBenefactorExpirationFrame.
    pub sole_healing_benefactor_expiration_frame: u32,
    /// C++ BaseRegenerateUpdate (structure auto-heal).
    #[serde(default)]
    pub base_regenerate: Option<crate::game_logic::host_base_regenerate::HostBaseRegenerateData>,
    /// C++ ModuleTag_DefaultAutoHealBehavior (trainable self-heal).
    #[serde(default)]
    pub default_auto_heal: Option<crate::game_logic::host_heal::HostDefaultAutoHealData>,
    /// C++ AutoHealBehavior radius module clocks (ambulance
    /// ModuleTag_22 infantry / ModuleTag_23 vehicle) — per-module randomized
    /// first wake + independent HealingDelay sleeps.
    #[serde(default)]
    pub ambulance_auto_heal: Option<crate::game_logic::host_heal::HostAmbulanceAutoHealData>,
}
