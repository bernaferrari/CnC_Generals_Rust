//! Live RailroadBehavior::onCollide, dispatched by the receiving partition.

use generals_game_domain::math::PortableMath as _;
use super::*;
use crate::game_logic::combat::DamageType;
use crate::game_logic::host_usa_pilot::HostDeathType;
use crate::game_logic::{AIState, Object, ScriptPresentationEffects};
use game_engine::common::system::kind_of::KindOfMask;
use generals_sim::GameLogicResult;

impl GameLogic {
    pub(in crate::game_logic) fn dispatch_railroad_contact(
        &mut self,
        train_id: ObjectId,
        other_id: ObjectId,
        contact_point: Vec3,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Some(car) = self.economy.infrastructure.railroad.get(train_id) else {
            return Ok(());
        };
        if car.track.is_none() || car.waiting_in_wings || car.end_of_line {
            return Ok(());
        }
        let Some(train) = self.objects.get(&train_id) else {
            return Ok(());
        };
        let Some(other) = self.objects.get(&other_id) else {
            return Ok(());
        };
        let birth = std::sync::Arc::downgrade(&other.display.visual_draw_identity_token);
        let whistle = resolve_railroad_sound(&RailroadSound::Whistle, train.get_template());
        if self
            .economy.infrastructure.railroad
            .get(other_id)
            .is_some_and(HostRailroadCar::is_railroad_contact_end)
        {
            let locomotive = car.is_locomotive;
            let lead = car.is_lead_carriage;
            if locomotive || lead {
                self.kill_railroad_contact_object(other_id, effects)?;
            }
            if !locomotive && lead {
                self.kill_railroad_contact_object(train_id, effects)?;
            }
            return Ok(());
        }

        let structure = other.is_kind_of(KindOf::Structure);
        let demo_trap = structure && other.authors_behavior_module("DemoTrapUpdate");
        let kinds = other
            .get_template()
            .draw.receiving_client_template
            .as_ref()
            .map_or_else(
                || other.kind_of_cpp_mask(),
                |template| template.authored_kind_of_bits(),
            );
        let faction_targets = KindOfMask::FS_POWER
            | KindOfMask::FS_FACTORY
            | KindOfMask::FS_BASE_DEFENSE
            | KindOfMask::FS_TECHNOLOGY
            | KindOfMask::REBUILD_HOLE;
        let faction_structure = structure && kinds & faction_targets.bits() != 0;
        if faction_structure || demo_trap {
            let pos = other.get_position();
            let ready_trap = !faction_structure && !other.status.under_construction;
            if ready_trap {
                self.kill_railroad_contact_object(train_id, effects)?;
            }
            if self.object_birth_matches(other_id, &birth) {
                self.queue_railroad_impact(train_id, other_id, pos);
                self.kill_railroad_contact_object(other_id, effects)?;
            }
            return Ok(());
        }

        let definition = authored_railroad(train);
        let garrison_speed = definition.map_or(RAILROAD_RUNNING_GARRISON_SPEED_MAX, |r| {
            r.running_garrison_speed_max
        });
        let kill_speed = definition.map_or(RAILROAD_KILL_SPEED_MIN, |r| r.kill_speed_min);
        let speed = car.speed;
        let station = car.conductor_state == HostConductorState::WaitAtStation;
        let boarding = other.has_ai_update_interface()
            && matches!(other.ai_state(), AIState::Entering | AIState::SeekingRepair)
            && other.targeting.target == Some(train_id);
        if !owns_contact_physics(other)
            || other.transit.contained_by == Some(train_id)
            || (station && speed < garrison_speed && boarding)
        {
            return Ok(());
        }

        let pass = station
            || !car.is_locomotive
            || (car.conductor_state == HostConductorState::Coast && speed < garrison_speed);
        let infantry = other.is_kind_of(KindOf::Infantry);
        let train_pos = train.get_position();
        let (sin, cos) = train.get_orientation().p_sin_cos();
        let direction = Vec3::new(cos, 0.0, -sin);
        let other_pos = other.get_position();
        let delta = other_pos - train_pos;
        let overlap = train.geometry_info().major_radius + other.geometry_info().major_radius
            - delta.length()
            + 1.0;
        let frame = self.timing.frame;
        if let Some(whistle) = whistle {
            self.queue_railroad_contact_whistle(train_id, train_pos, &whistle, effects);
        }
        if !infantry {
            let displaced = other_pos + delta.normalize_or_zero() * (overlap / 4.0);
            self.set_owned_object_position_with_effects(other_id, displaced, frame, effects);
        }
        if pass || !self.object_birth_matches(other_id, &birth) {
            return Ok(());
        }

        let other = &self.objects[&other_id];
        let mut delta = (other.get_position() - train_pos).normalize_or_zero();
        let along = delta.dot(direction);
        if other.status.effectively_dead {
            delta *= (speed * 0.66).min(0.3);
        } else {
            delta *= (speed * 0.66).min(1.4);
            if speed >= kill_speed {
                self.kill_railroad_contact_object(other_id, effects)?;
                let pitch = self.timing.logic_random.next_real(-0.03, 0.03);
                let roll = self.timing.logic_random.next_real(-0.03, 0.03);
                if self.object_birth_matches(other_id, &birth)
                    && let Some(other) = self.objects.get_mut(&other_id)
                {
                    other.motion.shock.pitch_rate = pitch;
                    other.motion.shock.roll_rate = roll;
                }
            } else {
                self.queue_railroad_impact(train_id, other_id, contact_point);
                self.apply_settled_damage_owned_with_effects(
                    other_id,
                    speed * 10.0,
                    Some(train_id),
                    DamageType::Crush,
                    HostDeathType::Crushed,
                    None,
                    effects,
                )?;
            }
        }

        if !self.object_birth_matches(other_id, &birth) {
            return Ok(());
        }
        let pos = self.objects[&other_id].get_position();
        let lift = pos.with_y(pos.y.max(self.raw_terrain_ground_height_at(pos) + 2.0));
        self.set_owned_object_position_with_effects(other_id, lift, frame, effects);
        delta.y = self.timing.logic_random.next_real(0.05, speed / 10.0);
        delta *= along;
        if self.object_birth_matches(other_id, &birth)
            && let Some(other) = self.objects.get_mut(&other_id)
        {
            // Track speed, the knock-away caps and the infantry cutoff
            // are authored as distance travelled in one logic frame.
            let hz = generals_sim::time::LOGIC_FRAMES_PER_SECOND;
            if !infantry || other.velocity_magnitude() <= 5.0 * hz {
                other.add_velocity(delta * hz);
            }
            other.motion.physics_motion.allow_to_fall = true;
            other.set_allow_bouncing(true);
            other.motion.physics_motion.apply_friction_2d_when_airborne = true;

            if along > 0.0 {
                let cross = Vec3::new(direction.z, 0.0, -direction.x);
                let deviation = cross.dot(delta.normalize_or_zero());
                other.motion.shock.yaw_rate = deviation * -0.06 * speed;
            }
        }
        Ok(())
    }

