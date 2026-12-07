//! Missile AI Update Module
//!
//! Port of C++ MissileAIUpdate from:
//! GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Update/AIUpdate/MissileAIUpdate.cpp
//!
//! Implements smart missile behavior including tracking, homing, fuel management,
//! countermeasure resistance, and multi-stage flight patterns.
//!
//! Production reachability quarantine (hq-z1ahpj.2 slice 33): this is the
//! legacy GameLogic module-stack implementation, not the Main production
//! missile implementation. Main admits authored `MissileAIUpdate` blocks as
//! immutable projectile profiles and executes flight through `generals-sim`;
//! production does not call Common `ThingFactory::new_object` or the legacy
//! `WeaponTemplate::fire_weapon_template` path that could instantiate this
//! module. Keep it for the legacy GameLogic harnesses only: the inline tests
//! in this file, strict module-data/factory tests, and legacy object-module
//! xfer/assembly tests. Do not add production callers here; migrate missing
//! behavior to `generals-sim` instead.

use crate::GameLogicResult;
use crate::common::{
    AsciiString, Bool, Coord3D, INVALID_ID, KIND_OF_MASK_ALL, KIND_OF_MASK_NONE, KindOfMaskType,
    MODELCONDITION_JAMMED, Matrix3D, ModuleData, ObjectID, ObjectStatusMaskType, PathfindLayerEnum,
    Real, SECONDS_PER_LOGICFRAME_REAL, UnsignedInt, kindof_from_name,
};
use crate::damage::{DamageInfo, DamageInfoInput, DamageType, DeathType};
use crate::effects::FXList;
use crate::helpers::{
    TheFXListStore, TheGameLogic, TheParticleSystemManager, TheTerrainLogic,
    get_game_logic_random_value_real,
};
use crate::locomotor::BodyDamageType;
use crate::modules::{
    AIUpdateInterface, AIUpdateInterfaceExt, BehaviorModuleInterface, ContainModuleInterface,
    PhysicsBehaviorExt, ProjectileUpdateInterface, UPDATE_SLEEP_NONE, UpdateModuleInterface,
    UpdateSleepTime,
};
use crate::object::Object;
use crate::object::behavior::behavior_module::BehaviorModuleData;
use crate::path::PATHFIND_CELL_SIZE_F;
use crate::player::CMD_FROM_AI;
use crate::weapon::{WeaponSlotType, WeaponTemplate};
use game_engine::common::ini::ini_particle_sys::ParticleSystemTemplate;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::ModuleDataHandle;

use std::sync::{Arc, Weak};

mod frame_timing;

/// Wave 350: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

const BIGNUM: Real = 99999.0;
const APPROACH_HEIGHT: Real = 10.0;
const INVALID_PARTICLE_SYSTEM_ID: UnsignedInt = 0;

fn terrain_layer_to_logic_layer(layer: crate::path::PathfindLayerEnum) -> PathfindLayerEnum {
    match layer {
        crate::path::PathfindLayerEnum::Invalid => {
            PathfindLayerEnum::Ground
        }
        other => PathfindLayerEnum::from_u32(other as u32),
    }
}

/// Missile state machine states
/// Matches C++ MissileStateType from MissileAIUpdate.h
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissileState {
    /// Pre-launch state (waiting to be fired)
    PreLaunch,
    /// Launch delay before ignition
    Launch,
    /// Ignition moment (engines start, trail begins)
    Ignition,
    /// Attack mode without turning (initial straight flight)
    AttackNoTurn,
    /// Attack mode with full turning capability
    Attack,
    /// Final approach mode (precise terminal guidance)
    Kill,
    /// Self-destruct delay before removal
    KillSelf,
    /// Dead state (no longer active)
    Dead,
}

/// Missile AI Update module data (from INI)
/// Matches C++ MissileAIUpdateModuleData from MissileAIUpdate.cpp lines 42-59
#[derive(Debug, Clone)]
pub struct MissileAIUpdateModuleData {
    pub base: BehaviorModuleData,
    /// Fields inherited from AIUpdateModuleData by the original missile update.
    pub ai_base: crate::object::update::ai_update_interface::AIUpdateModuleData,
    /// Whether missile attempts to follow moving targets
    pub try_to_follow_target: bool,

    /// Fuel lifetime in frames (0 = unlimited)
    pub fuel_lifetime: UnsignedInt,

    /// Delay before ignition in frames
    pub ignition_delay: UnsignedInt,

    /// Initial velocity when fired
    pub initial_velocity: Real,

    /// Distance to travel before turning is allowed
    pub initial_distance: Real,

    /// Distance to target before diving/final approach
    pub dive_distance: Real,

    /// Distance to target for lock-on behavior change
    pub lock_distance: Real,

    /// Scatter distance when jammed by ECM
    pub distance_scatter_when_jammed: Real,

    /// Particle effects on ignition
    pub ignition_fx: Option<FXList>,

    /// Use weapon speed instead of initial velocity
    pub use_weapon_speed: bool,

    /// Detonate when fuel runs out
    pub detonate_on_no_fuel: bool,

    /// Kill garrison count for special warheads
    pub garrison_hit_kill_count: UnsignedInt,

    /// Required KindOf mask for garrison occupants killed by this missile
    pub garrison_hit_kill_kindof: KindOfMaskType,

    /// Forbidden KindOf mask for garrison occupants killed by this missile
    pub garrison_hit_kill_kindof_not: KindOfMaskType,

    /// FX for garrison kills
    pub garrison_hit_kill_fx: Option<FXList>,

    /// Whether detonation calls kill() instead of destroy()
    pub detonate_calls_kill: bool,

    /// Frames to delay before self-destruction after detonation
    pub kill_self_delay: UnsignedInt,
}

impl Default for MissileAIUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            ai_base: crate::object::update::ai_update_interface::AIUpdateModuleData::default(),
            try_to_follow_target: true,
            fuel_lifetime: 0,
            ignition_delay: 0,
            initial_velocity: 0.0,
            initial_distance: 0.0,
            dive_distance: 0.0,
            lock_distance: 75.0,
            distance_scatter_when_jammed: 75.0,
            ignition_fx: None,
            use_weapon_speed: false,
            detonate_on_no_fuel: false,
            garrison_hit_kill_count: 0,
            garrison_hit_kill_kindof: KIND_OF_MASK_NONE,
            garrison_hit_kill_kindof_not: KIND_OF_MASK_NONE,
            garrison_hit_kill_fx: None,
            detonate_calls_kill: false,
            kill_self_delay: 3, // Long enough for contrail to catch up
        }
    }
}

crate::impl_behavior_module_data_via_base!(MissileAIUpdateModuleData, base, ai_base);

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_bool_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Bool),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_bool(value)?);
    Ok(())
}

fn parse_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_real(value)?);
    Ok(())
}

fn parse_velocity_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_real(value)? * SECONDS_PER_LOGICFRAME_REAL);
    Ok(())
}

fn parse_duration_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_duration_unsigned_int(value)?);
    Ok(())
}

fn parse_unsigned_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_unsigned_int(value)?);
    Ok(())
}

fn parse_kind_of_mask(label: &str, tokens: &[&str]) -> KindOfMaskType {
    let mut mask = KIND_OF_MASK_NONE;
    for token in tokens.iter().copied().filter(|token| *token != "=") {
        if token == label || token.eq_ignore_ascii_case("NONE") {
            continue;
        }
        if token.eq_ignore_ascii_case("ALL") {
            return KIND_OF_MASK_ALL;
        }

        let normalized = token
            .trim()
            .trim_matches(',')
            .strip_prefix("KINDOF_")
            .or_else(|| token.trim().trim_matches(',').strip_prefix("KINDOF"))
            .unwrap_or_else(|| token.trim().trim_matches(','));
        if let Some(kind) = kindof_from_name(normalized) {
            mask |= kind.cpp_mask();
        } else {
            log::warn!("MissileAIUpdate.{} unknown KindOf token '{}'", label, token);
        }
    }
    mask
}

fn parse_garrison_hit_kill_fx(
    _ini: &mut INI,
    data: &mut MissileAIUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.garrison_hit_kill_fx = TheFXListStore::lookup_fx_list(value);
    if !value.eq_ignore_ascii_case("NONE") && data.garrison_hit_kill_fx.is_none() {
        log::warn!("MissileAIUpdate: unresolved GarrisonHitKillFX '{}'", value);
    }
    Ok(())
}

fn parse_ignition_fx(
    _ini: &mut INI,
    data: &mut MissileAIUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.ignition_fx = TheFXListStore::lookup_fx_list(value);
    if !value.eq_ignore_ascii_case("NONE") && data.ignition_fx.is_none() {
        log::warn!("MissileAIUpdate: unresolved IgnitionFX '{}'", value);
    }
    Ok(())
}

const MISSILE_AI_UPDATE_FIELDS: &[FieldParse<MissileAIUpdateModuleData>] = &[
    FieldParse {
        token: "TryToFollowTarget",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.try_to_follow_target = v, tokens)
        },
    },
    FieldParse {
        token: "FuelLifetime",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.fuel_lifetime = v, tokens)
        },
    },
    FieldParse {
        token: "IgnitionDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.ignition_delay = v, tokens)
        },
    },
    FieldParse {
        token: "InitialVelocity",
        parse: |ini, data, tokens| {
            parse_velocity_field(ini, &mut |v| data.initial_velocity = v, tokens)
        },
    },
    FieldParse {
        token: "DistanceToTravelBeforeTurning",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.initial_distance = v, tokens)
        },
    },
    FieldParse {
        token: "DistanceToTargetBeforeDiving",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.dive_distance = v, tokens),
    },
    FieldParse {
        token: "DistanceToTargetForLock",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.lock_distance = v, tokens),
    },
    FieldParse {
        token: "IgnitionFX",
        parse: parse_ignition_fx,
    },
    FieldParse {
        token: "UseWeaponSpeed",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.use_weapon_speed = v, tokens)
        },
    },
    FieldParse {
        token: "DetonateOnNoFuel",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.detonate_on_no_fuel = v, tokens)
        },
    },
    FieldParse {
        token: "DistanceScatterWhenJammed",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.distance_scatter_when_jammed = v, tokens)
        },
    },
    FieldParse {
        token: "GarrisonHitKillRequiredKindOf",
        parse: |_ini, data, tokens| {
            data.garrison_hit_kill_kindof =
                parse_kind_of_mask("GarrisonHitKillRequiredKindOf", tokens);
            Ok(())
        },
    },
    FieldParse {
        token: "GarrisonHitKillForbiddenKindOf",
        parse: |_ini, data, tokens| {
            data.garrison_hit_kill_kindof_not =
                parse_kind_of_mask("GarrisonHitKillForbiddenKindOf", tokens);
            Ok(())
        },
    },
    FieldParse {
        token: "GarrisonHitKillCount",
        parse: |ini, data, tokens| {
            parse_unsigned_field(ini, &mut |v| data.garrison_hit_kill_count = v, tokens)
        },
    },
    FieldParse {
        token: "GarrisonHitKillFX",
        parse: parse_garrison_hit_kill_fx,
    },
    FieldParse {
        token: "DetonateCallsKill",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.detonate_calls_kill = v, tokens)
        },
    },
    FieldParse {
        token: "KillSelfDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.kill_self_delay = v, tokens)
        },
    },
];

