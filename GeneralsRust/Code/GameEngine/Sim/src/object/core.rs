//! Core per-object flags and dynamic status.

use generals_game_domain::{ObjectId, Team};
use serde::{Deserialize, Serialize};

/// Core flags applied by Object construction, script actions, and command execution.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectCore {
    /// C++ Object::m_isSelectable, initialized from KINDOF_SELECTABLE.
    pub selectable: bool,
    /// StatusBitsUpgrade and other raw ObjectStatusMaskType bits.
    pub object_status_bits: u64,
    /// C++ OBJECT_STATUS_SCRIPT_UNSELLABLE.
    pub script_unsellable: bool,
    /// C++ Object::m_singleUseCommandUsed.
    pub single_use_command_used: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNSTEALTHED.
    pub script_unstealthed: bool,
    /// C++ OBJECT_STATUS_SCRIPT_TARGETABLE.
    pub script_targetable: bool,
}

impl ObjectCore {
    pub fn new(selectable: bool) -> Self {
        Self {
            selectable,
            ..Self::default()
        }
    }
}

/// Runtime of the installed C++ PilotFindVehicleUpdate module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PilotFindVehicleState {
    /// None is UPDATE_SLEEP_FOREVER for a human or a pilot without AI.
    pub next_wake_frame: Option<u32>,
    pub did_move_to_base: bool,
}

