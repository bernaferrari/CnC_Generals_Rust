//! Native flammable timers, ignition callbacks, and partition-based fire spread.
use crate::game_logic::{GameLogic, Object, ObjectId};
use glam::{Vec3, Vec3Swizzles};

/// Height of the burning stem, matching the foliage exposure probe.
const STEM: Vec3 = Vec3::new(0., 2., 0.);

impl GameLogic {
    fn fire_flooded(&self, object: &Object) -> bool {
        if object.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8 {
            return false;
        }
        let at = object.get_position();
        let film = self.battle.environment.landscape.ground.sample(at.xz());
        film.water > 0.6 && at.y <= film.height + 1.
    }

    /// Test the open segment between the two bodies. Both endpoints sit
    /// just above their support so travel along a floor remains possible.
    fn ember_path_clear(&self, source: ObjectId, target: ObjectId, from: glam::Vec3, to: glam::Vec3) -> bool {
        let lift = glam::Vec3::Y * 0.05;
        !self.separated_by_floor(from, to)
            && self.airflow_clear(from + lift, to + lift, |other| other != source && other != target)
    }

    /// Sample authoritative poses only when an ember transfer is due. Neither
    /// view visibility nor the renderer's history can select a fire recipient.
    pub(in crate::game_logic) fn aircraft_airflow(&self, point: glam::Vec3) -> glam::Vec2 {
        use generals_sim::airflow;
        use glam::Vec2;

        if !self.rules.motion_rules.enhanced() {
            return Vec2::ZERO;
        }
        let mut flow = Vec2::ZERO;
        self.partition_manager.visit_radius_coi_order(point.x, point.z, airflow::MAX_REACH, |raw| {
            let Some(o) = self.objects.lookup(&ObjectId(raw)) else { return };
            if let Some(wake) = crate::game_logic::atmosphere::Wake::of(o) {
                flow += wake.sample(self, point);
            }
        });
        flow.clamp_length_max(1.)
    }

    /// Run flammable Body callbacks through this receiving GameLogic. Native
    /// callbacks remain synchronous at the Object observation point; headless
    /// callbacks keep the existing owner-bound Body particle operation.
    fn with_receiving_flammable_body_fx<R>(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        operation: impl FnOnce(
            &mut crate::game_logic::Object,
            &mut crate::game_logic::object::BodyStateFxReceiver<'_>,
        ) -> R,
    ) -> Option<R> {
        let player = self.local_player_id();
        let frame = self.timing.frame as u32;
        let bone_source =
            player.and_then(|player| self.current_native_slave_source(id, player).ok());

        #[cfg(feature = "game_client")]
        {
            let victim = self.objects.get(&id)?;
            let source = victim.condition.damage.last_damage_source;
            let secondary = source
                .and_then(|source| self.objects.get(&source))
                .map(|object| {
                    Self::observe_host_fx_object(object, player, self.services.world_services.shroud())
                });
            let native_body = (
                self.live_draw_playback_identity(victim),
                self.is_loading_map(),
                self.native_lighting_time_of_day(),
                self.receiving_audio_locality_for_player(
                    victim
                        .owner_player_id
                        .map(|player| player as i32)
                        .unwrap_or(-1),
                ),
            );
            let environment = self.observe_object_fx_environment_for(id);
            let shroud = self.services.world_services.shroud();
            let terrain = self.services.world_services.terrain();
            let logic_random = &self.timing.logic_random;
            Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                player,
                shroud,
                effects,
                &environment,
                terrain,
                &self.pathfinding_system.grid,
                logic_random,
                |view| {
                    let object = self.objects.get_mut(&id)?;
                    let mut body_fx = |object: &mut crate::game_logic::Object,
                                       effect: crate::game_logic::object::BodyStateFx,
                                       source: Option<
                        &crate::game_logic::host_transition_damage_fx::HostDamageFxVictim,
                    >| {
                        if let crate::game_logic::object::BodyStateFx::NativeVisualState(state) =
                            &effect
                        {
                            if let Some(native_view) = view.effects.view.as_mut() {
                                let mut change = crate::game_logic::NativeBodyVisualChange {
                                    audio_policy: view.audio.policy().clone(),
                                    identity: native_body.0.clone(),
                                    state: generals_sim::object::BodyDamageType::Pristine,
                                    loading_map: native_body.1,
                                    time_of_day: native_body.2,
                                    locality: native_body.3,
                                };
                                let audio = view
                                    .effects
                                    .audio
                                    .as_mut()
                                    .and_then(|audio| audio.native_ambient());
                                change.deliver(*state, &mut **native_view, audio);
                            }
                            view.update_body_auto_particles(
                                &mut self.weapons.combat_particles,
                                object,
                                *state,
                                frame,
                            );
                        } else {
                            Self::execute_body_state_fx_with_view(
                                object,
                                effect,
                                source,
                                secondary.as_ref(),
                                player,
                                shroud,
                                &mut self.weapons.combat_particles,
                                frame,
                                &self.rules.combat_rules.damage_fx_definitions,
                                view,
                            );
                        }
                    };
                    Some(operation(object, &mut body_fx))
                },
            )
        }