impl MissileAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.ai_base,
            crate::object::update::ai_update_interface::AI_UPDATE_FIELDS,
            MISSILE_AI_UPDATE_FIELDS,
        )
    }
}

/// Missile AI Update Module
/// Matches C++ MissileAIUpdate class from MissileAIUpdate.cpp lines 97-127
#[derive(Debug)]
pub struct MissileAIUpdate {
    /// Module configuration data
    data: game_engine::common::thing::module::ModuleDataHandle,

    /// Owning projectile object id (for detonation effects)
    object_id: ObjectID,

    /// Current state in missile state machine
    state: MissileState,

    /// Frame when state was entered
    state_timestamp: UnsignedInt,

    /// Next frame to recalculate target position
    next_target_track_time: UnsignedInt,

    /// ID of object that launched this missile
    launcher_id: ObjectID,

    /// ID of target object (if targeting object)
    victim_id: ObjectID,

    /// Whether warhead is armed (can detonate)
    is_armed: bool,

    /// Frame when fuel expires
    fuel_expiration_date: UnsignedInt,

    /// Distance remaining before turning is allowed
    no_turn_dist_left: Real,

    /// Previous position (for distance tracking)
    prev_pos: Coord3D,
    /// Last pose passed to `update`. Used when the dual-world registry is empty
    /// so lock-distance / ignition still see a C++-faithful 2D range.
    last_known_pos: Option<Coord3D>,

    /// Maximum acceleration
    max_accel: Real,

    /// Weapon template for detonation
    detonation_weapon_tmpl: Option<Weak<WeaponTemplate>>,

    /// Exhaust particle system template
    exhaust_sys_tmpl: Option<Arc<ParticleSystemTemplate>>,

    /// Whether missile is tracking a moving target
    is_tracking_target: bool,

    /// Exhaust particle system ID
    exhaust_id: UnsignedInt, // Would be ParticleSystemID

    /// Extra weapon bonus flags from launcher
    extra_bonus_flags: crate::common::types::WeaponBonusConditionFlags,

    /// Original target position (for fallback)
    original_target_pos: Coord3D,

    /// Frames until countermeasure diversion occurs
    frames_till_decoyed: UnsignedInt,

    /// Whether missile does no damage (decoy mode)
    no_damage: bool,

    /// Whether missile has been jammed
    is_jammed: bool,
}

impl MissileAIUpdate {
    /// Create a new missile AI update module
    /// Matches C++ MissileAIUpdate::MissileAIUpdate from MissileAIUpdate.cpp lines 97-120
    pub fn new(data: ModuleDataHandle, current_frame: UnsignedInt) -> Self {
        let initial_distance = {
            let guard = data.read();
            guard.as_any().downcast_ref::<MissileAIUpdateModuleData>().expect("invalid MissileAI data").initial_distance
        };
        Self {
            data,
            object_id: INVALID_ID,
            state: MissileState::PreLaunch,
            state_timestamp: current_frame,
            next_target_track_time: UnsignedInt::MAX, // Never recalc by default
            launcher_id: INVALID_ID,
            victim_id: INVALID_ID,
            is_armed: false,
            fuel_expiration_date: 0,
            no_turn_dist_left: initial_distance,
            prev_pos: Coord3D::new(0.0, 0.0, 0.0),
            last_known_pos: None,
            max_accel: BIGNUM,
            detonation_weapon_tmpl: None,
            exhaust_sys_tmpl: None,
            is_tracking_target: false,
            exhaust_id: INVALID_PARTICLE_SYSTEM_ID,
            extra_bonus_flags: crate::common::types::WeaponBonusConditionFlags::none(),
            original_target_pos: Coord3D::new(0.0, 0.0, 0.0),
            frames_till_decoyed: 0,
            no_damage: false,
            is_jammed: false,
        }
    }

