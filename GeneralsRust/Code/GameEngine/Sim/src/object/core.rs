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

/// Active disable reasons. A stored deadline alone does not imply an active bit.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DisableState {
    pub awestruck: bool,
    pub brainwashed: bool,
    pub underpowered: bool,
    pub default: bool,
    pub unmanned: bool,
    pub hacked: bool,
    pub emp: bool,
    pub paralyzed: bool,
    pub subdued: bool,
    pub freefall: bool,
    pub script_disabled: bool,
    pub script_underpowered: bool,
    pub held: bool,
    pub until: DisableDeadlines,
}

/// Absolute logic frames. World continuations carry the non-archived deadlines separately.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DisableDeadlines {
    pub script_disabled: u32,
    pub script_underpowered: u32,
    pub awestruck: u32,
    pub brainwashed: u32,
    pub underpowered: u32,
    pub hacked: u32,
    pub emp: u32,
    pub paralyzed: u32,
    pub held: u32,
}

/// Pending passenger commands consumed by the owning world after a damage edge.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PassengerOrders {
    pub kill_garrisoned: u32,
    pub garrison_really_damaged_eject: bool,
    pub subdual_passenger_idle: bool,
    pub internet_center_resume_hack: bool,
}

/// SpyVisionUpdate sabotage and wake scheduling.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct SpyVisionStatus {
    pub disabled_until_frame: u32,
    pub reset_timers: bool,
    pub hack_two_wake_frame: u32,
}

/// A disguise changes its model at the midpoint of the transition.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DisguiseTransition {
    pub frames: u32,
    pub gaining: bool,
    pub halfpoint_reached: bool,
    pub opacity: f32,
}

/// Ownership before a vehicle lost its pilot and became neutral.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct UnmannedOwner {
    pub team: Option<Team>,
    pub player_id: Option<u32>,
}

/// Post-ejection damage immunity, independent of defection visuals.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct EjectionProtection {
    pub invulnerable: bool,
    pub until_frame: u32,
}

/// Weapon and targeting activity. Jamming blocks fire without stopping movement.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct WeaponActivity {
    pub firing: bool,
    pub ignoring_stealth: bool,
    pub aiming: bool,
    pub jammed: bool,
}

/// Script requests are independent of disables propagated by a parent.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ScriptStatus {
    pub disabled: bool,
    pub underpowered: bool,
}

/// One-shot death bookkeeping and rubble policy.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DeathStatus {
    pub started: bool,
    pub idle_worker_removed: bool,
    pub keep_as_rubble: bool,
    pub kind: crate::damage::DeathOutcome,
}

/// Sway, freefall origin and optional landing target for a deployed chute.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ParachuteState {
    pub open: bool,
    pub start_height: f32,
    pub pitch: f32,
    pub roll: f32,
    pub pitch_rate: f32,
    pub roll_rate: f32,
    pub landing_override: Option<glam::Vec3>,
}

/// State kept while descending a combat-drop rope.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct RappelState {
    pub dest_y: f32,
    pub target_is_bldg: bool,
    pub target: Option<ObjectId>,
    pub saved_speed: f32,
}

impl DisableState {
    #[inline]
    pub fn any_except_held(&self) -> bool {
        self.underpowered
            | self.unmanned
            | self.hacked
            | self.emp
            | self.paralyzed
            | self.subdued
            | self.freefall
            | self.default
            | self.script_disabled
            | self.script_underpowered
            | self.awestruck
            | self.brainwashed
    }

    pub fn power_interrupted(&self) -> bool {
        self.underpowered || self.emp || self.subdued || self.hacked
    }
}

