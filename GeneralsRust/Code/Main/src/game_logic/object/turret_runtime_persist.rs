//! Additional future-affecting TurretAI fields on the canonical Main owner.
//! CPP TurretAI::xfer319–353; authored data is rebuilt, explicit runtime tuning
//! overrides are saved because the Main setter API makes them observable.
use super::{Object, turret_runtime::HostTurretExtra};
use crate::save_load::snapshot::object_lifecycle::ObjectLifecycleError;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Tuning {
    fire_angle_sweep: [f32; 3],
    sweep_speed_mod: [f32; 3],
    allows_pitch: bool,
    fire_pitch: f32,
    min_pitch: f32,
    ground_unit_pitch: f32,
    pitch_rate: f32,
    min_idle_scan_angle: f32,
    max_idle_scan_angle: f32,
    min_idle_scan_interval: u32,
    max_idle_scan_interval: u32,
    fires_while_turning: bool,
}
impl Tuning {
    fn capture(e: &HostTurretExtra) -> Self {
        Self {
            fire_angle_sweep: e.fire_angle_sweep,
            sweep_speed_mod: e.sweep_speed_mod,
            allows_pitch: e.allows_pitch,
            fire_pitch: e.fire_pitch,
            min_pitch: e.min_pitch,
            ground_unit_pitch: e.ground_unit_pitch,
            pitch_rate: e.pitch_rate,
            min_idle_scan_angle: e.min_idle_scan_angle,
            max_idle_scan_angle: e.max_idle_scan_angle,
            min_idle_scan_interval: e.min_idle_scan_interval,
            max_idle_scan_interval: e.max_idle_scan_interval,
            fires_while_turning: e.fires_while_turning,
        }
    }
    fn apply(self, e: &mut HostTurretExtra) {
        e.fire_angle_sweep = self.fire_angle_sweep;
        e.sweep_speed_mod = self.sweep_speed_mod;
        e.allows_pitch = self.allows_pitch;
        e.fire_pitch = self.fire_pitch;
        e.min_pitch = self.min_pitch;
        e.ground_unit_pitch = self.ground_unit_pitch;
        e.pitch_rate = self.pitch_rate;
        e.min_idle_scan_angle = self.min_idle_scan_angle;
        e.max_idle_scan_angle = self.max_idle_scan_angle;
        e.min_idle_scan_interval = self.min_idle_scan_interval;
        e.max_idle_scan_interval = self.max_idle_scan_interval;
        e.fires_while_turning = self.fires_while_turning;
        e.seeded = true;
        e.definition_overridden = true;
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Persist {
    runtime: HostTurretExtra,
    tuning: Option<Tuning>,
}
impl Persist {
    pub(crate) fn validate_for_owner(
        &self,
        owner: &Object,
    ) -> Result<(), ObjectLifecycleError> {
        validate(self)?;
        if owner.turrets.turret_ai.turret_target_id.is_some() && self.runtime.target_pos.is_some() {
            return Err(invalid());
        }
        Ok(())
    }
    pub(crate) fn apply(self, owner: &mut Object) -> Result<(), ObjectLifecycleError> {
        self.validate_for_owner(owner)?;
        let mut state = self.runtime;
        // Serde omits immutable data. Restore constructor defaults first,
        // then rebuild from the receiving definitions, without running an update.
        let defaults = &owner.turrets.turret_runtime;
        state.fire_angle_sweep = defaults.fire_angle_sweep;
        state.sweep_speed_mod = defaults.sweep_speed_mod;
        state.allows_pitch = defaults.allows_pitch;
        state.fire_pitch = defaults.fire_pitch;
        state.min_pitch = defaults.min_pitch;
        state.ground_unit_pitch = defaults.ground_unit_pitch;
        state.pitch_rate = defaults.pitch_rate;
        state.min_idle_scan_angle = defaults.min_idle_scan_angle;
        state.max_idle_scan_angle = defaults.max_idle_scan_angle;
        state.min_idle_scan_interval = defaults.min_idle_scan_interval;
        state.max_idle_scan_interval = defaults.max_idle_scan_interval;
        state.fires_while_turning = defaults.fires_while_turning;
        state.has_authored_turret = defaults.has_authored_turret;
        state.controlled_weapon_slots = defaults.controlled_weapon_slots;
        state.seeded = false;
        state.definition_overridden = false;
        state.victim_team = None;
        state.move_loop_playing = false;
        if let Some(tuning) = self.tuning {
            tuning.apply(&mut state);
        }
        owner.turrets.turret_runtime = state;
        Ok(())
    }
}
pub(crate) fn capture(owner: &Object) -> Result<Persist, ObjectLifecycleError> {
    let payload = Persist {
        runtime: owner.turrets.turret_runtime.snapshot(),
        tuning: owner
            .turrets.turret_runtime
            .definition_overridden
            .then(|| Tuning::capture(&owner.turrets.turret_runtime)),
    };
    payload.validate_for_owner(owner)?;
    Ok(payload)
}
fn invalid() -> ObjectLifecycleError {
    ObjectLifecycleError::InvalidOwnerComponent {
        component: "turret runtime",
    }
}
fn validate(p: &Persist) -> Result<(), ObjectLifecycleError> {
    let e = &p.runtime;
    if !e.idle_scan_desired_rad.is_finite() || e.target_pos.is_some_and(|p| !p.is_finite()) {
        return Err(invalid());
    }
    if let Some(t) = &p.tuning {
        let values = [
            t.fire_pitch,
            t.min_pitch,
            t.ground_unit_pitch,
            t.pitch_rate,
            t.min_idle_scan_angle,
            t.max_idle_scan_angle,
        ];
        if values
            .into_iter()
            .chain(t.fire_angle_sweep)
            .chain(t.sweep_speed_mod)
            .any(|v| !v.is_finite())
            || t.pitch_rate < 0.0
            || t.min_idle_scan_angle < 0.0
            || t.max_idle_scan_angle < t.min_idle_scan_angle
            || t.max_idle_scan_interval < t.min_idle_scan_interval
            || t.fire_angle_sweep.iter().any(|v| *v < 0.0)
        {
            return Err(invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Object, Persist};
    use crate::game_logic::object::entity_lifecycle_inventory::PathFollow;
    use crate::game_logic::{ObjectId, Team, ThingTemplate};

    #[test]
    fn malformed_turret_runtime_rejects_before_any_owner_field_changes() {
        let mut owner = Object::new(ThingTemplate::new("InvalidTurret"), ObjectId(1), Team::USA);
        owner.turrets.turret_ai.turret_enabled = true;
        owner.motion.navigation.path_extra_distance = 7.0;
        owner.turrets.turret_runtime.enable_sweep_until = 40;
        let mut bad = Persist {
            runtime: owner.turrets.turret_runtime.clone(),
            tuning: None,
        };
        bad.runtime.idle_scan_desired_rad = f32::NAN;
        let mut envelope = owner.capture_object_lifecycle().unwrap();
        envelope.components.path_follow = Some(PathFollow {
            path_extra_distance: 99.0,
            is_exact_path: false,
            is_attack_path: false,
        });
        envelope.behaviors.turret_runtime = Some(bad);
        assert!(owner.apply_object_lifecycle(&envelope).is_err());
        assert_eq!(owner.motion.navigation.path_extra_distance, 7.0);
        assert_eq!(owner.turrets.turret_runtime.enable_sweep_until, 40);

    }
}

#[cfg(test)]
mod mixed_goal_tests {
    use super::*;
    use crate::game_logic::{GameLogic, ObjectId, Team, ThingTemplate};

    #[test]
    fn component_mixed_goal_rejects_without_mutating_receiver() {
        let mut owner = Object::new(ThingTemplate::new("MixedTurret"), ObjectId(1), Team::USA);
        owner.turrets.turret_ai.turret_target_id = Some(ObjectId(2));
        owner.turrets.turret_runtime.enable_sweep_until = 40;
        let mut payload = Persist {
            runtime: owner.turrets.turret_runtime.clone(),
            tuning: None,
        };
        payload.runtime.target_pos = Some(glam::Vec3::X);
        assert!(payload.apply(&mut owner).is_err());
        assert_eq!(owner.turrets.turret_runtime.enable_sweep_until, 40);
        assert!(owner.turrets.turret_runtime.target_pos.is_none());
        assert_eq!(owner.turrets.turret_ai.turret_target_id, Some(ObjectId(2)));
    }

    #[test]
    fn normal_encoded_snapshot_rejects_component_position_combined_with_scalar_object_goal() {
        let mut world = GameLogic::new();
        world
            .definitions.templates
            .insert("MixedTurret".into(), ThingTemplate::new("MixedTurret"));
        let owner = world
            .create_object("MixedTurret", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let victim = world
            .create_object("MixedTurret", Team::China, glam::Vec3::X)
            .unwrap();
        world.host_object_mut(owner).unwrap().turrets.turret_ai.turret_enabled = true;
        world.set_turret_target_object(owner, Some(victim), false);
        let builder = crate::save_load::snapshot::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&world).unwrap();
        let component = snapshot.objects.get_mut(&owner).unwrap()
            .lifecycle
            .behaviors
            .turret_runtime
            .as_mut()
            .unwrap();
        // The scalar Object fields still carry the original object goal.
        component.runtime.target_pos = Some(glam::Vec3::X);
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut candidate = GameLogic::new();
        candidate.definitions.templates = world.definitions.templates.clone();
        assert!(
            builder
                .restore_from_snapshot(&decoded, &mut candidate)
                .is_err()
        );
        // The running world is an independent owner, not the failed candidate.
        assert_eq!(
            world.host_object(owner).unwrap().turrets.turret_ai.turret_target_id,
            Some(victim)
        );
        assert!(
            world
                .host_object(owner)
                .unwrap()
                .turrets.turret_runtime
                .target_pos
                .is_none()
        );
    }
}