    fn data(&self) -> parking_lot::MappedRwLockReadGuard<'_, MissileAIUpdateModuleData> {
        game_engine::common::thing::module::ModuleDataGuard::map(self.data.read(), |data| {
            data.as_any().downcast_ref::<MissileAIUpdateModuleData>().expect("invalid MissileAI data")
        })
    }

    /// Switch to a new state
    /// Matches C++ MissileAIUpdate::switchToState from MissileAIUpdate.cpp lines 152-159
    fn switch_to_state(&mut self, new_state: MissileState, current_frame: UnsignedInt) {
        if self.state != new_state {
            self.state = new_state;
            self.state_timestamp = current_frame;
        }
    }

    fn exhaust_template_name(&self) -> String {
        self.exhaust_sys_tmpl
            .as_ref()
            .map(|template| template.name.as_str().to_string())
            .unwrap_or_default()
    }

    fn restore_exhaust_template_by_name(&mut self, name: String) {
        if name.is_empty() || self.exhaust_sys_tmpl.is_some() {
            return;
        }
        self.exhaust_sys_tmpl = Some(Arc::new(ParticleSystemTemplate::new(AsciiString::from(
            name.as_str(),
        ))));
    }

    fn create_exhaust(&mut self) {
        if self.exhaust_id != INVALID_PARTICLE_SYSTEM_ID {
            return;
        }
        let Some(template) = self.exhaust_sys_tmpl.as_ref() else {
            return;
        };
        let Some(manager) = TheParticleSystemManager::get() else {
            return;
        };
        if let Some(id) =
            manager.create_attached_particle_system_id(Some(template.name.as_str()), self.object_id)
        {
            self.exhaust_id = id;
        }
    }

    fn toss_exhaust(&mut self) {
        if self.exhaust_id == INVALID_PARTICLE_SYSTEM_ID {
            return;
        }
        if let Some(manager) = TheParticleSystemManager::get() {
            manager.destroy_particle_system(self.exhaust_id);
        }
        self.exhaust_id = INVALID_PARTICLE_SYSTEM_ID;
    }

    /// Launch missile at object or position
    /// Matches C++ MissileAIUpdate::projectileLaunchAtObjectOrPosition
    /// from MissileAIUpdate.cpp lines 164-183
    pub fn projectile_launch_at_object_or_position(
        &mut self,
        victim: Option<ObjectID>,
        victim_pos: &Coord3D,
        launch_pos: &Coord3D,
        launcher: Option<ObjectID>,
        detonation_weapon: Option<Weak<WeaponTemplate>>,
        exhaust_sys_override: Option<Arc<ParticleSystemTemplate>>,
    ) {
        self.launcher_id = launcher.unwrap_or(INVALID_ID);
        self.detonation_weapon_tmpl = detonation_weapon;
        // C++ MissileAIUpdate.cpp:178: the warhead inherits the launcher's
        // weapon-bonus condition flags at launch time.
        self.extra_bonus_flags = launcher
            .and_then(TheGameLogic::find_object_by_id)
            .and_then(|launcher_obj| {
                launcher_obj
                    .read()
                    .ok()
                    .map(|guard| guard.get_weapon_bonus_condition())
            })
            .unwrap_or_else(crate::common::types::WeaponBonusConditionFlags::none);

        self.projectile_fire_at_object_or_position(
            victim,
            victim_pos,
            launch_pos,
            exhaust_sys_override,
        );
    }

    /// Fire the missile (actual launch)
    /// Matches C++ MissileAIUpdate::projectileFireAtObjectOrPosition
    /// from MissileAIUpdate.cpp lines 191-275
    fn projectile_fire_at_object_or_position(
        &mut self,
        victim: Option<ObjectID>,
        victim_pos: &Coord3D,
        launch_pos: &Coord3D,
        exhaust_sys_override: Option<Arc<ParticleSystemTemplate>>,
    ) {
        self.exhaust_sys_tmpl = exhaust_sys_override;

        // Determine initial velocity (C++ uses detWeap->getWeaponSpeed when enabled).
        let (mut initial_vel_to_use, use_weapon_speed) = {
            let data = self.data();
            (data.initial_velocity, data.use_weapon_speed)
        };
        if use_weapon_speed {
            if let Some(weapon) = self
                .detonation_weapon_tmpl
                .as_ref()
                .and_then(|weak| weak.upgrade())
            {
                initial_vel_to_use = weapon.get_projectile_speed();
                // C++ MissileAIUpdate.cpp:198-211: m_maxAccel is only overridden
                // inside the UseWeaponSpeed branch; otherwise it stays BIGNUM.
                self.max_accel = initial_vel_to_use;
            }
        }

        // Calculate launch direction with Z boost for upward trajectory
        // Matches C++ lines 213-227
        let delta_z = victim_pos.z - launch_pos.z;
        let dx = victim_pos.x - launch_pos.x;
        let dy = victim_pos.y - launch_pos.y;
        let xy_dist = (dx * dx + dy * dy).sqrt().max(1.0);
        let _z_factor = if delta_z > 0.0 {
            delta_z / xy_dist
        } else {
            0.0
        };

        // The behavior wrapper applies the initial motive force and transform before delegating.

        self.switch_to_state(MissileState::Launch, TheGameLogic::get_frame());
        self.is_tracking_target = false;

        // Set up target tracking
        if victim.is_some() && self.data().try_to_follow_target {
            self.original_target_pos = *victim_pos;
            self.is_tracking_target = true;
            self.victim_id = victim.unwrap_or(INVALID_ID);
        } else {
            // C++ MissileAIUpdate.cpp:261-271: object victims with
            // TryToFollowTarget = No fall back to a coordinate shot.
            self.original_target_pos = *victim_pos;
            self.victim_id = INVALID_ID;
        }

        self.prev_pos = *launch_pos;
    }

    /// Handle collision with object or terrain
    /// Matches C++ MissileAIUpdate::projectileHandleCollision
    /// from MissileAIUpdate.cpp lines 279-361
    pub fn projectile_handle_collision(&mut self, other: Option<ObjectID>) -> bool {
        // Check if warhead is armed
        if !self.is_armed {
            return true; // Inert, no collision response
        }

        if other.is_none() && self.should_ignore_unexpected_ground_collision() {
            return true;
        }

        if let Some(other_id) = other {
            if let Some(template) = self
                .detonation_weapon_tmpl
                .as_ref()
                .and_then(|weak| weak.upgrade())
            {
                if !template.should_projectile_collide_with(
                    self.launcher_id,
                    self.object_id,
                    other_id,
                    self.victim_id,
                ) {
                    return true;
                }
            }

            // Special garrison kill logic
            // Matches C++ lines 316-352
            if self.handle_garrison_hit_kill(other_id) {
                return true;
            }
        }

        // Detonate on collision
        self.detonate();
        self.set_no_collisions_status();

        true
    }

    fn handle_garrison_hit_kill(&self, other_id: ObjectID) -> bool {
        // Wave 350: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.data().garrison_hit_kill_count == 0 {
            return false;
        }

        let Some(other_arc) = TheGameLogic::find_object_by_id(other_id) else {
            return false;
        };
        let contained_ids = {
            let Ok(other_guard) = other_arc.read() else {
                return false;
            };
            let Some(contain_handle) = other_guard.get_contain() else {
                return false;
            };
            let Ok(contain_guard) = contain_handle.lock() else {
                return false;
            };
            let immune = other_guard
                .get_garrison_contain_module_data()
                .ok()
                .map(|data| data.immune_to_clear_building_attacks)
                .unwrap_or(false);
            if contain_guard.get_contained_count() == 0
                || !contain_guard.is_garrisonable()
                || immune
            {
                return false;
            }
            contain_guard.get_contained_objects().into_owned()
        };

        let mut num_killed = 0;
        for contained_id in contained_ids {
            if num_killed >= self.data().garrison_hit_kill_count {
                break;
            }
            let Some(contained_arc) = TheGameLogic::find_object_by_id(contained_id) else {
                continue;
            };
            let Ok(mut contained_guard) = contained_arc.write() else {
                continue;
            };
            if contained_guard.is_effectively_dead()
                || !contained_guard.is_kind_of_multi(
                    self.data().garrison_hit_kill_kindof,
                    self.data().garrison_hit_kill_kindof_not,
                )
            {
                continue;
            }

            if self.launcher_id != INVALID_ID {
                let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(
                    self.launcher_id,
                    |launcher_guard| {
                        launcher_guard.score_the_kill(&contained_guard);
                    },
                );
            }
            contained_guard.kill(None, None);
            num_killed += 1;
        }

        if num_killed == 0 {
            return false;
        }

        let fx = self.data().garrison_hit_kill_fx.clone();
        if let Some(fx) = fx {
            let _ = fx.do_fx_obj(&other_arc, None);
        }
        let _ = TheGameLogic::destroy_object_by_id(self.object_id);
        true
    }

    /// Detonate the missile
    /// Matches C++ MissileAIUpdate::detonate from MissileAIUpdate.cpp lines 364-400
    fn detonate(&mut self) {
        // Wave 350: empty dual-world still enters KILL_SELF so leftover
        // ignition→detonate state matches C++ even in a host-only session.
        if dual_world_registry_unavailable() {
            self.switch_to_state(MissileState::KillSelf, TheGameLogic::get_frame());
            return;
        }

        let Some(obj_arc) = TheGameLogic::find_object_by_id(self.object_id) else {
            self.switch_to_state(MissileState::KillSelf, TheGameLogic::get_frame());
            return;
        };
        // C++ passes its source Object to synchronous weapon callbacks. Those
        // callbacks inspect and may damage objects, so retain only position
        // across firing, not the projectile's exclusive registry borrow.
        let obj_pos = match obj_arc.read() {
            Ok(obj) => *obj.get_position(),
            Err(_) => {
                self.switch_to_state(MissileState::KillSelf, TheGameLogic::get_frame());
                return;
            }
        };
        let weapon = self.detonation_weapon_tmpl.as_ref().and_then(Weak::upgrade);
        if let Some(template) = weapon.as_ref() {
            // Allocate under the store borrow, then fire after releasing it:
            // projectileless flight/damage can append to that same store.
            if let Ok(mut detonation) = crate::weapon::with_weapon_store(|store| {
                store.allocate_new_weapon(template, crate::weapon::WeaponSlotType::Primary)
            }) {
                if detonation.load_ammo_now(self.object_id).is_ok() {
                    let _ = detonation.fire_projectile_detonation_weapon(
                        self.object_id,
                        None,
                        Some(&obj_pos),
                        self.extra_bonus_flags,
                        !self.no_damage,
                    );
                }
            }
        }

        // C++ MissileAIUpdate.cpp:371-392 fires before reading current health
        // and applying ordered self-damage; callbacks may have changed it.
        let Ok(mut obj_guard) = obj_arc.write() else {
            self.switch_to_state(MissileState::KillSelf, TheGameLogic::get_frame());
            return;
        };
        let kill_projectile = weapon
            .as_ref()
            .map_or(!self.no_damage, |template| template.die_on_detonate);
        if kill_projectile {
            let max_health = obj_guard.get_max_health();
            let mut damage_info = DamageInfo {
                input: DamageInfoInput {
                    damage_type: DamageType::Unresistable,
                    death_type: DeathType::Detonated,
                    source_id: INVALID_ID,
                    amount: max_health,
                    ..Default::default()
                },
                ..Default::default()
            };
            let _ = obj_guard.attempt_damage(&mut damage_info);
        }

        if let Some(drawable) = obj_guard.get_drawable() {
            if let Ok(mut draw_guard) = drawable.write() {
                let _ = draw_guard.set_drawable_hidden(true);
            }
        }

        self.switch_to_state(MissileState::KillSelf, TheGameLogic::get_frame());
        obj_guard.set_status(ObjectStatusMaskType::MISSILE_KILLING_SELF, true);
    }

    /// Update missile state machine (per-frame update)
    /// Matches C++ MissileAIUpdate::update from MissileAIUpdate.cpp lines 628-745
    pub fn update(
        &mut self,
        current_frame: UnsignedInt,
        current_pos: Coord3D,
    ) -> GameLogicResult<()> {
        self.last_known_pos = Some(current_pos);

        // Update no-turn distance tracking
        if self.no_turn_dist_left > 0.0
            && matches!(
                self.state,
                MissileState::Ignition | MissileState::AttackNoTurn | MissileState::Attack
            )
        {
            let dist_this_turn = ((current_pos.x - self.prev_pos.x).powi(2)
                + (current_pos.y - self.prev_pos.y).powi(2)
                + (current_pos.z - self.prev_pos.z).powi(2))
            .sqrt();
            self.no_turn_dist_left -= dist_this_turn;
            self.prev_pos = current_pos;
        }

        // Handle countermeasure diversion
        if self.frames_till_decoyed > 0 && self.frames_till_decoyed <= current_frame {
            self.handle_countermeasure_diversion();
        }

        // Check if missile fell through world
        if current_pos.z < 0.0 {
            let _ = TheGameLogic::destroy_object_by_id(self.object_id);
            return Ok(());
        }

        // State machine
        match self.state {
            MissileState::PreLaunch => self.do_prelaunch_state(),
            MissileState::Launch => {
                self.do_launch_state(current_frame);
                // Special case: may transition to Ignition immediately
                if self.state == MissileState::Ignition {
                    self.do_ignition_state(current_frame);
                }
            }
            MissileState::Ignition => self.do_ignition_state(current_frame),
            MissileState::AttackNoTurn => self.do_attack_state(false, current_frame),
            MissileState::Attack => self.do_attack_state(true, current_frame),
            MissileState::Kill => self.do_kill_state(current_frame),
            MissileState::KillSelf => self.do_kill_self_state(current_frame),
            MissileState::Dead => self.do_dead_state(),
        }

        self.handle_bridge_layer_collision();

        Ok(())
    }

    fn handle_bridge_layer_collision(&mut self) {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(object_arc) = TheGameLogic::find_object_by_id(self.object_id) else {
            return;
        };
        let Ok(mut object_guard) = object_arc.write() else {
            return;
        };
        let old_layer = object_guard.get_layer();
        let terrain_logic = crate::terrain::get_terrain_logic();
        let Ok(terrain) = terrain_logic.read() else {
            return;
        };

        let new_layer_path = terrain.get_highest_layer_for_destination(object_guard.get_position());
        let new_layer = terrain_layer_to_logic_layer(new_layer_path);
        object_guard.set_layer(new_layer);

        if !self.projectile_is_armed()
            || old_layer == PathfindLayerEnum::Ground
            || new_layer != PathfindLayerEnum::Ground
        {
            return;
        }

        let mut test_pos = *object_guard.get_position();
        test_pos.z = 9999.0;
        let test_layer = terrain.get_highest_layer_for_destination(&test_pos);
        if terrain_layer_to_logic_layer(test_layer) != old_layer {
            return;
        }

        const FUDGE: Real = 2.0;
        test_pos.z =
            terrain.get_layer_height(test_pos.x, test_pos.y, test_layer, None, true) + FUDGE;
        let _ = object_guard.set_position(&test_pos);
        drop(object_guard);
        drop(terrain);
        self.detonate();
    }

    fn handle_countermeasure_diversion(&mut self) {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        self.frames_till_decoyed = 0;
        self.no_damage = true;

        let Some(victim_arc) = TheGameLogic::find_object_by_id(self.victim_id) else {
            return;
        };
        let Some(missile_arc) = TheGameLogic::find_object_by_id(self.object_id) else {
            return;
        };

        let target_id = {
            let Ok(missile_guard) = missile_arc.read() else {
                return;
            };
            let Ok(victim_guard) = victim_arc.read() else {
                return;
            };
            missile_guard.calculate_countermeasure_to_divert_to(&victim_guard)
        };
        if target_id == INVALID_ID {
            return;
        }

        let Some(target_arc) = TheGameLogic::find_object_by_id(target_id) else {
            return;
        };
        let Ok(target_guard) = target_arc.read() else {
            return;
        };
        let target_pos = *target_guard.get_position();
        let target_id = target_guard.get_id();
        drop(target_guard);

        let ai = missile_arc
            .read()
            .ok()
            .and_then(|missile_guard| missile_guard.get_ai_update_interface());
        if let Some(ai) = ai {
            ai.ai_move_to_object(target_id, CMD_FROM_AI);
        }

        self.original_target_pos = target_pos;
        self.is_tracking_target = true;
        self.victim_id = target_id;
    }

    /// Pre-launch state: disable movement
    /// Matches C++ MissileAIUpdate::doPrelaunchState from MissileAIUpdate.cpp lines 403-411
    fn do_prelaunch_state(&mut self) {
        self.set_locomotor_acceleration_and_turn(0.0, 0.0);
    }

    /// Launch state: wait for ignition delay
    /// Matches C++ MissileAIUpdate::doLaunchState from MissileAIUpdate.cpp lines 434-448
    fn do_launch_state(&mut self, current_frame: UnsignedInt) {
        self.set_locomotor_acceleration_and_turn(0.0, 0.0);

        let delay = self.data().ignition_delay;
        if frame_timing::ignition_ready(current_frame, self.state_timestamp, delay) {
            self.switch_to_state(MissileState::Ignition, current_frame);
        }
    }

    /// Ignition state: arm warhead, start exhaust, enable movement
    /// Matches C++ MissileAIUpdate::doIgnitionState from MissileAIUpdate.cpp lines 451-474
    fn do_ignition_state(&mut self, current_frame: UnsignedInt) {
        self.set_locomotor_acceleration_and_turn(self.max_accel, 0.0);

        let ignition_fx = self.data().ignition_fx.clone();
        if let Some(fx) = ignition_fx {
            if let Some(object_arc) = TheGameLogic::find_object_by_id(self.object_id) {
                let _ = fx.do_fx_obj(&object_arc, None);
            } else {
                // Live host: leftover OBJECT_REGISTRY is empty. C++ doFXObj
                // still runs on the missile via leftover manager + host pose.
                let _ = fx.do_fx_obj_ids(self.object_id, None, None);
            }
        }
        self.create_exhaust();

        // C++ arms the warhead even if FX / exhaust / locomotor walks fail.
        self.is_armed = true;

        let fuel_lifetime = self.data().fuel_lifetime;
        self.fuel_expiration_date = frame_timing::fuel_expiration(current_frame, fuel_lifetime);

        self.switch_to_state(MissileState::AttackNoTurn, current_frame);
    }

    /// Attack state: fly toward target with optional turning
    /// Matches C++ MissileAIUpdate::doAttackState from MissileAIUpdate.cpp lines 477-554
    fn do_attack_state(&mut self, turn_ok: bool, current_frame: UnsignedInt) {
        // Check fuel expiration
        if current_frame >= self.fuel_expiration_date {
            let detonate_on_no_fuel = self.data().detonate_on_no_fuel;
            if detonate_on_no_fuel {
                self.detonate();
                return;
            }

            self.set_locomotor_acceleration_and_turn(0.0, 0.0);
            self.toss_exhaust();
        } else {
            self.set_locomotor_acceleration_and_turn(
                self.max_accel,
                if turn_ok { BIGNUM } else { 0.0 },
            );
        }

        // Check lock distance for terminal guidance
        if self.handle_lock_distance(current_frame) {
            return;
        }

        // Check dive distance
        self.handle_dive_distance();

        // Check if traveled far enough to enable turning
        if self.no_turn_dist_left <= 0.0 {
            self.switch_to_state(MissileState::Attack, current_frame);
        }

        if self.is_tracking_target && self.current_goal_object().is_none() {
            self.airborne_target_gone(current_frame);
        }
    }

    fn handle_lock_distance(&mut self, current_frame: UnsignedInt) -> bool {
        let mut lock_distance = self.data().lock_distance;
        if lock_distance <= 0.0 {
            return false;
        }

        let Some(distance_to_target_sq) = self.distance_to_goal_2d_squared() else {
            return false;
        };

        if !self.is_tracking_target {
            lock_distance *= 0.5;
        }

        if distance_to_target_sq < lock_distance * lock_distance {
            if !self.is_tracking_target {
                if let Some(ai) = self.current_ai_interface() {
                    ai.ai_move_to_position(&self.original_target_pos, false, CMD_FROM_AI);
                }
            }
            self.switch_to_state(MissileState::Kill, current_frame);
            return true;
        }

        false
    }

    fn handle_dive_distance(&self) {
        let dive_distance = self.data().dive_distance;
        if dive_distance <= 0.0 {
            return;
        }
        let Some(ai) = self.current_ai_interface() else {
            return;
        };
        let mut has_loco = false;
        ai.with_cur_locomotor(&mut |_| has_loco = true);
        if !has_loco {
            return;
        }
        let Some(distance_to_target_sq) = self.distance_to_goal_position_2d_squared() else {
            return;
        };
        ai.with_cur_locomotor_mut(&mut |loco| {
            if loco.preferred_height > 0.0
                && distance_to_target_sq < dive_distance * dive_distance
            {
                loco.set_precise_z_pos(true);
            }
        });
    }

    fn distance_to_goal_2d_squared(&self) -> Option<Real> {
        let missile_pos = self.current_object_position()?;
        let goal_pos = if self.is_tracking_target {
            self.current_goal_object()
                .and_then(|goal| goal.read().ok().map(|guard| *guard.get_position()))
        } else {
            self.current_ai_interface()
                .and_then(|ai| ai.get_path_destination())
                .or(Some(self.original_target_pos))
        }?;

        let dx = missile_pos.x - goal_pos.x;
        let dy = missile_pos.y - goal_pos.y;
        Some(dx * dx + dy * dy)
    }

    fn distance_to_goal_position_2d_squared(&self) -> Option<Real> {
        let missile_pos = self.current_object_position()?;
        let goal_pos = self
            .current_ai_interface()
            .and_then(|ai| ai.get_path_destination())
            .or(Some(self.original_target_pos))?;
        let dx = missile_pos.x - goal_pos.x;
        let dy = missile_pos.y - goal_pos.y;
        Some(dx * dx + dy * dy)
    }

    fn current_goal_position(&self) -> Coord3D {
        self.current_ai_interface()
            .and_then(|ai| ai.get_path_destination())
            .unwrap_or(self.original_target_pos)
    }

    fn should_ignore_unexpected_ground_collision(&self) -> bool {
        let Some(pos) = self.current_object_position() else {
            return false;
        };
        let delta = pos - self.current_goal_position();

        delta.z > PATHFIND_CELL_SIZE_F && delta.length() > 3.0 * PATHFIND_CELL_SIZE_F
    }

    fn set_no_collisions_status(&self) {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(obj_arc) = TheGameLogic::find_object_by_id(self.object_id) else {
            return;
        };
        if let Ok(mut obj_guard) = obj_arc.write() {
            obj_guard.set_status(ObjectStatusMaskType::NO_COLLISIONS, true);
        };
    }

    fn current_object_position(&self) -> Option<Coord3D> {
        if !dual_world_registry_unavailable() {
            if let Some(pos) = TheGameLogic::find_object_by_id(self.object_id)
                .and_then(|object| object.read().ok().map(|guard| *guard.get_position()))
            {
                return Some(pos);
            }
        }
        self.last_known_pos
    }

    fn current_ai_interface(
        &self,
    ) -> Option<Arc<std::sync::Mutex<dyn crate::modules::AIUpdateInterface>>> {
        // Wave 350: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        TheGameLogic::find_object_by_id(self.object_id).and_then(|object| {
            object
                .read()
                .ok()
                .and_then(|guard| guard.get_ai_update_interface())
        })
    }

    fn current_goal_object(&self) -> Option<Arc<std::sync::RwLock<Object>>> {
        // Wave 350: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let ai = self.current_ai_interface()?;
        let goal_id = ai.lock().ok()?.get_goal_object_id();
        if goal_id == crate::common::INVALID_ID {
            return None;
        }
        crate::object::registry::OBJECT_REGISTRY.get_object(goal_id)
    }

    fn set_locomotor_acceleration_and_turn(&self, acceleration: Real, turn_rate: Real) {
        let Some(ai) = self.current_ai_interface() else {
            return;
        };
        ai.with_cur_locomotor_mut(&mut |loco| {
            loco.set_max_acceleration(acceleration);
            loco.set_max_turn_rate(turn_rate);
        });
    }

    fn current_locomotor_pristine_speed(&self) -> Option<Real> {
        let ai = self.current_ai_interface()?;
        let mut speed = None;
        ai.with_cur_locomotor(&mut |loco| {
            speed = Some(loco.get_max_speed_for_condition(BodyDamageType::Pristine));
        });
        speed
    }

    /// Kill state: precise terminal guidance to target
    /// Matches C++ MissileAIUpdate::doKillState from MissileAIUpdate.cpp lines 557-611
    fn do_kill_state(&mut self, current_frame: UnsignedInt) {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        // Check fuel
        if current_frame >= self.fuel_expiration_date {
            let detonate_on_no_fuel = self.data().detonate_on_no_fuel;
            if detonate_on_no_fuel {
                self.detonate();
                return;
            }

            // Lost target, fall back
            self.airborne_target_gone(current_frame);
            return;
        }

        let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(self.object_id, |guard| {
            guard.set_status(ObjectStatusMaskType::BRAKING, true);
        });

        self.set_locomotor_acceleration_and_turn(self.max_accel, BIGNUM);

        if self
            .current_ai_interface()
            .map(|ai| ai.is_idle())
            .unwrap_or(false)
        {
            if let Some(goal) = self.current_goal_object() {
                let close_enough = self.current_locomotor_pristine_speed().unwrap_or(1.0);
                if self.distance_to_goal_bounding_sphere_3d_squared(&goal)
                    < close_enough * close_enough
                {
                    if let Some(goal_pos) = goal.read().ok().map(|guard| *guard.get_position()) {
                        let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(
                            self.object_id,
                            |guard| {
                                let _ = guard.set_position(&goal_pos);
                            },
                        );
                    }
                    self.detonate();
                } else if let Some(goal_id) = goal.read().ok().map(|guard| guard.get_id()) {
                    if let Some(ai) = self.current_ai_interface() {
                        ai.ai_move_to_object(goal_id, CMD_FROM_AI);
                    }
                }
            } else {
                self.detonate();
            }
        }

        if self.is_tracking_target && self.current_goal_object().is_none() {
            self.airborne_target_gone(current_frame);
        }
    }

    fn distance_to_goal_bounding_sphere_3d_squared(
        &self,
        goal: &Arc<std::sync::RwLock<Object>>,
    ) -> Real {
        // Wave 350: empty dual-world → Real::MAX.
        if dual_world_registry_unavailable() {
            return Real::MAX;
        }

        let Some(missile) = TheGameLogic::find_object_by_id(self.object_id) else {
            return Real::MAX;
        };
        let Ok(missile_guard) = missile.read() else {
            return Real::MAX;
        };
        let Ok(goal_guard) = goal.read() else {
            return Real::MAX;
        };

        let missile_pos = missile_guard.get_position();
        let goal_pos = goal_guard.get_position();
        let missile_geom = missile_guard.get_geometry_info();
        let goal_geom = goal_guard.get_geometry_info();
        let missile_center_z =
            missile_pos.z + (missile_geom.bounds().min.z + missile_geom.bounds().max.z) * 0.5;
        let goal_center_z =
            goal_pos.z + (goal_geom.bounds().min.z + goal_geom.bounds().max.z) * 0.5;
        let dx = missile_pos.x - goal_pos.x;
        let dy = missile_pos.y - goal_pos.y;
        let dz = missile_center_z - goal_center_z;
        let center_dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let radius_sum =
            missile_geom.get_bounding_sphere_radius() + goal_geom.get_bounding_sphere_radius();
        let boundary_dist = if center_dist <= radius_sum {
            0.0
        } else {
            center_dist - radius_sum
        };
        boundary_dist * boundary_dist
    }

    /// Kill self state: delay before final destruction
    /// Matches C++ MissileAIUpdate::doKillSelfState from MissileAIUpdate.cpp lines 413-431
    fn do_kill_self_state(&mut self, current_frame: UnsignedInt) {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        // Hold in this state for delay frames
        if frame_timing::hold_for_contrail(
            current_frame,
            self.state_timestamp,
            self.data().kill_self_delay,
        ) {
            return;
        }

        if self.detonation_weapon_tmpl.is_some() {
            if self.data().detonate_calls_kill {
                let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(
                    self.object_id,
                    |obj_guard| {
                        obj_guard.kill(None, None);
                    },
                );
            } else {
                let _ = TheGameLogic::destroy_object_by_id(self.object_id);
            }
        }

        self.switch_to_state(MissileState::Dead, current_frame);
    }

    /// Dead state: no longer active
    /// Matches C++ MissileAIUpdate::doDeadState from MissileAIUpdate.cpp lines 614-622
    fn do_dead_state(&mut self) {
        self.set_locomotor_acceleration_and_turn(0.0, 0.0);
    }

    /// Handle lost airborne target
    /// Matches C++ MissileAIUpdate::airborneTargetGone from MissileAIUpdate.cpp lines 759-765
    fn airborne_target_gone(&mut self, current_frame: UnsignedInt) {
        // Run out of fuel immediately
        self.fuel_expiration_date = current_frame;
        self.switch_to_state(MissileState::KillSelf, current_frame);
    }

    /// Set frames until countermeasure diversion
    /// Matches C++ MissileAIUpdate::setFramesTillCountermeasureDiversionOccurs
    /// from MissileAIUpdate.cpp lines 770-774
    pub fn set_frames_till_countermeasure_diversion_occurs(
        &mut self,
        frames: UnsignedInt,
        current_frame: UnsignedInt,
    ) {
        self.frames_till_decoyed = current_frame + frames;
    }

    /// Mark missile as jammed by ECM
    /// Matches C++ MissileAIUpdate::projectileNowJammed from MissileAIUpdate.cpp lines 777-809
    pub fn projectile_now_jammed(&mut self) {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if self.is_jammed {
            return; // Already jammed
        }

        let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(self.object_id, |guard| {
            guard.set_model_condition_state(MODELCONDITION_JAMMED);
        });

        let scatter = self.data().distance_scatter_when_jammed;
        let mut target_position = if self.is_tracking_target {
            self.current_goal_object()
                .and_then(|goal| goal.read().ok().map(|guard| *guard.get_position()))
                .unwrap_or_else(|| self.current_goal_position())
        } else {
            self.current_goal_position()
        };

        target_position.x += get_game_logic_random_value_real(-scatter, scatter);
        target_position.y += get_game_logic_random_value_real(-scatter, scatter);
        if let Some(terrain) = TheTerrainLogic::get() {
            let layer = terrain.get_highest_layer_for_destination(&target_position);
            target_position.z =
                terrain.get_layer_height(target_position.x, target_position.y, layer);
        }

        if let Some(ai) = self.current_ai_interface() {
            ai.ai_move_to_position(&target_position, false, CMD_FROM_AI);
        }

        self.is_tracking_target = false;
        self.original_target_pos = target_position;
        self.victim_id = INVALID_ID;
        // C++ MissileAIUpdate.cpp:777-807 does not latch m_isJammed here.
        // Only the existing/restored true flag suppresses repeated scatter.
    }

    /// Check if missile is armed
    pub fn projectile_is_armed(&self) -> bool {
        self.is_armed
    }

    /// Get launcher ID
    pub fn projectile_get_launcher_id(&self) -> ObjectID {
        self.launcher_id
    }
}