/// Dynamic status of one object. Ground units carry no chute or rope payload.
#[derive(Debug, Default, Clone)]
pub struct ObjectStatus {
    pub off_map: bool,
    pub destroyed: bool,
    pub effectively_dead: bool,
    pub repulsor: bool,
    pub under_construction: bool,
    pub sold: bool,
    pub reconstructing: bool,
    pub selected: bool,
    pub deployed: bool,
    pub moving: bool,
    pub attacking: bool,
    pub using_ability: bool,
    pub airborne_target: bool,
    pub stealthed: bool,
    pub detected: bool,
    pub is_carbomb: bool,
    pub hijacked: bool,
    pub private_captured: bool,
    pub no_collisions: bool,
    pub masked: bool,
    pub unselectable: bool,
    pub disguised: bool,
    pub faerie_fire: bool,
    pub booby_trapped: bool,
    pub parachuting: bool,
    pub deck_height_offset: bool,
    pub wet: bool,
    pub disabled: DisableState,
    pub passengers: PassengerOrders,
    pub spy_vision: SpyVisionStatus,
    pub disguise: DisguiseTransition,
    pub crew: UnmannedOwner,
    pub ejection: EjectionProtection,
    pub weapon: WeaponActivity,
    pub script: ScriptStatus,
    pub death: DeathStatus,
    parachute: Option<Box<ParachuteState>>,
    pub rappel: Option<Box<RappelState>>,
}

impl ObjectStatus {
    pub fn parachute(&self) -> &ParachuteState {
        self.parachute.as_deref().unwrap_or(&ParachuteState::STOWED)
    }

    pub fn parachute_mut(&mut self) -> &mut ParachuteState {
        self.parachute.get_or_insert_with(Default::default)
    }

    pub fn restore_parachute(&mut self, state: ParachuteState) {
        self.parachute = (state != ParachuteState::STOWED).then(|| Box::new(state));
    }

    pub fn begin_freefall(&mut self, start_height: f32) {
        self.parachuting = true;
        self.airborne_target = true;
        *self.parachute_mut() = ParachuteState {
            start_height,
            landing_override: self.parachute().landing_override,
            ..ParachuteState::STOWED
        };
    }

    pub fn land(&mut self) {
        self.parachuting = false;
        self.airborne_target = false;
        self.parachute = None;
    }

    /// True when any transient status, disable, stealth, descent, or weapon flag
    /// prevents this object from settling into the resting ground-unit set.
    pub fn prevents_sleep(&self) -> bool {
        self.masked
            || self.effectively_dead
            || self.sold
            || self.destroyed
            || self.disabled.held
            || self.disabled.any_except_held()
            || self.airborne_target
            || self.moving
            || self.under_construction
            || self.selected
            || self.stealthed
            || self.disguised
            || self.detected
            || self.using_ability
            || self.attacking
            || self.weapon.aiming
            || self.weapon.firing
            || self.parachuting
            || self.rappel.is_some()
            || self.faerie_fire
            || self.ejection.invulnerable
            || self.disguise.frames > 0
    }

    fn saved_rappel(&self) -> RappelState {
        self.rappel.as_deref().copied().unwrap_or_default()
    }

    // Retain the positions of two retired, write-only flags in old archives.
    fn retired_flag(&self) -> bool {
        false
    }
}

impl ParachuteState {
    const STOWED: Self = Self {
        open: false,
        start_height: 0.0,
        pitch: 0.0,
        roll: 0.0,
        pitch_rate: 0.0,
        roll_rate: 0.0,
        landing_override: None,
    };
}

