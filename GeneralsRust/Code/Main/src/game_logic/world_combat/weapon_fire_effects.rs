//! CPP Weapon.cpp889–949: fire FX, then fire OCL, before damage/flight.
use super::super::*;
use super::AcceptedWeaponDischarge;

#[derive(Clone, Copy)]
struct AcceptedSelfDamagePose {
    epoch: u64,
    generation: u64,
}

impl GameLogic {
    #[cfg(test)]
    /// Finish one prepared shot synchronously, after releasing its Object loan.
    /// All callers share CPP FireFX -> FireOCL -> delivery -> barrel ordering.
    pub(in crate::game_logic) fn deliver_owned_weapon_shot(
        &mut self,
        slot: u8,
        mut shot: crate::game_logic::combat::PendingProjectile,
        capture: Option<super::weapon_visual_capture::PendingWeaponVisualDispatchCapture>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.deliver_owned_weapon_shot_with_effects(
            slot,
            shot,
            capture,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn deliver_owned_weapon_shot_with_effects(
        &mut self,
        slot: u8,
        shot: crate::game_logic::combat::PendingProjectile,
        capture: Option<super::weapon_visual_capture::PendingWeaponVisualDispatchCapture>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.deliver_owned_weapon_shot_with_rule_and_effects(
            slot, shot, capture, None, presentation_effects,
        )
    }

    pub(in crate::game_logic) fn deliver_owned_weapon_shot_with_rule_and_effects(
        &mut self,
        slot: u8,
        shot: crate::game_logic::combat::PendingProjectile,
        capture: Option<super::weapon_visual_capture::PendingWeaponVisualDispatchCapture>,
        explicit_rule: Option<std::sync::Arc<generals_sim::weapon::WeaponDefinition>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.deliver_owned_weapon_shot_with_rule_effects_and_range_policy(
            slot,
            shot,
            capture,
            explicit_rule,
            false,
            presentation_effects,
        )
    }

    pub(in crate::game_logic) fn deliver_owned_weapon_shot_with_rule_effects_and_range_policy(
        &mut self,
        slot: u8,
        mut shot: crate::game_logic::combat::PendingProjectile,
        mut capture: Option<super::weapon_visual_capture::PendingWeaponVisualDispatchCapture>,
        explicit_rule: Option<std::sync::Arc<generals_sim::weapon::WeaponDefinition>>,
        ignore_ranges: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        // Retain the selected immutable template before FireFX/FireOCL callbacks
        // can change content, selection, ownership or the firing object itself.
        let stream_rule = explicit_rule.clone().or_else(|| {
            self.objects.get(&shot.shooter_id)
                .and_then(|object| object.selected_native_weapon_rule(slot))
        });
        // C++ Weapon.cpp:849-887: fireWeaponTemplate revalidates max and min
        // attack range before FireFX/FireOCL/projectile launch (unless
        // ignoreRanges is set as in Weapon::forceFireWeapon, Weapon.cpp:2730);
        // a rejected shot suppresses all of those while the caller still spends
        // ammo/barrel/delay.
        if !ignore_ranges && !self.fire_time_range_allows(slot, &shot, stream_rule.as_deref()) {
            return Ok(false);
        }
        self.spread_round(stream_rule.as_deref(), &mut shot, capture.as_mut());
        if shot.stream_binding.is_none() {
            shot.stream_binding = stream_rule.as_ref().map(|rule| {
                crate::game_logic::combat::ProjectileStreamBinding {
                    slot,
                    name: rule.projectile_stream_name.clone(),
                }
            });
        }
        // The selected barrel belongs to this accepted shot even if a callback
        // changes the weapon's cursor before projectileLaunchAtObjectOrPosition.
        let fired_barrel = capture.as_ref().map_or(0, |capture| capture.fired_barrel);
        let is_disarm_shot = matches!(shot.damage_type, crate::game_logic::combat::DamageType::Disarm);
        let source_pose = self.prepare_accepted_self_damage_pose(shot.shooter_id);
        let epoch = source_pose.epoch;
        let accepted = self
            .begin_owned_weapon_effects_with_rule_and_effects(
                shot.shooter_id,
                slot,
                shot.target_id,
                shot.target_pos,
                shot.shooter_pos,
                capture,
                explicit_rule,
                presentation_effects,
            )?
            .map(|mut accepted| {
                if is_disarm_shot {
                    // C++ Weapon.cpp:2509-2554: DAMAGE_DISARM skips barrel advance.
                    accepted.advance_barrel = false;
                }
                accepted
            });
        // Accepted effects belong to this callback, never to later flight.
        shot.fire_fx_name.clear();
        shot.fire_ocl_name.clear();
        if self.view.visual_world_epoch != epoch {
            // The receiving match itself ended during the effect phase. An
            // old shot must not enter its replacement match's combat queue.
            return Ok(false);
        }
        self.refresh_accepted_projectileless_source_pose(&mut shot, source_pose);
        if let Some(source) = self.objects.get(&shot.shooter_id).filter(|object| {
            source_pose.generation != 0 && object.display.visual_object_generation == source_pose.generation
        }) {
            if let Some(context) = shot.source_context.as_mut() {
                // Weapon.cpp positions the projectile after FireFX and FireOCL,
                // and transfers the launcher's velocity at that same point.
                context.launch_transform = source.projectile_launch_transform(
                    slot, fired_barrel, presentation_effects.pristine_bones,
                );
                if self.rules.motion_rules.enhanced() && source.is_kind_of(KindOf::Infantry) && source.transit.contained_by.is_none()
                    && let Some(to) = shot.target_id.and_then(|id| self.objects.get(&id)).map(Object::get_position).or(shot.target_pos)
                    && let Some(launch) = context.launch_transform.as_mut()
                {
                    launch.w_axis = source.tube_mouth(to).extend(1.);
                }
                context.source_velocity = source.physical_velocity();
                context.launcher_bonus_mask = source.projectile_launch_bonus_mask();
            }
        }
        self.materialize_owned_passive_shot_with_effects(
            shot,
            stream_rule.as_deref(),
            presentation_effects,
        )?;
        Ok(if let Some(accepted) = accepted {
            self.finish_accepted_weapon_discharge(accepted);
            true
        } else {
            false
        })
    }

    /// C++ `WeaponTemplate::fireWeaponTemplate` (`Weapon.cpp:819-887`) fire-time
    /// range and min-range revalidation. Rejecting here suppresses FireFX,
    /// FireOCL, projectile launch, and damage while callers still commit
    /// ammo/barrel/delay (`Weapon.cpp:2617-2619`).
    fn fire_time_range_allows(
        &self,
        slot: u8,
        shot: &crate::game_logic::combat::PendingProjectile,
        stream_rule: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> bool {
        // C++ DAMAGE_DISARM executes before fireWeaponTemplate (Weapon.cpp:2509-2554).
        if matches!(shot.damage_type, crate::game_logic::combat::DamageType::Disarm) {
            return true;
        }
        let Some(source) = self.objects.get(&shot.shooter_id) else {
            return true;
        };
        let slot_weapon = source.armament.slot(slot);
        let raw_attack_range = stream_rule
            .map(|rule| rule.attack_range)
            .filter(|&r| r > 0.0)
            .or_else(|| (shot.attack_range > 0.0).then_some(shot.attack_range))
            .or_else(|| slot_weapon.map(|w| w.range).filter(|&r| r > 0.0));
        let Some(raw_attack_range) = raw_attack_range else {
            return true;
        };
        let raw_min_range = stream_rule
            .map(|rule| rule.minimum_attack_range)
            .unwrap_or(shot.min_attack_range)
            .max(slot_weapon.map_or(0.0, |w| w.min_range));

        let range_multiplier = source
            .weapon_bonus_fields_for_slot_with_solo_set(slot, &self.rules.combat_rules.solo_weapon_bonus_set)
            .1;
        let attack_range =
            generals_sim::weapon::attack_range_with_multiplier(raw_attack_range, range_multiplier);
        let min_attack_range = generals_sim::weapon::minimum_attack_range(raw_min_range);
        let leech_range = stream_rule.is_some_and(|rule| rule.leech_range_weapon)
            || source.leech_range_active_for_slot(slot);

        let origin = shot.shooter_pos;
        let source_radius = (*source.geometry_info()).bounding_circle_radius();
        let dist = if let Some(target_id) = shot.target_id
            && let Some(victim) = self.objects.get(&target_id)
        {
            if victim.is_kind_of(KindOf::Bridge) {
                let pos = victim.get_position();
                let half = victim.display.selection_radius.max(20.0);
                let a = (pos.x - half, pos.z);
                let b = (pos.x + half, pos.z);
                let max_r = if leech_range { f32::MAX } else { attack_range };
                generals_sim::weapon::bridge_abutment_distance_2d(
                    (origin.x, origin.z),
                    source_radius,
                    a,
                    b,
                    max_r,
                )
            } else {
                let b = victim.get_position();
                let rb = (*victim.geometry_info()).bounding_circle_radius();
                generals_sim::weapon::boundary_distance_2d(
                    (origin.x, origin.z),
                    source_radius,
                    (b.x, b.z),
                    rb,
                )
            }
        } else if let Some(target_pos) = shot.target_pos {
            generals_sim::weapon::boundary_distance_2d(
                (origin.x, origin.z),
                source_radius,
                (target_pos.x, target_pos.z),
                0.0,
            )
        } else {
            return true;
        };
        let dist_sqr = dist * dist;

        // C++ Weapon.cpp:849-864: max range check (skipped for leech range).
        if !leech_range && dist_sqr > attack_range * attack_range {
            return false;
        }
        // C++ Weapon.cpp:867-887: min range check (distSqr < minAttackRangeSqr - 0.5f).
        if min_attack_range > 0.0 && dist_sqr < (min_attack_range * min_attack_range - 0.5) {
            return false;
        }
        true
    }

    /// Retain source identity across callbacks without retaining a borrow.
    fn prepare_accepted_self_damage_pose(&mut self, source: ObjectId) -> AcceptedSelfDamagePose {
        AcceptedSelfDamagePose {
            epoch: self.view.visual_world_epoch,
            generation: self.stamp_visual_object_generation(source),
        }
    }

    /// CPP Weapon.cpp998 rereads the original source after fire FX/OCL.
    /// An accepted shot survives source removal; a replacement ID is never
    /// allowed to supply the original source's pose.
    fn refresh_accepted_projectileless_source_pose(
        &self,
        shot: &mut crate::game_logic::combat::PendingProjectile,
        pose: AcceptedSelfDamagePose,
    ) {
        if pose.epoch != self.view.visual_world_epoch {
            return;
        }
        if let Some(source) = self.objects.get(&shot.shooter_id).filter(|object| {
            pose.generation != 0 && object.display.visual_object_generation == pose.generation
        }) {
            let position = source.get_position();
            // C++ samples the projectileless source position where the weapon
            // fires — after the FireFX/FireOCL callbacks ran.
            if crate::game_logic::combat::is_projectileless_object_name(
                &shot.projectile_object_name,
            ) {
                shot.shooter_pos = position;
            }
            if shot.self_damage_position.is_some() {
                shot.self_damage_position = Some(position);
            }
        }
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn begin_owned_weapon_effects_with_effects(
        &mut self,
        source: ObjectId,
        slot: u8,
        target: Option<ObjectId>,
        target_position: Option<Vec3>,
        origin: Vec3,
        prepared_capture: Option<super::weapon_visual_capture::PendingWeaponVisualDispatchCapture>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<AcceptedWeaponDischarge>> {
        self.begin_owned_weapon_effects_with_rule_and_effects(
            source, slot, target, target_position, origin, prepared_capture, None,
            presentation_effects,
        )
    }

    fn begin_owned_weapon_effects_with_rule_and_effects(
        &mut self,
        source: ObjectId,
        slot: u8,
        target: Option<ObjectId>,
        target_position: Option<Vec3>,
        origin: Vec3,
        prepared_capture: Option<super::weapon_visual_capture::PendingWeaponVisualDispatchCapture>,
        explicit_rule: Option<std::sync::Arc<generals_sim::weapon::WeaponDefinition>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<AcceptedWeaponDischarge>> {
        let Some(object) = self.objects.get(&source) else { return Ok(None) };
        let native = explicit_rule.or_else(|| object.selected_native_weapon_rule(slot));
        let fx = native
            .as_ref()
            .and_then(|rule| rule.get_fire_fx(object.veterancy.experience.level))
            .map_or("", |fx| fx.name())
            .to_owned();
        let play_when_stealthed = native.as_ref().is_some_and(|rule| rule.play_fx_when_stealthed);
        let Some(object) = self.objects.get_mut(&source) else { return Ok(None) };
        if let Some(capture) = prepared_capture {
            object.display.visuals.pending_weapon_visual_capture = Some(Box::new(capture));
        } else {
            object.capture_pending_weapon_visual_dispatch(
                slot,
                self.timing.frame,
                target,
                target_position,
            );
        }
        if let Some(capture) = object.display.visuals.pending_weapon_visual_capture.as_mut() {
            capture.source_pos = [origin.x, origin.y, origin.z];
            capture.selected_fx_is_present =
                !fx.trim().is_empty() && !fx.eq_ignore_ascii_case("None");
            capture.selected_fx_name = fx;
            capture.weapon_plays_fx_when_stealthed = play_when_stealthed;
        }
        let source_epoch = self.view.visual_world_epoch;
        let Some(accepted) =
            self.begin_accepted_weapon_discharge_with_effects(source, slot, presentation_effects)
        else {
            return Ok(None);
        };
        // Weapon.cpp:943 rereads rank on the same Object after FireFX.
        // A removed or replaced Object cannot receive this Object overload.
        // The accepted shot continues through its separate delivery path.
        if self.spawn_identity_matches(source, accepted.source_generation, source_epoch)
            && let Some(ocl) = native.as_ref().and_then(|rule| {
                rule.get_fire_ocl_name(self.objects[&source].veterancy.experience.level)
            })
        {
            let outcome = self.execute_receiving_object_ocl_with_births(
                ocl,
                source,
                None,
                presentation_effects,
            );
            if let Some(error) = outcome.error {
                return Err(error);
            }
        }
        Ok(Some(accepted))
    }
}

#[cfg(test)]
mod accepted_self_pose_tests {
    use super::*;
    use crate::assets::ini_template_loader::{
        WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
    };

    fn prepared() -> (GameLogic, crate::game_logic::combat::PendingProjectile) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "owner", false));
        world.add_player(Player::new(1, Team::GLA, "target", false));
        let mut rules = std::collections::HashMap::new();
        parse_weapon_definitions_ini_into(
            &mut rules,
            r#"
Weapon OwnedSelfPose
 PrimaryDamage = 20
 AttackRange = 100
 DelayBetweenShots = 0
 DamageDealtAtSelfPosition = Yes
 ProjectileObject = NONE
End
"#,
            WeaponDefinitionLoadType::Normal,
        );
        world
            .admit_weapon_content_snapshot(
                rules
                    .into_values()
                    .map(|rule| (rule.name.clone(), rule))
                    .collect(),
                &[],
            )
            .unwrap();
        let mut source = ThingTemplate::new("OwnedSelfPoseSource");
        source
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Attackable);
        source.set_primary_weapon_name("OwnedSelfPose");
        world.definitions.templates.insert(source.name.clone(), source);
        let target = ThingTemplate::new("OwnedSelfPoseTarget");
        world.definitions.templates.insert(target.name.clone(), target);
        let source = world
            .create_object_for_player("OwnedSelfPoseSource", 0, Vec3::ZERO)
            .unwrap();
        let target = world
            .create_object_for_player("OwnedSelfPoseTarget", 1, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        world.timing.frame = 30;
        let (_, shot) = world
            .objects
            .get_mut(&source)
            .unwrap()
            .prepare_passive_weapon_shot(
                0,
                target,
                1.0,
                false,
                30,
                Vec3::ZERO,
                &mut world.weapons.combat_system.fire_sound_loop_events,
                &mut world.events.attack_events,
                Some(&world.rules.combat_rules.projectile_definitions),
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            )
            .unwrap();
        (world, shot)
    }
    #[test]
    fn accepted_self_damage_pose_rereads_original_owner_after_effect_phase() {
        // Explicit continuation control; not a claim of native FX execution.
        let (mut world, mut shot) = prepared();
        let pose = world.prepare_accepted_self_damage_pose(shot.shooter_id);
        let target = shot.target_id;
        assert_eq!(shot.self_damage_position, Some(Vec3::ZERO));
        let changed = Vec3::new(7.0, 3.0, 5.0);
        world.set_fixture_object_position(shot.shooter_id, changed);
        world.refresh_accepted_projectileless_source_pose(&mut shot, pose);
        assert_eq!(shot.target_id, target);
        assert_eq!(shot.self_damage_position, Some(changed));
    }
    #[test]
    fn accepted_self_damage_pose_rejects_reused_birth_after_reset() {
        let (mut world, mut shot) = prepared();
        let pose = world.prepare_accepted_self_damage_pose(shot.shooter_id);
        let before = shot.self_damage_position;
        world.reset();
        world.add_player(Player::new(0, Team::USA, "new owner", false));
        let replacement = world
            .create_object_for_player("OwnedSelfPoseSource", 0, Vec3::new(99.0, 0.0, 0.0))
            .unwrap();
        assert_eq!(replacement, shot.shooter_id);
        world.refresh_accepted_projectileless_source_pose(&mut shot, pose);
        assert_eq!(
            shot.self_damage_position, before,
            "new match cannot supply an old accepted source pose"
        );
    }
}

#[cfg(test)]
mod ye145_source_generation_tests {
    use super::*;

    #[test]
    fn fire_ocl_retains_the_original_receiving_owner() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "owner", false));
        world.add_player(Player::new(1, Team::GLA, "enemy", false));
        let mut native = generals_sim::weapon::WeaponDefinition::new("Ye145Weapon".into());
        native.fire_ocl_names[0] = Some("Ye145FireOCL".into());
        world.admit_receiving_weapon_snapshot(vec![(native.name.clone(), native)]).unwrap();
        use generals_sim::object_creation_list::{
            GenericObjectCreationNugget, ObjectCreationList, ObjectCreationNugget,
        };

        let ocl = ObjectCreationList::new(vec![ObjectCreationNugget::Generic(
            GenericObjectCreationNugget {
                names: vec!["Ye145Child".into()],
                ..Default::default()
            },
        )]);
        world.admit_weapon_ocl_definition("Ye145FireOCL", ocl).unwrap();
        world
            .definitions.templates
            .insert("Ye145Child".into(), ThingTemplate::new("Ye145Child"));
        let mut source_t = ThingTemplate::new("Ye145Source");
        source_t
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Attackable);
        source_t.set_primary_weapon_name("Ye145Weapon");
        source_t.weapons.primary_weapon = Some(Weapon {
            damage: 1.0,
            range: 100.0,
            reload_time: 0.0,
            ammo: Some(3),
            clip_size: 3,
            last_fire_time: -10.0,
            ..Default::default()
        });
        world.definitions.templates.insert(source_t.name.clone(), source_t);
        let source = world
            .create_object_for_player("Ye145Source", 0, glam::Vec3::new(3.0, 0.0, 4.0))
            .unwrap();
        let origin = world.host_object(source).unwrap().get_position();
        let generation = world.stamp_visual_object_generation(source);
        let accepted = world
            .begin_owned_weapon_effects_with_effects(
                source,
                0,
                None,
                None,
                origin,
                None,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
            .expect("fire effects succeed").expect("accepted");
        assert_eq!(accepted.source_generation, generation);
        let child = world
            .host_objects()
            .registered_values()
            .find(|o| o.identity.template_name == "Ye145Child")
            .expect("FireOCL child");
        assert_eq!(child.team, Team::USA);
        assert_eq!(child.get_position(), origin);
        world.finish_accepted_weapon_discharge(accepted);
    }
    #[test]
    fn a_named_but_unbound_weapon_cannot_spawn_an_ambient_fire_ocl() {
        use gamelogic::system::engine_stores::{new_world_services, with_world_services};
        use generals_sim::object_creation_list::{
            GenericObjectCreationNugget, ObjectCreationList, ObjectCreationNugget,
        };

        let mut world = GameLogic::new();
        let child_name = "UnboundShotChild";
        world.definitions.templates.insert(child_name.into(), ThingTemplate::new(child_name));
        world.admit_weapon_ocl_definition(
            "UnboundShotOCL",
            ObjectCreationList::new(vec![ObjectCreationNugget::Generic(GenericObjectCreationNugget {
                names: vec![child_name.into()],
                ..Default::default()
            })]),
        ).unwrap();
        let source = ObjectId(145);
        let mut object = Object::new(ThingTemplate::new("UnboundShotSource"), source, Team::USA);
        // Attach a name without binding an authored WeaponSet rule.
        object.template_mut().set_primary_weapon_name("UnboundShotWeapon");
        object.armament.weapon = Some(Weapon::default());
        world.add_object(object);

        let ambient = new_world_services();
        with_world_services(&ambient, || {
            gamelogic::initialize_weapon_store().unwrap();
            let mut weapon = generals_sim::weapon::WeaponDefinition::new("UnboundShotWeapon".into());
            weapon.fire_ocl_names[0] = Some("UnboundShotOCL".into());
            gamelogic::with_weapon_store_mut(|store| {
                store.add_weapon_template(weapon);
                store.mark_host_bootstrap_complete();
            }).unwrap();
            assert!(world.begin_owned_weapon_effects_with_effects(
                source,
                0,
                None,
                None,
                Vec3::ZERO,
                None,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            ).unwrap().is_some());
        });
        assert!(!world.host_objects().registered_values().any(|object| object.identity.template_name == child_name));
    }

}