/// Behavior module wrapper so MissileAIUpdate participates in the update scheduler.
pub struct MissileAIUpdateBehavior {
    object: Weak<std::sync::RwLock<Object>>,
    pub(crate) update: MissileAIUpdate,
}

impl MissileAIUpdateBehavior {
    pub fn new(
        object: Arc<std::sync::RwLock<Object>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<MissileAIUpdateModuleData>() {
            return Err("Invalid MissileAIUpdate module data".into());
        }
        let current_frame = TheGameLogic::get_frame();
        let mut update = MissileAIUpdate::new(module_data, current_frame);
        if let Ok(guard) = object.read() {
            update.object_id = guard.get_id();
        }
        Ok(Self {
            object: Arc::downgrade(&object),
            update,
        })
    }

    pub fn update_mut(&mut self) -> &mut MissileAIUpdate {
        &mut self.update
    }

    pub fn set_frames_till_countermeasure_diversion_occurs(
        &mut self,
        frames: UnsignedInt,
        current_frame: UnsignedInt,
    ) {
        self.update
            .set_frames_till_countermeasure_diversion_occurs(frames, current_frame);
    }

    pub fn projectile_launch_at_object_or_position(
        &mut self,
        victim: Option<ObjectID>,
        victim_pos: &Coord3D,
        launcher: Option<ObjectID>,
        weapon_slot: WeaponSlotType,
        specific_barrel_to_use: i32,
        detonation_weapon: Option<Weak<WeaponTemplate>>,
        exhaust_sys_override: Option<Arc<ParticleSystemTemplate>>,
    ) {
        let launch_pos = if let Some(projectile_arc) = self.object.upgrade() {
            let _ = WeaponTemplate::position_projectile_for_launch(
                &projectile_arc,
                launcher.unwrap_or(INVALID_ID),
                weapon_slot,
                specific_barrel_to_use,
            );
            let launch_pos = projectile_arc
                .read()
                .map(|obj| obj.get_position().clone())
                .unwrap_or_else(|_| Coord3D::new(0.0, 0.0, 0.0));

            if let Ok(obj_guard) = projectile_arc.read() {
                if let Some(ai) = obj_guard.get_ai_update_interface() {
                    if victim.is_some() && self.update.data().try_to_follow_target {
                        ai.ai_move_to_object(victim.unwrap_or(INVALID_ID), CMD_FROM_AI);
                    } else {
                        // C++ MissileAIUpdate.cpp:261-271: object victims with
                        // TryToFollowTarget = No also fall back to a coordinate shot.
                        let mut initial_pos = *victim_pos;
                        if self.update.data().lock_distance > 0.0 {
                            initial_pos.z += APPROACH_HEIGHT;
                        }
                        ai.ai_move_to_position(&initial_pos, false, CMD_FROM_AI);
                    }
                }
            }

            if let Ok(mut obj_guard) = projectile_arc.write() {
                let (mut initial_vel, use_weapon_speed) = {
                    let data = self.update.data();
                    (data.initial_velocity, data.use_weapon_speed)
                };
                if use_weapon_speed {
                    if let Some(weapon) = detonation_weapon.as_ref().and_then(|weak| weak.upgrade())
                    {
                        initial_vel = weapon.get_projectile_speed();
                    }
                }
                let launch_ai = obj_guard.get_ai_update_interface();
                drop(obj_guard);
                if let Some(ai) = launch_ai {
                    if use_weapon_speed {
                        // C++ MissileAIUpdate.cpp:198-211: locomotor speed and
                        // acceleration caps are only overridden when UseWeaponSpeed
                        // is set; otherwise the authored locomotor limits stand.
                        if let Ok(mut ai_guard) = ai.try_lock() {
                            ai_guard.with_cur_locomotor_mut(&mut |loco| {
                                loco.set_max_speed(initial_vel);
                                loco.set_max_acceleration(initial_vel);
                            });
                        }
                    }
                }
                if let Ok(mut obj_guard) = projectile_arc.write() {
                    let dx = victim_pos.x - launch_pos.x;
                    let dy = victim_pos.y - launch_pos.y;
                    let delta_z = victim_pos.z - launch_pos.z;
                    let mut xy_dist = (dx * dx + dy * dy).sqrt();
                    if xy_dist < 1.0 {
                        xy_dist = 1.0;
                    }
                    let z_factor = if delta_z > 0.0 {
                        delta_z / xy_dist
                    } else {
                        0.0
                    };

                    let mut dir = obj_guard.get_transform_matrix().x_axis.truncate();
                    if dir.length_squared() < 1e-6 {
                        dir = Coord3D::new(dx, dy, delta_z);
                    }
                    if dir.length_squared() > 1e-6 {
                        dir = dir.normalize();
                    } else {
                        dir = Coord3D::new(1.0, 0.0, 0.0);
                    }
                    dir.z += 2.0 * z_factor;
                    if dir.length_squared() > 1e-6 {
                        dir = dir.normalize();
                    }

                    if let Some(physics) = obj_guard.get_physics() {
                        let force_mag = physics.get_mass() * initial_vel;
                        let force = dir * force_mag;
                        physics.apply_motive_force(&force);
                    }

                    let obj_pos = *obj_guard.get_position();
                    let transform = crate::common::build_transform_matrix(obj_pos, dir);
                    obj_guard.set_transform_matrix(&transform);
                }
            }

            launch_pos
        } else {
            Coord3D::new(0.0, 0.0, 0.0)
        };

        self.update.projectile_launch_at_object_or_position(
            victim,
            victim_pos,
            &launch_pos,
            launcher,
            detonation_weapon,
            exhaust_sys_override,
        );
    }
}