    fn kill_railroad_contact_object(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        self.apply_owned_kill_with_effects(
            id,
            DamageType::Unresistable,
            HostDeathType::Normal,
            effects,
        )?;
        Ok(())
    }

    fn queue_railroad_contact_whistle(
        &mut self,
        train: ObjectId,
        pos: Vec3,
        whistle: &str,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let queued = self.queued_audio_events.iter().any(|event| {
            !event.stop && event.object_id == Some(train) && event.event_type == whistle
        });
        let playing = effects
            .audio
            .as_deref_mut()
            .and_then(|audio| audio.ambient_retry_observation(train.0, whistle))
            .is_some_and(|observation| observation.is_playing);
        if !queued && !playing {
            self.queue_audio_event(
                AudioEventRequest::new(whistle)
                    .with_object(train)
                    .with_position(pos),
            );
        }
    }

    fn queue_railroad_impact(&mut self, train: ObjectId, victim: ObjectId, point: Vec3) {
        let Some(train) = self.objects.get(&train) else {
            return;
        };
        let Some(victim) = self.objects.get(&victim) else {
            return;
        };
        let physics = owns_contact_physics(victim);
        let bounce = if physics {
            &victim.motion.collision.landing_bounce.sound_name
        } else {
            ""
        };
        let Some(sound) = railroad_impact_sound(
            bounce,
            victim.is_kind_of(KindOf::Infantry),
            victim.is_kind_of(KindOf::HugeVehicle),
            victim.is_kind_of(KindOf::Structure),
            victim.is_kind_of(KindOf::Vehicle),
        )
        .and_then(|sound| resolve_railroad_sound(&sound, train.get_template())) else {
            return;
        };
        let pos = if physics {
            victim.get_position()
        } else {
            point
        };
        let volume = railroad_impact_volume(
            victim.velocity_per_tick().length(),
            victim.physics_get_mass().abs(),
            physics,
        );
        let mut event = AudioEventRequest::new(&sound)
            .with_position(pos)
            .with_volume(volume);
        if let Some(player) = victim.owner_player_id {
            event = event.with_player_index(player as i32);
        }
        self.queue_audio_event(event);
    }
}

