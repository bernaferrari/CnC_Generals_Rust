/// Host adapter for the sim-owned booby-trap decision chain. The adapter only
/// exposes world facts and executes the selected charge's StickyBomb effects;
/// scan filtering, nearest ordering, module admission, and ally suppression are
/// owned by `generals_sim::object_death`.
struct OwnedObjectDeathBoobyTrapHost<'a, 'e, 'x> {
    world: &'a mut GameLogic,
    structure_pos: Vec3,
    via_capture: bool,
    via_death: bool,
    effects: &'e mut crate::game_logic::ScriptPresentationEffects<'x>,
}

impl generals_sim::object_death::ObjectDeathBoobyTrapHost
    for OwnedObjectDeathBoobyTrapHost<'_, '_, '_>
{
    fn booby_trap_target_facts(
        &mut self,
        target_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<generals_sim::object_death::ObjectDeathBoobyTrapTargetFacts> {
        let target = self.world.objects.get(&ObjectId(target_id))?;
        Some(
            generals_sim::object_death::ObjectDeathBoobyTrapTargetFacts {
                trapped: target.status.booby_trapped,
                bounding_circle_radius: target.geometry_info().bounding_circle_radius(),
                off_map: crate::game_logic::host_deliver_payload::is_off_map_residual(
                    target.get_position(),
                    self.world.world_min.x,
                    self.world.world_min.z,
                    self.world.world_max.x,
                    self.world.world_max.z,
                ),
            },
        )
    }

    fn booby_trap_scan_candidates(
        &mut self,
        target_id: generals_game_domain::primitives::ObjectID,
        scan_radius: f32,
    ) -> Vec<generals_sim::object_death::ObjectDeathBoobyTrapCandidate> {
        let Some(target_pos) = self
            .world
            .objects
            .get(&ObjectId(target_id))
            .map(|target| target.get_position())
        else {
            return Vec::new();
        };
        let ids = self.world.partition_manager.ids_in_radius_iterator_order(
            target_pos.x,
            target_pos.z,
            scan_radius,
            |_| true,
        );
        ids.into_iter()
            .filter_map(|raw_id| {
                let object_id = ObjectId(raw_id);
                let object = self.world.objects.get(&object_id)?;
                let position = object.get_position();
                Some(generals_sim::object_death::ObjectDeathBoobyTrapCandidate {
                    object_id: raw_id,
                    producer_id: object.producer_id.map(|id| id.0),
                    is_booby_trap: object.is_kind_of(KindOf::BoobyTrap),
                    has_sticky_bomb_update: self
                        .world
                        .booby_trap_detonation_data(&object.template_name)
                        .is_some(),
                    off_map: crate::game_logic::host_deliver_payload::is_off_map_residual(
                        position,
                        self.world.world_min.x,
                        self.world.world_min.z,
                        self.world.world_max.x,
                        self.world.world_max.z,
                    ),
                    distance: (position.x - target_pos.x).hypot(position.z - target_pos.z),
                })
            })
            .collect()
    }

    fn booby_trap_trigger_relationship(
        &mut self,
        charge_id: generals_game_domain::primitives::ObjectID,
        trigger_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<game_engine::common::game_common::Relationship> {
        let charge_owner = self
            .world
            .objects
            .get(&ObjectId(charge_id))?
            .owner_player_id;
        let trigger = self.world.objects.get(&ObjectId(trigger_id))?;
        let trigger_team_name = if trigger.team_instance_name.is_empty() {
            self.world
                .default_host_team_instance_name(trigger.owner_player_id, trigger.team)
        } else {
            trigger.team_instance_name.clone()
        };
        Some(GameLogic::object_relationship_from_owner_to_team_identity(
            &self.world.team_factory,
            &self.world.players,
            charge_owner,
            trigger.owner_player_id,
            trigger.team_instance_id,
            &trigger_team_name,
        ))
    }

    fn detonate_booby_trap_charge(
        &mut self,
        target_id: generals_game_domain::primitives::ObjectID,
        charge_id: generals_game_domain::primitives::ObjectID,
    ) -> generals_sim::GameLogicResult<u32> {
        self.world.execute_selected_booby_trap_detonation(
            ObjectId(target_id),
            self.structure_pos,
            ObjectId(charge_id),
            self.via_capture,
            self.via_death,
            self.effects,
        )
    }
}

impl GameLogic {
    // -----------------------------------------------------------------------
    // GLA Rebel BoobyTrap residual
    // Fail-closed: not full StickyBombUpdate SpecialObject / MaxSpecialObjects matrix.
    // -----------------------------------------------------------------------

    /// Host BoobyTrap residual registry.
    pub fn booby_trap_residual(
        &self,
    ) -> &generals_sim::combat::booby_trap::BoobyTrapRegistry {
        &self.booby_trap
    }

    /// C++ StickyBombUpdate::xfer + Object status BOOBY_TRAPPED.
    /// Live WorldSnapshot has no nested booby field; restore the host registry
    /// and SpecialObject spawn counter after objects exist.
    pub fn restore_booby_traps(
        &mut self,
        registry: generals_sim::combat::booby_trap::BoobyTrapRegistry,
    ) {
        self.booby_trap = registry;
    }

    pub fn booby_trap_objects_spawned(&self) -> u32 {
        self.booby_trap.spawned_count()
    }

    /// C++ SpecialObject BoobyTrap ThingFactory residual.
    pub fn spawn_booby_trap_special_object(
        &mut self,
        planter_id: ObjectId,
        team: Team,
        structure_id: ObjectId,
    ) -> Option<ObjectId> {
        self.spawn_booby_trap_special_object_with_effects(
            planter_id,
            team,
            structure_id,
            StickyBombInitPosition::Target,
            &mut Default::default(),
        )
    }

    fn booby_trap_template_has_sticky_bomb_update(&self, template_name: &str) -> bool {

        self.receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(template_name))
            .is_some_and(|template| {
                template.behavior_modules().iter().any(|module| {
                    module
                        .name
                        .as_str()
                        .eq_ignore_ascii_case("StickyBombUpdate")
                        && module.data.is::<gamelogic::object::behavior::StickyBombUpdateModuleData>()
                })
            })
    }

    fn booby_trap_detonation_data(
        &self,
        template_name: &str,
    ) -> Option<(
        Option<std::sync::Arc<generals_sim::weapon::WeaponDefinition>>,
        Option<String>,
        Option<gamelogic::effects::FXList>,
    )> {

        self.receiving_module_content
            .as_ref()?
            .admitted_template(template_name)?
            .behavior_modules()
            .iter()
            .find_map(|module| {
                if !module
                    .name
                    .as_str()
                    .eq_ignore_ascii_case("StickyBombUpdate")
                {
                    return None;
                }
                let guard = module.data.read();
                let data = guard.downcast_ref::<gamelogic::object::behavior::StickyBombUpdateModuleData>()?;
                Some((
                    data.geometry_based_damage_weapon_template.as_ref().map(|rule| rule.shared_definition()),
                    data.geometry_based_damage_weapon_name.clone(),
                    data.geometry_based_damage_fx.clone(),
                ))
            })
    }

    /// C++ `GeometryInfo::makeRandomOffsetOnPerimeter` plus the script's
    /// transform into the target's world space. Called only after the charge
    /// factory callbacks, matching ScriptActions.cpp's creation-before-sample
    /// order.
    pub(crate) fn booby_trap_script_perimeter_position(
        &mut self,
        target_id: ObjectId,
    ) -> Option<glam::Vec3> {
        use crate::game_logic::HostGeometryType;

        let geometry = *self.objects.get(&target_id)?.geometry_info();
        let (local_x, local_z) = match geometry.geom_type {
            HostGeometryType::Sphere | HostGeometryType::Cylinder => (0.0, 0.0),
            HostGeometryType::Box => {
                if self.logic_random.next_real(0.0, 1.0) < 0.5 {
                    let x = self
                        .logic_random
                        .next_real(-geometry.major_radius, geometry.major_radius);
                    let z = if self.logic_random.next_real(0.0, 1.0) < 0.5 {
                        -geometry.minor_radius
                    } else {
                        geometry.minor_radius
                    };
                    (x, z)
                } else {
                    let z = self
                        .logic_random
                        .next_real(-geometry.minor_radius, geometry.minor_radius);
                    let x = if self.logic_random.next_real(0.0, 1.0) < 0.5 {
                        -geometry.major_radius
                    } else {
                        geometry.major_radius
                    };
                    (x, z)
                }
            }
        };
        // C++ ScriptActions reads the current complete transform after
        // sampling the local perimeter point. Host coordinates are Y-up.
        let transform = self.objects.get(&target_id)?.get_transform_matrix();
        Some(transform.transform_point3(glam::Vec3::new(local_x, 0.0, local_z)))
    }

    /// C++ ScriptActions.cpp:3629-3693 creates the requested authored template
    /// in the target's exact Team before checking for StickyBombUpdate. If the
    /// module is absent, the newly created object remains in the world.
    pub(crate) fn create_script_sticky_bomb_with_effects(
        &mut self,
        template_name: &str,
        target_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        use crate::game_logic::KindOf;

        let (target_birth, team, owner_player_id, team_name, team_id, radius) = {
            let Some(target) = self.objects.get(&target_id) else {
                return Ok(None);
            };
            (
                std::sync::Arc::downgrade(&target.visual_draw_identity_token),
                target.team,
                target
                    .owner_player_id
                    .and_then(|_| self.player_owner_for_host_object(target)),
                target.team_instance_name.clone(),
                match target.team_instance_id {
                    Some(team_id) => team_id,
                    None => return Ok(None),
                },
                target.geometry_info().bounding_circle_radius(),
            )
        };
        if template_name.trim().is_empty() || team_name.is_empty() {
            return Ok(None);
        }

        let creation = self.create_object_for_exact_team_with_birth_checked(
            template_name,
            team,
            owner_player_id,
            &team_name,
            team_id,
            glam::Vec3::ZERO,
            interpreter,
            effects,
        );
        let (charge_id, charge_birth) = match creation {
            Ok(Some(receipt)) => receipt,
            Ok(None) => return Ok(None),
            Err(error) => {
                if let Some((created_id, created_birth)) = error.committed {
                    if self.spawn_identity_matches(created_id, created_birth.0, created_birth.1) {
                        self.destroy_object_with_effects(created_id, effects)?;
                    }
                }
                log::error!(
                    "Failed to create scripted StickyBomb template: {}",
                    error.error
                );
                return Err(error.error);
            }
        };

        // The native constructor callbacks run before this test, matching
        // `newObject` followed by `findUpdateModule`. Do not destroy a normal
        // created object when it simply has no StickyBombUpdate behavior.
        if !self.spawn_identity_matches(charge_id, charge_birth.0, charge_birth.1) {
            return Ok(None);
        }
        if !self.booby_trap_template_has_sticky_bomb_update(template_name) {
            return Ok(Some(charge_id));
        }

        // C++ keeps the raw target Object pointer through factory callbacks.
        // Rust continues only if this is still the same receiving object.
        if !self.object_birth_matches(target_id, &target_birth) {
            return Ok(Some(charge_id));
        }
        let Some(position) = self.booby_trap_script_perimeter_position(target_id) else {
            return Ok(Some(charge_id));
        };
        let position = glam::Vec3::new(
            position.x,
            self.terrain_ground_height_at(glam::Vec3::new(position.x, 0.0, position.z))
                .unwrap_or(0.0),
            position.z,
        );

        if let Some(charge) = self.objects.get_mut(&charge_id) {
            charge.booby_trap_special = true;
            charge.booby_trap_attached_to = Some(target_id);
            charge.producer_id = Some(target_id);
        } else {
            return Ok(Some(charge_id));
        }
        if !self.object_birth_matches(target_id, &target_birth)
            || !self.spawn_identity_matches(charge_id, charge_birth.0, charge_birth.1)
        {
            return Ok(Some(charge_id));
        }
        self.set_owned_object_position_with_effects(charge_id, position, self.frame, effects);
        if !self.object_birth_matches(target_id, &target_birth)
            || !self.spawn_identity_matches(charge_id, charge_birth.0, charge_birth.1)
        {
            return Ok(Some(charge_id));
        }

        let charge_is_booby_trap = self
            .objects
            .get(&charge_id)
            .is_some_and(|charge| charge.is_kind_of(KindOf::BoobyTrap));
        if charge_is_booby_trap {
            if let Some(target) = self.objects.get_mut(&target_id) {
                target.set_status_booby_trapped(true);
            }
            let frame = self.frame;
            let _ =
                self.booby_trap
                    .install(target_id, target_id, team, frame, radius, Some(charge_id));
        }
        self.queue_resolved_per_unit_sound(
            charge_id,
            crate::game_logic::host_mines::STICKY_BOMB_CREATED_AUDIO,
            false,
            true,
            None,
            155,
        );
        Ok(Some(charge_id))
    }

    pub(crate) fn spawn_booby_trap_special_object_with_effects(
        &mut self,
        planter_id: ObjectId,
        team: Team,
        structure_id: ObjectId,
        position_request: StickyBombInitPosition,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.spawn_booby_trap_special_object_with_owner_effects(
            planter_id,
            team,
            structure_id,
            position_request,
            Some(planter_id),
            effects,
        )
    }

    /// `xp_sink` is set only by SpecialAbilityUpdate::createSpecialObject.
    /// ScriptActions::newObject(target->getTeam()) uses the target's Team but
    /// does not assign an experience sink.
    pub(crate) fn spawn_booby_trap_special_object_with_owner_effects(
        &mut self,
        planter_id: ObjectId,
        team: Team,
        structure_id: ObjectId,
        position_request: StickyBombInitPosition,
        xp_sink: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::KindOf;
        use crate::game_logic::host_booby_trap::BOOBY_TRAP_OBJECT;

        // C++ SpecialAbilityUpdate refuses to plant when the charge template
        // lacks its required StickyBombUpdate module.
        let offset_z = self
            .receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(BOOBY_TRAP_OBJECT))
            .and_then(|template| {
                template.behavior_modules().iter().find_map(|module| {
                    (module
                        .name
                        .as_str()
                        .eq_ignore_ascii_case("StickyBombUpdate"))
                    .then(|| {
                        module.data.read()
                            .downcast_ref::<gamelogic::object::behavior::StickyBombUpdateModuleData>()
                            .map(|data| data.offset_z)
                    })
                    .flatten()
                })
            });
        let Some(offset_z) = offset_z else {
            return None;
        };
        // A typed receiving module definition is insufficient if the host
        // object's admitted template was not installed. Do not invent a
        // competing ThingTemplate here.
        let Some(charge_template) = self.templates.get(BOOBY_TRAP_OBJECT) else {
            return None;
        };
        if !charge_template.kind_of.contains(&KindOf::BoobyTrap) {
            return None;
        }
        let (target_birth, planter_birth, owner_team, owner_team_name, owner_team_id) = {
            // C++ initStickyBomb requires a live Object pointer, not an alive
            // body. Ability callers own their own alive/targeting predicates.
            let target = self.objects.get(&structure_id)?;
            let planter = self.objects.get(&planter_id)?;
            (
                std::sync::Arc::downgrade(&target.visual_draw_identity_token),
                std::sync::Arc::downgrade(&planter.visual_draw_identity_token),
                planter.team,
                planter.team_instance_name.clone(),
                planter.team_instance_id?,
            )
        };
        if owner_team != team || owner_team_name.is_empty() {
            return None;
        }
        let owner_player_id = {
            let planter = self.objects.get(&planter_id)?;
            if planter.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(planter)?)
            } else {
                None
            }
        };
        let creation = self.create_object_for_exact_team_with_birth_checked(
            BOOBY_TRAP_OBJECT,
            owner_team,
            owner_player_id,
            &owner_team_name,
            owner_team_id,
            // C++ newObject(thing, Team*) returns before callers set any pose.
            glam::Vec3::ZERO,
            None,
            effects,
        );
        let (bid, charge_birth) = match creation {
            Ok(Some(receipt)) => receipt,
            Ok(None) => return None,
            Err(error) => {
                if let Some((created_id, created_birth)) = error.committed {
                    if self.spawn_identity_matches(created_id, created_birth.0, created_birth.1) {
                        let _ = self
                            .mark_object_for_destruction_with_effects(created_id, None, effects);
                    }
                }
                log::error!("Failed to create StickyBombUpdate charge: {}", error.error);
                return None;
            }
        };
        // Native factory callbacks can synchronously move, remove, or replace
        // either participant. Continue only with the births passed to C++
        // initStickyBomb; never write status onto a replacement at the same ID.
        if !self.object_birth_matches(structure_id, &target_birth)
            || !self.object_birth_matches(planter_id, &planter_birth)
            || !self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1)
        {
            if self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1) {
                let _ = self.destroy_object_with_effects(bid, effects);
            }
            return None;
        }
        if let Some(sink) = xp_sink {
            if !self.object_birth_matches(sink, &planter_birth) {
                if self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1) {
                    let _ = self.destroy_object_with_effects(bid, effects);
                }
                return None;
            }
            // SpecialAbilityUpdate::createSpecialObject calls setPosition,
            // setOrientation, then ExperienceTracker::setExperienceSink after
            // newObject (and its factory callbacks) returns. Re-read the
            // planter between pose operations because pose callbacks can run.
            let initial_position = self.objects.get(&planter_id)?.get_position();
            if !self.set_owned_object_position_with_effects(bid, initial_position, self.frame, effects) {
                return None;
            }
            if !self.object_birth_matches(structure_id, &target_birth)
                || !self.object_birth_matches(planter_id, &planter_birth)
                || !self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1)
            {
                if self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1) {
                    let _ = self.destroy_object_with_effects(bid, effects);
                }
                return None;
            }
            let initial_orientation = self.objects.get(&planter_id)?.get_orientation();
            if let Some(charge) = self.objects.get_mut(&bid) {
                charge.set_orientation_with_partition_owner(
                    initial_orientation,
                    &mut self.partition_manager,
                );
            } else {
                return None;
            }
            if !self.object_birth_matches(structure_id, &target_birth)
                || !self.object_birth_matches(planter_id, &planter_birth)
                || !self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1)
            {
                if self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1) {
                    let _ = self.destroy_object_with_effects(bid, effects);
                }
                return None;
            }
            if let Some(charge) = self.objects.get_mut(&bid) {
                charge.set_experience_sink(Some(sink));
            } else {
                return None;
            }
        }

        let (target_immobile, target_position, bomber_position) = {
            let target = self.objects.get(&structure_id)?;
            let planter = self.objects.get(&planter_id)?;
            (
                target.is_kind_of(KindOf::Immobile),
                target.get_position(),
                planter.get_position(),
            )
        };
        let mut position = match position_request {
            StickyBombInitPosition::Specific(position) => position,
            StickyBombInitPosition::ScriptPerimeter => {
                // The named script's factory callbacks have now run. Resolve
                // geometry, transform and RNG from the receiving target's
                // current state, as ScriptActions.cpp does after newObject.
                let Some(position) = self.booby_trap_script_perimeter_position(structure_id) else {
                    if self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1) {
                        let _ = self.destroy_object_with_effects(bid, effects);
                    }
                    return None;
                };
                position
            }
            StickyBombInitPosition::Target if target_immobile => {
                // StickyBombUpdate::initStickyBomb uses the bomber's current pose
                // for an immobile target, then snaps that point to the terrain.
                bomber_position
            }
            StickyBombInitPosition::Target => {
                let mut position = target_position;
                position.y += offset_z;
                position
            }
        };
        if !matches!(position_request, StickyBombInitPosition::Target) || target_immobile {
            position.y = self
                .terrain_ground_height_at(glam::Vec3::new(position.x, 0.0, position.z))
                .unwrap_or(0.0);
        }

        if let Some(o) = self.objects.get_mut(&bid) {
            o.booby_trap_special = true;
            o.booby_trap_attached_to = Some(structure_id);
            // StickyBombUpdate::initStickyBomb sets ProducerID to its target.
            o.producer_id = Some(structure_id);
        }
        if !self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1) {
            return None;
        }
        if !self.set_owned_object_position_with_effects(bid, position, self.frame, effects) {
            return None;
        }
        // Position callbacks can reenter too. Match C++'s order: target status
        // follows the charge move, then StickyBombCreated is admitted at the
        // resulting charge position.
        if !self.object_birth_matches(structure_id, &target_birth)
            || !self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1)
        {
            if self.spawn_identity_matches(bid, charge_birth.0, charge_birth.1) {
                let _ = self.destroy_object_with_effects(bid, effects);
            }
            return None;
        }
        if let Some(target) = self.objects.get_mut(&structure_id) {
            target.set_status_booby_trapped(true);
        }
        self.queue_resolved_per_unit_sound(
            bid,
            crate::game_logic::host_mines::STICKY_BOMB_CREATED_AUDIO,
            false,
            true,
            None,
            155,
        );
        self.booby_trap.record_spawned_object();
        Some(bid)
    }

    pub fn destroy_booby_trap_special_object(&mut self, charge_id: ObjectId) {
        self.destroy_booby_trap_special_object_with_effects(charge_id, &mut Default::default())
    }

    pub(crate) fn destroy_booby_trap_special_object_with_effects(
        &mut self,
        charge_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(o) = self.objects.get_mut(&charge_id) {
            if !o.booby_trap_special {
                return;
            }
            // Wave 751: under damage authority, do not zero host HP mid-frame
            // (dual with GW HP writeback). Project lethal via damage log + flags;
            // non-authority path keeps host HP clear.
            {
                o.internal_change_health(-o.health.current);
            }
            o.status.destroyed = true;
            o.status.effectively_dead = true;
            o.booby_trap_special = false;
            o.booby_trap_attached_to = None;
        }
        let _ = self.mark_object_for_destruction_with_effects(charge_id, None, effects);
    }

    /// C++ StickyBombUpdate residual for BoobyTrap SpecialObject.
    pub fn update_booby_trap_special_attachments(&mut self) {
        self.update_booby_trap_special_attachments_with_effects(&mut Default::default())
    }

    pub(crate) fn update_booby_trap_special_attachments_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.frame;
        let pairs: Vec<(ObjectId, ObjectId)> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.booby_trap_special {
                    o.booby_trap_attached_to.map(|s| (*id, s))
                } else {
                    None
                }
            })
            .collect();
        let mut destroy = Vec::new();
        let mut moves = Vec::new();
        for (cid, sid) in pairs {
            let Some(structure) = self.objects.get(&sid) else {
                let _ = self.booby_trap.take_plant(sid);
                destroy.push(cid);
                continue;
            };
            if !structure.is_alive() || structure.status.destroyed {
                // If C++ status was clear, its death detonation gate did not
                // consume the trap. The dying target still destroys its charge;
                // discard only the now-orphaned registry metadata here.
                let _ = self.booby_trap.take_plant(sid);
                destroy.push(cid);
                continue;
            }
            if let Some(charge) = self.objects.get(&cid) {
                moves.push((cid, self.sticky_attachment_position(charge, structure)));
            }
        }
        for (cid, pos) in moves {
            self.set_owned_object_position_with_effects(cid, pos, tree_move_frame, effects);
        }
        for cid in destroy {
            self.destroy_booby_trap_special_object_with_effects(cid, effects);
        }
    }

    /// Detonate residual BoobyTrap on structure (capture / death / special trigger).
    ///
    /// Returns units hit. Clears BOOBY_TRAPPED status and registry plant.
    pub fn detonate_booby_trap_at(
        &mut self,
        structure_id: ObjectId,
        structure_pos: Vec3,
        trigger_unit: Option<ObjectId>,
        via_capture: bool,
        via_death: bool,
    ) -> generals_sim::GameLogicResult<u32> {
        self.detonate_booby_trap_at_with_effects(
            structure_id,
            structure_pos,
            trigger_unit,
            via_capture,
            via_death,
            &mut Default::default(),
        )
    }

    pub(crate) fn detonate_booby_trap_at_with_effects(
        &mut self,
        structure_id: ObjectId,
        structure_pos: Vec3,
        trigger_unit: Option<ObjectId>,
        via_capture: bool,
        via_death: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        if !self
            .sticky_bomb_detonations_in_progress
            .insert(structure_id.0)
        {
            return Ok(0);
        }
        let hits = self.detonate_booby_trap_at_guarded(
            structure_id,
            structure_pos,
            trigger_unit,
            via_capture,
            via_death,
            effects,
        );
        self.sticky_bomb_detonations_in_progress
            .remove(&structure_id.0);
        hits
    }

    fn detonate_booby_trap_at_guarded(
        &mut self,
        structure_id: ObjectId,
        structure_pos: Vec3,
        trigger_unit: Option<ObjectId>,
        via_capture: bool,
        via_death: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        let mut host = OwnedObjectDeathBoobyTrapHost {
            world: self,
            structure_pos,
            via_capture,
            via_death,
            effects,
        };
        let outcome = generals_sim::object_death::execute_object_death_booby_trap(
            &mut host,
            structure_id.0,
            trigger_unit.map(|id| id.0),
        )?;
        Ok(outcome.hits())
    }

    /// Execute the host-side StickyBombUpdate::detonate effects after sim has
    /// admitted one exact charge. Damage, FX, status clearing, kill credit,
    /// and the charge's own death remain ordered host mutations.
    fn execute_selected_booby_trap_detonation(
        &mut self,
        structure_id: ObjectId,
        structure_pos: Vec3,
        charge_id: ObjectId,
        via_capture: bool,
        via_death: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::object::DamageHitContext;
        use crate::game_logic::thing::HostGeometryType;

        let Some((target_birth, target_pos)) = self.objects.get(&structure_id).map(|target| {
            (
                std::sync::Arc::downgrade(&target.visual_draw_identity_token),
                target.get_position(),
            )
        }) else {
            return Ok(0);
        };
        let Some((charge_birth, charge_template_name)) =
            self.objects.get(&charge_id).map(|charge| {
                (
                    std::sync::Arc::downgrade(&charge.visual_draw_identity_token),
                    charge.template_name.clone(),
                )
            })
        else {
            return Ok(0);
        };
        let Some((authored_weapon, authored_weapon_name, damage_fx)) =
            self.booby_trap_detonation_data(&charge_template_name)
        else {
            log::error!("Selected BoobyTrap charge lacks typed StickyBombUpdate data");
            return Ok(0);
        };
        // C++ INI::parseWeaponTemplate keeps the authored name; rebind it to
        // the receiving Weapon.ini catalog even if parse had no bound store.
        let authored_name = authored_weapon_name
            .or_else(|| authored_weapon.as_ref().map(|w| w.name.to_string()));
        let weapon_was_authored = authored_name.is_some();
        let weapon = authored_name.and_then(|name| match self.weapon_definitions.as_ref() {
            Some(catalog) => catalog.get(&name.to_ascii_lowercase()).cloned(),
            None => authored_weapon.clone(),
        });
        if weapon_was_authored && weapon.is_none() {
            log::error!("Selected StickyBombUpdate weapon is missing from receiving Weapon.ini");
            return Ok(0);
        }
        if !self.object_birth_matches(structure_id, &target_birth)
            || !self.object_birth_matches(charge_id, &charge_birth)
        {
            return Ok(0);
        }

        let mut hits = 0u32;
        let Some(weapon) = weapon else {
            // C++ with no GeometryBasedDamageWeapon skips the blast block, then
            // still clears BOOBY_TRAPPED and kills the StickyBomb object.
            self.finish_booby_trap_detonation(
                structure_id,
                &target_birth,
                charge_id,
                &charge_birth,
                0,
                via_capture,
                via_death,
                structure_pos,
                None,
                0.0,
                effects,
            )?;
            return Ok(0);
        };
        let target_geometry = self
            .objects
            .get(&structure_id)
            .map(|target| *target.geometry_info())
            .unwrap_or_default();
        let bounding_circle = target_geometry.bounding_circle_radius();
        let primary_damage = weapon.primary_damage;
        let secondary_damage = weapon.secondary_damage;
        let primary_range = weapon.primary_damage_radius + bounding_circle;
        let secondary_range = weapon.secondary_damage_radius + bounding_circle;
        let max_radius = primary_range.max(secondary_range);
        let primary_range_sqr = primary_range * primary_range;
        let damage_type = DamageType::from_store(weapon.damage_type);
        let death_type =
            crate::game_logic::host_usa_pilot::HostDeathType::from_store(weapon.death_type);
        let damage_context = {
            let Some(charge) = self.objects.get(&charge_id) else {
                return Ok(0);
            };
            DamageHitContext::new_selected(Some(charge), None, damage_type, Some(weapon.as_ref()))
        };
        let victim_ids = self.partition_manager.ids_in_radius_iterator_order(
            target_pos.x,
            target_pos.z,
            max_radius,
            |_| true,
        );
        let mut victims = Vec::new();
        for raw_id in victim_ids {
            let id = ObjectId(raw_id);
            let Some(victim) = self.objects.get(&id) else {
                continue;
            };
            let geometry = *victim.geometry_info();
            let center_offset = match geometry.geom_type {
                HostGeometryType::Sphere => 0.0,
                HostGeometryType::Cylinder | HostGeometryType::Box => geometry.height * 0.5,
            };
            let position = victim.get_position();
            let dx = position.x - target_pos.x;
            // C++ Geometry::getZDeltaToCenter is height. Main maps C++ height
            // Z to host Vec3 Y; host Z is the ground-plane depth axis.
            let dy = position.y + center_offset - target_pos.y;
            let dz = position.z - target_pos.z;
            let center_distance = (dx * dx + dy * dy + dz * dz).sqrt();
            let boundary_distance = (center_distance - geometry.bounding_sphere_radius()).max(0.0);
            if boundary_distance <= max_radius {
                victims.push((
                    boundary_distance * boundary_distance,
                    id,
                    std::sync::Arc::downgrade(&victim.visual_draw_identity_token),
                ));
            }
        }
        // StickyBombUpdate calls iterateObjectsInRange with its default
        // ITER_FASTEST ordering. Preserve the receiving partition traversal;
        // numeric boundary distance selects damage radius only.
        for (distance_sqr, victim_id, victim_birth) in victims {
            if !self.object_birth_matches(structure_id, &target_birth)
                || !self.object_birth_matches(charge_id, &charge_birth)
            {
                return Ok(hits);
            }
            if !self.object_birth_matches(victim_id, &victim_birth) {
                continue;
            }
            let amount = if distance_sqr <= primary_range_sqr {
                primary_damage
            } else {
                secondary_damage
            };
            let result = self.apply_owned_damage_with_effects(
                victim_id,
                amount,
                Some(charge_id),
                damage_type,
                death_type,
                None,
                &damage_context,
                effects,
            )?;
            if result.as_ref().is_some_and(|result| result.destroyed()) {
                hits = hits.saturating_add(1);
            }
            // Damage callbacks can recursively trigger this target; the
            // per-target guard blocks reentry until the original ordered pass
            // completes. Birth checks also prevent operating on replacements.
            if !self.object_birth_matches(structure_id, &target_birth)
                || !self.object_birth_matches(charge_id, &charge_birth)
            {
                return Ok(hits);
            }
        }
        let fx_position = self
            .objects
            .get(&structure_id)
            .filter(|_| self.object_birth_matches(structure_id, &target_birth))
            .map(|target| target.get_position())
            .unwrap_or(target_pos);
        self.finish_booby_trap_detonation(
            structure_id,
            &target_birth,
            charge_id,
            &charge_birth,
            hits,
            via_capture,
            via_death,
            fx_position,
            damage_fx,
            secondary_range,
            effects,
        )?;
        Ok(hits)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_booby_trap_detonation(
        &mut self,
        structure_id: ObjectId,
        target_birth: &std::sync::Weak<()>,
        charge_id: ObjectId,
        charge_birth: &std::sync::Weak<()>,
        hits: u32,
        via_capture: bool,
        via_death: bool,
        fx_position: Vec3,
        damage_fx: Option<gamelogic::effects::FXList>,
        secondary_range: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(fx) = damage_fx {
            let dispatched = self.dispatch_fx_list_at_host_position_oriented_with_effects(
                fx.name(),
                fx_position,
                None,
                0.0,
                secondary_range,
                None,
                effects,
            );
            if !dispatched {
                log::warn!(
                    "Receiving StickyBombUpdate FXList '{}' had no executable FX",
                    fx.name()
                );
            }
        }
        if !self.object_birth_matches(structure_id, target_birth)
            || !self.object_birth_matches(charge_id, charge_birth)
        {
            return Ok(());
        }
        // StickyBombUpdate clears status after damage and FX, then kills the
        // charge. Registry state is discarded afterward as metadata only.
        if let Some(target) = self.objects.get_mut(&structure_id) {
            target.set_status_booby_trapped(false);
        }
        if self.object_birth_matches(charge_id, charge_birth) {
            // StickyBombUpdate::detonate calls Object::kill(), which enters
            // the receiving Body and its synchronous authored Die callbacks.
            // The charge need not have originated in the host's trap registry.
            let _ = self.apply_owned_kill_with_effects(
                charge_id,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                effects,
            )?;
            if self.object_birth_matches(charge_id, charge_birth) {
                if let Some(charge) = self.objects.get_mut(&charge_id) {
                    charge.booby_trap_special = false;
                    charge.booby_trap_attached_to = None;
                }
            }
        }
        self.booby_trap.forget_structure(structure_id);
        self.booby_trap
            .record_detonation(hits, via_capture, via_death);
        Ok(())
    }
}