        #[cfg(not(feature = "game_client"))]
        {
            let mut body_particles =
                crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate {
                    particles: &mut self.combat_particles,
                    random: &mut self.session_view.client_random,
                    player,
                    services: &self.world_services,
                    frame,
                    source: bone_source,
                    pristine_bones: effects.pristine_bones,
                };
            let audio = &mut self.queued_audio_events;
            let random = &self.logic_random;
            let object = self.objects.get_mut(&id)?;
            let mut body_fx = |object: &mut crate::game_logic::Object,
                               effect: crate::game_logic::object::BodyStateFx,
                               source: Option<
                &crate::game_logic::host_transition_damage_fx::HostDamageFxVictim,
            >| {
                Self::execute_body_state_fx_without_view_with_particles(
                    object,
                    effect,
                    source,
                    audio,
                    random,
                    &self.damage_fx_definitions,
                    &mut body_particles,
                )
            };
            Some(operation(object, &mut body_fx))
        }
    }

    /// C++ FireSpreadUpdate selects and immediately ignites its closest target.
    pub(in crate::game_logic) fn ignite_object_fire_spread(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let frame = self.timing.frame as u32;
        self.with_receiving_flammable_body_fx(id, effects, |object, body_fx| {
                object.try_ignite_fire_spread_with_body_fx(frame, body_fx)
            })
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub(in super::super) fn update_fire_spread(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_fire_spread_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_fire_spread_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.timing.frame as u32;
        // C++ GameLogic::update runs due Flammable/FireSpread updates without
        // an isEffectivelyDead check; only physically destroyed objects stop.
        // Clean, unlit trees have no clocks to inspect. Candidate iteration
        // also visits every object touched since the frame's mask snapshot.
        let ids: Vec<ObjectId> = self
            .objects
            .candidates(Self::FIRE_CLOCK)
            .filter(|(_, o)| {
                !o.status.destroyed
                    && o.condition.damage.fire_spread.as_ref().is_some_and(|fire| {
                        fire.flammable_due(frame) || fire.spread_due(frame)
                    })
            })
            .map(|(id, _)| *id)
            .collect();
        if ids.is_empty() {
            return Ok(());
        }

        let mut ignited_this_update = std::collections::HashSet::new();
        for id in ids {
            if ignited_this_update.contains(&id) {
                continue;
            }
            // Earlier callbacks may have retired, destroyed, or re-timed this
            // object; recheck the due predicate before taking a mutable loan.
            let due = self.objects.get(&id).is_some_and(|object| {
                !object.status.destroyed
                    && object.condition.damage.fire_spread.as_ref().is_some_and(|fire| {
                        fire.flammable_due(frame) || fire.spread_due(frame)
                    })
            });
            if !due {
                continue;
            }
            // Reuse the normal timer tail so a doused tree stops its loop,
            // body particles and ember clock together. Preserve existing char.
            let soaked = self.rules.motion_rules.enhanced() && self.objects.get(&id).is_some_and(|o| {
                self.fire_flooded(o) || self.spray_reaches_fire(o.get_position() + STEM, id)
            });
            let (position, aflame_damage, incarnation, flammable_due) = {
                let Some(object) = self.objects.get_mut(&id) else {
                    continue;
                };
                let position = object.get_position();
                let Some(fire) = object.condition.damage.fire_spread.as_mut() else {
                    continue;
                };
                let doused = soaked && fire.is_aflame();
                let flammable_due = doused || fire.flammable_due(frame);
                let aflame_damage = if doused {
                    fire.aflame_end_frame = frame;
                    fire.damage_end_frame = 0;
                    fire.burned_end_frame = 0;
                    fire.flame_damage_accum = 0.;
                    fire.flame_damage_limit = fire.flame_damage_limit_data;
                    fire.next_spread_frame = u32::MAX;
                    0.
                } else if flammable_due {
                    fire.begin_tick_flammable(frame)
                } else {
                    0.0
                };
                (
                    position,
                    aflame_damage,
                    std::sync::Arc::clone(&object.display.visual_draw_identity_token),
                    flammable_due,
                )
            };
            // C++ FlammableUpdate::update calls doAflameDamage before the
            // burned and aflame-end timers; allow its Body callbacks to finish
            // before advancing this object's timer tail.
            if aflame_damage > 0.0 {
                self.heat_surface(position, 18., aflame_damage, id);
                let _ = self.apply_settled_damage_owned_with_effects(
                    id,
                    aflame_damage,
                    Some(id),
                    crate::game_logic::combat::DamageType::Flame,
                    crate::game_logic::host_usa_pilot::HostDeathType::Burned,
                    None,
                    presentation_effects,
                )?;
            }
            // DOT runs the full synchronous Body callback chain. It may remove
            // this object or replace the slot with a new incarnation using the
            // same ObjectId; never apply this tick's saved timer continuation
            // to that replacement.
            if !self.objects.get(&id).is_some_and(|object| {
                std::sync::Arc::ptr_eq(&object.display.visual_draw_identity_token, &incarnation)
            }) {
                continue;
            }
            let (tail, stop_sound) = {
                let Some(object) = self.objects.get_mut(&id).filter(|object| {
                    std::sync::Arc::ptr_eq(&object.display.visual_draw_identity_token, &incarnation)
                }) else {
                    continue;
                };
                let object_burned = object.has_object_status_bit("BURNED");
                let Some(fire) = object.condition.damage.fire_spread.as_mut() else {
                    continue;
                };
                let tail = if flammable_due {
                    fire.finish_tick_flammable_with_burned_status(frame, object_burned)
                } else {
                    crate::game_logic::host_fire_spread::FlammableTickResult::default()
                };
                let stop_sound = tail
                    .stop_burning_sound
                    .then(|| fire.burning_sound_name.clone());
                (tail, stop_sound)
            };

            if tail.smoldering {
                if let Some(object) = self.objects.get_mut(&id) {
                    object.apply_flammable_smoldering_visuals();
                }
            }
            // FlammableUpdate::update handles the burned timer first, then
            // stops audio before clearing AFLAME and invoking Body::setAflame.
            if let Some(sound) = stop_sound {
                self.stop_fire_spread_burning_sound(id, position, &sound);
            }
            if tail.became_burned || tail.returned_to_normal {
                self.with_receiving_flammable_body_fx(id, presentation_effects, |object, body_fx| {
                    object.apply_flammable_extinguish_visuals_with_body_fx(body_fx);
                });
            }
            // After the flammable callbacks the slot may hold a new
            // incarnation; only the exact owner still owes its spread clock.
            let (position, ember_ocl, range, team, veterancy, orientation, velocity) = {
                let Some(object) = self.objects.get(&id).filter(|object| {
                    std::sync::Arc::ptr_eq(&object.display.visual_draw_identity_token, &incarnation)
                }) else {
                    continue;
                };
                let Some(fire) = object.condition.damage.fire_spread.as_ref() else {
                    continue;
                };
                if !fire.spread_due(frame) {
                    continue;
                }
                // C++ FireSpreadUpdate.cpp:93-103 tests the Object's AFLAME
                // status bit at the scheduled wake; an extinguished source
                // returns FOREVER — no ember, target search, or retry RNG.
                if !object.has_object_status_bit("AFLAME") {
                    if let Some(fire) = self
                        .objects
                        .get_mut(&id)
                        .and_then(|object| object.condition.damage.fire_spread.as_mut())
                    {
                        fire.next_spread_frame = u32::MAX;
                    }
                    continue;
                }
                (
                    object.get_position(),
                    fire.ocl_embers.clone(),
                    fire.spread_try_range,
                    object.team,
                    object.veterancy.experience.level,
                    object.get_orientation(),
                    object.movement.velocity,
                )
            };
            // C++ FireSpreadUpdate.cpp:93-135 + ObjectCreationList.cpp:996-1006:
            // the authored OCLEmbers list births at the source pose carrying
            // the source's live team, veterancy, orientation and velocity.
            if !ember_ocl.is_empty() {
                let outcome = self.execute_parsed_weapon_ocl_with_births(
                    &ember_ocl,
                    Some(id),
                    team,
                    veterancy,
                    orientation,
                    velocity,
                    position,
                    None,
                    presentation_effects,
                );
                if let Some(error) = outcome.error {
                    log::error!("{error}");
                }
            }
            // C++ FireSpreadUpdate.cpp:118 getClosestObject +
            // PartitionFilterFlammable::allow (FireSpreadUpdate.cpp:36-48):
            // admit only objects whose FlammableUpdate wouldIgnite();
            // destroyed objects left the partition. The cell walk keeps the
            // original strict 3-D range and first COI on ties — no
            // whole-world scan.
            let nearest = if range != 0.0 {
                // Sample the current wake rather than adding the previous
                // surface step's stored gust again. Wind and wash can cancel.
                let air = if self.rules.motion_rules.enhanced() {
                    let wind = self.ember_wind(id, position + STEM);
                    (self.aircraft_airflow(position)
                        + wind / crate::game_logic::atmosphere::SURFACE_WAKE_SPEED)
                        .clamp_length_max(1.)
                } else {
                    glam::Vec2::ZERO
                };
                self.partition_manager.closest_in_radius(
                    position.x,
                    position.z,
                    range,
                    |raw| {
                        let candidate = ObjectId(raw);
                        if candidate == id {
                            return None;
                        }
                        let object = self.objects.lookup(&candidate)?;
                        if object.status.destroyed || !object.condition.damage.fire_spread.as_ref().is_some_and(|fire| fire.would_ignite()) {
                            return None;
                        }
                        let destination = object.get_position();
                        let offset = destination - position;
                        let distance = offset.length_squared();
                        // Reject distant candidates before any geometry query.
                        if distance >= range * range {
                            return Some(distance);
                        }
                        if !self.rules.motion_rules.enhanced() {
                            return Some(distance);
                        }
                        if self.fire_flooded(object)
                            || !self.ember_path_clear(id, candidate, position, destination)
                        {
                            return None;
                        }
                        let (heat, vapor) = self.ignition_air(destination + STEM, candidate)?;
                        // Authored fire eligibility and radius remain hard limits.
                        // Only bias the rank inside the current partition ring.
                        let body = object.physical_profile(self.battle.environment.ground_surface.as_ref(), self.timing.frame);
                        let along = glam::Vec2::new(offset.x, offset.z).dot(air);
                        let wind = 0.45 * along.max(0.) / distance.sqrt().max(0.01);
                        let warmth = body.heat * body.ignition_readiness();
                        // Warm, dry targets win ties. Vapor cools the path, but cannot
                        // extend the authored transfer radius or ignite a blocked target.
                        let environment = 1. + 0.55 * vapor - 0.15 * heat.min(1.);
                        Some(distance * (1. - wind) * (1. - 0.25 * warmth) * environment)
                    },
                ).map(ObjectId)
            } else {
                None
            };
            if let Some(target) = nearest {
                if self.ignite_object_fire_spread(target, presentation_effects) {
                    ignited_this_update.insert(target);
                }
            }
            // FireSpreadUpdate calculates its next wake only after the
            // target's ignition has completed, so its draw follows any
            // draw made by that target's startFireSpreading callback.
            if let Some(object) = self.objects.get_mut(&id).filter(|object| {
                std::sync::Arc::ptr_eq(&object.display.visual_draw_identity_token, &incarnation)
            }) {
                if let Some(fire) = object.condition.damage.fire_spread.as_mut() {
                    fire.schedule_next_spread_with_random(frame, &self.timing.logic_random);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn airflow_world() -> GameLogic {
        let mut world = GameLogic::new();
        let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
        let mut objects = String::new();
        for kind in ["HOVER", "WINGS"] {
            locomotors.apply_source(&format!(
                    "Locomotor {kind}Drive\n Surfaces = AIR\n Speed = 80\n MinSpeed = 10\n MinTurnSpeed = 10\n Appearance = {kind}\nEnd\n"
                )).unwrap();
            objects.push_str(&format!(
                r#"
Object {kind}Craft
  KindOf = AIRCRAFT VEHICLE
  Geometry = CYLINDER
  GeometryMajorRadius = 14
  GeometryHeight = 4
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface AI
  End
  Locomotor = SET_NORMAL {kind}Drive
End
"#
            ));
        }
        world.admit_locomotor_definitions(locomotors).unwrap();
        let trees = crate::game_logic::host_fire_spread::fire_fixture_ini(&["Tree"], &[]);
        let sources = r#"
Object Shelter
  KindOf = STRUCTURE IMMOBILE
  Geometry = BOX
  GeometryMajorRadius = 0.6
  GeometryMinorRadius = 6
  GeometryHeight = 12
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object Ferry
  KindOf = BOAT VEHICLE
  Geometry = CYLINDER
  GeometryMajorRadius = 20
  GeometryHeight = 4
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object WakeSource
  KindOf = AIRCRAFT VEHICLE
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#;
        world
            .admit_object_ini_sources([
                ("trees.ini".into(), trees),
                ("wake.ini".into(), sources.into()),
                ("flight.ini".into(), objects),
            ])
            .unwrap();
        world
    }

    #[test]
    fn clear_air_wind_pulls_an_open_canopy_towards_the_map_breeze() {
        use crate::game_logic::{ContainModuleKind, Object, Team, ThingTemplate};
        use generals_sim::world_rules::MotionRules;
        use glam::Vec3;
        for (rules, open) in [(MotionRules::Enhanced, true), (MotionRules::Enhanced, false),
            (MotionRules::Classic, true)] {
            let mut world = airflow_world();
            world.rules.motion_rules = rules;
            world.timing.frame = 1;
            world.script_interpreter().unwrap().frame_mut().breeze_info.set_sway(
                std::f32::consts::FRAC_PI_2, 0., 0.5, 60, 0.,
            );
            let wind = world.prevailing_wind(world.timing.frame);
            assert!(wind.length() > 1.);
            let mut template = ThingTemplate::new("WindProbe");
            template.set_health(100.);
            template.transport.contain_module.kind = ContainModuleKind::Parachute;
            let id = ObjectId(71);
            let mut chute = Object::new(template, id, Team::USA);
            chute.set_position(Vec3::new(100., 150., 100.));
            chute.set_status_parachute_open(open);
            chute.motion.physics_motion.allow_to_fall = true;
            chute.movement.velocity = Vec3::new(wind.x, 0., wind.y) * 0.5;
            world.add_object(chute);
            assert!(world.battle.environment.atmosphere.fronts().is_empty() && world.battle.environment.atmosphere.parcels().is_empty());
            world.integrate_owned_physics_motion_with_stun_hint(&mut Default::default()).unwrap();
            let kick = world.objects[&id].previous_velocity_change();
            let expected = if open && rules.enhanced() {
                Vec3::new(wind.x, 0., wind.y) * 0.025
            } else {
                Vec3::ZERO
            };
            assert!(kick.abs_diff_eq(expected, 1e-5), "{rules:?} {open} {kick:?}");
        }
    }

    #[test]
    fn cold_splash_and_low_rotors_can_save_a_burning_tree_but_heat_and_high_flight_cannot() {
        use crate::game_logic::{Team, combat::DamageType};
        use glam::Vec3;
        for (height, flame, doused) in [(0., false, true), (0., true, false),
            (14., false, true), (230., false, false)] {
            let mut world = airflow_world();
            crate::game_logic::atmosphere::river(&mut world);
            let at = Vec3::new(105., 20., 105.);
            let tree = world.create_object("Tree", Team::Neutral, at + Vec3::X * 4.).unwrap();
            assert!(world.ignite_object_fire_spread(tree, &mut Default::default()));
            if height > 0. {
                world.create_object("HOVERCraft", Team::Neutral, at + Vec3::Y * height).unwrap();
                world.timing.frame = 6;
                world.integrate_owned_physics_motion_with_stun_hint(&mut Default::default()).unwrap();
            } else {
                let kind = if flame { DamageType::Flame } else { DamageType::Explosive };
                world.apply_air_impact(at, 18., kind, 80., 0., ObjectId(44));
            }
            let health = world.objects[&tree].active_body_ledger.health.current;
            world.timing.frame = world.objects[&tree].condition.damage.fire_spread.as_ref().unwrap().damage_end_frame;
            world.update_fire_spread().unwrap();
            let victim = &world.objects[&tree];
            let fire = victim.condition.damage.fire_spread.as_ref().unwrap();
            assert_eq!(!fire.is_aflame(), doused, "height={height} flame={flame}");
            assert_eq!(!victim.has_object_status_bit("AFLAME"), doused);
            assert_eq!(victim.active_body_ledger.health.current == health, doused);
            if doused {
                assert!(!fire.burning_sound_active && !fire.body_aflame);
                assert_eq!(fire.next_spread_frame, u32::MAX);
            }
        }
    }

    #[test]
    fn hull_wake_can_save_the_bank_only_on_the_exposed_side_of_a_pass() {
        use crate::game_logic::Team;
        use generals_sim::world_rules::MotionRules;
        use glam::Vec3;
        for (speed, wall, rules, saved) in [
            (40., false, MotionRules::Enhanced, true),
            (-40., false, MotionRules::Enhanced, false),
            (40., true, MotionRules::Enhanced, false),
            (0., false, MotionRules::Enhanced, false),
            (40., false, MotionRules::Classic, false),
        ] {
            let mut world = airflow_world();
            world.rules.motion_rules = rules;
            crate::game_logic::atmosphere::river(&mut world);
            let id = world.create_object("Ferry", Team::Neutral, Vec3::new(60., 20., 136.)).unwrap();
            let hull = world.objects.get_mut(&id).unwrap();
            hull.display.selection_radius = 20.;
            hull.movement.velocity = Vec3::Z * speed;
            if wall {
                world.create_object("Shelter", Team::Neutral, Vec3::new(44., 20., 121.)).unwrap();
            }
            let bank = Vec3::new(39., 22.5, 121.);
            let tree = world.create_object("Tree", Team::Neutral, bank).unwrap();
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            assert!(world.ignite_object_fire_spread(tree, &mut Default::default()));
            world.timing.frame = 6;
            world.integrate_owned_physics_motion_with_stun_hint(&mut Default::default()).unwrap();
            let fire = world.objects[&tree].condition.damage.fire_spread.as_ref().unwrap();
            world.timing.frame = fire.damage_end_frame;
            world.update_fire_spread().unwrap();
            assert_eq!(!world.objects[&tree].condition.damage.fire_spread.as_ref().unwrap().is_aflame(), saved,
                "speed={speed}, wall={wall}, {rules:?}, {:?}", world.battle.environment.atmosphere);
        }
    }

    #[test]
    fn dry_blast_buffets_both_flight_bodies_beyond_damage_without_stun_or_retargeting() {
        use crate::game_logic::{Team, combat::DamageType};
        use glam::Vec3;
        for name in ["HOVERCraft", "WINGSCraft"] {
            let mut w = airflow_world();
            let center = Vec3::new(35., 0., 105.);
            let id = w
                .create_object(name, Team::Neutral, center + Vec3::new(70., 32., 0.))
                .unwrap();
            let hp = w.objects[&id].active_body_ledger.health.current;
            let goal = w.objects[&id].motion.navigation.requested_destination;
            w.deliver_air_impact(
                center,
                18.,
                DamageType::Explosive,
                0.,
                100.,
                40.,
                ObjectId(77),
            );
            assert!(w.battle.environment.atmosphere.parcels().is_empty());
            for tick in 1..=5 {
                w.advance_atmosphere(tick, 0.);
                assert_eq!(w.aircraft_air_acceleration(&w.objects[&id], 0.), Vec3::ZERO);
            }
            w.advance_atmosphere(6, 0.);
            let expected = w.aircraft_air_acceleration(&w.objects[&id], 0.);
            assert!(
                expected.x > 0. && expected.y > 0.
                    && expected.with_y(expected.y / 30.).length() < 0.4,
                "{name} {expected:?}"
            );
            assert_eq!(w.aircraft_air_acceleration(&w.objects[&id], 31.), Vec3::ZERO);
            let before = w.objects[&id].motion.physics.pending_velocity_change;
            w.integrate_owned_physics_motion_with_stun_hint(&mut Default::default())
                .unwrap();
            let o = &w.objects[&id];
            assert!(
                (o.motion.physics.last_velocity_change - before - expected).length() < 0.0001,
                "{name} {:?}",
                o.motion.physics.last_velocity_change
            );
            assert_eq!(o.active_body_ledger.health.current, hp);
            assert_eq!(o.motion.shock.stun_frames, 0);
            assert_eq!(o.motion.navigation.requested_destination, goal);
        }
    }

    #[test]
    fn both_flight_bodies_are_sheltered_from_vapor_only_below_the_roof() {
        use crate::game_logic::Team;
        use generals_sim::environment::atmosphere::Parcel;
        use glam::Vec3;
        for name in ["HOVERCraft", "WINGSCraft"] {
            for (height, wall, sheltered) in [(9., false, false), (9., true, true), (24., true, false)] {
                let mut world = airflow_world();
                let center = Vec3::new(90., height, 100.);
                let id = world.create_object(name, Team::Neutral, center + Vec3::X * 20.).unwrap();
                if wall {
                    world.create_object("Shelter", Team::Neutral, Vec3::new(100., 0., 100.)).unwrap();
                }
                world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
                world.battle.environment.atmosphere.emit(Parcel {
                    center, velocity: Vec3::Y, radius: 36., heat: 0.5, vapor: 1., smoke: 0., ceiling: None,
                });
                let before = world.objects[&id].motion.physics.pending_velocity_change;
                world.integrate_owned_physics_motion_with_stun_hint(&mut Default::default()).unwrap();
                let kick = world.objects[&id].motion.physics.last_velocity_change - before;
                assert_eq!(kick == Vec3::ZERO, sheltered, "{name} {height} {wall} {kick:?}");
            }
        }
    }

    #[test]
    fn pilot_only_banks_for_mist_that_can_reach_the_flight_path() {
        use crate::game_logic::{Player, Team};
        use generals_sim::environment::atmosphere::Parcel;
        use glam::Vec3;
        let mut world = airflow_world();
        world.add_player(Player::new(1, Team::USA, "Pilot", false));
        let id = world.create_object("WINGSCraft", Team::USA, Vec3::new(110., 11., 70.)).unwrap();
        let plane = world.objects.get_mut(&id).unwrap();
        plane.owner_player_id = Some(1);
        plane.movement.velocity = Vec3::Z * 30.;
        // Outside the cloud now. The projected position is inside its radius.
        world.battle.environment.atmosphere.emit(Parcel {
            center: Vec3::new(90., 11., 100.), velocity: Vec3::Y, radius: 32.,
            heat: 0.5, vapor: 1., smoke: 0., ceiling: None,
        });
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        let exposed = world.aircraft_air_acceleration(&world.objects[&id], 0.);
        assert!(exposed.x > 0. && exposed.y == 0. && exposed.z == 0., "{exposed:?}");
        world.create_object("Shelter", Team::Neutral, Vec3::new(100., 0., 100.)).unwrap();
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        assert_eq!(world.aircraft_air_acceleration(&world.objects[&id], 0.), Vec3::ZERO);
    }

    #[test]
    fn airborne_wings_crossing_river_vapor_receive_a_bounded_physics_impulse() {
        use crate::game_logic::Team;
        use glam::Vec3;
        let mut world = airflow_world();
        crate::game_logic::atmosphere::river(&mut world);
        let bank = Vec3::new(105., 20., 105.);
        world.heat_surface(bank, 14., 36., ObjectId(77));
        for frame in 1..=45 {
            world.advance_atmosphere(frame, 0.);
        }
        let p = world.battle.environment.atmosphere.parcels()[0];
        assert!(p.center.y > 50. && p.vapor > 0.);
        let id = world.create_object("WINGSCraft", Team::Neutral, p.center).unwrap();
        let aircraft = &world.objects[&id];
        let before = aircraft.motion.physics.pending_velocity_change;
        assert_eq!(world.aircraft_air_acceleration(aircraft, p.center.y - 1.), Vec3::ZERO);
        world.integrate_owned_physics_motion_with_stun_hint(&mut Default::default()).unwrap();
        let delta = world.host_object(id).unwrap().motion.physics.last_velocity_change - before;
        let gust = delta.with_y(delta.y / 30.);
        assert!(gust.length() > 0.01 && gust.length() <= 0.151, "{delta:?}");
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn interactive_hull_loss_releases_once_even_without_a_renderer() {
        use crate::game_logic::Team;
        use generals_sim::world_rules::MotionRules;
        use glam::Vec3;
        for mode in [MotionRules::Enhanced, MotionRules::Classic] {
            let mut world = airflow_world();
            world.rules.motion_rules = mode;
            crate::game_logic::atmosphere::river(&mut world);
            let at = Vec3::new(105., 20., 105.);
            let id = world.create_object("Ferry", Team::Neutral, at).unwrap();
            world.rules.match_rules.game_mode = crate::game_logic::GameMode::Shell;
            let mut env = crate::presentation_frame::WorldEnvironment::default();
            let mut scene = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
            scene.world_env.world_min = [0.; 3];
            scene.world_env.world_max = [320.; 3];
            env.observe(&scene, &world, |_| generals_sim::material::Material::Water);
            assert!(world.apply_host_damage(id, 1000.).unwrap().0);
            let count = world.battle.environment.landscape.transport.patches().len();
            assert_eq!(count > 0, mode.enhanced());
            world.update();
            env.observe_travel_tick(&world, 0);
            env.observe_travel_tick(&world, 0);
            assert_eq!(env.surface_fx.patches.len(), count);
            assert_eq!(world.battle.environment.landscape.transport.patches().len(), count);
        }
    }

    #[test]
    fn interactive_burning_spill_heats_water_and_dam_break_is_finite() {
        use crate::game_logic::Team;
        use generals_sim::environment::transport::{Load, Release};
        use generals_sim::material::Material;
        use glam::{Vec2, Vec3, Vec3Swizzles};
        let mut world = airflow_world();
        crate::game_logic::atmosphere::river(&mut world);
        let at = Vec3::new(105.,20.,105.);
        let id = world.create_object("Ferry", Team::Neutral, at).unwrap();
        world.objects.get_mut(&id).unwrap().display.appearance.drawable_hidden = true;
        assert!(world.apply_host_damage(id,1000.).unwrap().0);
        world.battle.environment.landscape.ground.burn(at.xz(),3.);
        world.advance_landscape(3,0.);
        assert!(world.battle.environment.landscape.transport.patches().iter().any(|p| p.load==Load::Fuel && p.burning));
        world.advance_landscape(6,0.);
        world.advance_landscape(9,0.);
        assert!(world.battle.environment.atmosphere.parcels().iter().any(|p| p.vapor>0.));
        let dam = Vec3::new(24., 22., 72.);
        world.release_structure(
            ObjectId(1),
            Release {
                at: dam,
                radius: 16.,
                direction: Vec2::X,
                fuel: 0.,
                material: Material::Concrete,
            },
            18.,
            true,
        );
        let released = world.battle.environment.landscape.ground.sample(dam.xz()).water;
        assert!(released>0.);
        world.advance_landscape(12,0.);
        let remaining = world.battle.environment.landscape.ground.sample(dam.xz()).water;
        assert!(remaining<released);
        assert!(world.battle.environment.landscape.ground.iter().any(|(p,c)|p!=dam.xz() && p.x<64. && c.water>0.));
    }

    #[test]
    fn interactive_ground_exposure_respects_decks_and_ordinary_body_armor() {
        use crate::game_logic::Team;
        use generals_sim::environment::landscape::Deposit;
        use glam::{Vec3,Vec3Swizzles};
        let mut world=airflow_world();
        let at=Vec3::new(104.,0.,104.);
        let exposed=world.create_object("Ferry",Team::Neutral,at).unwrap();
        let deck=world.create_object("Ferry",Team::Neutral,at).unwrap();
        world.objects.get_mut(&deck).unwrap().motion.pathfind_layer =
            generals_sim::pathfinding::PathfindLayerEnum::Bridge1 as u8;
        world.battle.environment.landscape.ground.deposit(at.xz(),Deposit::Heat,2.);
        world.timing.frame=6;
        world.exchange_with_bodies(&mut Default::default()).unwrap();
        assert!(world.objects.get(&exposed).unwrap().active_body_ledger.health.current<100.);
        assert_eq!(world.objects.get(&deck).unwrap().active_body_ledger.health.current,100.);
    }

    #[test]
    fn interactive_acoustic_path_delays_distant_cues_and_muffles_only_behind_cover() {
        use crate::game_logic::Team;
        use generals_sim::world_rules::MotionRules;
        use glam::Vec3;
        let mut world = airflow_world();
        world.rules.motion_rules = MotionRules::Enhanced;
        let from = Vec3::new(55., 0., 105.);
        let ear = Vec3::new(155., 3., 105.);
        assert!(world.acoustic_path(from, from + Vec3::X).is_none());
        let open = world.acoustic_path(from, ear).unwrap();
        assert!((37. ..38.).contains(&open.delay_ms));
        let id = world
            .create_object("Shelter", Team::Neutral, Vec3::new(105., 0., 105.))
            .unwrap();
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let covered = world.acoustic_path(from, ear).unwrap();
        assert_eq!(covered.delay_ms, open.delay_ms);
        assert!(covered.transmission < open.transmission);
        world.host_object_mut(id).unwrap().status.destroyed = true;
        assert_eq!(
            world.acoustic_path(from, ear).unwrap().transmission,
            open.transmission
        );
        world.rules.motion_rules = MotionRules::Classic;
        assert!(world.acoustic_path(from, ear).is_none());
    }

    #[test]
    fn rotated_shelter_rebuilds_from_saved_geometry_and_reopens_on_removal() {
        use crate::game_logic::Team;
        use glam::Vec3;
        let mut world = airflow_world();
        let center = Vec3::new(105., 0., 105.);
        let id = world.create_object("Shelter", Team::Neutral, center).unwrap();
        let (wall, partition) = world.host_object_and_partition_mut(id).unwrap();
        wall.set_orientation_with_partition_owner(std::f32::consts::FRAC_PI_4, partition);
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();

        let builder = crate::save_load::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&world).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut loaded = airflow_world();
        builder.restore_from_snapshot(&decoded, &mut loaded).unwrap();

        for game in [&mut world, &mut loaded] {
            // Positive yaw faces toward -Z. At 45° the long side runs along +X,+Z.
            let edge = center + Vec3::new(3., 1., 3.);
            let across = Vec3::new(1., 0., -1.);
            let outside = center + Vec3::new(3., 1., -3.);
            assert!(game.airflow_clear(outside - across, outside + across, |_| true));
            assert!(!game.airflow_clear(edge - across, edge + across, |_| true));
            assert!(!game.ember_path_clear(ObjectId(700), ObjectId(701), edge - across, edge + across));
            assert!(game.ember_path_clear(id, ObjectId(701), edge, edge + across));
            assert!(game.airflow_clear(edge + across, edge + 2. * across, |_| true));
            assert!(!game.airflow_clear(center.with_y(40.), center, |_| true));
            game.host_object_mut(id).unwrap().status.destroyed = true;
            assert!(game.airflow_clear(center.with_y(40.), center, |_| true));
        }
    }

    #[test]
    fn ember_transfer_obeys_solid_floors_in_both_directions() {
        use crate::game_logic::{Team, pathfinding::PathfindingGround};
        use generals_sim::world_rules::MotionRules;
        use glam::Vec3;
        for (rules, broken, expected) in [
            (MotionRules::Enhanced, false, false),
            (MotionRules::Enhanced, true, true),
            (MotionRules::Classic, false, true),
        ] {
            for (start, end) in [(0., 2.), (2., 0.)] {
                let mut world = airflow_world();
                world.rules.motion_rules = rules;
                world.pathfinding_system.grid.stamp_bridge_deck(
                    Vec3::new(80., 2., 80.), Vec3::new(130., 2., 80.),
                    Vec3::new(80., 2., 130.), Vec3::new(130., 2., 130.),
                    broken, &PathfindingGround::Flat(0.),
                );
                let mut tree = |y| world.create_object("Tree", Team::Neutral, Vec3::new(105., y, 105.)).unwrap();
                let source = tree(start);
                let target = tree(end);
                let mut effects = crate::game_logic::ScriptPresentationEffects::default();
                assert!(world.ignite_object_fire_spread(source, &mut effects));
                world.update_owned_partition_with_effects(&mut effects).unwrap();
                world.host_object_mut(source).unwrap().condition.damage.fire_spread.as_mut().unwrap().next_spread_frame = 0;
                world.set_current_frame(30);
                world.update_fire_spread().unwrap();
                assert_eq!(world.host_object(target).unwrap().condition.damage.fire_spread.as_ref().unwrap().is_aflame(),
                    expected, "{rules:?}, broken={broken}, from={start}");
            }
        }
    }

    #[test]
    fn embers_follow_the_map_wind_and_skip_flooded_roots_below_decks() {
        use crate::game_logic::Team;
        use generals_sim::pathfinding::PathfindLayerEnum::{Bridge1, Ground};
        use generals_sim::world_rules::MotionRules::{Classic, Enhanced};
        for (rules, lean, flooded, layer, expect_near) in [
            (Enhanced, 0., false, Ground, true),
            (Enhanced, 0.5, false, Ground, false),
            (Enhanced, 0., true, Ground, false),
            (Enhanced, 0., true, Bridge1, true),
            (Classic, 0.5, true, Ground, true),
        ] {
            let mut world = airflow_world();
            world.rules.motion_rules = rules;
            world.script_interpreter().unwrap().frame_mut().breeze_info.set_sway(
                std::f32::consts::FRAC_PI_2, 0., lean, 60, 0.,
            );
            // Straddle a surface-cell edge inside one search ring.
            let at = Vec3::new(96.5, 0., 105.);
            let mut tree = |x| world.create_object("Tree", Team::Neutral, at + Vec3::X * x).unwrap();
            let source = tree(0.);
            let near = tree(-2.);
            let far = tree(2.3);
            if flooded {
                world.battle.environment.landscape.ground.wet((at - Vec3::X * 2.).xz(), 1.);
            }
            let mut effects = Default::default();
            assert!(world.ignite_object_fire_spread(source, &mut effects));
            world.update_owned_partition_with_effects(&mut effects).unwrap();
            world.host_object_mut(near).unwrap().motion.pathfind_layer = layer as u8;
            world.host_object_mut(source).unwrap().condition.damage.fire_spread.as_mut().unwrap().next_spread_frame = 1;
            world.set_current_frame(1);
            world.update_fire_spread().unwrap();
            let lit = [near, far].map(|id| world.objects[&id].condition.damage.fire_spread.as_ref().unwrap().is_aflame());
            assert_eq!(lit, [expect_near, !expect_near], "{rules:?} {lean} {flooded} {layer:?}");
        }
    }

    #[test]
    fn aircraft_bias_only_local_eligible_ember_transfers() {
        use crate::game_logic::{LocomotorAppearance, Team};
        use glam::Vec3;
        use generals_sim::world_rules::MotionRules;
        let transfer = |rules: MotionRules, height, held, appearance, speed, downwind| {
            let mut world = airflow_world();
            world.rules.motion_rules = rules;
            // Isolate the aircraft wake. The ordinary map breeze can carry
            // embers downwind on its own, even with a grounded aircraft.
            world.script_interpreter().unwrap().frame_mut().breeze_info.set_sway(
                0., 0., 0., 60, 0.,
            );
            assert_eq!(world.prevailing_wind(30), glam::Vec2::ZERO);
            let center = Vec3::new(105., 0., 105.);
            let mut spawn = |name, x, y| world.create_object(name, Team::Neutral, center + Vec3::new(x, y, 0.)).unwrap();
            let source = spawn("Tree", 0., 0.);
            let near = spawn("Tree", -2., 0.);
            let far = spawn("Tree", downwind, 0.);
            let id = spawn("WakeSource", if speed > 0. { 20. } else { -14. }, height);
            let actor = world.host_object_mut(id).unwrap();
            actor.motion.locomotor.loco_appearance = appearance;
            actor.display.selection_radius = 14.;
            actor.movement.velocity = Vec3::X * speed;
            actor.set_status_disabled_held(held);
            let mut effects = crate::game_logic::ScriptPresentationEffects::default();
            assert!(world.ignite_object_fire_spread(source, &mut effects));
            world.update_owned_partition_with_effects(&mut effects).unwrap();
            if rules.enhanced() && height == 14. && !held && appearance == LocomotorAppearance::Hover {
                let building = world.create_object("Shelter", Team::Neutral, center - Vec3::X * 7.).unwrap();
                world.update_owned_partition_with_effects(&mut effects).unwrap();
                let origin = world.host_object(id).unwrap().get_position();
                assert_eq!(world.aircraft_airflow(center), glam::Vec2::ZERO);
                assert!(world.airflow_clear(origin, center, |other| other != building));
                assert!(world.airflow_clear(origin, center.with_y(14.), |_| true));
                assert!(!world.airflow_clear(origin.with_y(1.), center.with_y(1.), |_| true));
                world.host_object_mut(building).unwrap().status.no_collisions = true;
                assert!(world.aircraft_airflow(center).x > 0.);
                for destroyed in [false, true] {
                    world.pathfinding_system.grid.stamp_bridge_deck(
                        Vec3::new(80., 8., 80.), Vec3::new(130., 8., 80.),
                        Vec3::new(80., 8., 130.), Vec3::new(130., 8., 130.),
                        destroyed, &crate::game_logic::pathfinding::PathfindingGround::Flat(0.),
                    );
                    assert_eq!(world.aircraft_airflow(center).x > 0., destroyed);
                }
            }
            world.host_object_mut(source).unwrap().condition.damage.fire_spread.as_mut().unwrap().next_spread_frame = 0;
            world.set_current_frame(30);
            world.update_fire_spread().unwrap();
            [near, far].map(|id| world.host_object(id).unwrap().condition.damage.fire_spread.as_ref().unwrap().is_aflame())
        };
        use LocomotorAppearance::{Hover, Wings};
        let run = |y, held, kind, speed, distance| {
            transfer(MotionRules::Enhanced, y, held, kind, speed, distance)
        };
        assert_eq!(transfer(MotionRules::Classic, 14., false, Hover, 0., 2.1), [true, false]);
        assert_eq!(transfer(MotionRules::Classic, 10., false, Wings, 80., 2.1), [true, false]);
        assert_eq!(run(14., false, Hover, 0., 2.1), [false, true]);
        assert_eq!(run(10., false, Wings, 80., 2.1), [false, true]);
        for (y, held, kind, speed) in [(200., false, Hover, 0.), (14., true, Hover, 0.),
            (0., false, Hover, 0.), (14., false, Wings, 0.)] {
            assert_eq!(run(y, held, kind, speed, 2.1), [true, false]);
        }
        assert_eq!(run(14., false, Hover, 0., 51.), [true, false]);
    }

    #[test]
    fn saved_fire_resolves_both_aircraft_and_each_shelter_at_ember_time() {
        use crate::game_logic::Team;
        use glam::Vec3;

        let point = Vec3::new(105., 0., 105.);
        let mut world = airflow_world();
        world.set_logic_random_seed(791);
        let mut spawn = |name, x, y| {
            world
                .create_object(name, Team::Neutral, point + Vec3::new(x, y, 0.))
                .unwrap()
        };
        let source = spawn("Tree", 0., 0.);
        let near = spawn("Tree", -2., 0.);
        let far = spawn("Tree", 2.1, 0.);
        let rotor = spawn("HOVERCraft", -14., 14.);
        let wing = spawn("WINGSCraft", 20., 10.);
        let walls = [spawn("Shelter", -7., 0.), spawn("Shelter", 7., 0.)];
        world.host_object_mut(wing).unwrap().movement.velocity = Vec3::X * 80.;
        let mut effects = Default::default();
        assert!(world.ignite_object_fire_spread(source, &mut effects));
        world
            .update_owned_partition_with_effects(&mut effects)
            .unwrap();
        let deadline = world
            .host_object(source)
            .unwrap()
            .condition.damage.fire_spread
            .as_ref()
            .unwrap()
            .next_spread_frame;
        assert!((30..=60).contains(&deadline));
        for tick in 1..deadline {
            world.set_current_frame(tick.into());
            world.update_fire_spread().unwrap();
        }
        let builder = crate::save_load::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&world).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded =
            crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut loaded = airflow_world();
        builder
            .restore_from_snapshot(&decoded, &mut loaded)
            .unwrap();
        for id in [rotor, wing] {
            let a = world.host_object(id).unwrap();
            let b = loaded.host_object(id).unwrap();
            assert_eq!(a.motion.locomotor.loco_appearance, b.motion.locomotor.loco_appearance);
            assert_eq!(a.movement.velocity, b.movement.velocity);
            assert_eq!(a.display.selection_radius, b.display.selection_radius);
        }
        let sample = |game: &mut GameLogic, mask: usize| {
            for (i, wall) in walls.iter().enumerate() {
                game.host_object_mut(*wall).unwrap().status.destroyed = mask & (1 << i) != 0;
            }
            game.aircraft_airflow(point)
        };
        let flows = [0, 1, 2, 3].map(|mask| {
            let flow = sample(&mut world, mask);
            assert_eq!(flow, sample(&mut loaded, mask));
            flow
        });
        assert_eq!(flows[0], glam::Vec2::ZERO);
        assert!(flows[1].x > 0. && flows[2].x > 0., "{flows:?}");
        assert_eq!(flows[3], (flows[1] + flows[2]).clamp_length_max(1.));
        let transfer = |game: &mut GameLogic, downwind: bool| {
            game.set_current_frame(deadline.into());
            game.update_fire_spread().unwrap();
            let states = [near, far].map(|id| {
                game.host_object(id)
                    .unwrap()
                    .condition.damage.fire_spread
                    .as_ref()
                    .unwrap()
                    .is_aflame()
            });
            assert_eq!(states, [!downwind, downwind]);
            let next = game
                .host_object(source)
                .unwrap()
                .condition.damage.fire_spread
                .as_ref()
                .unwrap()
                .next_spread_frame;
            assert!(next > deadline);
            (next, game.timing.logic_random.snapshot())
        };
        let expected = transfer(&mut world, true);
        assert_eq!(expected, transfer(&mut loaded, true));
        // The same saved fire with both walls still intact must
        // choose the nearer tree without spending extra random draws.
        let mut sheltered = airflow_world();
        builder.restore_from_snapshot(&decoded, &mut sheltered).unwrap();
        assert_eq!(expected, transfer(&mut sheltered, false));
    }

    #[test]
    fn cold_forest_skips_clock_reads_but_sees_same_tick_ignition_and_last_ember() {
        use crate::game_logic::Team;
        let mut world = airflow_world();
        let mut trees = Vec::new();
        for i in 0..128 {
            let at = Vec3::new(i as f32 * 8., 0., 100.);
            trees.push(world.create_object("Tree", Team::Neutral, at).unwrap());
        }
        let count = |w: &GameLogic| w.objects.candidates(GameLogic::FIRE_CLOCK).count();
        world.objects.active_mask();
        assert_eq!(count(&world), 0);
        let source = trees[4];
        assert!(world.ignite_object_fire_spread(source, &mut Default::default()));
        let last = trees[7];
        world.host_object_mut(last).unwrap().condition.damage.fire_spread.as_mut().unwrap().next_spread_frame = 1;
        assert_eq!(count(&world), 2);
        world.objects.active_mask();
        assert_eq!(count(&world), 2);
        world.set_current_frame(1);
        world.update_fire_spread().unwrap();
        assert_eq!(world.objects[&last].condition.damage.fire_spread.as_ref().unwrap().next_spread_frame, u32::MAX);
        world.objects.active_mask();
        assert_eq!(count(&world), 1);
        assert_eq!(world.objects.candidates(GameLogic::FIRE_CLOCK).next().unwrap().0, &source);
    }

    /// The mutation counter only moves when a deadline actually fires.
    #[test]
    fn sleeping_fire_clocks_take_no_mutable_object_loan() {
        let mut logic = GameLogic::new();
        crate::game_logic::host_fire_spread::admit_fire_fixture(
            &mut logic,
            &["DogwoodTreeA"],
            &[],
        );
        let a = logic
            .create_object(
                "DogwoodTreeA",
                crate::game_logic::Team::Neutral,
                glam::Vec3::ZERO,
            )
            .expect("a");
        assert!(logic.ignite_object_fire_spread(
            a,
            &mut crate::game_logic::ScriptPresentationEffects::default()
        ));

        // Every clock ignition armed sleeps in the future at the same frame.
        let health_before = logic.host_object(a).unwrap().active_body_ledger.health.current;
        let before = logic.objects.read().mutation_count();
        logic.update_fire_spread().unwrap();
        let after_sleep = logic.objects.read().mutation_count();
        assert_eq!(
            before, after_sleep,
            "sleeping clocks must not take a mutable object loan"
        );
        assert_eq!(logic.host_object(a).unwrap().active_body_ledger.health.current, health_before);

        // Crossing the armed damage deadline takes the loan and applies DOT.
        let damage_frame = logic
            .host_object(a)
            .unwrap()
            .condition.damage.fire_spread
            .as_ref()
            .map(|fire| fire.damage_end_frame)
            .expect("ignition arms a damage clock");
        assert!(damage_frame > 0);
        logic.set_current_frame(damage_frame as u64);
        logic.update_fire_spread().unwrap();
        let after_dot = logic.objects.read().mutation_count();
        assert_ne!(after_sleep, after_dot, "a due clock must take the loan");
        assert!(
            logic.host_object(a).unwrap().active_body_ledger.health.current < health_before,
            "a due damage clock applies aflame damage"
        );
    }

    /// FlammableUpdate.cpp:202-213 sources burn DOT from the burning object
    /// itself. That self-hit still enters scoreTheKill, so the victim owner
    /// records the loss, while the same-side/self relationship prevents any
    /// enemy kill credit or attacker XP.
    #[test]
    fn aflame_dot_self_source_records_victim_loss_without_attacker_credit() {
        let source = "Object FlamingScoreVictim\nKindOf = VEHICLE SCORE\nBuildCost = 500\nExperienceValue = 25 25 25 25\nSkillPointValue = 25 25 25 25\nBody = ActiveBody BodyTag\nMaxHealth = 5\nInitialHealth = 5\nEnd\nBehavior = FlammableUpdate BurnTag\nFlameDamageLimit = 2\nFlameDamageExpiration = 2000\nBurnedDelay = 0\nAflameDuration = 3500\nAflameDamageDelay = 500\nAflameDamageAmount = 5\nBurningSoundName = GenericFireMediumLoop\nEnd\nEnd\n";
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([("fire-self-attribution.ini".into(), source.into())])
            .expect("self-attribution fixture admitted");
        for (id, team, alliance) in [(0, crate::game_logic::Team::China, 1), (2, crate::game_logic::Team::GLA, 2)] {
            let mut player = crate::game_logic::Player::new(id, team, &format!("Owner{id}"), id == 0);
            player.alliance_team = alliance;
            world.add_player(player);
        }
        let victim = world
            .create_object_for_player("FlamingScoreVictim", 2, glam::Vec3::ZERO)
            .expect("victim");
        assert!(world.ignite_object_fire_spread(
            victim,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        ));
        let damage_frame = world.objects[&victim]
            .condition.damage.fire_spread
            .as_ref()
            .expect("fire data")
            .damage_end_frame;
        world.set_current_frame(damage_frame as u64);
        world.update_fire_spread().expect("burn tick");

        assert_eq!(world.objects[&victim].condition.damage.last_damage_source, Some(victim));
        assert!(world.objects[&victim].status.on_die_started);
        assert_eq!(world.roster.players[&2].statistics.units_lost(), 1);
        assert_eq!(world.roster.players[&2].statistics.units_destroyed(), 0);
        assert_eq!(world.roster.players[&0].statistics.units_destroyed(), 0);
        assert_eq!(world.roster.players[&0].skill_points, 0);
        assert_eq!(world.objects[&victim].veterancy.experience.current, 0.0);
    }

}