impl UpdateModuleInterface for MissileAIUpdateBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        let Some(object) = self.object.upgrade() else {
            return Ok(UPDATE_SLEEP_NONE);
        };
        let current_frame = TheGameLogic::get_frame();
        let position = object
            .read()
            .map_err(|_| "MissileAIUpdateBehavior object lock poisoned")?
            .get_position()
            .clone();
        self.update
            .update(current_frame, position)
            .map_err(|err| Box::new(err) as Box<dyn std::error::Error + Send + Sync>)?;
        Ok(UPDATE_SLEEP_NONE)
    }
}

impl ProjectileUpdateInterface for MissileAIUpdateBehavior {
    fn projectile_update(&mut self, _object_id: ObjectID, _delta_time: Real) {
        let _ = UpdateModuleInterface::update(self);
    }

    fn projectile_get_launcher_id(&self) -> ObjectID {
        self.update.projectile_get_launcher_id()
    }

    fn projectile_now_jammed(&mut self) {
        if let Some(object) = self.object.upgrade() {
            if let Ok(mut guard) = object.write() {
                guard.set_model_condition_state(MODELCONDITION_JAMMED);
            }
        }
        self.update.projectile_now_jammed();
    }

    fn set_frames_till_countermeasure_diversion_occurs(
        &mut self,
        frames: UnsignedInt,
        current_frame: UnsignedInt,
    ) {
        self.set_frames_till_countermeasure_diversion_occurs(frames, current_frame);
    }
}

