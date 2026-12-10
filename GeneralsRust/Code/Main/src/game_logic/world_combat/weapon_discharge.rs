//! Exact accepted WeaponSet-discharge authority.
//!
//! This is the narrow bridge between a real live weapon discharge and frozen
//! Drawable presentation. It intentionally does not observe the AI
//! `host_fire_intent` residual: those writes can occur without a physical
//! `Weapon::fireWeaponTemplate` equivalent.

use super::super::*;
use generals_sim::weapon::WeaponSlotType;

/// Owned continuation across fire effects and damage callbacks. The captured
/// barrel and source generation survive without retaining a mutable object loan.
pub(in crate::game_logic) struct AcceptedWeaponDischarge {
    pub(in crate::game_logic) has_authored_fire_fx: bool,
    pub(in crate::game_logic) advance_barrel: bool,
    event: crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeEvent,
    pub(in crate::game_logic) source_generation: u64,
    weapon_revision: Option<u64>,
}

impl GameLogic {
    /// Normalize one already-accepted live discharge.
    ///
    /// Callers invoke this only after their concrete WeaponSet slot consumed
    /// ammo / completed its accepted fire path. The helper reads the barrel
    /// before advancing it, allocates a world-monotonic sequence, stamps the
    /// durable Object marker, and appends the presentation-only event in one
    /// operation. Lower-level per-victim damage helpers must not call this:
    /// a splash weapon still produces one recoil cue, not one per victim.
    pub(in super::super) fn record_accepted_weapon_discharge(
        &mut self,
        source: ObjectId,
        weapon_slot: u8,
    ) -> Option<crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeEvent> {
        self.record_accepted_weapon_discharge_with_effects(
            source,
            weapon_slot,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn record_accepted_weapon_discharge_with_effects(
        &mut self,
        source: ObjectId,
        weapon_slot: u8,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeEvent> {
        let accepted = self.begin_accepted_weapon_discharge_with_effects(
            source,
            weapon_slot,
            presentation_effects,
        )?;
        Some(self.finish_accepted_weapon_discharge(accepted))
    }

    pub(in crate::game_logic) fn begin_accepted_weapon_discharge_with_effects(
        &mut self,
        source: ObjectId,
        weapon_slot: u8,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<AcceptedWeaponDischarge> {
        WeaponSlotType::from_u32(u32::from(weapon_slot))?;

        // C++ `Weapon::privateFireWeapon` queries the current Drawable's
        // exact barrel count immediately before it captures/advances the
        // slot cursor. Main's equivalent is a cache-only host configuration:
        // successful map/start prewarm may have validated this exact Draw
        // state; an unavailable/busy/unsupported source deliberately leaves
        // the existing one-barrel or staged-restore cursor untouched.
        let _ = self.configure_cached_weapon_barrel_topology_for_object(source);

        let pending = self
            .objects
            .get_mut(&source)
            .and_then(|object| object.take_pending_weapon_visual_capture());
        let locally_controlled = self.objects.get(&source).is_some_and(|object| {
            source_is_locally_controlled(object.owner_player_id, self.local_player_id())
        });
        let source_object_generation = self.stamp_visual_object_generation(source);

        // Retain the pre-advance barrel exactly once. If no concrete source
        // Weapon is attached, fail closed rather than inventing PRIMARY/0.
        let fired_barrel = pending
            .as_ref()
            .map(|capture| capture.fired_barrel)
            .or_else(|| {
                self.objects
                    .get_mut(&source)?
                    .fired_barrel_for_slot(weapon_slot)
            })?;

        let weapon_revision = pending.as_ref().map_or_else(
            || self.objects.get(&source)?.weapon_instance_revision(weapon_slot),
            |capture| capture.weapon_revision,
        );
        // Zero is reserved for an unseen Object marker. A malformed restored
        // counter is normalized by the setter below; keep this defensive guard
        // too because this is the only allocator.
        let sequence = self.next_weapon_discharge_sequence.max(1);
        self.next_weapon_discharge_sequence = sequence.saturating_add(1).max(1);
        let visual_plan = pending.as_ref().and_then(|capture| {
            self.freeze_pending_weapon_visual_plan(
                source,
                capture,
                sequence,
                source_object_generation,
                locally_controlled,
            )
        });
        if let (Some(capture), Some(plan)) = (pending.as_ref(), visual_plan.as_ref()) {
            self.play_dispatch_fire_fx_with_effects(source, capture, plan, presentation_effects);
        } else if let Some(capture) = pending.as_ref().filter(|capture| {
            capture.source_gate(locally_controlled).fx_route()
                == Some(crate::presentation_frame::FrozenWeaponVisualFxRoute::BroadcastWithFireFx)
        }) {
            // Without a frozen Drawable plan, retain the receiving barrel or
            // source-position FireFX fallback.
            if !capture.selected_fx_name.is_empty() {
                // C++ Weapon.cpp:923-926 plays at the fired barrel's FX-bone
                // world matrix; the source position is only the no-topology
                // fallback. Contact weapons detonate at the victim instead.
                let fire_fx_bone = if capture.is_contact_weapon {
                    None
                } else {
                    self.weapon_fire_fx_bone_world(
                        source,
                        capture.weapon_slot,
                        capture.fired_barrel,
                    )
                };
                let pos = fire_fx_bone
                    .as_ref()
                    .map(|(pos, _)| *pos)
                    .unwrap_or_else(|| {
                        Vec3::new(
                            capture.source_pos[0],
                            capture.source_pos[1],
                            capture.source_pos[2],
                        )
                    });
                let target = capture.target_pos.map(|p| Vec3::new(p[0], p[1], p[2]));
                let matrix = self
                    .objects
                    .get(&source)
                    .map(|o| o.get_transform_matrix())
                    .map(|m| match fire_fx_bone {
                        Some((_, bone_yaw)) => m * glam::Mat4::from_rotation_y(bone_yaw),
                        None => m,
                    });
                let _ = self.spawn_receiving_weapon_fire_fx_with_effects(
                    pos,
                    target,
                    capture.logic_frame,
                    source,
                    capture.target_id,
                    &capture.selected_fx_name,
                    "",
                    "",
                    "",
                    capture.weapon_speed,
                    capture.damage_radius,
                    matrix,
                    presentation_effects,
                );
            }
        }
        let event = crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeEvent {
            source,
            weapon_slot,
            fired_barrel,
            sequence,
            logic_frame: self.frame,
            visual_plan,
        };
        Some(AcceptedWeaponDischarge {
            has_authored_fire_fx: pending
                .as_ref()
                .is_some_and(|capture| capture.selected_fx_is_present),
            advance_barrel: true,
            event,
            source_generation: source_object_generation,
            weapon_revision,
        })
    }

    /// Advance only the original receiving source after its shot callback.
    pub(in crate::game_logic) fn finish_accepted_weapon_discharge(
        &mut self,
        accepted: AcceptedWeaponDischarge,
    ) -> crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeEvent {
        let event = accepted.event;
        if let Some(object) = self
            .objects
            .get_mut(&event.source)
            .filter(|object| object.visual_object_generation == accepted.source_generation)
        {
            // Both combat owners count the same accepted discharge, never an
            // aiming-only update or a replacement source with the same ID.
            // Hellfire residual counter keys on the fired authored weapon.
            if object
                .weapon_name_for_slot(event.weapon_slot)
                .is_some_and(|w| {
                    w.eq_ignore_ascii_case(
                        crate::game_logic::host_slave_drones::HELLFIRE_MISSILE_WEAPON,
                    )
                })
            {
                self.hellfire_drone_residual_auto_fires =
                    self.hellfire_drone_residual_auto_fires.saturating_add(1);
            }
            if object
                .weapon_name_for_slot(event.weapon_slot)
                .is_some_and(|w| {
                    w.eq_ignore_ascii_case(
                        crate::game_logic::host_slave_drones::BATTLE_DRONE_MACHINE_GUN,
                    )
                })
            {
                self.battle_drone_residual_fires =
                    self.battle_drone_residual_fires.saturating_add(1);
            }
            if object
                .weapon_name_for_slot(event.weapon_slot)
                .is_some_and(|w| {
                    w.eq_ignore_ascii_case(
                        crate::game_logic::host_helix_minigun::HELIX_MINIGUN_WEAPON,
                    )
                })
            {
                self.helix_minigun_residual_fires =
                    self.helix_minigun_residual_fires.saturating_add(1);
            }
            object.stamp_weapon_discharge_marker(WeaponDischargeMarker {
                sequence: event.sequence,
                weapon_slot: event.weapon_slot,
                fired_barrel: event.fired_barrel,
                logic_frame: event.logic_frame,
            });
            if accepted.advance_barrel
                && accepted.weapon_revision.is_some()
                && accepted.weapon_revision == object.weapon_instance_revision(event.weapon_slot)
            {
                object.advance_weapon_barrel_after_shot(event.weapon_slot);
            }
        }
        // A callback may destroy the source; its already accepted effect is
        // still published, but a replacement with the same ID is never changed.
        self.weapon_discharge_log.record(event.clone());
        event
    }

    /// The next unused logical sequence for v4 save capture.
    #[inline]
    pub fn weapon_discharge_next_sequence_for_snapshot(&self) -> u64 {
        self.next_weapon_discharge_sequence.max(1)
    }

    /// Restore the next unused logical sequence. Presentation events are
    /// transient, so a staged load deliberately begins with an empty queue;
    /// durable per-object markers establish the no-replay baseline instead.
    #[inline]
    pub fn restore_weapon_discharge_next_sequence(&mut self, next_sequence: u64) {
        self.next_weapon_discharge_sequence = next_sequence.max(1);
        self.weapon_discharge_log.clear();
    }

    fn play_dispatch_fire_fx_with_effects(
        &mut self,
        source: ObjectId,
        capture: &super::weapon_visual_capture::PendingWeaponVisualDispatchCapture,
        plan: &crate::presentation_frame::FrozenWeaponVisualDispatchPlan,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::presentation_frame::FrozenWeaponVisualFxRoute;
        if plan.fx_route != FrozenWeaponVisualFxRoute::BroadcastWithFireFx {
            return;
        }
        if capture.selected_fx_name.is_empty() {
            return;
        }
        let source_pos = Vec3::new(
            capture.source_pos[0],
            capture.source_pos[1],
            capture.source_pos[2],
        );
        let target_pos = self.resolved_visual_target_pos(capture);
        // C++ Weapon.cpp:923-926 plays at the fired barrel's FX-bone world
        // matrix; the source position is only the no-topology fallback.
        // Contact weapons detonate at the victim instead.
        let fire_fx_bone = if capture.is_contact_weapon {
            None
        } else {
            self.weapon_fire_fx_bone_world(source, capture.weapon_slot, capture.fired_barrel)
        };
        let where_pos = if capture.is_contact_weapon {
            target_pos
        } else {
            fire_fx_bone
                .as_ref()
                .map(|(pos, _)| *pos)
                .unwrap_or(source_pos)
        };
        let matrix = self
            .objects
            .get(&source)
            .map(|o| o.get_transform_matrix())
            .map(|m| match fire_fx_bone {
                Some((_, bone_yaw)) => m * glam::Mat4::from_rotation_y(bone_yaw),
                None => m,
            });
        let _ = self.spawn_receiving_weapon_fire_fx_with_effects(
            where_pos,
            Some(target_pos),
            capture.logic_frame,
            source,
            capture.target_id,
            &capture.selected_fx_name,
            "",
            "",
            "",
            capture.weapon_speed,
            capture.damage_radius,
            matrix,
            presentation_effects,
        );
    }

    /// Move one accepted-shot batch out of this driving world at publication.
    /// Borrowed frame queries must not call this mutating transport boundary.
    pub fn take_weapon_discharges_for_presentation(
        &mut self,
    ) -> Vec<crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeEvent> {
        self.weapon_discharge_log.take_for_presentation()
    }
}

/// The receiving session supplies immediate FX while the particle registry is
/// borrowed independently. Both authored shot paths use this same boundary.
impl GameLogic {
    pub(crate) fn spawn_receiving_weapon_fire_fx(
        &mut self,
        muzzle_position: Vec3,
        impact_position: Option<Vec3>,
        logic_frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx: &str,
        detonation_fx: &str,
        fire_ocl: &str,
        detonation_ocl: &str,
        weapon_speed: f32,
        damage_radius: f32,
        drawable_transform: Option<glam::Mat4>,
    ) -> Vec<u32> {
        self.spawn_receiving_weapon_fire_fx_with_effects(
            muzzle_position,
            impact_position,
            logic_frame,
            shooter,
            target,
            fire_fx,
            detonation_fx,
            fire_ocl,
            detonation_ocl,
            weapon_speed,
            damage_radius,
            drawable_transform,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_receiving_weapon_fire_fx_with_effects(
        &mut self,
        muzzle_position: Vec3,
        impact_position: Option<Vec3>,
        logic_frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx: &str,
        detonation_fx: &str,
        fire_ocl: &str,
        detonation_ocl: &str,
        weapon_speed: f32,
        damage_radius: f32,
        drawable_transform: Option<glam::Mat4>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Vec<u32> {
        #[cfg(feature = "game_client")]
        {
            // The registry only records presentation marker IDs; its dispatch
            // callback cannot mutate gameplay. Finish that bounded bookkeeping
            // loan, then run every original nugget synchronously in source order
            // before returning to the weapon continuation.
            let mut callbacks = Vec::new();
            let ids = self
                .combat_particles
                .spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
                    muzzle_position,
                    impact_position,
                    logic_frame,
                    shooter,
                    target,
                    fire_fx,
                    detonation_fx,
                    fire_ocl,
                    detonation_ocl,
                    weapon_speed,
                    damage_radius,
                    drawable_transform,
                    &mut |name, position, secondary, speed, radius, matrix| {
                        callbacks.push((
                            name.to_owned(),
                            position,
                            secondary,
                            speed,
                            radius,
                            matrix,
                        ));
                        true
                    },
                );
            for (name, position, secondary, speed, radius, matrix) in callbacks {
                self.dispatch_fx_list_at_host_position_oriented_with_effects(
                    &name,
                    position,
                    secondary,
                    speed,
                    radius,
                    matrix,
                    presentation_effects,
                );
            }
            ids
        }
        #[cfg(not(feature = "game_client"))]
        {
            self.combat_particles
                .spawn_weapon_fire_fx_named_ocl_oriented(
                    muzzle_position,
                    impact_position,
                    logic_frame,
                    shooter,
                    target,
                    fire_fx,
                    detonation_fx,
                    fire_ocl,
                    detonation_ocl,
                    weapon_speed,
                    damage_radius,
                    drawable_transform,
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_discharge_normalizes_preadvance_barrel_and_freezes_every_event() {
        let mut logic = GameLogic::new();
        logic.frame = 77;
        let source = ObjectId(701);
        let mut object = Object::new(ThingTemplate::new("DischargeSource"), source, Team::USA);
        object.weapon = Some(Weapon {
            damage: 1.0,
            range: 100.0,
            ..Weapon::default()
        });
        assert!(object.set_weapon_barrel_count_for_slot(0, 3));
        object.weapon_instances[0].current_barrel = 2;
        object.weapon_instances[0].shots_left_on_barrel = 1;
        logic.objects.insert(source, object);

        let first = logic
            .record_accepted_weapon_discharge(source, 0)
            .expect("first accepted primary discharge");
        let second = logic
            .record_accepted_weapon_discharge(source, 0)
            .expect("second accepted primary discharge");
        assert_eq!((first.sequence, first.fired_barrel), (1, 2));
        assert_eq!((second.sequence, second.fired_barrel), (2, 0));
        assert_eq!(logic.weapon_discharge_next_sequence_for_snapshot(), 3);

        let marker = logic
            .host_object(source)
            .expect("source")
            .weapon_discharge_marker();
        assert_eq!(
            marker,
            WeaponDischargeMarker {
                sequence: 2,
                weapon_slot: 0,
                fired_barrel: 0,
                logic_frame: 77,
            }
        );
        assert_eq!(
            logic
                .host_object(source)
                .expect("source")
                .weapon_barrel_state_for_slot(0)
                .expect("primary barrel")
                .current_barrel,
            1,
            "two accepted shots must advance after capturing barrels 2 then 0"
        );

        // A presentation frame can trail multiple fixed logic steps. It must
        // receive both accepted events, rather than only the last drain batch.
        let frame =
            crate::presentation_frame::PresentationFrame::try_publish(&mut logic, 0, None, false).unwrap();
        let frozen: Vec<_> = frame
            .events
            .iter()
            .filter_map(|event| match event {
                crate::presentation_frame::PresentationEvent::WeaponDischarged {
                    source: event_source,
                    weapon_slot,
                    fired_barrel,
                    sequence,
                    logic_frame,
                    ..
                } if *event_source == source => {
                    Some((*sequence, *weapon_slot, *fired_barrel, *logic_frame))
                }
                _ => None,
            })
            .collect();
        assert_eq!(frozen, vec![(1, 0, 2, 77), (2, 0, 0, 77)]);
        assert!(
            crate::presentation_frame::PresentationFrame::try_publish(&mut logic, 0, None, false).unwrap()
                .events
                .iter()
                .all(|event| !matches!(
                    event,
                    crate::presentation_frame::PresentationEvent::WeaponDischarged { .. }
                )),
            "accepted discharges must be frozen once, not replayed forever"
        );
    }

    #[test]
    fn weapon_discharge_restore_clamps_counter_and_rejects_bad_marker_slot() {
        let mut logic = GameLogic::new();
        logic.restore_weapon_discharge_next_sequence(0);
        assert_eq!(logic.weapon_discharge_next_sequence_for_snapshot(), 1);

        let mut object = Object::new(ThingTemplate::new("MarkerSource"), ObjectId(702), Team::USA);
        assert!(!object.restore_weapon_discharge_marker(9, 3, 1, 22));
        assert_eq!(
            object.weapon_discharge_marker(),
            WeaponDischargeMarker::unseen()
        );
    }
}

#[cfg(test)]
#[path = "weapon_discharge_owner_tests.rs"]
mod accepted_discharge_owner_boundary_tests;