fn owns_contact_physics(object: &Object) -> bool {
    if object.get_template().draw.receiving_client_template.is_some() {
        object.authors_behavior_module("PhysicsBehavior")
    } else {
        !object.is_kind_of(KindOf::Structure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_content::{FixtureObject, admit_fixture_content};
    use crate::game_logic::Team;
    use game_engine::common::random_value::RandomState;

    const SEED: [u32; 6] = [100, 0, 0, 0, 0, 0];

    fn world(victim_kind: &str, victim_behavior: &str) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        let actor = |name| {
            FixtureObject::new(name)
                .health(100.0)
                .field("Geometry = CYLINDER")
                .field("GeometryMajorRadius = 10")
                .field("GeometryHeight = 5")
        };
        admit_fixture_content(
            &mut world,
            &[
                actor("CollisionTrain").kind_of("VEHICLE")
                    .module("Behavior = RailroadBehavior Rail\n IsLocomotive = Yes\n WhistleSound = FixtureWhistle\n SmallMetalBounceSound = FixtureImpact\nEnd"),
                actor("CollisionVictim").kind_of(victim_kind).module(victim_behavior),
            ],
            &[],
        );
        let center = Vec3::new(40.0, 0.0, 40.0);
        let train = world
            .create_object("CollisionTrain", Team::USA, center)
            .unwrap();
        let victim = world
            .create_object(
                "CollisionVictim",
                Team::China,
                center + Vec3::new(5.0, 0.0, 2.0),
            )
            .unwrap();
        let mut state = HostRailroadCar::new_locomotive(train);
        state.track = Some(HostTrainTrack::default());
        // These contacts occur after the train has entered the track.
        state.waiting_in_wings = false;
        state.speed = 0.5;
        world.restore_railroad_car(state);
        world.timing.logic_random.set_seed_words(SEED);
        (world, train, victim)
    }

    #[test]
    fn railroad_partition_contact_applies_crush_and_advances_only_the_receiving_rng() {
        let (mut owner, train, victim) = world(
            "VEHICLE",
            "Behavior = PhysicsBehavior Phys\n Mass = 10\nEnd",
        );
        let (peer, peer_train, peer_victim) = world(
            "VEHICLE",
            "Behavior = PhysicsBehavior Phys\n Mass = 10\nEnd",
        );
        assert_eq!((train, victim), (peer_train, peer_victim));
        owner
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let struck = owner.host_object(victim).unwrap();
        assert_eq!(struck.active_body_ledger.health.current, 95.0);
        assert!(struck.motion.physics_motion.allow_to_fall);
        assert!(struck.motion.physics_motion.apply_friction_2d_when_airborne);
        assert!(struck.motion.shock.allow_bounce);
        assert!(struck.get_position().y >= 2.0);
        assert!(struck.physical_velocity().y > 1., "the car should lift the victim");

        let mut expected = RandomState::default();
        expected.set_seed_words(SEED);
        expected.next_real(0.05, 0.05);
        assert_eq!(owner.timing.logic_random.seed_words(), expected.seed_words());
        assert_eq!(peer.timing.logic_random.seed_words(), SEED);
        assert_eq!(peer.host_object(victim).unwrap().active_body_ledger.health.current, 100.0);
    }

    #[test]
    fn railroad_contact_orders_station_push_before_crush_gate_and_kill_before_spin() {
        let physics = "Behavior = PhysicsBehavior Phys\n Mass = 10\nEnd";
        let (mut world, train, victim) = world("VEHICLE", physics);
        let origin = world.host_object(victim).unwrap().get_position();
        world.economy.infrastructure.railroad.get_mut(train).unwrap().conductor_state = HostConductorState::WaitAtStation;
        world
            .dispatch_railroad_contact(train, victim, origin, &mut Default::default())
            .unwrap();
        let struck = world.host_object(victim).unwrap();
        assert_eq!(struck.active_body_ledger.health.current, 100.0);
        assert!(struck.get_position().x > origin.x);
        assert_eq!(struck.get_position().y, origin.y);
        assert!(!struck.motion.physics_motion.allow_to_fall);
        assert_eq!(world.timing.logic_random.seed_words(), SEED);
        assert_eq!(
            world
                .queued_audio_events
                .iter()
                .filter(|e| e.event_type == "FixtureWhistle")
                .count(),
            1
        );

        let loco = world.economy.infrastructure.railroad.get_mut(train).unwrap();
        loco.conductor_state = HostConductorState::Accelerate;
        loco.speed = 2.0;
        world
            .dispatch_railroad_contact(train, victim, origin, &mut Default::default())
            .unwrap();
        assert!(world.host_object(victim).is_none_or(|obj| !obj.is_alive()));
        let mut expected = RandomState::default();
        expected.set_seed_words(SEED);
        let expected_pitch = expected.next_real(-0.03, 0.03);
        let expected_roll = expected.next_real(-0.03, 0.03);
        expected.next_real(0.05, 0.2);
        assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
        if let Some(wreck) = world.host_object(victim) {
            assert_eq!(wreck.motion.shock.pitch_rate, expected_pitch);
            assert_eq!(wreck.motion.shock.roll_rate, expected_roll);
        }
        assert_eq!(
            world
                .queued_audio_events
                .iter()
                .filter(|e| e.event_type == "FixtureWhistle")
                .count(),
            1
        );
    }
}