impl BehaviorModuleInterface for MissileAIUpdateBehavior {
    fn get_module_name(&self) -> &'static str {
        "MissileAIUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_projectile_update_interface(&mut self) -> Option<&mut dyn ProjectileUpdateInterface> {
        Some(self)
    }
}

pub struct MissileAIUpdateFactory;
impl MissileAIUpdateFactory {
    pub fn create_behavior(
        thing: Arc<std::sync::RwLock<Object>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(MissileAIUpdateBehavior::new(thing, module_data)?))
    }
}

impl Snapshotable for MissileAIUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut object_id = self.object_id;
        xfer.xfer_object_id(&mut object_id)
            .map_err(|e| format!("MissileAIUpdate crc object_id: {:?}", e))?;
        let mut state: i32 = self.state as i32;
        xfer.xfer_int(&mut state)
            .map_err(|e| format!("MissileAIUpdate crc state: {:?}", e))?;
        let mut state_timestamp = self.state_timestamp;
        xfer.xfer_unsigned_int(&mut state_timestamp)
            .map_err(|e| format!("MissileAIUpdate crc state_timestamp: {:?}", e))?;
        let mut next_target_track_time = self.next_target_track_time;
        xfer.xfer_unsigned_int(&mut next_target_track_time)
            .map_err(|e| format!("MissileAIUpdate crc next_target_track_time: {:?}", e))?;
        let mut launcher_id = self.launcher_id;
        xfer.xfer_object_id(&mut launcher_id)
            .map_err(|e| format!("MissileAIUpdate crc launcher_id: {:?}", e))?;
        let mut victim_id = self.victim_id;
        xfer.xfer_object_id(&mut victim_id)
            .map_err(|e| format!("MissileAIUpdate crc victim_id: {:?}", e))?;
        let mut is_armed = self.is_armed;
        xfer.xfer_bool(&mut is_armed)
            .map_err(|e| format!("MissileAIUpdate crc is_armed: {:?}", e))?;
        let mut fuel_expiration_date = self.fuel_expiration_date;
        xfer.xfer_unsigned_int(&mut fuel_expiration_date)
            .map_err(|e| format!("MissileAIUpdate crc fuel_expiration_date: {:?}", e))?;
        let mut no_turn_dist_left = self.no_turn_dist_left;
        xfer.xfer_real(&mut no_turn_dist_left)
            .map_err(|e| format!("MissileAIUpdate crc no_turn_dist_left: {:?}", e))?;
        let mut prev_pos_x = self.prev_pos.x;
        xfer.xfer_real(&mut prev_pos_x)
            .map_err(|e| format!("MissileAIUpdate crc prev_pos.x: {:?}", e))?;
        let mut prev_pos_y = self.prev_pos.y;
        xfer.xfer_real(&mut prev_pos_y)
            .map_err(|e| format!("MissileAIUpdate crc prev_pos.y: {:?}", e))?;
        let mut prev_pos_z = self.prev_pos.z;
        xfer.xfer_real(&mut prev_pos_z)
            .map_err(|e| format!("MissileAIUpdate crc prev_pos.z: {:?}", e))?;
        let mut max_accel = self.max_accel;
        xfer.xfer_real(&mut max_accel)
            .map_err(|e| format!("MissileAIUpdate crc max_accel: {:?}", e))?;
        let mut exhaust_name = self.exhaust_template_name();
        xfer.xfer_ascii_string(&mut exhaust_name)
            .map_err(|e| format!("MissileAIUpdate crc exhaust_name: {:?}", e))?;
        let mut is_tracking_target = self.is_tracking_target;
        xfer.xfer_bool(&mut is_tracking_target)
            .map_err(|e| format!("MissileAIUpdate crc is_tracking_target: {:?}", e))?;
        let mut extra_bonus_flags = self.extra_bonus_flags.bits();
        xfer.xfer_unsigned_int(&mut extra_bonus_flags)
            .map_err(|e| format!("MissileAIUpdate crc extra_bonus_flags: {:?}", e))?;
        let mut exhaust_id = self.exhaust_id;
        xfer.xfer_unsigned_int(&mut exhaust_id)
            .map_err(|e| format!("MissileAIUpdate crc exhaust_id: {:?}", e))?;
        let mut original_target_pos_x = self.original_target_pos.x;
        xfer.xfer_real(&mut original_target_pos_x)
            .map_err(|e| format!("MissileAIUpdate crc original_target_pos.x: {:?}", e))?;
        let mut original_target_pos_y = self.original_target_pos.y;
        xfer.xfer_real(&mut original_target_pos_y)
            .map_err(|e| format!("MissileAIUpdate crc original_target_pos.y: {:?}", e))?;
        let mut original_target_pos_z = self.original_target_pos.z;
        xfer.xfer_real(&mut original_target_pos_z)
            .map_err(|e| format!("MissileAIUpdate crc original_target_pos.z: {:?}", e))?;
        let mut frames_till_decoyed = self.frames_till_decoyed;
        xfer.xfer_unsigned_int(&mut frames_till_decoyed)
            .map_err(|e| format!("MissileAIUpdate crc frames_till_decoyed: {:?}", e))?;
        let mut no_damage = self.no_damage;
        xfer.xfer_bool(&mut no_damage)
            .map_err(|e| format!("MissileAIUpdate crc no_damage: {:?}", e))?;
        let mut is_jammed = self.is_jammed;
        xfer.xfer_bool(&mut is_jammed)
            .map_err(|e| format!("MissileAIUpdate crc is_jammed: {:?}", e))?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        xfer.xfer_object_id(&mut self.object_id)
            .map_err(|e| format!("MissileAIUpdate xfer object_id: {:?}", e))?;
        let mut state: i32 = self.state as i32;
        xfer.xfer_int(&mut state)
            .map_err(|e| format!("MissileAIUpdate xfer state: {:?}", e))?;
        self.state = match state {
            0 => MissileState::PreLaunch,
            1 => MissileState::Launch,
            2 => MissileState::Ignition,
            3 => MissileState::AttackNoTurn,
            4 => MissileState::Attack,
            5 => MissileState::Kill,
            6 => MissileState::KillSelf,
            _ => MissileState::Dead,
        };
        xfer.xfer_unsigned_int(&mut self.state_timestamp)
            .map_err(|e| format!("MissileAIUpdate xfer state_timestamp: {:?}", e))?;
        xfer.xfer_unsigned_int(&mut self.next_target_track_time)
            .map_err(|e| format!("MissileAIUpdate xfer next_target_track_time: {:?}", e))?;
        xfer.xfer_object_id(&mut self.launcher_id)
            .map_err(|e| format!("MissileAIUpdate xfer launcher_id: {:?}", e))?;
        xfer.xfer_object_id(&mut self.victim_id)
            .map_err(|e| format!("MissileAIUpdate xfer victim_id: {:?}", e))?;
        xfer.xfer_bool(&mut self.is_armed)
            .map_err(|e| format!("MissileAIUpdate xfer is_armed: {:?}", e))?;
        xfer.xfer_unsigned_int(&mut self.fuel_expiration_date)
            .map_err(|e| format!("MissileAIUpdate xfer fuel_expiration_date: {:?}", e))?;
        xfer.xfer_real(&mut self.no_turn_dist_left)
            .map_err(|e| format!("MissileAIUpdate xfer no_turn_dist_left: {:?}", e))?;
        xfer.xfer_real(&mut self.prev_pos.x)
            .map_err(|e| format!("MissileAIUpdate xfer prev_pos.x: {:?}", e))?;
        xfer.xfer_real(&mut self.prev_pos.y)
            .map_err(|e| format!("MissileAIUpdate xfer prev_pos.y: {:?}", e))?;
        xfer.xfer_real(&mut self.prev_pos.z)
            .map_err(|e| format!("MissileAIUpdate xfer prev_pos.z: {:?}", e))?;
        xfer.xfer_real(&mut self.max_accel)
            .map_err(|e| format!("MissileAIUpdate xfer max_accel: {:?}", e))?;
        let mut exhaust_name = self.exhaust_template_name();
        xfer.xfer_ascii_string(&mut exhaust_name)
            .map_err(|e| format!("MissileAIUpdate xfer exhaust_name: {:?}", e))?;
        if xfer.is_reading() {
            self.restore_exhaust_template_by_name(exhaust_name);
        }
        xfer.xfer_bool(&mut self.is_tracking_target)
            .map_err(|e| format!("MissileAIUpdate xfer is_tracking_target: {:?}", e))?;
        let mut extra_bonus_flags = self.extra_bonus_flags.bits();
        xfer.xfer_unsigned_int(&mut extra_bonus_flags)
            .map_err(|e| format!("MissileAIUpdate xfer extra_bonus_flags: {:?}", e))?;
        self.extra_bonus_flags =
            crate::common::types::WeaponBonusConditionFlags::from_bits_truncate(extra_bonus_flags);
        xfer.xfer_unsigned_int(&mut self.exhaust_id)
            .map_err(|e| format!("MissileAIUpdate xfer exhaust_id: {:?}", e))?;
        xfer.xfer_real(&mut self.original_target_pos.x)
            .map_err(|e| format!("MissileAIUpdate xfer original_target_pos.x: {:?}", e))?;
        xfer.xfer_real(&mut self.original_target_pos.y)
            .map_err(|e| format!("MissileAIUpdate xfer original_target_pos.y: {:?}", e))?;
        xfer.xfer_real(&mut self.original_target_pos.z)
            .map_err(|e| format!("MissileAIUpdate xfer original_target_pos.z: {:?}", e))?;
        xfer.xfer_unsigned_int(&mut self.frames_till_decoyed)
            .map_err(|e| format!("MissileAIUpdate xfer frames_till_decoyed: {:?}", e))?;
        xfer.xfer_bool(&mut self.no_damage)
            .map_err(|e| format!("MissileAIUpdate xfer no_damage: {:?}", e))?;
        xfer.xfer_bool(&mut self.is_jammed)
            .map_err(|e| format!("MissileAIUpdate xfer is_jammed: {:?}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::drawable::{DrawableExt, DrawableType};
    use game_engine::system::{xfer_load::XferLoad, xfer_save::XferSave};
    use std::io::Cursor;
    use std::sync::{Mutex, MutexGuard, OnceLock, RwLock};

    static GAME_LOGIC_TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    fn game_logic_test_guard() -> MutexGuard<'static, ()> {
        GAME_LOGIC_TEST_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap()
    }

    fn reset_game_logic_objects() {
        if let Ok(mut logic) = crate::system::game_logic::get_game_logic().lock() {
            logic.clear_all_objects();
        }
    }

    fn register_test_object(object_id: ObjectID) -> Arc<RwLock<Object>> {
        let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
        crate::system::game_logic::get_game_logic()
            .lock()
            .unwrap()
            .register_object(object.clone())
            .unwrap();
        object
    }

    fn test_weapon_template() -> (Arc<WeaponTemplate>, Weak<WeaponTemplate>) {
        let weapon = Arc::new(WeaponTemplate::new(String::from("TestMissileWeapon")));
        let weak = Arc::downgrade(&weapon);
        (weapon, weak)
    }

    #[test]
    fn test_missile_state_machine() {
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData { ignition_delay: 1,
        ..Default::default() });
        let mut missile = MissileAIUpdate::new(data, 0);

        assert_eq!(missile.state, MissileState::PreLaunch);
        assert!(!missile.is_armed);

        // Launch
        missile.switch_to_state(MissileState::Launch, 0);
        missile.do_launch_state(0);
        assert_eq!(missile.state, MissileState::Launch); // No transition yet

        // After ignition delay
        missile.do_launch_state(1);
        assert_eq!(missile.state, MissileState::Ignition);

        // Ignition arms the missile
        missile.do_ignition_state(1);
        assert!(missile.is_armed);
        assert_eq!(missile.state, MissileState::AttackNoTurn);
    }

    #[test]
    fn test_missile_collision() {
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut missile = MissileAIUpdate::new(data, 0);

        // Unarmed missile doesn't respond to collision
        assert!(missile.projectile_handle_collision(Some(1)));
        assert_eq!(missile.state, MissileState::PreLaunch);

        // Armed missile detonates on collision
        missile.is_armed = true;
        missile.projectile_handle_collision(Some(1));
        assert_eq!(missile.state, MissileState::KillSelf);
    }

    #[test]
    fn test_missile_ground_collision_above_far_goal_is_ignored() {
        let _guard = game_logic_test_guard();
        reset_game_logic_objects();

        let object_id = 1010;
        let object = register_test_object(object_id);
        object
            .write()
            .unwrap()
            .set_position(&Coord3D::new(45.0, 0.0, 20.0))
            .unwrap();

        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut missile = MissileAIUpdate::new(data, 0);
        missile.object_id = object_id;
        missile.is_armed = true;
        missile.original_target_pos = Coord3D::new(0.0, 0.0, 0.0);

        assert!(missile.projectile_handle_collision(None));
        assert_eq!(missile.state, MissileState::PreLaunch);
        assert!(
            !object
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoCollisions)
        );

        reset_game_logic_objects();
    }

    #[test]
    fn test_missile_ground_collision_detonates_and_disables_collisions() {
        let _guard = game_logic_test_guard();
        reset_game_logic_objects();

        let object_id = 1011;
        let object = register_test_object(object_id);
        object
            .write()
            .unwrap()
            .set_position(&Coord3D::new(0.0, 0.0, 0.0))
            .unwrap();

        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut missile = MissileAIUpdate::new(data, 0);
        missile.object_id = object_id;
        missile.is_armed = true;
        missile.original_target_pos = Coord3D::new(0.0, 0.0, 0.0);

        assert!(missile.projectile_handle_collision(None));
        assert_eq!(missile.state, MissileState::KillSelf);
        assert!(
            object
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoCollisions)
        );

        reset_game_logic_objects();
    }

    #[test]
    fn projectile_collision_respects_weapon_collision_filter() {
        let _guard = game_logic_test_guard();
        reset_game_logic_objects();

        let projectile = register_test_object(1012);
        register_test_object(1013);
        let (_weapon, weak_weapon) = test_weapon_template();
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut missile = MissileAIUpdate::new(data, 0);
        missile.object_id = 1012;
        missile.is_armed = true;
        missile.detonation_weapon_tmpl = Some(weak_weapon);

        assert!(missile.projectile_handle_collision(Some(1013)));
        assert_eq!(missile.state, MissileState::PreLaunch);
        assert!(
            !projectile
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoCollisions)
        );

        reset_game_logic_objects();
    }

    #[test]
    fn projectile_collision_always_hits_intended_victim() {
        let _guard = game_logic_test_guard();
        crate::weapon::initialize_weapon_store().unwrap();
        reset_game_logic_objects();

        let projectile = register_test_object(1014);
        register_test_object(1015);
        let (_weapon, weak_weapon) = test_weapon_template();
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut missile = MissileAIUpdate::new(data, 0);
        missile.object_id = 1014;
        missile.victim_id = 1015;
        missile.is_armed = true;
        missile.detonation_weapon_tmpl = Some(weak_weapon);

        assert!(missile.projectile_handle_collision(Some(1015)));
        assert_eq!(missile.state, MissileState::KillSelf);
        assert_eq!(projectile.read().unwrap().get_health(), 100.0);
        assert!(
            projectile
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::MissileKillingSelf,)
        );
        assert!(
            projectile
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoCollisions)
        );

        reset_game_logic_objects();
    }

    #[test]
    fn detonation_preserves_cpp_template_and_no_damage_self_damage_rules() {
        let _guard = game_logic_test_guard();
        crate::weapon::initialize_weapon_store().unwrap();
        // C++ MissileAIUpdate.cpp:371-392: DieOnDetonate applies even with
        // noDamage; without a template, noDamage suppresses self-damage.
        for (index, (die_on_detonate, no_damage, should_die)) in [
            (None, false, true),
            (None, true, false),
            (Some(false), false, false),
            (Some(false), true, false),
            (Some(true), false, true),
            (Some(true), true, true),
        ]
        .into_iter()
        .enumerate()
        {
            reset_game_logic_objects();
            let object_id = 1020 + index as ObjectID;
            let projectile = register_test_object(object_id);
            let template = die_on_detonate.map(|die| {
                let mut template = WeaponTemplate::new(format!("DetonationRule{index}"));
                template.die_on_detonate = die;
                Arc::new(template)
            });
            let mut missile =
                MissileAIUpdate::new(ModuleDataHandle::new(MissileAIUpdateModuleData::default()), 0);
            missile.object_id = object_id;
            missile.no_damage = no_damage;
            missile.detonation_weapon_tmpl = template.as_ref().map(Arc::downgrade);

            missile.detonate();

            assert_eq!(missile.state, MissileState::KillSelf);
            let projectile = projectile.read().unwrap();
            assert_eq!(
                projectile.get_health(),
                if should_die { 0.0 } else { 100.0 }
            );
            assert!(projectile.test_status(crate::common::ObjectStatusTypes::MissileKillingSelf));
        }
        reset_game_logic_objects();
    }

    #[test]
    fn test_countermeasure_diversion() {
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut missile = MissileAIUpdate::new(data, 0);

        missile.set_frames_till_countermeasure_diversion_occurs(10, 0);
        assert_eq!(missile.frames_till_decoyed, 10);
        assert!(!missile.no_damage);
    }

    #[test]
    fn test_jamming() {
        let _guard = game_logic_test_guard();
        reset_game_logic_objects();
        struct RestoreJamFixture {
            terrain: Option<crate::terrain::TerrainLogic>,
            seed: [u32; 6],
        }
        impl Drop for RestoreJamFixture {
            fn drop(&mut self) {
                *crate::terrain::get_terrain_logic().write().unwrap() =
                    self.terrain.take().unwrap();
                crate::helpers::set_game_logic_random_seed(self.seed);
            }
        }
        let mut map = crate::system::map_loader::MapData::new();
        map.width = 32;
        map.height = 32;
        map.heightmap = vec![24; 32 * 32];
        map.boundaries = vec![crate::common::ICoord2D::new(32, 32)];
        let mut terrain = crate::terrain::TerrainLogic::new();
        terrain.load_map_data(map);
        let previous = std::mem::replace(
            &mut *crate::terrain::get_terrain_logic().write().unwrap(),
            terrain,
        );
        let _restore = RestoreJamFixture {
            terrain: Some(previous),
            seed: game_engine::common::random_value::get_game_logic_random_seed_state(),
        };
        let projectile = register_test_object(1026);
        let drawable = Arc::new(RwLock::new(crate::object::Drawable::new(
            1026,
            1026,
            "JammingProjectile".to_string(),
            DrawableType::Static,
        )));
        projectile
            .write()
            .unwrap()
            .set_drawable(Some(Arc::clone(&drawable)));

        let seed = [0x1234, 0x5678, 0x9abc, 0xdef0, 0x1357, 0x2468];
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData { distance_scatter_when_jammed: 100.0,
        ..Default::default() });
        let mut missile = MissileAIUpdate::new(data, 0);
        missile.object_id = 1026;
        missile.victim_id = 77;
        missile.is_tracking_target = true;
        missile.no_damage = true;
        let original = Coord3D::new(100.0, 100.0, 10.0);
        crate::helpers::set_game_logic_random_seed(seed);
        let expected_x = original.x + get_game_logic_random_value_real(-100.0, 100.0);
        let expected_y = original.y + get_game_logic_random_value_real(-100.0, 100.0);
        let after_first = game_engine::common::random_value::get_game_logic_random_seed_state();
        let expected_second_x = expected_x + get_game_logic_random_value_real(-100.0, 100.0);
        let expected_second_y = expected_y + get_game_logic_random_value_real(-100.0, 100.0);
        let after_second = game_engine::common::random_value::get_game_logic_random_seed_state();
        let terrain = TheTerrainLogic::get().unwrap();
        let first_target = Coord3D::new(expected_x, expected_y, original.z);
        let expected_z = terrain.get_layer_height(
            expected_x,
            expected_y,
            terrain.get_highest_layer_for_destination(&first_target),
        );
        let second_target = Coord3D::new(expected_second_x, expected_second_y, expected_z);
        let expected_second_z = terrain.get_layer_height(
            expected_second_x,
            expected_second_y,
            terrain.get_highest_layer_for_destination(&second_target),
        );
        assert!(expected_z > 0.0);
        crate::helpers::set_game_logic_random_seed(seed);
        missile.original_target_pos = original;
        missile.projectile_now_jammed();

        // C++ never sets m_isJammed here: each subsequent call scatters the
        // updated goal again, consuming exactly X then Y random draws.
        assert!(!missile.is_jammed);
        assert!(!missile.is_tracking_target);
        assert_eq!(missile.victim_id, INVALID_ID);
        assert!(missile.no_damage);
        assert!((missile.original_target_pos.x - expected_x).abs() < 0.001);
        assert!((missile.original_target_pos.y - expected_y).abs() < 0.001);
        assert_eq!(missile.original_target_pos.z, expected_z);
        assert_eq!(
            game_engine::common::random_value::get_game_logic_random_seed_state(),
            after_first
        );
        assert!(
            drawable
                .read()
                .unwrap()
                .get_model_conditions()
                .contains(MODELCONDITION_JAMMED)
        );

        missile.projectile_now_jammed();
        assert!(!missile.is_jammed);
        assert!(!missile.is_tracking_target);
        assert_eq!(missile.victim_id, INVALID_ID);
        assert!((missile.original_target_pos.x - expected_second_x).abs() < 0.001);
        assert!((missile.original_target_pos.y - expected_second_y).abs() < 0.001);
        assert_eq!(missile.original_target_pos.z, expected_second_z);
        assert_eq!(
            game_engine::common::random_value::get_game_logic_random_seed_state(),
            after_second
        );
        assert!(
            drawable
                .read()
                .unwrap()
                .get_model_conditions()
                .contains(MODELCONDITION_JAMMED)
        );

        // Preserve the C++ early return for a flag restored/pre-set true.
        missile.is_jammed = true;
        missile.is_tracking_target = true;
        missile.victim_id = 77;
        let target_before = missile.original_target_pos;
        drawable
            .write()
            .unwrap()
            .clear_model_condition_state(MODELCONDITION_JAMMED);
        missile.projectile_now_jammed();
        assert!(missile.is_jammed);
        assert!(missile.is_tracking_target);
        assert_eq!(missile.victim_id, 77);
        assert!(missile.no_damage);
        assert_eq!(missile.original_target_pos, target_before);
        assert_eq!(
            game_engine::common::random_value::get_game_logic_random_seed_state(),
            after_second
        );
        assert!(
            !drawable
                .read()
                .unwrap()
                .get_model_conditions()
                .contains(MODELCONDITION_JAMMED)
        );
        reset_game_logic_objects();
    }

    #[test]
    fn kill_self_without_detonation_template_only_goes_dead() {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let _guard = game_logic_test_guard();
        reset_game_logic_objects();
        let object = register_test_object(1001);
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData { kill_self_delay: 3,
        ..Default::default() });
        let mut missile = MissileAIUpdate::new(data, 10);
        missile.object_id = 1001;
        missile.switch_to_state(MissileState::KillSelf, 10);

        missile.do_kill_self_state(13);

        assert_eq!(missile.state, MissileState::Dead);
        assert!(TheGameLogic::find_object_by_id(1001).is_some());
        assert!(!object.read().unwrap().is_effectively_dead());
        reset_game_logic_objects();
    }

    #[test]
    fn kill_self_destroy_path_queues_object_removal() {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let _guard = game_logic_test_guard();
        reset_game_logic_objects();
        register_test_object(1002);
        let (_weapon, weak_weapon) = test_weapon_template();
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData { kill_self_delay: 2,
        detonate_calls_kill: false,
        ..Default::default() });
        let mut missile = MissileAIUpdate::new(data, 20);
        missile.object_id = 1002;
        missile.detonation_weapon_tmpl = Some(weak_weapon);
        missile.switch_to_state(MissileState::KillSelf, 20);

        missile.do_kill_self_state(21);
        assert_eq!(missile.state, MissileState::KillSelf);
        assert!(TheGameLogic::find_object_by_id(1002).is_some());

        missile.do_kill_self_state(22);
        assert_eq!(missile.state, MissileState::Dead);
        {
            let mut logic = crate::system::game_logic::get_game_logic().lock().unwrap();
            logic.cleanup_dead_objects().unwrap();
        }
        assert!(TheGameLogic::find_object_by_id(1002).is_none());
        reset_game_logic_objects();
    }

    #[test]
    fn kill_self_kill_path_runs_object_kill() {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let _guard = game_logic_test_guard();
        reset_game_logic_objects();
        let object = register_test_object(1003);
        let (_weapon, weak_weapon) = test_weapon_template();
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData { kill_self_delay: 0,
        detonate_calls_kill: true,
        ..Default::default() });
        let mut missile = MissileAIUpdate::new(data, 30);
        missile.object_id = 1003;
        missile.detonation_weapon_tmpl = Some(weak_weapon);
        missile.switch_to_state(MissileState::KillSelf, 30);

        missile.do_kill_self_state(30);

        assert_eq!(missile.state, MissileState::Dead);
        assert!(object.read().unwrap().is_effectively_dead());
        assert!(TheGameLogic::find_object_by_id(1003).is_some());
        reset_game_logic_objects();
    }

    #[test]
    fn update_below_world_queues_projectile_destruction() {
        // Wave 350: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let _guard = game_logic_test_guard();
        reset_game_logic_objects();
        register_test_object(1004);
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut missile = MissileAIUpdate::new(data, 0);
        missile.object_id = 1004;

        missile.update(1, Coord3D::new(0.0, 0.0, -0.01)).unwrap();

        assert!(TheGameLogic::find_object_by_id(1004).is_some());
        {
            let mut logic = crate::system::game_logic::get_game_logic().lock().unwrap();
            logic.cleanup_dead_objects().unwrap();
        }
        assert!(TheGameLogic::find_object_by_id(1004).is_none());
        reset_game_logic_objects();
    }

    #[test]
    fn xfer_preserves_extra_bonus_flags() {
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut saved = MissileAIUpdate::new(data.clone(), 7);
        saved.extra_bonus_flags = crate::common::types::WeaponBonusConditionFlags::GARRISONED
            | crate::common::types::WeaponBonusConditionFlags::FRENZY_TWO;
        saved.exhaust_id = 99;
        saved.exhaust_sys_tmpl = Some(Arc::new(ParticleSystemTemplate::new(AsciiString::from(
            "TestMissileExhaust",
        ))));
        saved.original_target_pos = Coord3D::new(1.0, 2.0, 3.0);
        saved.frames_till_decoyed = 123;
        saved.no_damage = true;
        saved.is_jammed = true;

        let mut bytes = Cursor::new(Vec::new());
        {
            let mut xfer = XferSave::new(&mut bytes, 6);
            saved.xfer(&mut xfer).unwrap();
        }

        bytes.set_position(0);
        let mut loaded = MissileAIUpdate::new(data, 0);
        {
            let mut xfer = XferLoad::new(&mut bytes, 6);
            loaded.xfer(&mut xfer).unwrap();
        }

        assert_eq!(loaded.extra_bonus_flags, saved.extra_bonus_flags);
        assert_eq!(loaded.exhaust_id, saved.exhaust_id);
        assert_eq!(loaded.exhaust_template_name(), "TestMissileExhaust");
        assert_eq!(loaded.frames_till_decoyed, saved.frames_till_decoyed);
        assert_eq!(loaded.no_damage, saved.no_damage);
        assert_eq!(loaded.is_jammed, saved.is_jammed);
    }

    #[test]
    fn toss_exhaust_invalidates_id_without_manager() {
        let data = ModuleDataHandle::new(MissileAIUpdateModuleData::default());
        let mut missile = MissileAIUpdate::new(data, 0);
        missile.exhaust_id = 44;

        missile.toss_exhaust();

        assert_eq!(missile.exhaust_id, INVALID_PARTICLE_SYSTEM_ID);
    }

    #[test]
    fn parses_missile_module_data_tokens() {
        let mut data = MissileAIUpdateModuleData::default();
        let mut ini = INI::new();

        parse_bool_field(
            &mut ini,
            &mut |value| data.try_to_follow_target = value,
            &["No"],
        )
        .unwrap();
        parse_duration_field(&mut ini, &mut |value| data.ignition_delay = value, &["1s"]).unwrap();
        parse_velocity_field(
            &mut ini,
            &mut |value| data.initial_velocity = value,
            &["30.0"],
        )
        .unwrap();
        data.garrison_hit_kill_kindof =
            parse_kind_of_mask("GarrisonHitKillRequiredKindOf", &["INFANTRY", "HERO"]);

        assert!(!data.try_to_follow_target);
        assert_eq!(data.ignition_delay, 30);
        assert!((data.initial_velocity - 1.0).abs() < 0.001);
        assert_ne!(data.garrison_hit_kill_kindof, KIND_OF_MASK_NONE);
    }
}