/// Dynamic status and continuation owned by one Object.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct ObjectStatus {
    /// C++ Object::OFF_MAP private status; persisted by the object continuation.
    #[serde(skip)]
    pub off_map: bool,
    /// `Object::m_scriptStatus` is distinct from the disabled mask, which may
    /// also be changed by a containing object or its SpawnBehavior owner.
    /// The world save carries the script bit separately from the disabled mask.
    #[serde(skip)]
    pub script_status_disabled: bool,
    #[serde(skip)]
    pub script_status_underpowered: bool,
    #[serde(skip)]
    pub disabled_script_disabled_until_frame: u32,
    #[serde(skip)]
    pub disabled_script_underpowered_until_frame: u32,
    /// Original disabled mask bits 8/9, saved by the world continuation.
    #[serde(skip)]
    pub disabled_awestruck: bool,
    #[serde(skip)]
    pub disabled_brainwashed: bool,
    #[serde(skip)]
    pub disabled_awestruck_until_frame: u32,
    #[serde(skip)]
    pub disabled_brainwashed_until_frame: u32,

    pub destroyed: bool,
    /// C++ `Object::onDie` ran once for this death (die modules must not re-fire).
    #[serde(default)]
    pub on_die_started: bool,
    /// C++ InGameUI idle-worker removal receipt for this dead object. Main
    /// derives worker membership rather than retaining C++'s UI object list.
    #[serde(default)]
    pub idle_worker_removed: bool,
    /// C++ isEffectivelyDead residual (rubble kept in world).
    #[serde(default)]
    pub effectively_dead: bool,
    /// C++ KeepObjectDie rubble residual (object stays after death).
    #[serde(default)]
    pub keep_as_rubble: bool,
    /// C++ OBJECT_STATUS_REPULSOR residual (script SetRepulsor / dead civs).
    #[serde(default)]
    pub repulsor: bool,
    pub under_construction: bool,
    /// C++ OBJECT_STATUS_SOLD residual (BuildAssistant sell process).
    #[serde(default)]
    pub sold: bool,
    /// C++ OBJECT_STATUS_RECONSTRUCTING residual (RebuildHoleBehavior).
    #[serde(default)]
    pub reconstructing: bool,
    /// Selection of the associated drawable (C++ Drawable::m_selected).
    pub selected: bool,
    /// C++ OBJECT_STATUS_DEPLOYED residual (DeployStyle AI / artillery unpack).
    #[serde(default)]
    pub deployed: bool,
    pub moving: bool,
    pub attacking: bool,
    /// C++ OBJECT_STATUS_IS_FIRING_WEAPON residual (AttackFireWeaponState).
    #[serde(default)]
    pub is_firing_weapon: bool,
    /// C++ OBJECT_STATUS_IGNORING_STEALTH residual.
    #[serde(default)]
    pub ignoring_stealth: bool,
    /// C++ OBJECT_STATUS_IS_AIMING_WEAPON residual (AttackAimAtTargetState).
    #[serde(default)]
    pub is_aiming_weapon: bool,
    /// C++ OBJECT_STATUS_IS_USING_ABILITY residual (SpecialAbilityUpdate prep/fire).
    /// CamoNetting StealthForbiddenConditions USING_ABILITY residual gate.
    #[serde(default)]
    pub using_ability: bool,
    pub airborne_target: bool,
    /// C++ OBJECT_STATUS_STEALTHED residual.
    pub stealthed: bool,
    /// C++ OBJECT_STATUS_DETECTED residual (revealed by detector / temporary reveal).
    /// Stealthed + not detected => not targetable / not visible to enemies.
    pub detected: bool,
    /// C++ DISABLED_UNDERPOWERED: set when player's power supply < demand.
    pub disabled_underpowered: bool,
    /// Object::setDisabled stores FOREVER even when frame equality leaves the bit clear.
    #[serde(skip)]
    pub disabled_underpowered_until_frame: u32,
    /// C++ DISABLED_DEFAULT residual (WaveGuide starts disabled until DamDie).
    #[serde(default)]
    pub disabled_default: bool,
    /// C++ DISABLED_UNMANNED residual (DAMAGE_KILLPILOT / Jarmen Kell snipe).
    /// Vehicle stays alive but cannot act; team is typically Neutral.
    #[serde(default)]
    pub disabled_unmanned: bool,
    /// C++ DAMAGE_DEPLOY residual edge (AssaultTransport beginAssault signal).
    #[serde(default)]
    pub pending_deploy_assault: bool,
    /// C++ DAMAGE_KILL_GARRISONED residual: floor(amount) occupants pending clear.
    #[serde(default)]
    pub pending_kill_garrisoned: u32,
    /// C++ GarrisonContain::onBodyDamageStateChange — walk occupants out on
    /// the edge into BODY_REALLYDAMAGED (unless GARRISONABLE_UNTIL_DESTROYED).
    #[serde(default)]
    pub pending_garrison_really_damaged_eject: bool,
    /// C++ ActiveBody::onSubdualChange → OpenContain::orderAllPassengersToIdle.
    /// HostObject cannot mutate occupants; GameLogic flushes this edge.
    #[serde(default)]
    pub pending_subdual_passenger_idle: bool,
    /// C++ Patch 1.01 IC un-subdual → orderAllPassengersToHackInternet.
    #[serde(default)]
    pub pending_internet_center_resume_hack: bool,
    /// C++ DISABLED_HACKED residual (Black Lotus DisableVehicleHack).
    /// Vehicle stays alive on its team but cannot move/attack until frame expires.
    #[serde(default)]
    pub disabled_hacked: bool,
    /// Absolute host logic frame when DISABLED_HACKED expires (0 = inactive).
    #[serde(default)]
    pub disabled_hacked_until_frame: u32,
    /// C++ DISABLED_EMP residual (EMPUpdate / SuperweaponEMPPulse).
    /// Vehicle/structure stays alive but cannot move/attack/produce until frame expires.
    #[serde(default)]
    pub disabled_emp: bool,
    /// Absolute host logic frame when DISABLED_EMP expires (0 = inactive).
    #[serde(default)]
    pub disabled_emp_until_frame: u32,
    /// C++ DISABLED_PARALYZED residual (BattlePlanChangeParalyzeTime).
    /// Army members freeze on Strategy Center plan change until frame expires.
    #[serde(default)]
    pub disabled_paralyzed: bool,
    /// Absolute host logic frame when DISABLED_PARALYZED expires (0 = inactive).
    #[serde(default)]
    pub disabled_paralyzed_until_frame: u32,
    /// Fire-only residual: weapons cannot fire (`canFireWeapon`).
    /// C++ MODELCONDITION_JAMMED is missile-jam; vehicle ECM uses DISABLED_SUBDUED.
    /// Does **not** skip update modules or freeze movement.
    #[serde(default)]
    pub weapons_jammed: bool,
    /// C++ DISABLED_SUBDUED (ActiveBody::onSubdualChange). Full halt:
    /// GameLogic skips update modules (AIUpdate processes only DISABLED_HELD).
    /// ECM vehicle disabler + Microwave building disabler both set this
    /// when `isSubdued()` (`currentSubdual >= maxHealth`).
    #[serde(default)]
    pub disabled_subdued: bool,
    /// C++ DISABLED_FREEFALL residual (PhysicsBehavior IS_IN_FREEFALL while airborne).
    #[serde(default)]
    pub disabled_freefall: bool,
    /// C++ OBJECT_STATUS_IS_CARBOMB residual (ConvertToCarBombCrateCollide).
    /// Vehicle uses SuicideCarBomb weapon set residual and detonates on attack fire.
    #[serde(default)]
    pub is_carbomb: bool,
    /// C++ OBJECT_STATUS_HIJACKED residual (ConvertToHijackedVehicleCrateCollide).
    #[serde(default)]
    pub hijacked: bool,
    /// C++ Object::m_privateStatus CAPTURED residual (setCaptured).
    /// Sticky once true (C++ rarely clears).
    #[serde(default)]
    pub private_captured: bool,
    /// C++ OBJECT_STATUS_NO_COLLISIONS residual (hijacker in vehicle / parachute).
    #[serde(default)]
    pub no_collisions: bool,
    /// C++ OBJECT_STATUS_MASKED residual (not selectable/targetable by AI/player).
    #[serde(default)]
    pub masked: bool,
    /// C++ OBJECT_STATUS_UNSELECTABLE residual.
    #[serde(default)]
    pub unselectable: bool,
    /// C++ OBJECT_STATUS_DISGUISED residual (Bomb Truck StealthUpdate disguise).
    /// Disguised units are not pure-stealth invisible; enemies see disguise team.
    #[serde(default)]
    pub disguised: bool,

    /// C++ StealthUpdate m_disguiseTransitionFrames residual.
    #[serde(default)]
    pub disguise_transition_frames: u32,
    /// C++ m_transitioningToDisguise residual (true = gaining look).
    #[serde(default)]
    pub disguise_transitioning_to: bool,
    /// C++ m_disguiseHalfpointReached residual (model swap at mid transition).
    #[serde(default)]
    pub disguise_halfpoint_reached: bool,
    /// Host residual opacity factor during disguise transition (0..1 presentation).
    #[serde(default)]
    pub disguise_transition_opacity: f32,
    /// C++ SpyVisionUpdate::setDisabledUntilFrame residual (Internet Center sabotage).
    #[serde(default)]
    pub spy_vision_disabled_until_frame: u32,
    /// C++ SpyVisionUpdate m_resetTimersNextUpdate (sabotage/EMP edge).
    #[serde(default)]
    pub spy_vision_reset_timers: bool,
    /// C++ SpyVisionUpdate self-powered Hack II next wake (after interval).
    #[serde(default)]
    pub spy_vision_hack_two_wake_frame: u32,
    /// C++ OBJECT_STATUS_FAERIE_FIRE residual (AvengerTargetDesignator paint).
    /// Attackers shooting a painted target gain TARGET_FAERIE_FIRE 150% ROF.
    #[serde(default)]
    pub faerie_fire: bool,
    /// C++ OBJECT_STATUS_BOOBY_TRAPPED residual (Rebel SpecialAbilityBoobyTrap).
    #[serde(default)]
    pub booby_trapped: bool,
    /// Host residual: OCL_EjectPilotOnGround InvulnerableTime post-eject shield.
    /// C++ goInvulnerable / UNDETECTED_DEFECTOR residual (damage blocked host-side).
    #[serde(default)]
    pub eject_invulnerable: bool,
    /// Absolute host logic frame when eject InvulnerableTime expires (0 = inactive).
    #[serde(default)]
    pub eject_invulnerable_until_frame: u32,
    /// The PilotFindVehicleUpdate wake and base latch are written by OXOB.
    #[serde(skip)]
    pub pilot_find_vehicle: Option<PilotFindVehicleState>,
    /// C++ OBJECT_STATUS_PARACHUTING residual (OCL_EjectPilotViaParachute /
    /// AmericaParachute host residual). Pilot sinks until ground.
    #[serde(default)]
    pub parachuting: bool,
    /// AmericaParachute OpenClose residual: chute has opened after OpenDist freefall.
    #[serde(default)]
    pub parachute_open: bool,
    /// Spawn height (y) when parachuting began — OpenDist freefall distance residual.
    #[serde(default)]
    pub parachute_start_height: f32,
    /// AmericaParachute pitch/roll sway residual (radians). C++ ParachuteContain
    /// `m_pitch` / `m_roll` spring-damper while chute open.
    #[serde(default)]
    pub parachute_pitch: f32,
    #[serde(default)]
    pub parachute_roll: f32,
    /// AmericaParachute pitch/roll rates residual (radians per logic frame).
    #[serde(default)]
    pub parachute_pitch_rate: f32,
    #[serde(default)]
    pub parachute_roll_rate: f32,
    /// C++ ParachuteContain::m_landingOverride residual (DeliverPayload aim).
    #[serde(default)]
    pub parachute_landing_override: Option<glam::Vec3>,
    /// C++ ParachuteContain::m_isLandingOverrideSet residual.
    #[serde(default)]
    pub parachute_landing_override_set: bool,
    /// C++ `AIRappelState` residual — descending a combat-drop rope.
    #[serde(default)]
    pub rappelling: bool,
    /// Host-Y dest (C++ `m_destZ`: layer height + structure roof).
    #[serde(default)]
    pub rappel_dest_y: f32,
    /// C++ `m_targetIsBldg`.
    #[serde(default)]
    pub rappel_target_is_bldg: bool,
    /// C++ rappel goal object (garrison structure).
    #[serde(default)]
    pub rappel_target: Option<ObjectId>,
    /// Locomotor max speed saved across `setDesiredSpeed(m_rappelSpeed)`.
    #[serde(default)]
    pub rappel_saved_speed: f32,
    /// Original controlling team when DISABLED_UNMANNED was applied.
    /// Host killpilot sets team Neutral; this preserves PartitionFilterPlayer residual.
    #[serde(default)]
    pub unmanned_owner_team: Option<Team>,
    /// Exact controlling-player provenance captured with `DISABLED_UNMANNED`.
    /// A kill-pilot transition normally makes the vehicle Neutral and clears
    /// `Object::owner_player_id`; retaining this separately lets the pilot
    /// `VeterancyCrateCollide IsPilot` path require the same C++ controlling
    /// player rather than treating a shared faction as one owner.
    #[serde(default)]
    pub unmanned_owner_player_id: Option<u32>,
    /// Residual death type for DieMux DeathTypes filters (EjectPilotDie etc).
    /// Default Normal (combat residual). Set to Crushed/Splatted for crush deaths.
    #[serde(default)]
    pub death_type: crate::damage::DeathOutcome,
    /// C++ OBJECT_STATUS_DECK_HEIGHT_OFFSET residual (parked on airfield/carrier).
    #[serde(default)]
    pub deck_height_offset: bool,
    /// C++ OBJECT_STATUS_WET residual (WaveGuideUpdate doDamage once-gate).
    #[serde(default)]
    pub wet: bool,
    /// C++ DISABLED_SCRIPT_DISABLED (WB/script Enabled=No).
    #[serde(default)]
    pub disabled_script_disabled: bool,
    /// C++ DISABLED_SCRIPT_UNDERPOWERED (WB/script Powered=No).
    #[serde(default)]
    pub disabled_script_underpowered: bool,
    /// C++ DISABLED_HELD (Battle Bus second-life hulk / contain freeze).
    #[serde(default)]
    pub disabled_held: bool,
    /// C++ m_disabledTillFrame[DISABLED_HELD], carried by the native disabled
    /// continuation when it cannot be derived from the legacy active bit.
    #[serde(skip)]
    pub disabled_held_until_frame: u32,
    /// C++ OBJECT_STATUS_MISSILE_KILLING_SELF (MissileAIUpdate::detonate → KillSelf).
    #[serde(default)]
    pub missile_killing_self: bool,
}
