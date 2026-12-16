//! Main GameLogic death dispatch, retained death phases, and destruction requests.
//! C++ Object/Die modules: preserve their synchronous ordering on the driving owner.
use super::*;
#[path = "death/authored.rs"]
mod authored;
#[path = "death/radar_decal.rs"]
mod radar_decal;
#[path = "death/spawn_notification.rs"]
mod spawn_notification;
#[path = "death/partition_maintenance.rs"]
mod partition_maintenance;
#[path = "death/post_team.rs"]
mod post_team;
mod eject_pilot;
#[path = "death/slow_death.rs"]
mod slow_death;
#[path = "death/jet_slow_death.rs"]
mod jet_slow_death;
#[path = "death/helicopter_slow_death.rs"]
mod helicopter_slow_death;
#[path = "death/crate_drop.rs"]
mod crate_drop;

#[cfg(all(test, feature = "game_client"))]
#[path = "structure_topple_fx_tests.rs"]
mod structure_topple_fx_tests;
#[path = "structure_topple_owned.rs"]
mod structure_topple_owned;

impl GameLogic {

    fn apply_death_transfer_damage_with_effects(
        &mut self,
        id: &ObjectId,
        subdual: f32,
        transfer_dmg: f32,
        source: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(receiving_damage_id) = self.objects.get(id).map(|object| object.id) else {
            return Ok(());
        };
        if subdual > 0.0 {
            self.apply_residual_damage_owned_with_effects(
                receiving_damage_id,
                subdual,
                None,
                crate::game_logic::combat::DamageType::SubdualUnresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                    crate::game_logic::combat::DamageType::SubdualUnresistable,
                ),
                None,
                presentation_effects,
            )?;
        }
        if transfer_dmg > 0.0 {
            self.apply_residual_damage_owned_with_effects(
                receiving_damage_id,
                transfer_dmg,
                source,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                    crate::game_logic::combat::DamageType::Unresistable,
                ),
                None,
                presentation_effects,
            )?;
        }
        Ok(())
    }

    /// Legacy fallback for templates without receiving die declarations.
    pub(in super::super::super) fn apply_fire_weapon_when_dead(&mut self, dying_id: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.apply_fire_weapon_when_dead_with_effects(
            dying_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn apply_fire_weapon_when_dead_with_effects(
        &mut self,
        dying_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_fire_weapon_when_dead::{
            death_weapon_for_dying_object, splash_damage_at_distance,
        };

        let Some(obj) = self.objects.get(&dying_id) else {
            return Ok(());
        };
        let has_receiving_die_declarations =
            obj.thing().template.native_die_declarations.is_some();
        if obj.fire_weapon_when_dead_fired || has_receiving_die_declarations {
            return Ok(());
        }
        if obj.status.under_construction {
            return Ok(());
        }
        let Some(splash) = death_weapon_for_dying_object(&obj.template_name, obj.status.death_type)
        else {
            return Ok(());
        };
        let pos = obj.get_position();
        let team = obj.team;
        let max_r = splash.primary_radius.max(splash.secondary_radius);

        let is_helix_napalm_bomb = obj.helix_napalm_bomb_projectile;
        let black_napalm_bomb = obj.template_name.to_ascii_lowercase().contains("black");
        // Weapon.cpp:1463-1475 redirects a projectile-fired weapon to the
        // ProjectileUpdateInterface launcher. In this owner the materialized
        // projectile carries that launcher as producer_id; without a launcher
        // the C++ input is INVALID_ID, not the projectile itself.
        let projectile_has_launcher_interface = obj.is_kind_of(KindOf::Projectile)
            && (obj.authors_behavior_module("DumbProjectileBehavior")
                || obj.authors_behavior_module("MissileAIUpdate")
                || obj.authors_behavior_module("NeutronMissileUpdate"));
        let death_weapon_source = if projectile_has_launcher_interface {
            obj.producer_id
        } else {
            Some(dying_id)
        };

        // Mark fired
        if let Some(obj) = self.objects.get_mut(&dying_id) {
            obj.fire_weapon_when_dead_fired = true;
        }

        let victims: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if *id == dying_id || !o.is_alive() {
                    return None;
                }
                let p = o.get_position();
                let dx = p.x - pos.x;
                let dz = p.z - pos.z;
                let dist = (dx * dx + dz * dz).sqrt();
                if dist <= max_r { Some(*id) } else { None }
            })
            .collect();

        let mut destroy_ids = Vec::new();
        for vid in victims {
            let Some(v) = self.objects.get_mut(&vid) else {
                continue;
            };
            let p = v.get_position();
            let dx = p.x - pos.x;
            let dz = p.z - pos.z;
            let dist = (dx * dx + dz * dz).sqrt();
            let dmg = splash_damage_at_distance(&splash, dist);
            if dmg <= 0.0 {
                continue;
            }
            let receiving_damage_target_id = v.id;
            let destroyed = self.apply_residual_damage_owned_with_effects(
                receiving_damage_target_id,
                dmg,
                death_weapon_source,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                    crate::game_logic::combat::DamageType::Unresistable,
                ),
                None,
                presentation_effects,
            )?;
            if destroyed {
                destroy_ids.push(vid);
            }
        }
        // Presentation residual: death explosion particle at epicenter.
        let _ = self.combat_particles.spawn(
            crate::game_logic::combat_particles::CombatParticleKind::DeathExplosion,
            pos,
            self.frame,
            Some(dying_id),
            None,
        );
        if is_helix_napalm_bomb {
            // Honesty: HeightDie detonation residual counted as blast path.
            self.helix_napalm.blast_hits = self
                .helix_napalm
                .blast_hits
                .saturating_add(destroy_ids.len() as u32);
            let _ = black_napalm_bomb;
        }
        let _ = team;
        for id in destroy_ids {
            // Avoid re-entrancy loops: queue destroy without re-firing this dying unit.
            if id != dying_id {
                self.queue_after_death_completion(id, Some(team));
            }
        }
        Ok(())
    }


    pub(crate) fn mark_object_for_destruction(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
    ) -> generals_sim::GameLogicResult<()> {
        self.mark_object_for_destruction_with_effects(
            id,
            killer,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn mark_object_for_destruction_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // This existing adapter has no accepted Body input. Do not fabricate
        // one from preferred history; migrating its callers remains explicit.
        self.begin_object_death_with_effects(id, killer, None, None, presentation_effects)
    }

    pub(in crate::game_logic) fn mark_object_for_destruction_with_topple(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: crate::game_logic::object::OnDieInput,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> generals_sim::GameLogicResult<()> {
        self.mark_object_for_destruction_with_topple_with_effects(
            id,
            killer,
            input,
            topple_interpreter,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in crate::game_logic) fn mark_object_for_destruction_with_topple_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: crate::game_logic::object::OnDieInput,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.begin_object_death_with_effects(
            id,
            killer,
            Some(input),
            topple_interpreter,
            presentation_effects,
        )
    }

    /// C++ GameLogic::destroyObject requests deletion independently of body
    /// death. Already-started death retains its pending completion effects;
    /// a live direct request never manufactures an onDie operation.
    pub fn destroy_object(&mut self, id: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.destroy_object_with_effects(
            id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn destroy_object_with_effects(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.request_object_destruction_with_effects(id, None, presentation_effects)
    }

    /// A synchronous authored Die callback retains its admitted death credit.
    /// Public direct deletion carries none and never manufactures a death.
    pub(in crate::game_logic) fn request_object_destruction(
        &mut self,
        id: ObjectId,
        death_credit: Option<Team>,
    ) -> generals_sim::GameLogicResult<()> {
        self.request_object_destruction_with_effects(
            id,
            death_credit,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in crate::game_logic) fn request_object_destruction_with_effects(
        &mut self,
        id: ObjectId,
        death_credit: Option<Team>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get(&id) else {
            return Ok(());
        };
        if self.objects_to_destroy.iter().any(|event| event.id == id) {
            return Ok(());
        }
        if object.status.on_die_started {
            if let Some(object) = self.objects.get_mut(&id) {
                object.set_locomotor_goal_none();
                object.movement.clear_path();
            }
            self.enqueue_object_destruction_with_effects(id, death_credit, presentation_effects)?;
            self.apply_object_delete_callbacks_with_effects(id, presentation_effects)?;
        } else {
            self.destroy_live_object_with_effects(id, presentation_effects)?;
        }
        Ok(())
    }

    pub(in crate::game_logic) fn queue_after_death_completion(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
    ) {
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        if self.objects_to_destroy.iter().any(|event| event.id == id) {
            return;
        }
        self.objects_to_destroy
            .push_back(DestructionEvent::after_death(id, killer));
        if object.is_kind_of(KindOf::WalkOnTopOfWall) {
            self.pathfinding_system.unregister_wall_piece(id);
        }
    }
    pub(crate) fn pending_object_removal_snapshot(&self) -> std::collections::VecDeque<DestructionEvent> {
        self.objects_to_destroy.clone()
    }

    pub(crate) fn restore_pending_object_removals(
        &mut self,
        removals: std::collections::VecDeque<DestructionEvent>,
    ) {
        self.objects_to_destroy = removals;
    }

    fn enqueue_object_destruction_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Timed kernels may already stamp destroyed before reporting final
        // completion. Queue identity, not that bit, proves admission here.
        if !self.objects.contains_key(&id)
            || self.objects_to_destroy.iter().any(|event| event.id == id)
        {
            return Ok(());
        }
        self.apply_pending_create_object_die_with_effects(id, presentation_effects)?;
        self.queue_after_death_completion(id, killer);
        if let Some(object) = self.objects.get_mut(&id) {
            object.status.destroyed = true;
        }
        Ok(())
    }

    fn begin_object_death(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: Option<crate::game_logic::object::OnDieInput>,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> generals_sim::GameLogicResult<()> {
        self.begin_object_death_with_effects(
            id,
            killer,
            input,
            topple_interpreter,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    fn begin_object_death_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: Option<crate::game_logic::object::OnDieInput>,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut receiving_effects = presentation_effects.reborrow();
        if let Some(interpreter) = topple_interpreter {
            receiving_effects.script_events =
                Some(interpreter);
        }
        let presentation_effects = &mut receiving_effects;

        // The same numeric ID can be replaced by a callback. Only the birth
        // whose onDie starts in this operation can receive the Team callback.
        let dying_generation = self.objects.get(&id).and_then(|object| {
            (!object.status.on_die_started).then_some(object.visual_object_generation)
        });
        let dying_epoch = self.visual_world_epoch;
        let death_position = self
            .objects
            .get(&id)
            .map(|object| object.get_position())
            .unwrap_or_default();
        self.object_lifecycle_callback_depth += 1;
        // C++ Object::onDie first checks a producer-linked StickyBomb charge
        // before running Die modules. The sim seam owns trap/scan/charge/ally
        // admission; this call executes only the selected host mutations.
        let mut result = self
            .detonate_booby_trap_at_with_effects(
                id,
                death_position,
                None,
                false,
                true,
                presentation_effects,
            )
            .map(|_| ());
        if result.is_ok() {
            result = self.begin_object_death_callbacks_with_effects(
                id,
                killer,
                input,
                topple_interpreter,
                presentation_effects,
            );
        }
        if result.is_ok() {
            if let Some(birth) = dying_generation {
                // C++ Object::onDie next removes radar data, then starts the
                // Drawable terrain-decal fade. Sim owns those admission checks
                // and their order; Main performs only the host effects.
                result = self
                    .execute_owned_object_death_radar_decal_cleanup(id, birth, dying_epoch)
                    .map(|_| ());
            }
        }
        if result.is_ok() {
            if let Some(birth) = dying_generation {
                // C++ Object::onDie next notifies the producer's SpawnBehavior.
                // Sim owns producer/roster admission, replacement deadline
                // selection, the AggregateHealth branch, and effect ordering.
                result = self
                    .execute_owned_object_death_spawn_notification(
                        id,
                        birth,
                        dying_epoch,
                        input.and_then(|damage| damage.source),
                        presentation_effects,
                    )
                    .map(|_| ());
            }
        }
        if result.is_ok() {
            if let Some(birth) = dying_generation {
                // C++ Object::onDie next refreshes partition/shroud/value/threat
                // maintenance. Sim owns stamp validity, masks, gates, and the
                // exact effect sequence; Main performs the host mutations.
                result = self
                    .execute_owned_object_death_partition_maintenance(id, birth, dying_epoch)
                    .map(|_| ());
            }
        }
        if result.is_ok() && dying_generation.is_some() {
            result = self.notify_owned_team_of_object_death_with_effects(
                id,
                topple_interpreter,
                presentation_effects,
                dying_generation.map(|birth| (birth, dying_epoch)),
            );
        }
        if result.is_ok() {
            if let Some(birth) = dying_generation {
                // C++ Object::onDie then performs local-loss EVA/fake-radar
                // notification, idle-worker UI removal, and reconstruction
                // restart/attacker transfer in that order.
                result = self
                    .execute_owned_object_death_loss_notification(
                        id,
                        birth,
                        dying_epoch,
                        input.and_then(|damage| damage.source),
                    )
                    .map(|_| ());
            }
        }
        if result.is_ok() {
            if let Some(birth) = dying_generation {
                result = self
                    .execute_owned_object_death_idle_worker_removal(id, birth, dying_epoch)
                    .map(|_| ());
            }
        }
        if result.is_ok() {
            if let Some(birth) = dying_generation {
                result = self.execute_owned_object_death_reconstruction_restart(
                    id,
                    birth,
                    dying_epoch,
                    presentation_effects,
                );
            }
        }
        self.object_lifecycle_callback_depth -= 1;
        result
    }

    fn begin_object_death_callbacks_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: Option<crate::game_logic::object::OnDieInput>,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self
            .objects_to_destroy
            .iter()
            .any(|event| event.id == id && !event.needs_death_effects())
        {
            return Ok(());
        }
        if self
            .objects
            .get(&id)
            .is_some_and(|o| o.status.on_die_started)
        {
            return Ok(());
        }
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.status.on_die_started = true;
            if let Some(credit) = killer {
                obj.deferred_destruction_credit = Some(credit);
            }
        }
        // PropagandaTowerBehavior::onDie releases recipients before any
        // deferred death; onDelete subsequently finds an empty inside list.
        self.remove_propaganda_tower_influence(id);
        if input.is_some()
            && self
                .objects
                .get(&id)
                .is_some_and(|object| {
                    object.thing().template.native_die_declarations.is_some()
                })
        {
            self.run_authored_die_modules_with_effects(
                id,
                killer,
                input.expect("checked incoming death"),
                topple_interpreter,
                presentation_effects,
            )?;
            return Ok(());
        }
        let fx_source = match input {
            Some(input) => input.source,
            None => self
                .objects
                .get(&id)
                .and_then(|object| object.last_damage_source),
        };
        self.fire_owned_fx_list_die_from_source_with_effects(id, fx_source, presentation_effects);
        if let Some(object) = self.objects.get_mut(&id) {
            object.fire_create_object_die();
        }
        self.apply_pending_create_object_die_with_effects(id, presentation_effects)?;
        self.admit_object_drawable_deselection(id);
        self.assault_transport_give_final_orders(id);
        // C++ AIUpdate dtor / setCurrentVictim(NULL) + turret nuke on death.
        self.drop_jet_targeters_on_attack_exit(id);
        self.stop_move_loop_sound(id);
        self.stop_ambient_sound(id);

        if let Some(obj) = self.objects.get_mut(&id) {
            // C++ retires partition value/threat in the later onDie partition
            // maintenance phase, not inside Die-module postlude.
            // C++ BoneFXUpdate dtor / onDelete: killRunningParticleSystems.
            if let Some(bfx) = obj.bone_fx_damage.as_mut() {
                bfx.stop_all_bone_fx_with_owner(presentation_effects);
            }
        }
        // C++ BridgeTowerBehavior::onDie kills the span; BridgeBehavior::onDie
        // kills towers. Keep the husk so rubble stays repairable.
        let is_bridge_member = self.objects.get(&id).is_some_and(|obj| {
            obj.is_kind_of(KindOf::Bridge)
                || obj.is_kind_of(KindOf::BridgeTower)
                || generals_sim::bridge_behavior::is_bridge_or_tower_template(
                    &obj.template_name,
                )
        });
        if is_bridge_member {
            if let Some(obj) = self.objects.get_mut(&id) {
                if !obj.status.keep_as_rubble {
                    obj.convert_bridge_to_rubble_husk(self.frame);
                }
            }
            self.apply_owned_bridge_death_links_with_effects(id, presentation_effects);
            return Ok(());
        }

        // C++ AIDockState::onExit → AIDockMachine::halt → cancelDock on death.
        self.cancel_dock_reservation(id);

        // CPP OverlordContain200: deactivate before synchronous child kill;
        // the child's callbacks still resolve the installed outer object.
        let redirected = self.redirected_containment_owner(id);
        if redirected != id {
            if let Some(outer) = self.objects.get_mut(&id) {
                outer.overlord_redirection_active = false;
            }
            self.apply_owned_kill_with_effects(
                redirected,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                presentation_effects,
            )?;
            // Base TransportContain::onDie now sees the physical payload in
            // the hull's literal roster, not the redirected infantry list.
            self.remove_direct_contained_child_with_effects(id, redirected, presentation_effects)?;
        }

        // All contained effects complete on the installed owner before later
        // InstantDeath, SlowDeath or retained-body callbacks can observe it.
        self.complete_installed_containment_death_with_effects(
            id,
            killer,
            input,
            presentation_effects,
        )?;

        // C++ ProductionUpdate cancelAndRefund on death start (before topple/slow-death deferral).
        self.cancel_all_production(id);
        // C++ SpecialPowerCompletionDie::onDie residual.
        self.maybe_notify_special_power_completion(id, presentation_effects);
        // C++ LeafletDropBehavior::onDie follows SpecialPowerCompletionDie in
        // retail LeafletContainer module order. The fallback path covers host
        // payload objects whose bare template has no native die declaration list.
        self.apply_leaflet_drop_die_with_effects(id, presentation_effects);
        // C++ DamDie::onDie residual fires with other die modules at death start.
        self.maybe_apply_dam_die(id);
        // C++ FireWeaponWhenDeadBehavior::onDie is synchronous at death
        // start, before SlowDeath/KeepObjectDie can defer physical removal.
        self.apply_fire_weapon_when_dead_with_effects(id, presentation_effects)?;
        // Wave 754: C++ EjectPilotDie::onDie at death start (before SlowDeath defer).
        self.maybe_apply_eject_pilot_die_with_effects(
            id, input.and_then(|hit| hit.source), topple_interpreter, presentation_effects,
        )?;
        // C++ SpawnBehavior::onDie SpawnedRequireSpawner — kill remaining slaves.
        let spawn_death_type = input
            .map(|input| input.death_type)
            .or_else(|| self.objects.get(&id).map(|object| object.status.death_type))
            .unwrap_or(crate::game_logic::host_usa_pilot::HostDeathType::Normal);
        self.apply_spawned_require_spawner_on_die_with_effects(
            id,
            spawn_death_type,
            presentation_effects,
        )?;
        self.maybe_apply_upgrade_die(id);
        // C++ RebuildHoleExposeDie::onDie at death start (before topple/slow-death).
        // WorkerRespawnDelay starts here, not after collapse Done.
        let _ = self.maybe_spawn_rebuild_hole_with_effects(id, presentation_effects);
        // C++ InstantDeathBehavior::onDie — FX/OCL/Weapon then destroyObject.
        let death_type = input
            .map(|input| input.death_type)
            .or_else(|| self.objects.get(&id).map(|object| object.status.death_type));
        if let Some(death_type) = death_type {
            if self.try_apply_instant_death_with_effects(id, death_type, presentation_effects)? {
                self.queue_after_death_completion(id, killer);
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.status.destroyed = true;
                }

                return Ok(());
            }
        }
        let source = match input {
            Some(input) => input.source,
            None => self
                .objects
                .get(&id)
                .and_then(|object| object.last_damage_source),
        };
        let crusher_xz = source.and_then(|src| {
            let crusher = self.objects.get(&src)?;
            let p = crusher.get_position();
            Some((p.x, p.z))
        });
        if let Some(obj) = self.objects.get_mut(&id) {
            if !obj.front_crushed && !obj.back_crushed {
                if let Some(input) = input {
                    obj.fire_crush_die_from_input(input.damage_type, crusher_xz);
                } else {
                    obj.fire_crush_die_from_crusher(crusher_xz);
                }
            }
        }
        // Wave 482: BuildAssistant sell finish removes the object immediately.
        // Do not defer into StructureTopple/Collapse / SlowDeath / KeepObjectDie —
        // those combat-death peels left sold structures alive forever in host-only tests.
        let (sold, is_rebuild_hole) = self
            .objects
            .get(&id)
            .map(|o| (o.status.sold, o.rebuild_hole.present))
            .unwrap_or((false, false));
        // Wave 715: MSG_DOZER_CANCEL_CONSTRUCT / unfinished builds remove immediately
        // through their cancellation path, not through combat death. C++ has no
        // UNDER_CONSTRUCTION guard in StructureToppleUpdate or SlowDeathBehavior:
        // a partially built structure killed by damage still runs its authored
        // topple, collapse, slow-death, or KeepObjectDie modules, with DieMux
        // status filters supplying the only construction-sensitive admission.
        // Rebuild holes are already craters (no StructureToppleUpdate in C++).
        // C++ LandMineInterface::disarm destroys mines immediately: KINDOF_DEMOTRAP
        // mines are not buildings, so they must never defer into StructureTopple/
        // Collapse / SlowDeath / KeepObjectDie residuals even when their residual
        // template carries KindOf::Structure.
        // Body death follows its authored delayed or retained death behavior.
        let is_mine = self.objects.get(&id).is_some_and(|o| o.mine_data.is_some());
        // Derived containment callbacks have already completed while installed.
        // An authored delayed death may retain the empty owner afterward.
        let defer_death_animations = !sold && !is_rebuild_hole && !is_mine;
        if defer_death_animations {
            // C++ StructureTopple/Collapse residual: buildings fall/sink before remove.
            let source = match input {
                Some(input) => input.source,
                None => self
                    .objects
                    .get(&id)
                    .and_then(|object| object.last_damage_source),
            };
            if self.try_begin_structure_topple_with_override_with_effects(
                id,
                source,
                topple_interpreter,
                presentation_effects,
            ) {
                return Ok(());
            }
            // C++ SlowDeathBehavior residual: infantry/vehicles delay destroy + sink.
            // deferred_destruction_credit was stamped at onDie start for final destroyObject.
            if self.try_begin_slow_death_instead_of_destroy(id, input, presentation_effects)? {
                return Ok(());
            }
            // C++ KeepObjectDie residual: leave rubble, do not DestroyDie-remove.
            if self
                .try_begin_keep_object_die_instead_of_destroy_with_effects(id, presentation_effects)?
            {
                return Ok(());
            }
        }
        self.enqueue_object_destruction_with_effects(id, killer, presentation_effects)?;
        Ok(())
    }

    /// C++ InstantDeathBehavior::onDie residual.
    pub(in super::super::super) fn try_apply_instant_death(
        &mut self,
        id: ObjectId,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
    ) -> generals_sim::GameLogicResult<bool> {
        self.try_apply_instant_death_with_effects(
            id,
            death_type,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn try_apply_instant_death_with_effects(
        &mut self,
        id: ObjectId,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let extra_owned = {
            let Some(obj) = self.objects.get(&id) else {
                return Ok(false);
            };
            obj.owner_player_id
                .and_then(|pid| self.players.get(&pid))
                .map(|p| p.completed_upgrades.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default()
        };
        let fired = {
            let Some(obj) = self.objects.get_mut(&id) else {
                return Ok(false);
            };
            if !obj.fire_instant_death_for_with_random(
                death_type,
                Some(&self.logic_random),
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            ) {
                false
            } else {
                if !extra_owned.is_empty() {
                    let _ = extra_owned;
                }
                true
            }
        };
        if !fired {
            return Ok(false);
        }
        self.apply_pending_create_object_die_with_effects(id, presentation_effects)?;
        if let Some(wpn) = self
            .objects
            .get_mut(&id)
            .and_then(|o| o.pending_instant_death_weapon.take())
        {
            // C++ InstantDeathBehavior.cpp:141-147 creates, fires and deletes
            // a temporary Weapon from the authored template. This request
            // has no persistent module key or snapshot state.
            let spec = crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadEphemeralWeaponSpec {
                module_source_index: 0,
                weapon_template_name: wpn,
                weapon_slot: crate::game_logic::host_temporary_weapon_behavior::TemporaryWeaponSlot::Primary,
            };
            self.create_and_fire_temp_weapon_with_effects(id, &spec, presentation_effects)?;
        }
        Ok(true)
    }

    /// C++ KeepObjectDie residual: convert to lasting rubble, skip remove.
    pub(in super::super::super) fn try_begin_keep_object_die_instead_of_destroy(
        &mut self,
        id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.try_begin_keep_object_die_instead_of_destroy_with_effects(
            id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn try_begin_keep_object_die_instead_of_destroy_with_effects(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let frame = self.frame;
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        // Wave 775: StructureCollapse/Topple already ran their presentation; after Done
        // allow normal destroy instead of KeepObjectDie forever-defer (civilian barns).
        let collapse_done = obj
            .structure_collapse_data
            .as_ref()
            .map(|d| {
                matches!(
                    d.state,
                    crate::game_logic::host_structure_collapse::HostStructureCollapseState::Done
                )
            })
            .unwrap_or(false);
        let topple_done = obj
            .structure_topple_data
            .as_ref()
            .map(|d| {
                matches!(
                    d.state,
                    crate::game_logic::host_structure_topple::HostStructureToppleState::Done
                )
            })
            .unwrap_or(false);
        if collapse_done || topple_done {
            return Ok(false);
        }
        if obj.status.keep_as_rubble {
            return Ok(true);
        }
        if !obj.begin_keep_object_die(
            frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        ) {
            return Ok(false);
        }
        // Death FX / OCL peels without world removal.
        self.fire_owned_fx_list_die_with_effects(id, presentation_effects);
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.fire_create_object_die();
        }
        self.apply_pending_create_object_die_with_effects(id, presentation_effects)?;
        Ok(true)
    }

    /// C++ DamDie::onDie residual — enable KINDOF_WAVEGUIDE objects.
    /// C++ UpgradeDie::onDie residual.
    pub(in super::super::super) fn maybe_apply_upgrade_die(&mut self, id: ObjectId) {
        let (producer, upgrade) = {
            let Some(obj) = self.objects.get_mut(&id) else {
                return;
            };
            let Some(ud) = obj.upgrade_die.as_mut() else {
                return;
            };
            if ud.fired {
                return;
            }
            ud.fired = true;
            (obj.producer_id, ud.upgrade_to_remove.clone())
        };
        let Some(pid) = producer else {
            self.upgrade_die_reg.record_missing_producer();
            return;
        };
        if !self.objects.contains_key(&pid) {
            self.upgrade_die_reg.record_missing_producer();
            return;
        }
        if self.remove_object_upgrade_with_receiving_rules(pid, &upgrade) {
            self.upgrade_die_reg.record_removal();
        } else {
            self.upgrade_die_reg.record_missing_upgrade();
        }
    }

    /// C++ UpgradeDie::onDie for one authored module: remove that module's
    /// own UpgradeToRemove from the live producer. The name-inferred residual
    /// payload is marked consumed so it cannot remove a second time.
    pub(in super::super::super) fn apply_authored_upgrade_die(
        &mut self,
        id: ObjectId,
        upgrade: &str,
    ) {
        let Some(obj) = self.objects.get_mut(&id) else {
            return;
        };
        if let Some(ud) = obj.upgrade_die.as_mut() {
            ud.fired = true;
        }
        let Some(pid) = obj.producer_id.filter(|pid| self.objects.contains_key(pid)) else {
            self.upgrade_die_reg.record_missing_producer();
            return;
        };
        if self.remove_object_upgrade_with_receiving_rules(pid, upgrade) {
            self.upgrade_die_reg.record_removal();
        } else {
            self.upgrade_die_reg.record_missing_upgrade();
        }
    }

    /// Execute DamDie only when this exact object authors an applicable DamDie.
    /// Native traversal applies the slot DieMux before invoking this effect;
    /// the legacy fallback predicate parses the same mux from the receiving
    /// definition. The dam's template name is irrelevant in C++.
    pub(in super::super::super) fn maybe_apply_dam_die(&mut self, id: ObjectId) {
        let authored = self.objects.get(&id).is_some_and(|object| {
            object.authored_die_module_is_applicable("DamDie", |kind| {
                matches!(
                    kind,
                    crate::game_logic::native_die_definition::NativeDieKind::Dam
                )
            })
        });
        if authored {
            self.apply_dam_die_enable_waveguides();
        }
    }

    pub(in super::super::super) fn apply_dam_die_enable_waveguides(&mut self) {
        let frame = self.frame;
        for obj in self.objects.registered_values_mut() {
            // C++ DamDie.cpp:71-84 enables only KINDOF_WAVEGUIDE objects.
            if obj.is_kind_of(crate::game_logic::KindOf::WaveGuide) {
                obj.status.disabled_default = false;
                if obj.wave_guide_data.is_none() {
                    let mut wg = crate::game_logic::host_wave_guide::HostWaveGuideData::default();
                    wg.facing = obj.get_orientation();
                    wg.ensure_active(frame.max(1));
                    obj.wave_guide_data = Some(wg);
                } else if let Some(wg) = obj.wave_guide_data.as_mut() {
                    wg.ensure_active(frame.max(1));
                }
            }
        }
    }

    pub(in super::super::super) fn try_begin_slow_death_instead_of_destroy(
        &mut self,
        id: ObjectId,
        input: Option<crate::game_logic::object::OnDieInput>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let frame = self.frame;
        // Jet crash residual. Ground/deck explode must not fall through to heli/slow.
        let is_jet = self.objects.get(&id).is_some_and(|obj| {
            crate::game_logic::host_jet_slow_death::is_jet_slow_death_template(&obj.template_name)
                || obj.jet_slow_death.is_some()
        });
        if is_jet {
            let Some(obj) = self.objects.get(&id) else {
                return Ok(false);
            };
            if obj.jet_slow_death.as_ref().map(|j| j.done).unwrap_or(false) {
                return Ok(false);
            }
            if obj
                .jet_slow_death
                .as_ref()
                .map(|j| j.is_active())
                .unwrap_or(false)
            {
                return Ok(true);
            }
            let start = self
                .objects
                .get_mut(&id)
                .map(|obj| {
                    obj.begin_jet_slow_death(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ))
                })
                .unwrap_or_default();
            self.commit_slow_death_idle_owned(id, start, effects)?;
            return Ok(start.defer_destruction);
        }
        // Helicopter spiral crash residual.
        let Some(obj) = self.objects.get(&id) else {
            return Ok(false);
        };
        if obj
            .helicopter_slow_death
            .as_ref()
            .map(|h| h.done)
            .unwrap_or(false)
        {
            return Ok(false);
        }
        if obj
            .helicopter_slow_death
            .as_ref()
            .map(|h| h.is_active())
            .unwrap_or(false)
        {
            return Ok(true);
        }
        let start = self
            .objects
            .get_mut(&id)
            .map(|obj| {
                obj.begin_helicopter_slow_death(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ))
            })
            .unwrap_or_default();
        self.commit_slow_death_idle_owned(id, start, effects)?;
        if start.stop_ambient_playback {
            self.stop_native_drawable_ambient_playback(id, effects)?;
        }
        if start.defer_destruction {
            return Ok(true);
        }
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        // Already finished slow death → allow destroy.
        if obj
            .slow_death
            .as_ref()
            .map(|s| s.is_done())
            .unwrap_or(false)
        {
            return Ok(false);
        }
        // Mid slow death → keep deferring.
        if obj
            .slow_death
            .as_ref()
            .map(|s| s.is_active())
            .unwrap_or(false)
        {
            return Ok(true);
        }
        if obj.begin_slow_death(
            frame,
            input,
            &self.logic_random,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        ) {
            return Ok(true);
        }
        Ok(false)
    }

    fn commit_slow_death_idle_owned(
        &mut self,
        id: ObjectId,
        start: crate::game_logic::object::SlowDeathStart,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if !start.enter_idle {
            return Ok(());
        }
        self.set_ai_state_decision_aware_with_effects(id, AIState::Idle, effects)?;
        // C++ beginSlowDeath clears the target after setState(Idle) onExit.
        if let Some(object) = self.objects.get_mut(&id) {
            object.target = None;
        }
        Ok(())
    }

    /// CPP doDamageLine fires each real weapon before that point's FX. The
    /// immutable template is resolved before lending the owner to callbacks.
    pub(crate) fn apply_structure_topple_crush_samples(
        &mut self,
        building_id: ObjectId,
        samples: Vec<crate::game_logic::host_structure_topple::StructureToppleCrushSample>,
    ) -> Result<(), String> {
        self.apply_structure_topple_crush_samples_with_effects(
            building_id,
            samples,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_structure_topple_crush_samples_with_effects(
        &mut self,
        building_id: ObjectId,
        samples: Vec<crate::game_logic::host_structure_topple::StructureToppleCrushSample>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<(), String> {
        let Some(weapon) = self.preflight_owned_structure_topple_crushing(building_id)? else {
            return Ok(());
        };
        self.apply_prepared_structure_topple_crush_samples_with_effects(
            building_id,
            samples,
            &weapon,
            presentation_effects,
        )
    }

    pub(super) fn preflight_owned_structure_topple_crushing(
        &self,
        building_id: ObjectId,
    ) -> Result<Option<std::sync::Arc<generals_sim::weapon::WeaponDefinition>>, String> {
        let Some(source) = self.objects.get(&building_id) else {
            return Ok(None);
        };
        let Some(data) = source.structure_topple_data.as_ref() else {
            return Ok(None);
        };
        let name = data.crushing_weapon_name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("NONE") {
            return Ok(None);
        }
        // CPP TheWeaponStore->findWeaponTemplate reads this engine's store:
        // the admitted receiving catalog, which the splash route also uses.
        let template = match self.weapon_definitions.as_ref() {
            Some(definitions) => definitions.get(&name.to_ascii_lowercase())
                .map(|rule| (rule.clone(), false)),
            None => crate::game_logic::weapon_bootstrap::with_host_weapon_store(|store| {
                store.find_weapon_template(name).map(|rule| (
                    rule.shared_definition(),
                    rule.fire_ocl.iter().any(Option::is_some),
                ))
            })
            .map_err(|error| format!("StructureTopple {building_id:?} weapon {name}: {error}"))?,
        };
        // CPP findWeaponTemplate(NULL) returns without firing or advancing the
        // sweep. A missing definition is not an invented default weapon.
        let Some((template, has_direct_fire_ocl)) = template else {
            return Ok(None);
        };
        let authored_name =
            |name: &str| !name.trim().is_empty() && !name.eq_ignore_ascii_case("NONE");
        let unsupported = if source.contained_by.is_some() {
            Some("contained firing source")
        } else if authored_name(&template.projectile_name)
            || authored_name(&template.projectile_stream_name)
        {
            Some("projectile/stream birth")
        } else if authored_name(&template.laser_name) {
            Some("laser birth")
        } else if template.damage_dealt_at_self_position {
            Some("DamageDealtAtSelfPosition")
        } else if template.damage_status_type.bits() != 0 {
            Some("DamageStatusType")
        } else if template.scatter_radius != 0.0 || !template.scatter_targets.is_empty() {
            Some("scatter targeting")
        } else if template.historic_bonus_count > 0 {
            Some("historic bonus weapon")
        } else if template.radius_damage_angle < std::f32::consts::PI {
            Some("directional radius damage")
        } else if template.affects_mask.bits()
            & generals_sim::weapon::WeaponAffectsMask::KILLS_SELF
            != 0
        {
            Some("KillsSelf")
        } else if template.fire_fx.iter().any(Option::is_some)
            || has_direct_fire_ocl
            || template
                .fire_ocl_names
                .iter()
                .flatten()
                .any(|name| authored_name(name))
            || !template.fire_sound.is_empty()
        {
            Some("weapon fire-time FX/OCL/audio")
        } else if !template.weapon_speed.is_finite() || template.weapon_speed <= 0.0 {
            Some("invalid weapon speed")
        } else {
            None
        };
        if let Some(reason) = unsupported {
            return Err(format!(
                "StructureTopple {building_id:?} weapon {name} does not yet admit {reason}"
            ));
        }
        // Geometric admission of the complete eventual sweep happens before
        // any real phase mutation. This owned copy derives points only; its
        // state/cursor is never replayed or written back to the Object.
        let facing_width = data.crush_facing_width();
        let rows = (data.building_height as f64 / 25.0).ceil() + 1.0;
        let columns = (2.0 * facing_width as f64 / 25.0).ceil() + 1.0;
        if !source.get_position().is_finite()
            || !data.building_height.is_finite()
            || data.building_height < 0.0
            || !facing_width.is_finite()
            || facing_width < 0.0
            || rows * columns > 262_144.0
        {
            return Err(format!(
                "StructureTopple {building_id:?} weapon {name} has invalid or unsupported sweep geometry"
            ));
        }
        let mut point_plan = data.clone();
        point_plan.state =
            crate::game_logic::host_structure_topple::HostStructureToppleState::WaitingForDone;
        point_plan.last_crushed_location = 0.0;
        let position = source.get_position();
        let points = point_plan.take_crush_sweep_samples(position.x, position.z);
        self.validate_structure_topple_crush_points(building_id, &points, &template)?;
        Ok(Some(template))
    }

    pub(super) fn validate_structure_topple_crush_points(
        &self,
        building_id: ObjectId,
        samples: &[crate::game_logic::host_structure_topple::StructureToppleCrushSample],
        weapon: &generals_sim::weapon::WeaponDefinition,
    ) -> Result<(), String> {
        let Some(source) = self.objects.get(&building_id) else {
            return Ok(());
        };
        for s in samples {
            let height = self
                .terrain_ground_height_at(glam::Vec3::new(s.x, 0.0, s.z))
                .unwrap_or(0.0);
            let impact = glam::Vec3::new(s.x, height, s.z);
            let delay = source.get_position().distance(impact) / weapon.weapon_speed;
            if !impact.is_finite() || !delay.is_finite() || delay >= 1.0 {
                return Err(format!(
                    "StructureTopple {building_id:?} weapon {} requires unsupported delayed/invalid positional damage",
                    weapon.name
                ));
            }
        }
        Ok(())
    }

    pub(super) fn apply_prepared_structure_topple_crush_samples(
        &mut self,
        building_id: ObjectId,
        samples: Vec<crate::game_logic::host_structure_topple::StructureToppleCrushSample>,
        weapon: &generals_sim::weapon::WeaponDefinition,
    ) -> Result<(), String> {
        self.apply_prepared_structure_topple_crush_samples_with_effects(
            building_id,
            samples,
            weapon,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(super) fn apply_prepared_structure_topple_crush_samples_with_effects(
        &mut self,
        building_id: ObjectId,
        samples: Vec<crate::game_logic::host_structure_topple::StructureToppleCrushSample>,
        weapon: &generals_sim::weapon::WeaponDefinition,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<(), String> {
        self.validate_structure_topple_crush_points(building_id, &samples, weapon)?;
        for s in samples {
            // Release the source loan before damage/onDie. Each following
            // point rereads this match's source and bonuses after callbacks.
            let Some(source) = self.objects.get(&building_id) else {
                break;
            };
            let team = source.team;
            let (damage_bonus, _, _, _, radius_bonus) =
                self.receiving_weapon_bonus_fields(source, Some(weapon));
            let crushing_fx = source
                .structure_topple_data
                .as_ref()
                .map(|data| data.crushing_fx.clone())
                .unwrap_or_default();
            let height = self
                .terrain_ground_height_at(glam::Vec3::new(s.x, 0.0, s.z))
                .unwrap_or(0.0);
            let impact = glam::Vec3::new(s.x, height, s.z);
            // CPP Weapon.cpp1293-1470: the shared actual Main weapon route
            // includes structures, authored affects/armor/death, and finishes
            // each victim's onDie before visiting the next candidate.
            self.apply_instant_hit_splash_at_with_effects(
                impact,
                weapon.primary_damage * damage_bonus,
                weapon.secondary_damage * damage_bonus,
                weapon.primary_damage_radius * radius_bonus,
                weapon.secondary_damage_radius * radius_bonus,
                building_id,
                team,
                ObjectId(0), // positional shot has no primary victim
                Some(weapon),
                presentation_effects,
            ).map_err(|error| error.to_string())?;
            // CPP doDamageLine407-429: even an empty/no-damage weapon shot is
            // followed by its CrushingFX at this exact terrain point.
            if !crushing_fx.is_empty()
                && self
                    .objects
                    .get(&building_id)
                    .is_some_and(|source| source.structure_topple_fx_is_allowed())
            {
                self.dispatch_fx_list_at_host_position_with_effects(
                    &crushing_fx,
                    impact,
                    presentation_effects,
                );
            }
        }
        Ok(())
    }

    /// C++ CreateObjectDie::onDie residual — spawn OCL templates at dying object.
    pub fn apply_pending_create_object_die(&mut self, dying_id: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.apply_pending_create_object_die_with_effects(
            dying_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_pending_create_object_die_with_effects(
        &mut self,
        dying_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.apply_pending_create_object_die_with_interpreter_and_effects(
            dying_id,
            None,
            presentation_effects,
        )
    }

    pub(crate) fn apply_pending_create_object_die_with_interpreter_and_effects(
        &mut self,
        dying_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let receiving_pending = self.objects.get(&dying_id).is_some_and(|object| {
            object.native_die_runtime.pending_create.is_some()
                && object
                    .thing()
                    .template
                    .receiving_object_definition
                    .is_some()
        });
        let receiving_declaration = self.objects.get(&dying_id).and_then(|object| {
            let source_index = object.native_die_runtime.pending_create?;
            object
                .thing()
                .template
                .native_die_declarations
                .as_deref()?
                .iter()
                .find(|declaration| declaration.source_index == source_index)
                .and_then(|declaration| match &declaration.kind {
                    crate::game_logic::native_die_definition::NativeDieKind::Create {
                        config: Some(config),
                    } => Some(config.clone()),
                    _ => None,
                })
        });
        if receiving_pending {
            let damage_dealer = if let Some(object) = self.objects.get_mut(&dying_id) {
                let (_, _, _, _, source) = object.take_pending_create_object_die_spawns();
                if let Some(index) = object.native_die_runtime.pending_create.take() {
                    object.native_die_runtime.completed.insert(index);
                }
                source
            } else {
                None
            };
            if let Some(config) = receiving_declaration {
                self.execute_receiving_die_ocl_with_effects(
                    dying_id,
                    damage_dealer,
                    &config,
                    interpreter,
                    presentation_effects,
                )?;
            }
            return Ok(());
        }
        let (spawns, transfer_dmg, transfer, subdual, source, team, owner_player_id, pos) = {
            let Some(o) = self.objects.get_mut(&dying_id) else {
                return Ok(());
            };
            let (spawns, dmg, transfer, subdual, source) =
                o.take_pending_create_object_die_spawns();
            if let Some(index) = o.native_die_runtime.pending_create.take() {
                o.native_die_runtime.completed.insert(index);
            }
            (
                spawns,
                dmg,
                transfer,
                subdual,
                source,
                o.team,
                o.owner_player_id,
                o.get_position(),
            )
        };
        self.execute_create_object_die_spawns_with_effects(
            dying_id,
            spawns,
            transfer_dmg,
            transfer,
            subdual,
            source,
            team,
            owner_player_id,
            pos,
            presentation_effects,
        )
    }


    fn execute_create_object_die_spawns_with_effects(
        &mut self,
        dying_id: ObjectId,
        spawns: Vec<String>,
        transfer_dmg: f32,
        transfer: bool,
        subdual: f32,
        source: Option<ObjectId>,
        team: Team,
        owner_player_id: Option<u32>,
        pos: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if spawns.is_empty() {
            return Ok(());
        }
        let mut spawned_ids: Vec<ObjectId> = Vec::new();
        for tmpl in spawns {
            let tl = tmpl.to_ascii_lowercase();
            if tl.contains("debris") || tl.contains("barrel") {
                use generals_sim::debris::DebrisPlan;
                let plan = if tl.contains("barrel") {
                    DebrisPlan::damaged_barrel()
                } else {
                    let mut p = DebrisPlan::generic_tank_debris();
                    p.model_or_template = tmpl.clone();
                    p
                };
                let inherit = self
                    .objects
                    .get(&dying_id)
                    .map(|o| o.movement.velocity)
                    .unwrap_or(Vec3::ZERO);
                let ids = self.spawn_ocl_create_debris_with_effects(
                    &plan,
                    team,
                    pos,
                    inherit,
                    owner_player_id,
                    presentation_effects,
                );
                if transfer {
                    for id in &ids {
                        self.apply_death_transfer_damage_with_effects(
                            id,
                            subdual,
                            transfer_dmg,
                            source,
                            presentation_effects,
                        )?;
                    }
                }
                spawned_ids.extend(ids);
                continue;
            }
            if !self.templates.contains_key(&tmpl) {
                let mut t = ThingTemplate::new(&tmpl);
                t.set_health(100.0);
                if tmpl.to_ascii_lowercase().contains("tunnel")
                    || tmpl.to_ascii_lowercase().contains("network")
                {
                    t.add_kind_of(KindOf::Structure);
                }
                self.templates.insert(tmpl.clone(), t);
            }
            let Some(new_id) = self.create_object_for_owner_or_team_with_effects(
                &tmpl,
                team,
                owner_player_id,
                pos,
                None,
                presentation_effects,
            ) else {
                continue;
            };
            if let Some(dying) = self.objects.get(&dying_id) {
                let yaw = dying.get_orientation();
                if let Some(n) = self.objects.get_mut(&new_id) {
                    n.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
                    n.producer_id = Some(dying_id);
                }
            }
            if let Some(n) = self.objects.get_mut(&new_id) {
                n.ensure_fuel_air_gas_slow_death(self.frame);
                if n.fuel_air_gas_slow_death.is_some() {
                    self.fuel_air_gas_reg.record_install();
                }
            }
            if transfer {
                self.apply_death_transfer_damage_with_effects(
                    &new_id,
                    subdual,
                    transfer_dmg,
                    source,
                    presentation_effects,
                )?;
            }
            spawned_ids.push(new_id);
        }
        if transfer {
            for new_id in spawned_ids {
                let _ = self.transfer_attack(dying_id, new_id);
            }
        }
        Ok(())
    }

    pub(in super::super::super) fn try_begin_structure_topple_instead_of_destroy(
        &mut self,
        id: ObjectId,
    ) -> bool {
        self.try_begin_structure_topple_instead_of_destroy_with_effects(
            id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn try_begin_structure_topple_instead_of_destroy_with_effects(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let source = self
            .objects
            .get(&id)
            .and_then(|object| object.last_damage_source);
        self.try_begin_structure_topple_with_override_with_effects(
            id,
            source,
            None,
            presentation_effects,
        )
    }

    fn try_begin_structure_topple_with_override(
        &mut self,
        id: ObjectId,
        incoming_source: Option<ObjectId>,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> bool {
        self.try_begin_structure_topple_with_override_with_effects(
            id,
            incoming_source,
            topple_interpreter,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    fn try_begin_structure_topple_with_override_with_effects(
        &mut self,
        id: ObjectId,
        incoming_source: Option<ObjectId>,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.try_begin_structure_die_with_override_with_effects(
            id,
            incoming_source,
            topple_interpreter,
            None,
            presentation_effects,
        )
    }

    /// Drain and execute the synchronized object-creation half of C++
    /// StructureCollapseUpdate::doPhaseStuff once the Object/module loan has
    /// ended. The positional overload has no source transform matrix; debris
    /// offsets remain world-space offsets from the building position.
    pub(in crate::game_logic) fn execute_structure_collapse_phase_ocls_with_effects(
        &mut self,
        id: ObjectId,
        ocl_names: Vec<String>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        for ocl_name in ocl_names {
            let name = ocl_name.trim();
            if name.is_empty() || name.eq_ignore_ascii_case("None") {
                continue;
            }
            let Some((position, orientation)) = self
                .objects
                .get(&id)
                .map(|object| (object.get_position(), object.get_orientation()))
            else {
                break;
            };
            let outcome = self.execute_receiving_positional_ocl_with_angle_and_births(
                name,
                id,
                position,
                orientation,
                presentation_effects,
            );
            if let Some(error) = outcome.error {
                log::warn!(
                    "structure collapse OCL `{name}` failed after committed creation: {error}"
                );
            }
        }
    }

    /// C++ StructureCollapseUpdate completion side effects owned by the
    /// world: stop BoneFX particle production and rewrite the orientation so
    /// the transform notification reaches every observer. The POST_COLLAPSE
    /// model-condition transition itself is Object state and already happened
    /// inside the collapse tick; body particle systems re-evaluate through
    /// the frame-driven body runtime.
    pub(in crate::game_logic) fn finish_owned_structure_collapse(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(object) = self.objects.get_mut(&id) {
            let effects = &mut presentation_effects.reborrow_for_world(
                &mut self.partition_manager,
                &self.host_trigger_world,
                &self.team_factory,
            );
            if let Some(bfx) = object.bone_fx_damage.as_mut() {
                bfx.stop_all_bone_fx_with_owner(effects);
            }
            let orientation = object.get_orientation();
            object.set_orientation_with_effects(orientation, effects);
        }
    }

    fn try_begin_structure_die_with_override(
        &mut self,
        id: ObjectId,
        incoming_source: Option<ObjectId>,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        collapse_only: Option<bool>,
    ) -> bool {
        self.try_begin_structure_die_with_override_with_effects(
            id,
            incoming_source,
            topple_interpreter,
            collapse_only,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    fn try_begin_structure_die_with_override_with_effects(
        &mut self,
        id: ObjectId,
        incoming_source: Option<ObjectId>,
        topple_interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        collapse_only: Option<bool>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();

        let attacker_pos = {
            incoming_source.and_then(|sid| {
                self.objects.get(&sid).map(|s| {
                    let p = s.get_position();
                    (p.x, p.z)
                })
            })
        };
        let frame = self.frame;
        // Read at the actual Topple admission, after prior onDie callbacks.
        // An explicitly supplied interpreter remains authoritative even when
        // its named override is absent; no process owner or mirror is selected.
        let override_direction = self
            .teardown_object(id)
            .and_then(|object| {
                topple_interpreter
                    .map(crate::game_logic::ScriptExecution::interpreter)
                    .or_else(|| self.script_interpreter())
                    .and_then(|engine| engine.topple_direction_for_name(&object.name))
            })
            .map(|direction| (direction.x, direction.y));
        #[cfg(feature = "game_client")]
        let fx_player = self.local_player_id();
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        if !obj.is_kind_of(KindOf::Structure) {
            return false;
        }
        // Already finished collapse or topple → allow normal destroy.
        let collapse_done = obj
            .structure_collapse_data
            .as_ref()
            .map(|d| {
                matches!(
                    d.state,
                    crate::game_logic::host_structure_collapse::HostStructureCollapseState::Done
                )
            })
            .unwrap_or(false);
        let topple_done = obj
            .structure_topple_data
            .as_ref()
            .map(|d| {
                matches!(
                    d.state,
                    crate::game_logic::host_structure_topple::HostStructureToppleState::Done
                )
            })
            .unwrap_or(false);
        if match collapse_only {
            Some(true) => collapse_done,
            Some(false) => topple_done,
            None => collapse_done || topple_done,
        } {
            return false;
        }
        let collapse_active = obj
            .structure_collapse_data
            .as_ref()
            .is_some_and(|data| data.is_active());
        let topple_active = obj
            .structure_topple_data
            .as_ref()
            .is_some_and(|data| data.is_active());
        if match collapse_only {
            Some(true) => collapse_active,
            Some(false) => topple_active,
            None => collapse_active || topple_active,
        } {
            return true;
        }
        // Prefer StructureCollapse for civilian/prop peels; else StructureTopple.
        #[cfg(feature = "game_client")]
        let mut collapse_phase_ocls = Vec::new();
        #[cfg(feature = "game_client")]
        let collapse_started = Self::with_object_fx_services(
            &mut self.session_view,
            &mut self.queued_audio_events,
            fx_player,
            self.world_services.shroud(),
            presentation_effects,
            &fx_operation_environment,
            self.world_services.terrain(),
            &self.pathfinding_system.grid,
            &self.logic_random,
            |view| {
                if collapse_only == Some(false) {
                    return false;
                }
                let Some((started, retired)) = obj.prepare_structure_collapse(frame, view.logic_random) else {
                    return false;
                };
                if !started {
                    return true;
                }
                view.retire_particles(retired);
                obj.dispatch_pending_collapse_fx_with(&mut |name, object, at_object| {
                    Self::dispatch_object_phase_fx_with_view(
                        name,
                        object,
                        at_object,
                        fx_player,
                        self.world_services.shroud(),
                        view,
                    );
                });
                collapse_phase_ocls = obj
                    .structure_collapse_data
                    .as_mut()
                    .map(|data| data.take_pending_phase_ocl())
                    .unwrap_or_default();
                true
            },
        );
        #[cfg(not(feature = "game_client"))]
        let collapse_started = collapse_only != Some(false) && obj.begin_structure_collapse(
            frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            &self.logic_random,
        );
        #[cfg(not(feature = "game_client"))]
        let collapse_phase_ocls = if collapse_started {
            obj.structure_collapse_data
                .as_mut()
                .map(|data| data.take_pending_phase_ocl())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if collapse_started {
            let _ = obj;
            self.execute_structure_collapse_phase_ocls_with_effects(
                id,
                collapse_phase_ocls,
                presentation_effects,
            );
            return true;
        }
        if collapse_only == Some(true) {
            return false;
        }
        if !obj.thing().template.authored_structure_topple {
            return false;
        }
        // Original StructureToppleUpdate::onDie gates before AI/deselect,
        // direction/delay selection, Start effects or runtime installation.
        if !obj.structure_topple_die_is_applicable() {
            return false;
        }
        let delay = obj
            .thing()
            .template
            .structure_topple_definition
            .as_ref()
            .and_then(|definition| definition.as_ref().ok())
            .map(|definition| {
                let hi = definition.max_delay.max(definition.min_delay);
                let span = hi.wrapping_sub(definition.min_delay).wrapping_add(1);
                if span == 0 {
                    hi
                } else {
                    definition
                        .min_delay
                        .wrapping_add(self.logic_random.next_u32() % span)
                }
            })
            .unwrap_or(0);
        let position = obj.get_position();
        let radius =
            ((*obj.geometry_info()).major_radius + (*obj.geometry_info()).minor_radius) * 0.5 * 0.9;
        let random_unit = self.logic_random.next_u32() as f32 / u32::MAX as f32;
        let angle = match attacker_pos {
            Some((x, z)) => {
                (position.z - z).atan2(position.x - x)
                    + (random_unit * 2.0 - 1.0) * std::f32::consts::PI / 8.0
            }
            None => random_unit * std::f32::consts::TAU,
        };
        let original_direction = (angle.cos(), angle.sin());
        // The named script override changes the fall direction, but C++ keeps
        // the pre-override angle for the delay-burst position.
        let direction = override_direction.or(Some(original_direction));
        let mut burst = glam::Vec3::new(
            position.x + radius * original_direction.0,
            0.0,
            position.z + radius * original_direction.1,
        );
        let _ = obj;
        burst.y = self.terrain_ground_height_at(burst).unwrap_or(0.0);
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();
        let prepared = self.objects.get_mut(&id).is_some_and(|object| {
            object.prepare_structure_topple_with_direction(
                frame,
                attacker_pos,
                direction,
                delay,
                Some(burst),
                self.weapon_definitions.as_ref(),
                &mut self.session_view.client_random,
            )
        });
        if prepared {
            self.dispatch_owned_structure_topple_fx_with_effects(id, presentation_effects);
            let frame = self.frame;
            if let Some(data) = self
                .objects
                .get_mut(&id)
                .and_then(|object| object.structure_topple_data.as_mut())
            {
                data.finish_start_fx_dispatch(frame, &mut self.session_view.client_random);
            }
        }
        prepared
    }
}

#[cfg(test)]
mod fire_death_attribution_tests {
    use super::*;
    use glam::Vec3;

    fn attribution_world() -> GameLogic {
        let source = "Object LauncherWitness\nKindOf = VEHICLE SCORE\nIsTrainable = Yes\nBody = ActiveBody LauncherBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject NapalmBomb\nKindOf = PROJECTILE\nBody = ActiveBody BombBody\nMaxHealth = 10\nInitialHealth = 10\nEnd\nBehavior = DumbProjectileBehavior Flight\nEnd\nEnd\nObject VictimWitness\nKindOf = VEHICLE SCORE\nBuildCost = 500\nExperienceValue = 25 25 25 25\nSkillPointValue = 25 25 25 25\nBody = ActiveBody VictimBody\nMaxHealth = 2\nInitialHealth = 2\nEnd\nEnd\n";
        let mut world = GameLogic::new();
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "fire-attribution.ini".into(),
                    source.into(),
                )])
                .unwrap(),
            )
            .unwrap();
        for (id, team, alliance) in [(0, Team::USA, 1), (2, Team::GLA, 2)] {
            let mut player = Player::new(id, team, &format!("Owner{id}"), id == 0);
            player.alliance_team = alliance;
            world.add_player(player);
        }
        for template in world.get_templates_mut().values_mut() {
            if template.name.eq_ignore_ascii_case("NapalmBomb") {
                template.native_die_declarations = None;
            }
        }
        world.frame = 10;
        world
    }

    #[test]
    fn projectile_death_weapon_kill_experience_belongs_to_launcher_not_bomb() {
        let mut world = attribution_world();
        let launcher = world
            .create_object_for_player("LauncherWitness", 0, Vec3::new(-100.0, 0.0, 0.0))
            .unwrap();
        let bomb = world
            .create_object_for_player("NapalmBomb", 0, Vec3::ZERO)
            .unwrap();
        let victim = world
            .create_object_for_player("VictimWitness", 2, Vec3::ZERO)
            .unwrap();
        for id in [launcher, bomb, victim] {
            let object = world.host_object_mut(id).unwrap();
            object.status.under_construction = false;
            object.construction_percent = 1.0;
        }
        world.host_object_mut(bomb).unwrap().producer_id = Some(launcher);

        world
            .apply_fire_weapon_when_dead_with_effects(
                bomb,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
            .unwrap();

        assert!(!world.host_object(victim).unwrap().is_alive());
        assert_eq!(world.host_object(launcher).unwrap().experience.current, 25.0);
        assert_eq!(world.host_object(bomb).unwrap().experience.current, 0.0);
        assert_eq!(world.players[&0].statistics.units_destroyed(), 1);
        assert_eq!(world.players[&2].statistics.units_lost(), 1);
    }

    #[test]
    fn projectile_death_weapon_without_launcher_has_no_damage_source() {
        let mut world = attribution_world();
        let bomb = world
            .create_object_for_player("NapalmBomb", 0, Vec3::ZERO)
            .unwrap();
        let victim = world
            .create_object_for_player("VictimWitness", 2, Vec3::ZERO)
            .unwrap();
        for id in [bomb, victim] {
            let object = world.host_object_mut(id).unwrap();
            object.status.under_construction = false;
            object.construction_percent = 1.0;
        }

        world
            .apply_fire_weapon_when_dead_with_effects(
                bomb,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
            .unwrap();

        assert!(!world.host_object(victim).unwrap().is_alive());
        assert_eq!(world.players[&0].statistics.units_destroyed(), 0);
        assert_eq!(world.players[&2].statistics.units_lost(), 0);
        assert_eq!(world.host_object(bomb).unwrap().experience.current, 0.0);
    }
}