// The archive is a flat record, including for positional serializers.
// Skip fields carried only by the world's continuation.
crate::flat_snapshot! {
    ObjectStatus, "ObjectStatus", {
        destroyed: bool => destroyed,
        #[serde(default)] on_die_started: bool => death.started,
        #[serde(default)] idle_worker_removed: bool => death.idle_worker_removed,
        #[serde(default)] effectively_dead: bool => effectively_dead,
        #[serde(default)] keep_as_rubble: bool => death.keep_as_rubble,
        #[serde(default)] repulsor: bool => repulsor,
        under_construction: bool => under_construction,
        #[serde(default)] sold: bool => sold,
        #[serde(default)] reconstructing: bool => reconstructing,
        selected: bool => selected,
        #[serde(default)] deployed: bool => deployed,
        moving: bool => moving,
        attacking: bool => attacking,
        #[serde(default)] is_firing_weapon: bool => weapon.firing,
        #[serde(default)] ignoring_stealth: bool => weapon.ignoring_stealth,
        #[serde(default)] is_aiming_weapon: bool => weapon.aiming,
        #[serde(default)] using_ability: bool => using_ability,
        airborne_target: bool => airborne_target,
        stealthed: bool => stealthed,
        detected: bool => detected,
        disabled_underpowered: bool => disabled.underpowered,
        #[serde(default)] disabled_default: bool => disabled.default,
        #[serde(default)] disabled_unmanned: bool => disabled.unmanned,
        #[serde(default)] pending_deploy_assault: bool => retired_flag(),
        #[serde(default)] pending_kill_garrisoned: u32 => passengers.kill_garrisoned,
        #[serde(default)] pending_garrison_really_damaged_eject: bool => passengers.garrison_really_damaged_eject,
        #[serde(default)] pending_subdual_passenger_idle: bool => passengers.subdual_passenger_idle,
        #[serde(default)] pending_internet_center_resume_hack: bool => passengers.internet_center_resume_hack,
        #[serde(default)] disabled_hacked: bool => disabled.hacked,
        #[serde(default)] disabled_hacked_until_frame: u32 => disabled.until.hacked,
        #[serde(default)] disabled_emp: bool => disabled.emp,
        #[serde(default)] disabled_emp_until_frame: u32 => disabled.until.emp,
        #[serde(default)] disabled_paralyzed: bool => disabled.paralyzed,
        #[serde(default)] disabled_paralyzed_until_frame: u32 => disabled.until.paralyzed,
        #[serde(default)] weapons_jammed: bool => weapon.jammed,
        #[serde(default)] disabled_subdued: bool => disabled.subdued,
        #[serde(default)] disabled_freefall: bool => disabled.freefall,
        #[serde(default)] is_carbomb: bool => is_carbomb,
        #[serde(default)] hijacked: bool => hijacked,
        #[serde(default)] private_captured: bool => private_captured,
        #[serde(default)] no_collisions: bool => no_collisions,
        #[serde(default)] masked: bool => masked,
        #[serde(default)] unselectable: bool => unselectable,
        #[serde(default)] disguised: bool => disguised,
        #[serde(default)] disguise_transition_frames: u32 => disguise.frames,
        #[serde(default)] disguise_transitioning_to: bool => disguise.gaining,
        #[serde(default)] disguise_halfpoint_reached: bool => disguise.halfpoint_reached,
        #[serde(default)] disguise_transition_opacity: f32 => disguise.opacity,
        #[serde(default)] spy_vision_disabled_until_frame: u32 => spy_vision.disabled_until_frame,
        #[serde(default)] spy_vision_reset_timers: bool => spy_vision.reset_timers,
        #[serde(default)] spy_vision_hack_two_wake_frame: u32 => spy_vision.hack_two_wake_frame,
        #[serde(default)] faerie_fire: bool => faerie_fire,
        #[serde(default)] booby_trapped: bool => booby_trapped,
        #[serde(default)] eject_invulnerable: bool => ejection.invulnerable,
        #[serde(default)] eject_invulnerable_until_frame: u32 => ejection.until_frame,
        #[serde(default)] parachuting: bool => parachuting,
        #[serde(default)] parachute_open: bool => parachute().open,
        #[serde(default)] parachute_start_height: f32 => parachute().start_height,
        #[serde(default)] parachute_pitch: f32 => parachute().pitch,
        #[serde(default)] parachute_roll: f32 => parachute().roll,
        #[serde(default)] parachute_pitch_rate: f32 => parachute().pitch_rate,
        #[serde(default)] parachute_roll_rate: f32 => parachute().roll_rate,
        #[serde(default)] parachute_landing_override: Option<glam::Vec3> => parachute().landing_override,
        #[serde(default)] parachute_landing_override_set: bool => parachute().landing_override.is_some(),
        #[serde(default)] rappelling: bool => rappel.is_some(),
        #[serde(default)] rappel_dest_y: f32 => saved_rappel().dest_y,
        #[serde(default)] rappel_target_is_bldg: bool => saved_rappel().target_is_bldg,
        #[serde(default)] rappel_target: Option<ObjectId> => saved_rappel().target,
        #[serde(default)] rappel_saved_speed: f32 => saved_rappel().saved_speed,
        #[serde(default)] unmanned_owner_team: Option<Team> => crew.team,
        #[serde(default)] unmanned_owner_player_id: Option<u32> => crew.player_id,
        #[serde(default)] death_type: crate::damage::DeathOutcome => death.kind,
        #[serde(default)] deck_height_offset: bool => deck_height_offset,
        #[serde(default)] wet: bool => wet,
        #[serde(default)] disabled_script_disabled: bool => disabled.script_disabled,
        #[serde(default)] disabled_script_underpowered: bool => disabled.script_underpowered,
        #[serde(default)] disabled_held: bool => disabled.held,
        #[serde(default)] missile_killing_self: bool => retired_flag(),
    } |saved| {
        let _ = (saved.pending_deploy_assault, saved.missile_killing_self);
        let mut status = ObjectStatus {
            destroyed: saved.destroyed,
            effectively_dead: saved.effectively_dead,
            repulsor: saved.repulsor,
            under_construction: saved.under_construction,
            sold: saved.sold,
            reconstructing: saved.reconstructing,
            selected: saved.selected,
            deployed: saved.deployed,
            moving: saved.moving,
            attacking: saved.attacking,
            using_ability: saved.using_ability,
            airborne_target: saved.airborne_target,
            stealthed: saved.stealthed,
            detected: saved.detected,
            is_carbomb: saved.is_carbomb,
            hijacked: saved.hijacked,
            private_captured: saved.private_captured,
            no_collisions: saved.no_collisions,
            masked: saved.masked,
            unselectable: saved.unselectable,
            disguised: saved.disguised,
            faerie_fire: saved.faerie_fire,
            booby_trapped: saved.booby_trapped,
            parachuting: saved.parachuting,
            deck_height_offset: saved.deck_height_offset,
            wet: saved.wet,
            disabled: DisableState {
                underpowered: saved.disabled_underpowered,
                default: saved.disabled_default,
                unmanned: saved.disabled_unmanned,
                hacked: saved.disabled_hacked,
                emp: saved.disabled_emp,
                paralyzed: saved.disabled_paralyzed,
                subdued: saved.disabled_subdued,
                freefall: saved.disabled_freefall,
                script_disabled: saved.disabled_script_disabled,
                script_underpowered: saved.disabled_script_underpowered,
                held: saved.disabled_held,
                until: DisableDeadlines {
                    hacked: saved.disabled_hacked_until_frame,
                    emp: saved.disabled_emp_until_frame,
                    paralyzed: saved.disabled_paralyzed_until_frame,
                    ..Default::default()
                },
                ..Default::default()
            },
            passengers: PassengerOrders {
                kill_garrisoned: saved.pending_kill_garrisoned,
                garrison_really_damaged_eject: saved.pending_garrison_really_damaged_eject,
                subdual_passenger_idle: saved.pending_subdual_passenger_idle,
                internet_center_resume_hack: saved.pending_internet_center_resume_hack,
            },
            spy_vision: SpyVisionStatus {
                disabled_until_frame: saved.spy_vision_disabled_until_frame,
                reset_timers: saved.spy_vision_reset_timers,
                hack_two_wake_frame: saved.spy_vision_hack_two_wake_frame,
            },
            disguise: DisguiseTransition {
                frames: saved.disguise_transition_frames,
                gaining: saved.disguise_transitioning_to,
                halfpoint_reached: saved.disguise_halfpoint_reached,
                opacity: saved.disguise_transition_opacity,
            },
            crew: UnmannedOwner {
                team: saved.unmanned_owner_team,
                player_id: saved.unmanned_owner_player_id,
            },
            ejection: EjectionProtection {
                invulnerable: saved.eject_invulnerable,
                until_frame: saved.eject_invulnerable_until_frame,
            },
            weapon: WeaponActivity {
                firing: saved.is_firing_weapon,
                ignoring_stealth: saved.ignoring_stealth,
                aiming: saved.is_aiming_weapon,
                jammed: saved.weapons_jammed,
            },
            death: DeathStatus {
                started: saved.on_die_started,
                idle_worker_removed: saved.idle_worker_removed,
                keep_as_rubble: saved.keep_as_rubble,
                kind: saved.death_type,
            },
            rappel: saved.rappelling.then(|| Box::new(RappelState {
                dest_y: saved.rappel_dest_y,
                target_is_bldg: saved.rappel_target_is_bldg,
                target: saved.rappel_target,
                saved_speed: saved.rappel_saved_speed,
            })),
            ..Default::default()
        };
        status.restore_parachute(ParachuteState {
            open: saved.parachute_open,
            start_height: saved.parachute_start_height,
            pitch: saved.parachute_pitch,
            roll: saved.parachute_roll,
            pitch_rate: saved.parachute_pitch_rate,
            roll_rate: saved.parachute_roll_rate,
            landing_override: saved.parachute_landing_override.filter(|_| saved.parachute_landing_override_set),
        });
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_objects_read_and_restore_without_descent_allocations() {
        let status = ObjectStatus::default();
        assert!(!status.parachute().open);
        assert!(status.parachute.is_none());
        let mut legacy = serde_json::to_value(&status).unwrap();
        legacy["pending_deploy_assault"] = true.into();
        legacy["missile_killing_self"] = true.into();
        legacy["rappel_saved_speed"] = 4.into();
        legacy["parachute_landing_override"] = serde_json::json!([1, 2, 3]);
        let restored: ObjectStatus = serde_json::from_value(legacy).unwrap();
        assert!(restored.rappel.is_none());
        assert!(restored.parachute.is_none());
        assert_eq!(
            serde_json::to_value(restored).unwrap(),
            serde_json::to_value(status).unwrap()
        );
    }

    #[test]
    fn flat_status_preserves_active_descent_and_separates_world_deadlines() {
        let mut status = ObjectStatus::default();
        status.disabled.held = true;
        status.disabled.until.held = 17;
        status.disabled.until.emp = 33;
        status.parachute_mut().landing_override = Some(glam::Vec3::X);
        status.begin_freefall(80.0);
        status.parachute_mut().open = true;
        status.rappel = Some(Box::new(RappelState {
            target: Some(ObjectId(2)),
            ..Default::default()
        }));
        let saved = serde_json::to_value(&status).unwrap();
        assert!(saved.get("disabled").is_none());
        assert!(saved.get("disabled_held_until_frame").is_none());
        assert_eq!(saved["disabled_emp_until_frame"], 33);
        assert_eq!(saved["parachute_landing_override_set"], true);
        assert_eq!(saved["rappelling"], true);

        let mut restored: ObjectStatus = serde_json::from_value(saved).unwrap();
        assert!(restored.disabled.held);
        assert_eq!(restored.disabled.until.held, 0);
        assert!(!restored.disabled.emp);
        assert_eq!(restored.disabled.until.emp, 33);
        assert_eq!(restored.parachute(), status.parachute());
        assert_eq!(restored.rappel, status.rappel);
        restored.land();
        assert!(restored.parachute.is_none());
        assert!(!restored.parachuting && !restored.airborne_target);
        assert!(status.parachute().open);
    }

    #[test]
    fn prevents_sleep_tracks_every_active_status_flag() {
        let base = ObjectStatus::default();
        assert!(!base.prevents_sleep());

        let cases: Vec<fn(&mut ObjectStatus)> = vec![
            |s| s.masked = true,
            |s| s.effectively_dead = true,
            |s| s.sold = true,
            |s| s.destroyed = true,
            |s| s.disabled.held = true,
            |s| s.disabled.emp = true,
            |s| s.airborne_target = true,
            |s| s.moving = true,
            |s| s.under_construction = true,
            |s| s.selected = true,
            |s| s.stealthed = true,
            |s| s.disguised = true,
            |s| s.detected = true,
            |s| s.using_ability = true,
            |s| s.attacking = true,
            |s| s.weapon.aiming = true,
            |s| s.weapon.firing = true,
            |s| s.parachuting = true,
            |s| s.rappel = Some(Box::new(RappelState::default())),
            |s| s.faerie_fire = true,
            |s| s.ejection.invulnerable = true,
            |s| s.disguise.frames = 1,
        ];
        for (i, mutate) in cases.into_iter().enumerate() {
            let mut s = ObjectStatus::default();
            mutate(&mut s);
            assert!(s.prevents_sleep(), "case {i} must prevent sleep");
        }
    }
}
