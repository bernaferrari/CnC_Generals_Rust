//! OCL debris/fire-weapon/attack execution, FireWeaponPower, and ScudStorm salvo scheduling.
use generals_game_domain::math::PortableMath as _;
use super::*;

impl GameLogic {
    /// C++ ObjectCreationList CreateDebris residual with disposition force.
    pub fn spawn_ocl_create_debris(
        &mut self,
        plan: &generals_sim::debris::DebrisPlan,
        team: Team,
        origin: Vec3,
        inherit_vel: Vec3,
        owner_player_id: Option<u32>,
    ) -> Vec<ObjectId> {
        self.spawn_ocl_create_debris_with_effects(
            plan,
            team,
            origin,
            inherit_vel,
            owner_player_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_ocl_create_debris_with_effects(
        &mut self,
        plan: &generals_sim::debris::DebrisPlan,
        team: Team,
        origin: Vec3,
        inherit_vel: Vec3,
        owner_player_id: Option<u32>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Vec<ObjectId> {
        use generals_sim::debris::{
            debris_initial_velocity, disposition_enables_bounce, spin_rate_rad_per_frame,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let mut out = Vec::new();
        let name = if plan.model_or_template.is_empty() {
            "GenericDebris".to_string()
        } else {
            plan.model_or_template.clone()
        };
        if !self.definitions.templates.contains_key(&name) {
            let mut t = ThingTemplate::new(&name);
            t.set_health(plan.mass.max(1.0) * 10.0)
                .add_kind_of(KindOf::Projectile);
            self.definitions.templates.insert(name.clone(), t);
        }
        for i in 0..plan.count.max(1) {
            let mut pos = origin + plan.offset;
            // slight index scatter residual
            pos.x += (i as f32) * 0.5;
            pos.z += (i as f32) * 0.35;
            let Some(id) = self.create_object_for_owner_or_team_with_effects(
                &name,
                team,
                owner_player_id,
                pos,
                None,
                presentation_effects,
            ) else {
                continue;
            };
            let vel = debris_initial_velocity(
                plan.disposition,
                inherit_vel,
                i,
                plan.min_force,
                plan.max_force,
                plan.min_pitch_deg,
                plan.max_pitch_deg,
            );
            if let Some(o) = self.objects.get_mut(&id) {
                o.set_velocity_per_tick(vel);
                // spin residual into orientation rate if field exists — use orientation nudge
                let spin = spin_rate_rad_per_frame(plan.spin_rate_deg);
                o.set_orientation_with_partition_owner(
                    o.get_orientation() + spin * (i as f32 + 1.0),
                    &mut self.partition_manager,
                );
                o.set_extra_friction(plan.extra_friction);
                // C++ ObjectCreationList.cpp:1121-1123 flying/up/random debris.
                if disposition_enables_bounce(plan.disposition) {
                    o.set_extra_bounciness(plan.extra_bounciness);
                    o.set_allow_bouncing(true);
                }
                if !plan.bounce_sound.is_empty() {
                    o.set_bounce_sound(plan.bounce_sound.clone());
                }
            }
            out.push(id);
        }
        out
    }

    /// C++ FireWeaponNugget::create residual — spawn projectile template toward target.
    pub fn execute_ocl_fire_weapon(
        &mut self,
        ocl_or_weapon: &str,
        source_id: ObjectId,
        primary: Vec3,
        secondary: Vec3,
    ) -> Option<ObjectId> {
        self.execute_ocl_fire_weapon_with_effects(
            ocl_or_weapon,
            source_id,
            primary,
            secondary,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn execute_ocl_fire_weapon_with_effects(
        &mut self,
        ocl_or_weapon: &str,
        source_id: ObjectId,
        primary: Vec3,
        secondary: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_ocl_fire_weapon_attack::fire_weapon_plan_for_ocl;
        use crate::game_logic::{KindOf, ThingTemplate};

        let plan = fire_weapon_plan_for_ocl(ocl_or_weapon)?;
        self.weapons.warheads.ocl_fire_weapon_attack_reg
            .record_fire_weapon(&plan.weapon_name);
        let team = self
            .objects
            .get(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        if !self.definitions.templates.contains_key(&plan.projectile_template) {
            let mut t = ThingTemplate::new(&plan.projectile_template);
            t.set_health(100.0)
                .add_kind_of(KindOf::Projectile)
                .add_kind_of(KindOf::Aircraft);
            if generals_sim::combat::neutron_missile::is_neutron_missile_flight_template(
                &plan.projectile_template,
            ) {
                // Retail WeaponObjects.ini NeutronMissile geometry. This is the
                // geometry whose bounding sphere the intermediate snap reads.
                t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
                t.geometry.geometry_info.is_small = true;
                t.geometry.geometry_info.major_radius = 7.0;
                t.geometry.geometry_info.height = 60.0;
                t.geometry.geometry_info.authored = true;
            }
            self.definitions.templates.insert(plan.projectile_template.clone(), t);
        }
        // Spawn at primary (launcher) residual; smart-bomb course toward secondary.
        let id = self.create_object_with_script_effects(
            &plan.projectile_template,
            team,
            primary,
            None,
            presentation_effects,
        )?;
        let decal_players = self.radius_decal_player_view(
            self.objects
                .get(&id)
                .and_then(|object| object.owner_player_id),
        );
        let source_velocity = self
            .objects
            .get(&source_id)
            .map(|source| source.velocity_per_tick())
            .unwrap_or(Vec3::ZERO);
        let flight = self.objects.get(&id).and_then(|object| {
            generals_sim::combat::neutron_missile::NeutronMissileFlight::for_template(
                &object.identity.template_name,
                object.get_position(),
                secondary,
                Some(source_id.0),
                self.timing.frame,
            )
        });
        let has_flight = flight.is_some();
        self.objects.replace_neutron_missile_flight(id, flight.map(|mut flight| {
            // Original projectile launch copies the launcher velocity before the first drift.
            flight.vel = source_velocity;
            flight
        }));
        if let Some(o) = self.objects.get_mut(&id) {
            o.note_producer(source_id);
            let yaw = (secondary.z - primary.z).p_atan2(secondary.x - primary.x);
            o.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            if has_flight {
                self.weapons.warheads.neutron_missile_update_reg.record_launch();
                // C++ NeutronMissileUpdate DeliveryDecal residual on the missile itself.
                let created = o.create_delivery_radius_decal_with_player_view_and_effects(
                    secondary,
                    self.timing.frame,
                    0.0,
                    decal_players,
                    presentation_effects,
                );
                if created {
                    // NeutronMissileUpdate owns its delivery decal directly; it is
                    // not RadiusDecalUpdate's killWhenNoLongerAttacking decal.
                    if let Some(rd) = o.display.appearance.radius_decal_update.as_mut() {
                        rd.set_kill_when_no_longer_attacking(false);
                    }
                    self.behavior.behavior_modules.radius_decal_update_reg.record_create();
                }
            } else {
                // Non-neutron projectiles: smart-bomb course residual.
                let mut p = o.get_position();
                p.y = p.y.max(80.0);
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, p, self.timing.frame, presentation_effects) {
                    return None;
                }
                let o = self.objects.get_mut(&id)?;
                let _ = o.set_smart_bomb_target(secondary);
                let dx = secondary.x - primary.x;
                let dz = secondary.z - primary.z;
                let dist = (dx * dx + dz * dz).sqrt().max(1.0);
                o.set_velocity_per_tick(glam::Vec3::new(dx / dist * 25.0, 5.0, dz / dist * 25.0));
            }
        }
        self.weapons.warheads.ocl_fire_weapon_attack_reg.record_projectile();
        Some(id)
    }

    /// C++ FireWeaponPower::doSpecialPowerAtLocation reloads the receiving
    /// unit, issues the attack-position order, and aims its turrets.
    pub fn activate_fire_weapon_power(&mut self, source_id: ObjectId, location: Vec3) -> bool {
        let ok = self
            .objects
            .get_mut(&source_id)
            .is_some_and(|o| o.activate_fire_weapon_power(Some((location.x, location.z)), self.timing.frame));
        if !ok {
            return false;
        }
        // C++ aiAttackPosition(loc, maxShotsToFire, CMD_FROM_AI)
        if let Some(o) = self.objects.get_mut(&source_id) {
            o.targeting.target_location = Some(location);
            o.set_ai_state(
                crate::game_logic::AIState::Attacking,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            let shots = o
                .abilities.powers.fire_weapon_power
                .as_ref()
                .map(|r| r.shots_remaining as i32)
                .unwrap_or(1);
            o.set_max_shots_to_fire(shots);
        }
        // C++ for i in MAX_TURRETS: setTurretTargetPosition(i, loc)
        self.set_turret_target_position(source_id, Some(location));
        true
    }

    /// C++ FireWeaponPower::doSpecialPowerAtObject.
    /// Reload, `aiAttackObject`, and `setTurretTargetObject` for every turret.
    pub fn activate_fire_weapon_power_at_object(
        &mut self,
        source_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        if self.objects.get(&target_id).is_none() {
            return false;
        }
        let ok = self
            .objects
            .get_mut(&source_id)
            .is_some_and(|o| o.activate_fire_weapon_power_at_object(target_id, self.timing.frame));
        if !ok {
            return false;
        }
        if let Some(o) = self.objects.get_mut(&source_id) {
            o.set_target_with_operation(
                Some(target_id),
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            let shots = o
                .abilities.powers.fire_weapon_power
                .as_ref()
                .map(|r| r.shots_remaining as i32)
                .unwrap_or(1);
            o.set_max_shots_to_fire(shots);
        }
        self.set_turret_target_object(source_id, Some(target_id), false);
        true
    }

    /// C++ AttackNugget::create residual — multi-shot attack position + delivery decal.
    pub fn execute_ocl_attack(
        &mut self,
        ocl_name: &str,
        source_id: ObjectId,
        target: Vec3,
    ) -> bool {
        self.execute_ocl_attack_with_effects(ocl_name, source_id, target, &mut Default::default())
    }

    pub(crate) fn execute_ocl_attack_with_effects(
        &mut self,
        ocl_name: &str,
        source_id: ObjectId,
        target: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_ocl_fire_weapon_attack::attack_plan_for_ocl;

        let plan = match attack_plan_for_ocl(ocl_name) {
            Some(p) => p,
            None => return false,
        };
        self.weapons.warheads.ocl_fire_weapon_attack_reg
            .record_attack(plan.number_of_shots);
        // FireWeaponPower-style multi-shot attack residual on source.
        if let Some(o) = self.objects.get_mut(&source_id) {
            let _ = o.activate_fire_weapon_power(Some((target.x, target.z)), self.timing.frame);
            if let Some(req) = o.abilities.powers.fire_weapon_power.as_mut() {
                req.shots_remaining = plan.number_of_shots.max(1);
                req.target_x = target.x;
                req.target_z = target.z;
                req.has_location = true;
            }
            // Attack target location.
            o.targeting.target_location = Some(target);
        }
        // C++ RadiusDecalUpdate delivery decal.
        if plan.delivery_decal_radius > 0.0 {
            let _ = self.create_delivery_radius_decal_with_effects(
                source_id,
                target,
                0.0,
                presentation_effects,
            );
            self.weapons.warheads.ocl_fire_weapon_attack_reg.record_decal();
        }
        // Retail ScudStorm ownership is the pad weapon attack created by
        // AttackNugget (ObjectCreationList.cpp:180-187), not a parallel spawn
        // registry. The compatibility scheduler is strictly test-quarantined;
        // production fail-closed behavior must not synthesize missiles when
        // authored object/weapon content is absent.
        #[cfg(test)]
        if plan.ocl_name.contains("ScudStorm") {
            self.spawn_scud_storm_missile_flight(source_id, target);
        }
        true
    }

    /// Test-only compatibility scheduler for the non-retail parallel registry.
    /// Retail schedules ScudStorm shots through the pad weapon clip instead.
    #[cfg(test)]
    pub fn spawn_scud_storm_missile_flight(&mut self, source_id: ObjectId, target: Vec3) -> u32 {
        use crate::game_logic::special_power_strikes::scud_storm_points;

        let team = self
            .objects
            .get(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        let launch = self
            .objects
            .get(&source_id)
            .map(|o| o.get_position())
            .unwrap_or(target);
        let points = scud_storm_points(target);
        let before = self.weapons.warheads.scud_storm_missile_flight_reg.scheduled;
        let _ = team;
        self.weapons.warheads.scud_storm_missile_flight_reg.schedule_wave(
            self.timing.frame,
            source_id.0,
            0,
            launch,
            &points,
            &self.timing.logic_random,
        );
        self.weapons.warheads.scud_storm_missile_flight_reg
            .scheduled
            .saturating_sub(before)
    }

    pub(in super::super::super) fn ensure_scud_storm_missile_template(&mut self) {
        use crate::game_logic::special_power_strikes::SCUD_STORM_MISSILE_OBJECT;
        use crate::game_logic::{KindOf, ThingTemplate};
        if !self.definitions.templates.contains_key(SCUD_STORM_MISSILE_OBJECT) {
            let mut t = ThingTemplate::new(SCUD_STORM_MISSILE_OBJECT);
            t.set_health(10000.0)
                .add_kind_of(KindOf::Projectile)
                .add_kind_of(KindOf::Aircraft);
            self.definitions.templates
                .insert(SCUD_STORM_MISSILE_OBJECT.to_string(), t);
        }
    }

    pub(in super::super::super) fn spawn_due_scud_storm_missiles_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_scud_storm_missile_flight::HostScudStormMissileFlightData;
        use crate::game_logic::special_power_strikes::SCUD_STORM_MISSILE_OBJECT;

        // C++ WeaponSet.cpp:428-432 — dead building cannot fire remaining clip shots.
        // Leftover weapon_set_able already matches; live registry must drop unlaunched.
        self.cancel_unlaunched_scud_storm_for_dead_pads();

        let due = self
            .weapons.warheads.scud_storm_missile_flight_reg
            .take_due_spawns(self.timing.frame);
        if due.is_empty() {
            return;
        }
        self.ensure_scud_storm_missile_template();
        let mut n = 0u32;
        for p in due {
            let team = self
                .objects
                .get(&ObjectId(p.source_id))
                .map(|o| o.team)
                .unwrap_or(Team::Neutral);
            let Some(mid) = self.create_object_with_script_effects(
                SCUD_STORM_MISSILE_OBJECT,
                team,
                p.launch,
                None,
                presentation_effects,
            ) else {
                continue;
            };
            if let Some(o) = self.objects.get_mut(&mid) {
                o.work.producer_id = Some(ObjectId(p.source_id));
                // C++ Weapon.cpp:1109-1112 / ObjectCreationList.cpp:386-393 setCreator.
                o.bind_special_power_completion_creator(p.source_id);
                o.aircraft.flights.scud_storm_missile_flight = Some(Box::new(HostScudStormMissileFlightData::start(
                    p.launch,
                    p.target,
                    p.missile_index,
                    Some(p.source_id),
                )));
            }

            n = n.saturating_add(1);
        }
        self.weapons.warheads.scud_storm_missile_flight_reg.record_launch(n);
    }

    /// C++ AttackNugget fires via the pad weapon; dead pad stops the remaining salvo.
    fn cancel_unlaunched_scud_storm_for_dead_pads(&mut self) {
        let mut dead = Vec::new();
        for p in &self.weapons.warheads.scud_storm_missile_flight_reg.pending {
            if !dead.contains(&p.source_id) && !self.scud_storm_pad_can_fire(p.source_id) {
                dead.push(p.source_id);
            }
        }
        for id in dead {
            self.weapons.warheads.scud_storm_missile_flight_reg
                .cancel_unlaunched_for_source(id);
        }
    }

    /// Only the receiving match can supply the firing pad for this salvo.
    fn scud_storm_pad_can_fire(&self, source_id: u32) -> bool {
        self.objects.get(&ObjectId(source_id)).is_some_and(|object| object.is_alive())
    }
}
