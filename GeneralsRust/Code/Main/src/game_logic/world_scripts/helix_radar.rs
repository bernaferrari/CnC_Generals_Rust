//! Host scripts `impl GameLogic` — `helix_radar`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! nuclear tanks / booby trap / helix napalm / steal cash / radar / spy
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) enum StickyBombInitPosition {
    Target,
    Specific(glam::Vec3),
    ScriptPerimeter,
}

/// C++ `ActionManager.cpp:1652-1672` `SPECIAL_CASH_HACK`.
fn is_legal_superweapon_cash_hack_victim(victim: &Object, caster_team: Option<Team>) -> bool {
    use crate::game_logic::host_hero_abilities::is_cash_hack_target;
    if !victim.is_alive() {
        return false;
    }
    if !victim.is_kind_of(KindOf::Structure) {
        return false;
    }
    let Some(caster_team) = caster_team else {
        return false;
    };
    // C++ relationship ENEMIES — same-team / Neutral are not enemies.
    if victim.team == caster_team || victim.team == Team::Neutral || caster_team == Team::Neutral {
        return false;
    }
    if !victim.thing().template.capturable || victim.thing().template.immune_to_capture {
        return false;
    }
    if victim.rebuild_hole.present {
        return false;
    }
    if victim.status.under_construction
        || victim.construction_percent + 0.001 < 1.0
        || victim.status.sold
    {
        return false;
    }
    is_cash_hack_target(
        &victim.template_name,
        victim.is_kind_of(KindOf::SupplyCenter),
        victim.is_kind_of(KindOf::FSSupplyCenter),
        victim.is_kind_of(KindOf::FSBlackMarket),
        victim.is_kind_of(KindOf::FSSupplyDropzone),
    )
}

/// C++ `Object::look` lookingMask: controller `getRelationship(current->defaultTeam) == ALLIES`.
/// FFA same-faction enemies do not share RadarVanScan / SpySat ping disks.
fn looker_mask_for_controller(
    players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
    controller_id: u32,
) -> u32 {
    use game_engine::common::game_common::Relationship;
    let mut mask = 0u32;
    for &pid in players.keys() {
        if GameLogic::player_relationship_from_map(players, controller_id, pid)
            == Relationship::Allies
        {
            mask |= 1u32 << pid.min(31);
        }
    }
    if mask == 0 {
        mask = 1u32 << controller_id.min(31);
    }
    mask
}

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
    // China Nuclear Tanks residual (death blast + radiation + speed)
    // Fail-closed: not full FireWeaponWhenDead exclusive / Nuclear*Locomotor matrix.
    // -----------------------------------------------------------------------

    /// Host Nuclear Tanks residual registry.
    pub fn nuclear_tanks(
        &self,
    ) -> &crate::game_logic::host_nuclear_tanks::HostNuclearTanksRegistry {
        &self.nuclear_tanks
    }

    /// Apply residual NuclearTankDeathWeapon dual-radius blast + SmallRadiationField.
    pub fn apply_nuclear_tanks_death_detonation_at(
        &mut self,
        tank_id: ObjectId,
        tank_team: Team,
        tank_pos: Vec3,
        nuke_general: bool,
    ) -> generals_sim::GameLogicResult<bool> {
        self.apply_nuclear_tanks_death_detonation_at_with_effects(
            tank_id,
            tank_team,
            tank_pos,
            nuke_general,
            &mut Default::default(),
        )
    }

    pub(crate) fn apply_nuclear_tanks_death_detonation_at_with_effects(
        &mut self,
        tank_id: ObjectId,
        tank_team: Team,
        tank_pos: Vec3,
        nuke_general: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_nuclear_tanks::{
            NUCLEAR_TANK_DAMAGE_TYPE, NUCLEAR_TANK_DEATH_AUDIO, NUCLEAR_TANK_DEATH_TYPE,
            SMALL_RADIATION_AUDIO, is_legal_nuclear_death_target, nuclear_tank_death_damage_at,
            nuclear_tank_death_splash_radius,
        };

        let max_radius = nuclear_tank_death_splash_radius(nuke_general);
        let mut blast_hits = 0u32;
        let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
        let victim_ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        for vid in victim_ids {
            if vid == tank_id {
                continue;
            }
            let Some(victim) = self.objects.get(&vid) else {
                continue;
            };
            let combat_kind = victim.is_kind_of(KindOf::Attackable)
                || victim.is_kind_of(KindOf::Structure)
                || victim.is_kind_of(KindOf::Infantry)
                || victim.is_kind_of(KindOf::Vehicle)
                || victim.is_kind_of(KindOf::Aircraft);
            if !is_legal_nuclear_death_target(
                victim.is_alive(),
                false,
                victim.status.under_construction,
                combat_kind,
            ) {
                continue;
            }
            let vpos = victim.get_position();
            let dist = {
                let dx = vpos.x - tank_pos.x;
                let dz = vpos.z - tank_pos.z;
                (dx * dx + dz * dz).sqrt()
            };
            if dist > max_radius {
                continue;
            }
            let dmg = nuclear_tank_death_damage_at(dist, nuke_general);
            if dmg <= 0.0 {
                continue;
            }
            if let Some(victim) = self.objects.get_mut(&vid) {
                blast_hits = blast_hits.saturating_add(1);
                if {
                    let owned_victim_id = victim.id;
                    let owned_damage_type =
                        crate::game_logic::armor::damage_type_from_legacy_name(
                            NUCLEAR_TANK_DAMAGE_TYPE,
                        );
                    self.apply_residual_damage_owned_with_effects(
                        owned_victim_id,
                        dmg,
                        Some(tank_id),
                        owned_damage_type,
                        crate::game_logic::armor::death_type_from_legacy_name(
                            NUCLEAR_TANK_DEATH_TYPE,
                        ),
                        None,
                        effects,
                    )?
                } {
                    destroy_ids.push((vid, tank_team));
                }
            }
        }

        self.nuclear_tanks
            .record_death_detonation(blast_hits, nuke_general);
        let _ = self
            .nuclear_tanks
            .spawn_radiation_zone(tank_id, tank_team, tank_pos, self.frame);

        self.queue_audio_event(
            AudioEventRequest::new(NUCLEAR_TANK_DEATH_AUDIO)
                .with_object(tank_id)
                .with_position(tank_pos)
                .with_priority(190),
        );
        self.queue_audio_event(
            AudioEventRequest::new(SMALL_RADIATION_AUDIO)
                .with_position(tank_pos)
                .with_priority(140),
        );
        let _ = self.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            tank_pos,
            self.frame,
            Some(tank_id),
            None,
        );

        for (vid, killer) in destroy_ids {
            let _ = self.mark_object_for_destruction_with_effects(vid, Some(killer), effects);
        }
        Ok(true)
    }

    /// Advance Nuclear Tanks SmallRadiationField residual zones.
    pub(in super::super) fn update_nuclear_tanks_radiation_zones(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_nuclear_tanks_radiation_zones_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_nuclear_tanks_radiation_zones_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.nuclear_tanks.active_zones().is_empty() {
            return Ok(());
        }
        {
            use crate::game_logic::host_nuclear_tanks::{
                SMALL_RADIATION_FIELD_MAX_HEALTH, SMALL_RADIATION_FIELD_OBJECT,
            };
            use crate::game_logic::world_objects::contamination_field_objects::ContaminationFieldObjectKind;

            let pending: Vec<(u32, ObjectId, Team, Vec3, u32)> = self
                .nuclear_tanks
                .active_zones()
                .iter()
                .filter(|zone| zone.object_id.is_none())
                .map(|zone| {
                    (
                        zone.id,
                        zone.source_object,
                        zone.source_team,
                        zone.position,
                        zone.expires_frame,
                    )
                })
                .collect();
            for (zone_id, source, team, position, expires_frame) in pending {
                if let Some(object_id) = self.spawn_contamination_field_object_with_effects(
                    ContaminationFieldObjectKind::Radiation,
                    SMALL_RADIATION_FIELD_OBJECT,
                    team,
                    position,
                    source,
                    expires_frame,
                    SMALL_RADIATION_FIELD_MAX_HEALTH,
                    effects,
                ) {
                    self.nuclear_tanks
                        .bind_radiation_object(zone_id, object_id);
                }
            }
        }
        let object_positions: Vec<(ObjectId, Vec3, Team, bool, f32, f32, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| {
                (
                    *id,
                    obj.get_position(),
                    obj.team,
                    obj.is_alive(),
                    obj.geometry_info().center_height(),
                    obj.geometry_info().bounding_sphere_radius(),
                    obj.is_significantly_above_terrain(),
                )
            })
            .collect();
        let plans = self
            .nuclear_tanks
            .plan_due_ticks_with_geometry(self.frame, &object_positions);
        let frame = self.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            for hit in &plan.hits {
                let Some(killed) = self.apply_owned_radiation_field_tick(
                    hit.target_id,
                    hit.damage,
                    plan.source_object,
                    plan.source_team,
                    effects,
                )? else {
                    continue;
                };
                total_damage += hit.damage;
                applications += 1;
                destroyed += u32::from(killed);
            }

            self.nuclear_tanks.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.nuclear_tanks.prune_expired(frame);
        Ok(())
    }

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

    // -----------------------------------------------------------------------
    // China Helix NapalmBomb special ability residual
    // Fail-closed: not full SpecialObject fall / Firestorm expand animation.
    // -----------------------------------------------------------------------

    /// Host Helix Napalm residual registry.
    /// C++ HistoricBonus → FirestormSmallCreationWeapon residual drain.
    pub(in super::super) fn drain_historic_bonus_firestorms(&mut self) {
        let pending = self.combat_system.take_historic_bonus_firestorms();
        for p in pending {
            // Reuse Helix firestorm DoT residual zones (same OCL FirestormSmall numbers).
            let _ = self.helix_napalm.record_drop_and_spawn_firestorm(
                p.source_id,
                p.source_team,
                p.position,
                self.frame,
                p.black_napalm,
                0,
                0.0,
            );
        }
    }

    pub fn helix_napalm(&self) -> &crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry {
        &self.helix_napalm
    }





    /// Activate Helix NapalmBomb residual at `target_position`.
    ///
    /// Retail: SpecialAbilityHelixNapalmBomb → SpecialObject NapalmBomb →
    /// HeightDie → NapalmBombWeapon blast + OCL_FirestormSmall.
    /// Requires Upgrade_HelixNapalmBomb residual unlock (TestHelix always unlocked).
    /// BlackNapalm player upgrade residual raises Firestorm tick damage.
    /// C++ SpecialObject NapalmBomb residual (Helix drop → HeightDie → FireWeaponWhenDead).
    pub fn spawn_helix_napalm_bomb_projectile(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        black_napalm: bool,
    ) -> Option<ObjectId> {
        self.spawn_helix_napalm_bomb_projectile_with_effects(
            source_id,
            from,
            aim,
            black_napalm,
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_helix_napalm_bomb_projectile_with_effects(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        black_napalm: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_height_die::HostHeightDieData;
        use crate::game_logic::host_helix_napalm::{
            NAPALM_BOMB_FALL_SPEED_PER_FRAME, NAPALM_BOMB_HEIGHT_DIE_TARGET,
            NAPALM_BOMB_MAX_HEALTH, NAPALM_BOMB_PROJECTILE,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let tpl_name = if black_napalm {
            "BlackNapalmBomb"
        } else {
            NAPALM_BOMB_PROJECTILE
        };
        if !self.templates.contains_key(tpl_name) {
            let mut t = ThingTemplate::new(tpl_name);
            t.add_kind_of(KindOf::Projectile)
                .set_health(NAPALM_BOMB_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates.insert(tpl_name.to_string(), t);
        }
        // Also seed NapalmBomb name for height_die peel when black uses alias.
        if black_napalm && !self.templates.contains_key(NAPALM_BOMB_PROJECTILE) {
            let mut t = ThingTemplate::new(NAPALM_BOMB_PROJECTILE);
            t.add_kind_of(KindOf::Projectile)
                .set_health(NAPALM_BOMB_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates.insert(NAPALM_BOMB_PROJECTILE.to_string(), t);
        }
        let team = self
            .objects
            .get(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        let source_owner_player_id = {
            let source = self.objects.get(&source_id)?;
            if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            }
        };
        // Drop slightly below the Helix so freefall residual is visible.
        let mut start = from;
        if start.y < aim.y + 20.0 {
            start.y = aim.y + 40.0;
        }
        // Bias XZ toward aim so the bomb lands near the intended drop point.
        let dir_xz = glam::Vec3::new(aim.x - start.x, 0.0, aim.z - start.z);
        let horiz = dir_xz.length();
        if horiz > 1.0 {
            start += dir_xz * (8.0 / horiz).min(1.0);
        }
        let pid = self.create_object_for_owner_or_team_with_effects(
            tpl_name,
            team,
            source_owner_player_id,
            start,
            None,
            effects,
        )?;
        if let Some(o) = self.objects.get_mut(&pid) {
            o.helix_napalm_bomb_projectile = true;
            o.note_producer(source_id);
            o.health.maximum = NAPALM_BOMB_MAX_HEALTH;
            Self::write_object_health_authority_aware(
                o,
                NAPALM_BOMB_MAX_HEALTH,
                &mut self.health_events,
            );
            // Fall velocity residual (Y-up).
            let fall_frames = ((start.y - aim.y).max(1.0) / NAPALM_BOMB_FALL_SPEED_PER_FRAME)
                .ceil()
                .max(1.0);
            let vx = (aim.x - start.x) / fall_frames;
            let vz = (aim.z - start.z) / fall_frames;
            o.movement.velocity = glam::Vec3::new(vx, -NAPALM_BOMB_FALL_SPEED_PER_FRAME, vz);
            if o.native_lifecycle.is_none() {
                o.height_die = Some(HostHeightDieData::with_target(
                    NAPALM_BOMB_HEIGHT_DIE_TARGET,
                    true,
                    self.frame,
                ));
            }
            o.ensure_height_die(self.frame);
        }
        self.helix_napalm.record_projectile_spawn();
        Some(pid)
    }

    pub fn update_helix_napalm_bomb_projectiles(&mut self) {
        self.update_helix_napalm_bomb_projectiles_with_effects(&mut Default::default());
    }
    pub fn update_helix_napalm_bomb_projectiles_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.frame;
        let flying: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.helix_napalm_bomb_projectile && o.is_alive() {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for id in flying {
            if let Some(o) = self.objects.get_mut(&id) {
                let p = o.get_position();
                let v = o.movement.velocity;
                let _ = o;
                self.set_owned_object_position_with_effects(id, p + v, tree_move_frame, effects);
            }
        }
    }

    pub fn activate_helix_napalm_bomb(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> generals_sim::GameLogicResult<Option<u32>> {
        self.activate_helix_napalm_bomb_with_effects(
            source_object,
            target_position,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_helix_napalm_bomb_with_effects(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<u32>> {
        use crate::game_logic::host_helix_napalm::{
            HELIX_FIRESTORM_AUDIO, HELIX_NAPALM_DROP_AUDIO, UPGRADE_CHINA_BLACK_NAPALM,
            UPGRADE_HELIX_NAPALM_BOMB, helix_napalm_unlocked, is_helix_napalm_caster,
        };

        let (source_team, template_name, black_napalm, unlocked) = {
            let Some(obj) = self.objects.get(&source_object) else {
                return Ok(None);
            };
            if !obj.is_alive() {
                return Ok(None);
            }
            if !is_helix_napalm_caster(&obj.template_name) {
                return Ok(None);
            }
            let has_upgrade = obj.has_upgrade_tag(UPGRADE_HELIX_NAPALM_BOMB)
                || obj.has_upgrade_tag("Upgrade_HelixNapalmBomb")
                || obj
                    .has_upgrade_tag(crate::game_logic::host_helix_napalm::UPGRADE_HELIX_NUKE_BOMB)
                || obj.has_upgrade_tag("Nuke_Upgrade_HelixNukeBomb")
                || obj.has_upgrade_tag("Upgrade_HelixNukeBomb");
            let unlocked = helix_napalm_unlocked(&obj.template_name, has_upgrade);
            if !unlocked {
                return Ok(None);
            }
            let black = obj.has_upgrade_tag(UPGRADE_CHINA_BLACK_NAPALM)
                || obj.has_upgrade_tag("Upgrade_ChinaBlackNapalm");
            (obj.team, obj.template_name.clone(), black, unlocked)
        };
        let _ = (template_name, unlocked);

        // C++ SpecialObject NapalmBomb fall residual (HeightDie → FireWeaponWhenDead + OCL firestorm).
        let from = self
            .objects
            .get(&source_object)
            .map(|o| o.get_position())
            .unwrap_or(target_position);
        let bomb_id = self.spawn_helix_napalm_bomb_projectile_with_effects(
            source_object,
            from,
            target_position,
            black_napalm,
            effects,
        );

        // Fail-closed fallback: if projectile spawn fails, keep instant blast residual.
        let (blast_hits, blast_damage) = if bomb_id.is_none() {
            use crate::game_logic::host_helix_napalm::{
                HELIX_NAPALM_SECONDARY_RADIUS, helix_napalm_blast_damage_at,
            };
            let mut blast_hits = 0u32;
            let mut blast_damage = 0.0f32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            let victim_ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
            for vid in victim_ids {
                if vid == source_object {
                    continue;
                }
                let Some(victim) = self.objects.get(&vid) else {
                    continue;
                };
                if !victim.is_alive() {
                    continue;
                }
                let vpos = victim.get_position();
                let dist = {
                    let dx = vpos.x - target_position.x;
                    let dz = vpos.z - target_position.z;
                    (dx * dx + dz * dz).sqrt()
                };
                if dist > HELIX_NAPALM_SECONDARY_RADIUS {
                    continue;
                }
                let dmg = helix_napalm_blast_damage_at(dist);
                if dmg <= 0.0 {
                    continue;
                }
                if let Some(victim) = self.objects.get_mut(&vid) {
                    blast_damage += dmg.min(victim.health.current.max(0.0));
                    blast_hits = blast_hits.saturating_add(1);
                    if {
                        let owned_victim_id = victim.id;
                        let owned_damage_type = crate::game_logic::armor::damage_type_from_legacy_name(crate::game_logic::host_helix_napalm::HELIX_NAPALM_DAMAGE_TYPE);
                        self.apply_residual_damage_owned_with_effects(owned_victim_id, dmg, Some(source_object), owned_damage_type, crate::game_logic::armor::death_type_from_legacy_name(crate::game_logic::host_helix_napalm::HELIX_NAPALM_DEATH_TYPE), None, effects)?
                    } {
                        destroy_ids.push((vid, source_team));
                    }
                }
            }
            for (vid, killer) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(vid, Some(killer), effects);
            }
            (blast_hits, blast_damage)
        } else {
            (0, 0.0)
        };

        let zone_id = self.helix_napalm.record_drop_and_spawn_firestorm(
            source_object,
            source_team,
            target_position,
            self.frame,
            black_napalm,
            blast_hits,
            blast_damage,
        );
        let _ = bomb_id;

        self.queue_audio_event(
            AudioEventRequest::new(HELIX_NAPALM_DROP_AUDIO)
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(170),
        );
        self.queue_audio_event(
            AudioEventRequest::new(HELIX_FIRESTORM_AUDIO)
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(140),
        );
        let _ = self.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            target_position,
            self.frame,
            Some(source_object),
            None,
        );

        Ok(Some(zone_id))
    }

    /// Advance Helix Napalm FirestormSmall residual zones.
    pub(in super::super) fn update_helix_napalm_firestorms(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_helix_napalm_firestorms_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_helix_napalm_firestorms_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        self.update_helix_firestorm_visuals(effects);
        let object_positions: Vec<(ObjectId, Vec3, Team, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
            .collect();

        let plans = self.helix_napalm.plan_due_ticks(frame, &object_positions);

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Flame;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                                owned_damage_type,
                            ),
                            None,
                            effects,
                        )
                    }?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            if plan.place_scorch {
                if let Some(zone) = self
                    .helix_napalm
                    .active_zones()
                    .iter()
                    .find(|z| z.id == plan.zone_id)
                {
                    let pos = zone.position;
                    let _ = self.combat_particles.spawn(
                        CombatParticleKind::DeathExplosion,
                        pos,
                        frame,
                        Some(plan.source_object),
                        None,
                    );
                }
            }

            self.helix_napalm.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.helix_napalm.prune_expired(frame);
        Ok(())
    }


    /// Transfer cash from the victim's controller to the caster's controller.
    pub(in super::super) fn steal_cash_between_players(
        &mut self,
        from_player_id: u32,
        to_player_id: u32,
        amount: u32,
    ) -> u32 {
        if amount == 0 || from_player_id == to_player_id {
            return 0;
        }
        let available = match self.players.get(&from_player_id) {
            Some(player) if player.is_alive && player.team != Team::Neutral => {
                player.resources.supplies
            }
            _ => return 0,
        };
        if !self
            .players
            .get(&to_player_id)
            .is_some_and(|player| player.is_alive && player.team != Team::Neutral)
        {
            return 0;
        }
        let stolen = amount.min(available);
        if stolen == 0 {
            return 0;
        }
        if let Some((source, economy_events)) = self.player_and_economy_events_mut(from_player_id) {
            source.apply_supply_spend_unchecked(stolen, economy_events);
        }
        if let Some((destination, economy_events)) =
            self.player_and_economy_events_mut(to_player_id)
        {
            destination.credit_supplies(stolen, economy_events);
        }
        stolen
    }

    // -----------------------------------------------------------------------
    // RadarScan / RadarVanScan FOW temporary-reveal residual
    // Fail-closed: not full OCL RadarVanPing / DynamicShroudClearingRangeUpdate.
    // -----------------------------------------------------------------------

    /// Host RadarScan residual registry (activate + honesty).
    pub fn radar_scans(&self) -> &crate::game_logic::host_radar_scan::HostRadarScanRegistry {
        &self.radar_scans
    }

    /// Activate RadarScan residual: temporary FOW reveal at `location`.
    ///
    /// Matches retail SpecialPowerRadarVanScan / RadarVanPing radius (150) and
    /// lifetime residual (10000 ms → 300 frames). Uses ShroudManager
    /// do_shroud_reveal + queue_undo_shroud_reveal so fog returns after duration.
    ///
    /// Fail-closed: not OCL object spawn / shrink curve / stealth detector.
    pub fn activate_radar_scan(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_radar_scan_with_effects(
            player_id,
            team,
            location,
            caster_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_radar_scan_with_effects(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_radar_scan::{
            HostRadarScan, RADAR_SCAN_ACTIVATE_AUDIO, RADAR_SCAN_DURATION_FRAMES, RADAR_SCAN_RADIUS,
        };
        use glam::Vec3 as Coord3D;

        // C++ Object::look: Allies via Player relationship, not faction Team.
        let player_mask = looker_mask_for_controller(&self.players, player_id);

        // ShroudManager grid axes are (x, y). Host residual gameplay uses glam
        // (x, z) as the ground plane (y = height). Feed horizontal plane into
        // shroud so temporary reveals land on FOW / PresentationFowGrid cells.
        let center = Coord3D::new(location.x, location.z, location.y);
        let radius = RADAR_SCAN_RADIUS;
        let duration = RADAR_SCAN_DURATION_FRAMES;
        let frame = self.frame;

        let fow_reveal_ok = {
            let shroud = std::sync::Arc::clone(self.world_services.shroud());
            let mut shroud_mgr = match shroud.lock() {
                Ok(mgr) => mgr,
                Err(_) => return false,
            };

            // C++ RadarVanPing: instant full VisionRange, then shrink after delay.
            // Do not queue_undo at the full radius — apply_radar_scan_dynamic_shroud
            // undoes/re-reveals as ShrinkDelay/ShrinkTime contract the disk.
            shroud_mgr.do_shroud_reveal(&center, radius, player_mask);

            let mut visible = shroud_mgr.is_position_visible(player_id.min(31), &center);
            if !visible {
                for bit in 0..32u32 {
                    if (player_mask & (1u32 << bit)) != 0
                        && shroud_mgr.is_position_visible(bit, &center)
                    {
                        visible = true;
                        break;
                    }
                }
            }
            visible
        };

        let scan_id = self.radar_scans.alloc_id();
        self.radar_scans.record_activation(HostRadarScan {
            id: scan_id,
            player_id,
            player_mask,
            location,
            radius,
            activate_frame: frame,
            expires_frame: frame.saturating_add(duration),
            caster_id,
            fow_reveal_ok,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            last_applied_radius: radius,
        });

        self.queue_audio_event(
            AudioEventRequest::new(RADAR_SCAN_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(150),
        );

        // C++ OCL SUPERWEAPON_RadarVanScan → RadarVanPing residual.
        let _ = self.spawn_radar_van_ping_with_effects(team, location, caster_id, effects);

        // Also enable radar UI residual if scripts had disabled it — scan is
        // a radar power; observability via radar_enabled honesty path.
        if !self.radar_enabled && !self.radar_forced {
            self.radar_enabled = true;
        }

        fow_reveal_ok || self.radar_scans.activations() > 0
    }

    /// Advance RadarScan residual: shrink FOW + expire + undo.
    pub(in super::super) fn update_radar_scans(&mut self) {
        self.update_radar_scans_with_effects(&mut Default::default());
    }

    pub(in super::super) fn update_radar_scans_with_effects(
        &mut self,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self.radar_scans.active_scans().is_empty() {
            self.apply_radar_scan_dynamic_shroud();
            self.undo_expired_radar_scan_shroud();
            self.radar_scans.prune_expired(self.frame);
        }
        if let Ok(mut shroud_mgr) = self.world_services.shroud().lock() {
            shroud_mgr.process_pending_undo_shroud_reveals(self.frame);
        }
    }

    // -----------------------------------------------------------------------
    // SpySatellite FOW temporary-reveal residual
    // Fail-closed: not full OCL SpySatellitePing / DynamicShroudClearingRangeUpdate.
    // -----------------------------------------------------------------------

    /// Host SpySatellite residual registry (activate + honesty).
    pub fn spy_satellites(
        &self,
    ) -> &crate::game_logic::host_spy_satellite::HostSpySatelliteRegistry {
        &self.spy_satellites
    }

    /// Activate SpySatellite residual: temporary FOW reveal at `location`.
    ///
    /// Matches retail SpecialPowerSpySatellite / SpySatellitePing radius (300) and
    /// lifetime residual (13000 ms → 390 frames). Uses ShroudManager
    /// do_shroud_reveal + queue_undo_shroud_reveal so fog returns after duration.
    ///
    /// Fail-closed: not OCL object spawn / grow-shrink curve / stealth detector /
    /// CIA Intelligence SpyVisionUpdate setUnitsVisionSpied path.
    /// Activate SuperweaponCashHack residual: steal science-tier cash from richest enemy.
    ///
    /// Matches retail CashHackSpecialPower MoneyAmount residual:
    /// - SCIENCE_CashHack1 → 1000
    /// - SCIENCE_CashHack2 → 2000
    /// - SCIENCE_CashHack3 → 4000
    ///
    /// Fail-closed: steals from richest enemy player economy (not full victim object
    /// clamp path / multiplayer academy classification).
    /// Residual honesty: last SuperweaponCashHack requested science-tier amount.
    pub fn last_cash_hack_request_amount(&self) -> u32 {
        self.last_cash_hack_request_amount
    }

    /// Residual honesty: last SuperweaponCashHack stolen amount.
    pub fn last_cash_hack_stolen_amount(&self) -> u32 {
        self.last_cash_hack_stolen_amount
    }

    /// Residual honesty: last SuperweaponCrateDrop spawned crate count.
    pub fn last_crate_drop_spawned(&self) -> u32 {
        self.last_crate_drop_spawned
    }

    /// Activate SuperweaponCrateDrop: AmericaJetCargoPlane DeliverPayload.
    ///
    /// C++ `OCLSpecialPower` CREATE_AT_EDGE_NEAR_SOURCE + `SUPERWEAPON_CrateDrop`
    /// (`200DollarCrate` × 10, DropDelay 300ms). Crates spawn from the inbound
    /// cargo plane via `update_deliver_payloads`, not instantly in a line.
    pub fn activate_crate_drop(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> u32 {
        self.activate_crate_drop_with_effects(
            player_id,
            location,
            caster_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_crate_drop_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_deliver_payload::{
            CARGO_PLANE_PREFERRED_HEIGHT, HostDeliverPayloadKind, SUPPLY_DROP_CARGO_APPROACH_AUDIO,
            SUPPLY_DROP_CARGO_TRANSPORT, create_at_edge_spawn_residual,
        };
        use crate::game_logic::host_money_crate::{
            SUPERWEAPON_CRATE_DROP_COUNT, SUPERWEAPON_CRATE_DROP_SPECIAL_POWER,
        };

        let (team, owner_player_id) = match caster_id.and_then(|caster| self.objects.get(&caster)) {
            Some(caster) => {
                let owner_player_id = if caster.owner_player_id.is_some() {
                    let Some(owner_player_id) = self.player_owner_for_host_object(caster) else {
                        return 0;
                    };
                    Some(owner_player_id)
                } else {
                    self.players
                        .get(&player_id)
                        .filter(|player| player.is_alive && player.team == caster.team)
                        .map(|player| player.id)
                };
                (caster.team, owner_player_id)
            }
            None => self
                .players
                .get(&player_id)
                .filter(|player| player.is_alive)
                .map(|player| (player.team, Some(player.id)))
                .unwrap_or((Team::Neutral, None)),
        };

        let tpl_name = HostDeliverPayloadKind::SuperweaponCrateDrop.payload_template();
        if !self.templates.contains_key(tpl_name) {
            let mut t = ThingTemplate::new(tpl_name);
            t.add_kind_of(KindOf::Resource)
                .add_kind_of(KindOf::Selectable)
                .set_health(1.0)
                .set_cost(0, 0);
            self.templates.insert(tpl_name.to_string(), t);
        }

        // C++ EDGE_NEAR_SOURCE cargo plane. Prefer the live OCL transport spawn.
        let transport_id =
            if let Some(caster) = caster_id.filter(|id| self.objects.contains_key(id)) {
                self.execute_ocl_special_power_with_effects(
                    SUPERWEAPON_CRATE_DROP_SPECIAL_POWER,
                    caster,
                    location,
                    effects,
                )
            } else {
                if !self.templates.contains_key(SUPPLY_DROP_CARGO_TRANSPORT) {
                    let mut t = ThingTemplate::new(SUPPLY_DROP_CARGO_TRANSPORT);
                    t.add_kind_of(KindOf::Aircraft)
                        .add_kind_of(KindOf::Vehicle)
                        .set_health(800.0);
                    self.templates
                        .insert(SUPPLY_DROP_CARGO_TRANSPORT.to_string(), t);
                }
                let mut edge = create_at_edge_spawn_residual(location);
                edge.y = CARGO_PLANE_PREFERRED_HEIGHT;
                self.create_object_for_owner_or_team_with_effects(
                    SUPPLY_DROP_CARGO_TRANSPORT,
                    team,
                    owner_player_id,
                    edge,
                    None,
                    effects,
                )
            };

        let source_id = caster_id.unwrap_or(ObjectId(0));
        let mission_id = self.host_deliver_payloads.queue_for_owner(
            HostDeliverPayloadKind::SuperweaponCrateDrop,
            source_id,
            team,
            owner_player_id,
            location,
            self.frame,
            tpl_name,
        );

        if let Some(tid) = transport_id {
            if let Some(t) = self.objects.get_mut(&tid) {
                if let Some(caster) = caster_id {
                    t.producer_id = Some(caster);
                    t.bind_special_power_completion_creator(caster.0);
                }
            }
            let plane_pos = self.objects.get(&tid).map(|o| o.get_position());
            if let Some(m) = self.host_deliver_payloads.get_mut(mission_id) {
                m.transport_object_id = Some(tid);
                m.transport_template = SUPPLY_DROP_CARGO_TRANSPORT.to_string();
            }
            if let (Some(pos), Some(flight)) = (
                plane_pos,
                self.host_deliver_payloads.cargo_flight_mut(mission_id),
            ) {
                flight.transport_template = SUPPLY_DROP_CARGO_TRANSPORT.to_string();
                flight.edge_spawn_pos = pos;
                flight.current_pos = pos;
                flight.delivery_distance =
                    HostDeliverPayloadKind::SuperweaponCrateDrop.delivery_distance();
                let dx = location.x - pos.x;
                let dz = location.z - pos.z;
                let dlen = (dx * dx + dz * dz).sqrt().max(0.001);
                flight.dir_x = dx / dlen;
                flight.dir_z = dz / dlen;
                if let Some(t) = self.objects.get_mut(&tid) {
                    t.set_orientation_with_partition_owner(
                        flight.dir_z.atan2(flight.dir_x),
                        &mut self.partition_manager,
                    );
                }
            }
        }

        self.queue_audio_event(
            AudioEventRequest::new(SUPPLY_DROP_CARGO_APPROACH_AUDIO)
                .with_position(location)
                .with_priority(160),
        );
        let planned = SUPERWEAPON_CRATE_DROP_COUNT.max(1);
        self.last_crate_drop_spawned = planned;
        planned
    }

    pub fn activate_cash_hack(
        &mut self,
        player_id: u32,
        caster_id: Option<ObjectId>,
        victim_id: Option<ObjectId>,
    ) -> Option<u32> {
        use crate::game_logic::host_hero_abilities::{
            CASH_HACK_ACTIVATE_AUDIO, cash_hack_money_from_authored_table,
            cash_hack_money_from_sciences,
        };

        let requested_owner_player_id = self
            .players
            .get(&player_id)
            .filter(|player| player.is_alive && player.team != Team::Neutral)
            .map(|player| player.id);
        // The live caster's ownership is authoritative.  An ownerless legacy
        // caster can still use the explicit command player (or a uniquely
        // resolved team owner), but a stale concrete owner fails closed.
        let caster_owner_player_id = match caster_id.and_then(|id| self.objects.get(&id)) {
            Some(caster) if !caster.is_alive() => None,
            Some(caster) if caster.owner_player_id.is_some() => {
                self.player_owner_for_host_object(caster)
            }
            Some(caster) => requested_owner_player_id
                .filter(|requested| {
                    self.players
                        .get(requested)
                        .is_some_and(|player| player.team == caster.team)
                })
                .or_else(|| self.player_owner_for_event(None, caster.team)),
            None => requested_owner_player_id,
        };

        let sciences: Vec<String> = caster_owner_player_id
            .and_then(|owner_player_id| self.players.get(&owner_player_id))
            .map(|p| p.unlocked_sciences.iter().cloned().collect())
            .unwrap_or_default();
        let amount = caster_id
            .and_then(|id| self.objects.get(&id))
            .and_then(|caster| {
                self.templates
                    .get(&caster.template_name)
                    .or_else(|| {
                        self.templates
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(&caster.template_name))
                            .map(|(_, v)| v)
                    })
            })
            .and_then(|template| template.cash_hack_module.as_ref())
            .map(|module| {
                cash_hack_money_from_authored_table(
                    module.default_amount_to_steal,
                    &module.upgrades,
                    sciences.iter().map(|s| s.as_str()),
                )
            })
            .unwrap_or_else(|| cash_hack_money_from_sciences(sciences.iter().map(|s| s.as_str())));

        // C++ CashHackSpecialPower::doSpecialPowerAtLocation is a no-op.
        // ActionManager.cpp:1652-1672 SPECIAL_CASH_HACK is object-only:
        // STRUCTURE + ENEMIES + CAPTURABLE + CASH_GENERATOR, not REBUILD_HOLE,
        // not UNDER_CONSTRUCTION / SOLD.
        let Some(victim_id) = victim_id else {
            return None;
        };
        let caster_team = caster_id
            .and_then(|id| self.objects.get(&id).map(|o| o.team))
            .or_else(|| {
                caster_owner_player_id.and_then(|id| self.players.get(&id).map(|p| p.team))
            });
        let Some(victim) = self.objects.get(&victim_id) else {
            return None;
        };
        if !is_legal_superweapon_cash_hack_victim(victim, caster_team) {
            return None;
        }
        let victim_team = victim.team;
        let victim_owner = victim.owner_player_id;
        let victim_player_id = self.player_owner_for_event(victim_owner, victim_team);

        let stolen = match (caster_owner_player_id, victim_player_id) {
            (Some(to_player_id), Some(from_player_id)) => {
                self.steal_cash_between_players(from_player_id, to_player_id, amount)
            }
            _ => 0,
        };
        if stolen > 0 {
            if let Some(p) = caster_owner_player_id.and_then(|id| self.get_player_mut(id)) {
                p.add_money_earned(stolen);
            }
            self.hero_abilities.record_cash_steal(stolen);
        }
        if let Some(cid) = caster_id {
            let pos = self
                .objects
                .get(&cid)
                .map(|o| o.get_position())
                .unwrap_or(Vec3::ZERO);
            self.queue_audio_event(
                AudioEventRequest::new(CASH_HACK_ACTIVATE_AUDIO)
                    .with_object(cid)
                    .with_position(pos)
                    .with_priority(180),
            );
            if stolen > 0 {
                // C++ GUI:AddCash over self (z+20 green), GUI:LoseCash over victim (z+30 red).
                self.spawn_sabotage_cash_floating_texts(cid, victim_id, stolen);
            }
        }
        // Honesty residual: last requested science-tier amount.
        self.last_cash_hack_request_amount = amount;
        self.last_cash_hack_stolen_amount = stolen;
        Some(stolen)
    }

    pub fn activate_spy_satellite(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_spy_satellite_with_effects(
            player_id,
            team,
            location,
            caster_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_spy_satellite_with_effects(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_spy_satellite::{
            HostSpySatellite, SPY_SATELLITE_ACTIVATE_AUDIO, SPY_SATELLITE_DURATION_FRAMES,
        };

        // C++ Object::look: Allies via Player relationship, not faction Team.
        let player_mask = looker_mask_for_controller(&self.players, player_id);

        // ShroudManager grid axes are (x, y). Host residual gameplay uses glam
        // (x, z) as the ground plane (y = height). Feed horizontal plane into
        // shroud so temporary reveals land on FOW / PresentationFowGrid cells.
        let duration = SPY_SATELLITE_DURATION_FRAMES;
        let frame = self.frame;

        // C++ DynamicShroudClearingRangeUpdate starts m_currentClearingRange = 0.
        // Grow/shrink is applied each tick in update_spy_satellites.
        let scan_id = self.spy_satellites.alloc_id();
        self.spy_satellites.record_activation(HostSpySatellite {
            id: scan_id,
            player_id,
            player_mask,
            location,
            radius: 0.0,
            activate_frame: frame,
            expires_frame: frame.saturating_add(duration),
            caster_id,
            fow_reveal_ok: false,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            last_applied_radius: 0.0,
        });
        self.queue_audio_event(
            AudioEventRequest::new(SPY_SATELLITE_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(150),
        );

        // C++ OCL SUPERWEAPON_SpySatellite → SpySatellitePing residual.
        let ping = self.spawn_spy_satellite_ping_with_effects(team, location, caster_id, effects);
        #[cfg(feature = "game_client")]
        if let Some(ping) = ping {
            self.admit_spy_grid(ping);
        }
        #[cfg(not(feature = "game_client"))]
        let _ = ping;

        self.spy_satellites.activations() > 0
    }

    /// Host SpyDrone: spawn a selectable stealthed AmericaVehicleSpyDrone scout.
    /// C++ OCLSpecialPower CREATE_ABOVE_LOCATION + CreateObject SUPERWEAPON_SpyDrone.
    /// Vision follows the unit (update_main_crate_vision); not a timed FOW ping.
    pub fn activate_spy_drone(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_spy_drone_with_effects(
            player_id,
            team,
            location,
            caster_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_spy_drone_with_effects(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_ocl_special_power::{
            OCL_CREATE_ABOVE_LOCATION_HEIGHT, OclCreateLocType, compute_creation_coord,
            default_map_extents,
        };
        use crate::game_logic::host_spy_drone::{
            HostSpyDrone, SPY_DRONE_ACTIVATE_AUDIO, SPY_DRONE_GROW_TIME_FRAMES,
            SPY_DRONE_LOCOMOTOR, SPY_DRONE_LOCOMOTOR_SPEED, SPY_DRONE_MAX_HEALTH, SPY_DRONE_MODEL,
            SPY_DRONE_PREFERRED_HEIGHT, SPY_DRONE_SPECIAL_POWER, SPY_DRONE_TEMPLATE,
            SPY_DRONE_VISION_RANGE, spy_drone_scan_radius_after_updates,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        {
            let tpl = self
                .templates
                .entry(SPY_DRONE_TEMPLATE.into())
                .or_insert_with(|| {
                    let mut t = ThingTemplate::new(SPY_DRONE_TEMPLATE);
                    t.set_health(SPY_DRONE_MAX_HEALTH);
                    t.sight_range = SPY_DRONE_VISION_RANGE;
                    t.shroud_clearing_range = 0.0;
                    t.model_name = Some(SPY_DRONE_MODEL.to_string());
                    t
                });
            tpl.add_kind_of(KindOf::Vehicle);
            tpl.add_kind_of(KindOf::Drone);
            tpl.add_kind_of(KindOf::Selectable);
            if tpl.sight_range <= 0.0 {
                tpl.sight_range = SPY_DRONE_VISION_RANGE;
            }
            if tpl.locomotor_name.is_none() {
                tpl.set_locomotor_name(SPY_DRONE_LOCOMOTOR);
            }
        }

        let owner_player_id = match caster_id.and_then(|caster| self.objects.get(&caster)) {
            Some(caster) if caster.owner_player_id.is_some() => {
                let Some(owner_player_id) = self.player_owner_for_host_object(caster) else {
                    return false;
                };
                Some(owner_player_id)
            }
            Some(caster) => self
                .players
                .get(&player_id)
                .filter(|player| player.is_alive && player.team == caster.team)
                .map(|player| player.id),
            None => self
                .players
                .get(&player_id)
                .filter(|player| player.is_alive && player.team == team)
                .map(|player| player.id),
        };

        let source_pos = caster_id
            .and_then(|id| self.objects.get(&id).map(|o| o.get_position()))
            .unwrap_or(location);
        let spawn_pos = if let Some(cid) = caster_id {
            self.plan_ocl_special_power(SPY_DRONE_SPECIAL_POWER, cid, location)
                .map(|plan| plan.creation_coord)
                .unwrap_or_else(|| {
                    let mut c = location;
                    c.y += OCL_CREATE_ABOVE_LOCATION_HEIGHT;
                    c
                })
        } else {
            let (minx, minz, maxx, maxz) = default_map_extents();
            compute_creation_coord(
                OclCreateLocType::AboveLocation,
                source_pos,
                location,
                minx,
                minz,
                maxx,
                maxz,
            )
        };

        let spawned_id = self.create_object_for_owner_or_team_with_effects(
            SPY_DRONE_TEMPLATE,
            team,
            owner_player_id,
            spawn_pos,
            None,
            effects,
        );
        let spawn_ok = spawned_id.is_some();
        let frame = self.frame;
        let start_radius = spy_drone_scan_radius_after_updates(0);
        let spy_locomotor = spawned_id
            .and_then(|id| self.host_object(id))
            .filter(|object| object.movement.max_speed <= 10.01)
            .and_then(|_| self.resolve_receiving_locomotor(SPY_DRONE_LOCOMOTOR));
        if let Some(id) = spawned_id {
            let random = self.logic_random.clone();
            if let Some((obj, health_events, partition)) = self.host_object_health_partition_mut(id)
            {
                obj.health.maximum = SPY_DRONE_MAX_HEALTH;
                Self::write_object_health_authority_aware(obj, SPY_DRONE_MAX_HEALTH, health_events);
                obj.template_mut().add_kind_of(KindOf::Selectable);
                obj.template_mut().add_kind_of(KindOf::Vehicle);
                obj.template_mut().add_kind_of(KindOf::Drone);
                obj.set_status_unselectable(false);
                obj.set_status_stealthed(true);
                obj.innate_stealth = true;

                obj.detector.enabled = true;
                obj.detector.range = SPY_DRONE_VISION_RANGE;

                obj.apply_stealth_detector_ctor_stagger(frame, &random);
                obj.vision_range = SPY_DRONE_VISION_RANGE;
                obj.set_shroud_clearing_range_with_partition_owner(start_radius, partition);
                if obj.movement.max_speed <= 10.01 {
                    if let Some(binding) = spy_locomotor {
                        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(
                            obj, &binding,
                        );
                    } else {
                        obj.movement.max_speed = SPY_DRONE_LOCOMOTOR_SPEED;
                        obj.movement.acceleration = 100.0;
                        obj.movement.turn_rate = 180.0_f32.to_radians();
                    }
                }
                if obj.loco_preferred_height <= 0.0 {
                    obj.loco_preferred_height = SPY_DRONE_PREFERRED_HEIGHT;
                }
                if let Some(cid) = caster_id {
                    obj.producer_id = Some(cid);
                    obj.bind_special_power_completion_creator(cid.0);
                }
            }
        }

        let mut player_mask = 0u32;
        for (&pid, player) in &self.players {
            if player.team == team {
                player_mask |= 1u32 << pid.min(31);
            }
        }
        if player_mask == 0 {
            player_mask = 1u32 << player_id.min(31);
        }

        let act_id = self.spy_drones.alloc_id();
        self.spy_drones.record_activation(HostSpyDrone {
            id: act_id,
            player_id,
            player_mask,
            location: spawn_pos,
            radius: start_radius,
            activate_frame: frame,
            expires_frame: frame.saturating_add(SPY_DRONE_GROW_TIME_FRAMES.saturating_add(8)),
            caster_id,
            spawned_id,
            fow_reveal_ok: spawn_ok,
            spawn_ok,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            grow_index: 1,
            growing: true,
        });

        self.queue_audio_event(
            AudioEventRequest::new(SPY_DRONE_ACTIVATE_AUDIO)
                .with_position(spawn_pos)
                .with_priority(150),
        );

        spawn_ok
    }

    /// Host SpyDrone residual registry (activate + grow + honesty).
    pub fn spy_drones(&self) -> &crate::game_logic::host_spy_drone::HostSpyDroneRegistry {
        &self.spy_drones
    }
    /// Residual honesty: at least one missile was diverted by Countermeasures.
    /// C++ CountermeasuresBehavior flare OCL SpecialObject residual.
    pub fn spawn_countermeasure_flare_object(
        &mut self,
        aircraft_id: ObjectId,
        volley_index: u32,
    ) -> Option<ObjectId> {
        self.spawn_countermeasure_flare_object_with_effects(
            aircraft_id,
            volley_index,
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_countermeasure_flare_object_with_effects(
        &mut self,
        aircraft_id: ObjectId,
        volley_index: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let tree_move_frame = self.frame;
        use generals_sim::combat::countermeasures::{
            FLARE_LIFETIME_FRAMES, FLARE_MAX_HEALTH, FLARE_TEMPLATE_NAME, VOLLEY_SIZE,
            flare_volley_motive_force,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        if !self.templates.contains_key(FLARE_TEMPLATE_NAME) {
            let mut t = ThingTemplate::new(FLARE_TEMPLATE_NAME);
            t.add_kind_of(KindOf::Projectile)
                .set_health(FLARE_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates.insert(FLARE_TEMPLATE_NAME.to_string(), t);
        }
        let (team, origin, ori, vel, facing, speed, owner_player_id) = {
            let o = self.objects.get(&aircraft_id)?;
            let owner_player_id = if o.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(o)?)
            } else {
                None
            };
            let facing = o.unit_direction_xz();
            let vel = o.movement.velocity;
            let speed = (vel.x * vel.x + vel.y * vel.y + vel.z * vel.z).sqrt();
            (
                o.team,
                o.get_position(),
                o.get_orientation(),
                vel,
                facing,
                speed,
                owner_player_id,
            )
        };
        // C++ launchVolley: spawn at aircraft pose, not a static ring.
        let fid = self.create_object_for_owner_or_team_with_effects(
            FLARE_TEMPLATE_NAME,
            team,
            owner_player_id,
            origin,
            None,
            effects,
        )?;
        let expires = self.frame.saturating_add(FLARE_LIFETIME_FRAMES.max(1));
        if let Some(o) = self.objects.get_mut(&fid) {
            let _ = o;
            if !self.set_owned_object_position_with_effects(fid, origin, tree_move_frame, effects) {
                return None;
            }
            let o = self.objects.get_mut(&fid)?;
            o.set_orientation_with_partition_owner(ori, &mut self.partition_manager);
            o.movement.velocity += vel;
            o.invalidate_velocity_magnitude();
            let (mx, my, mz) = flare_volley_motive_force(facing, volley_index, VOLLEY_SIZE, speed);
            o.apply_motive_force(glam::Vec3::new(mx, my, mz), self.frame);
            o.integrate_physics_accel();
            o.countermeasure_flare = true;
            o.countermeasure_flare_expires_frame = Some(expires);
            o.producer_id = Some(aircraft_id);
            o.health.maximum = FLARE_MAX_HEALTH;
            Self::write_object_health_authority_aware(o, FLARE_MAX_HEALTH, &mut self.health_events);
            o.weapon = None;
            o.secondary_weapon = None;
        }
        self.countermeasures.record_flare_spawned(1);
        self.countermeasures.record_flare_id(aircraft_id, fid);
        Some(fid)
    }

    pub fn flush_countermeasure_flare_spawns(&mut self) {
        self.flush_countermeasure_flare_spawns_with_effects(&mut Default::default())
    }

    pub(crate) fn flush_countermeasure_flare_spawns_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.update_countermeasure_volleys();
        let pending = self.countermeasures.take_pending_flare_spawns();
        for spawn in pending {
            let _ = self.spawn_countermeasure_flare_object_with_effects(
                spawn.aircraft_id,
                spawn.volley_index,
                effects,
            );
        }
    }

    /// C++ CountermeasuresBehavior::update volley launch while airborne.
    pub fn update_countermeasure_volleys(&mut self) {
        use generals_sim::combat::countermeasures::update_countermeasures;
        let frame = self.frame;
        let ids = self.countermeasures.aircraft_ids();
        for id in ids {
            // CountermeasuresBehavior.cpp:190-197 leaves the entire update —
            // including flare-list validation — asleep for dead or inactive
            // modules. Validation itself is lines 199-212.
            let behavior_update_active = self.objects.get(&id).is_some_and(|o| {
                o.is_alive()
                    && generals_sim::combat::countermeasures::aircraft_has_countermeasures_upgrade(
                        &o.applied_upgrades,
                    )
            });
            if behavior_update_active {
                let objects = &self.objects;
                self.countermeasures
                    .validate_countermeasure_objects(id, |flare_id| {
                        objects.get(&flare_id).is_some()
                    });
            }
            let airborne = behavior_update_active
                && self
                    .objects
                    .get(&id)
                    .is_some_and(|o| o.status.airborne_target);
            update_countermeasures(&mut self.countermeasures, id, frame, airborne);
        }
    }

    pub fn update_countermeasure_flare_objects(&mut self) {
        self.update_countermeasure_flare_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_countermeasure_flare_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.frame;
        let frame = self.frame;
        let dt = 1.0 / 30.0;
        let live: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.countermeasure_flare)
            .map(|(id, _)| *id)
            .collect();
        if live.is_empty() {
            return;
        }
        for id in live {
            if let Some(o) = self.objects.get_mut(&id) {
                o.integrate_physics_accel();
                let v = o.movement.velocity;
                let mut p = o.get_position();
                p += v * dt;
                let _ = o;
                self.set_owned_object_position_with_effects(id, p, tree_move_frame, effects);
            }
        }
        let due: Vec<(ObjectId, Option<ObjectId>)> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if !o.countermeasure_flare {
                    return None;
                }
                if let Some(exp) = o.countermeasure_flare_expires_frame {
                    if exp <= frame {
                        return Some((*id, o.producer_id));
                    }
                }
                None
            })
            .collect();
        for (id, producer) in due {
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.countermeasure_flare = false;
            }
            if let Some(pid) = producer {
                self.countermeasures.retire_flare(pid, id);
            }
            let _ = self.mark_object_for_destruction_with_effects(id, None, effects);
        }
    }

    pub fn countermeasures_registry(
        &self,
    ) -> &generals_sim::combat::countermeasures::CountermeasuresRegistry {
        &self.countermeasures
    }

    /// Advance SpySatellite residual: DynamicShroud grow/shrink + expire + undo.
    pub(in super::super) fn update_spy_satellites(&mut self) {
        self.update_spy_satellites_with_effects(&mut Default::default());
    }

    pub(in super::super) fn update_spy_satellites_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        #[cfg(feature = "game_client")]
        self.update_spy_grid_decals(effects);
        let has_scans = !self.spy_satellites.active_scans().is_empty();
        if has_scans {
            self.apply_spy_satellite_dynamic_shroud();
            self.undo_expired_spy_satellite_shroud();
            self.spy_satellites.prune_expired(self.frame);
        }
        self.spy_drones.prune_expired(self.frame);
        if has_scans {
            if let Ok(mut shroud_mgr) = self.world_services.shroud().lock() {
                shroud_mgr.process_pending_undo_shroud_reveals(self.frame);
            }
        }
    }

    /// C++ DynamicShroudClearingRangeUpdate::update → setShroudClearingRange.
    fn apply_spy_satellite_dynamic_shroud(&mut self) {
        use glam::Vec3 as Coord3D;
        let frame = self.frame;
        let work: Vec<(u32, Vec3, f32, f32, u32)> = self
            .spy_satellites
            .active_scans()
            .iter()
            .map(|s| {
                let new_r = s.dynamic_shroud_radius(frame);
                (
                    s.player_id,
                    s.location,
                    s.last_applied_radius,
                    new_r,
                    s.player_mask,
                )
            })
            .collect();
        if work.is_empty() {
            return;
        }
        let shroud_manager = std::sync::Arc::clone(self.world_services.shroud());
        let Ok(mut shroud_mgr) = shroud_manager.lock() else {
            return;
        };
        for (player_id, location, old_r, new_r, player_mask) in &work {
            let center = Coord3D::new(location.x, location.z, location.y);
            if (*new_r - *old_r).abs() <= 0.01 {
                continue;
            }
            if *old_r > 0.01 {
                shroud_mgr.undo_shroud_reveal(&center, *old_r, *player_mask);
            }
            if *new_r > 0.01 {
                shroud_mgr.do_shroud_reveal(&center, *new_r, *player_mask);
            }
            let _ = player_id;
        }
        drop(shroud_mgr);
        let mut newly_visible = 0u32;
        if let Ok(shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            for scan in self.spy_satellites.active_scans_mut() {
                let new_r = scan.dynamic_shroud_radius(frame);
                scan.last_applied_radius = new_r;
                scan.radius = new_r;
                if scan.fow_reveal_ok || new_r <= 0.01 {
                    continue;
                }
                let center = Coord3D::new(scan.location.x, scan.location.z, scan.location.y);
                let mut visible = shroud_mgr.is_position_visible(scan.player_id.min(31), &center);
                if !visible {
                    for bit in 0..32u32 {
                        if (scan.player_mask & (1u32 << bit)) != 0
                            && shroud_mgr.is_position_visible(bit, &center)
                        {
                            visible = true;
                            break;
                        }
                    }
                }
                if visible {
                    scan.fow_reveal_ok = true;
                    newly_visible = newly_visible.saturating_add(1);
                }
            }
        }
        for _ in 0..newly_visible {
            self.spy_satellites.record_fow_reveal();
        }
    }

    fn undo_expired_spy_satellite_shroud(&mut self) {
        use glam::Vec3 as Coord3D;
        let frame = self.frame;
        let expired: Vec<(Vec3, f32, u32)> = self
            .spy_satellites
            .active_scans()
            .iter()
            .filter(|s| s.is_expired(frame) && s.last_applied_radius > 0.01)
            .map(|s| (s.location, s.last_applied_radius, s.player_mask))
            .collect();
        if expired.is_empty() {
            return;
        }
        if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            for (location, radius, player_mask) in expired {
                let center = Coord3D::new(location.x, location.z, location.y);
                shroud_mgr.undo_shroud_reveal(&center, radius, player_mask);
            }
        }
    }

    /// C++ RadarVanPing DynamicShroudClearingRangeUpdate shrink curve.
    fn apply_radar_scan_dynamic_shroud(&mut self) {
        use glam::Vec3 as Coord3D;
        let frame = self.frame;
        let work: Vec<(Vec3, f32, f32, u32, u32)> = self
            .radar_scans
            .active_scans()
            .iter()
            .map(|s| {
                let new_r = s.dynamic_shroud_radius(frame);
                (
                    s.location,
                    s.last_applied_radius,
                    new_r,
                    s.player_mask,
                    s.player_id,
                )
            })
            .collect();
        if work.is_empty() {
            return;
        }
        if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            for (location, old_r, new_r, player_mask, _) in &work {
                let center = Coord3D::new(location.x, location.z, location.y);
                if (*new_r - *old_r).abs() <= 0.01 {
                    continue;
                }
                if *old_r > 0.01 {
                    shroud_mgr.undo_shroud_reveal(&center, *old_r, *player_mask);
                }
                if *new_r > 0.01 {
                    shroud_mgr.do_shroud_reveal(&center, *new_r, *player_mask);
                }
            }
        }
        for scan in self.radar_scans.active_scans_mut() {
            let new_r = scan.dynamic_shroud_radius(frame);
            scan.last_applied_radius = new_r;
            scan.radius = new_r;
        }
    }

    fn undo_expired_radar_scan_shroud(&mut self) {
        use glam::Vec3 as Coord3D;
        let frame = self.frame;
        let expired: Vec<(Vec3, f32, u32)> = self
            .radar_scans
            .active_scans()
            .iter()
            .filter(|s| s.is_expired(frame) && s.last_applied_radius > 0.01)
            .map(|s| (s.location, s.last_applied_radius, s.player_mask))
            .collect();
        if expired.is_empty() {
            return;
        }
        if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            for (location, radius, player_mask) in expired {
                let center = Coord3D::new(location.x, location.z, location.y);
                shroud_mgr.undo_shroud_reveal(&center, radius, player_mask);
            }
        }
    }


}

#[cfg(test)]
mod cash_hack_target_tests {
    use super::*;
    use crate::game_logic::host_hero_abilities::CASH_HACK_ACTIVATE_AUDIO;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    fn insert_cc_and_depot(logic: &mut GameLogic) {
        logic
            .players
            .insert(0, Player::new(0, Team::China, "China", true));
        logic
            .players
            .insert(1, Player::new(1, Team::USA, "USA", false));
        logic.players.get_mut(&0).unwrap().resources.supplies = 0;
        logic.players.get_mut(&1).unwrap().resources.supplies = 5_000;

        let mut cc = ThingTemplate::new("ChinaCommandCenter");
        cc.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::CommandCenter)
            .set_health(5000.0);
        logic.templates.insert("ChinaCommandCenter".into(), cc);

        let mut depot = ThingTemplate::new("AmericaSupplyCenter");
        depot
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSSupplyCenter)
            .set_health(2000.0);
        depot.capturable = true;
        logic.templates.insert("AmericaSupplyCenter".into(), depot);

        let mut tank = ThingTemplate::new("AmericaTankCrusader");
        tank.add_kind_of(KindOf::Vehicle).set_health(400.0);
        logic.templates.insert("AmericaTankCrusader".into(), tank);
    }

    /// C++ ActionManager.cpp:1652-1672 — tank / unfinished / own / hole are no-ops.
    #[test]
    fn cash_hack_rejects_illegal_object_targets() {
        let mut logic = GameLogic::new();
        insert_cc_and_depot(&mut logic);
        let src = logic
            .create_object("ChinaCommandCenter", Team::China, Vec3::ZERO)
            .expect("cc");
        let tank = logic
            .create_object("AmericaTankCrusader", Team::USA, Vec3::new(40.0, 0.0, 0.0))
            .expect("tank");
        let unfinished = logic
            .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(80.0, 0.0, 0.0))
            .expect("uc");
        if let Some(o) = logic.host_object_mut(unfinished) {
            o.set_status_under_construction(true);
            o.construction_percent = 0.4;
        }
        let own = logic
            .create_object(
                "AmericaSupplyCenter",
                Team::China,
                Vec3::new(120.0, 0.0, 0.0),
            )
            .expect("own");
        let hole = logic
            .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(160.0, 0.0, 0.0))
            .expect("hole");
        if let Some(o) = logic.host_object_mut(hole) {
            o.rebuild_hole.present = true;
        }

        logic.queued_audio_events.clear();
        assert_eq!(logic.activate_cash_hack(0, Some(src), Some(tank)), None);
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(unfinished)),
            None
        );
        assert_eq!(logic.activate_cash_hack(0, Some(src), Some(own)), None);
        assert_eq!(logic.activate_cash_hack(0, Some(src), Some(hole)), None);
        assert!(
            !logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == CASH_HACK_ACTIVATE_AUDIO),
            "invalid CashHack must not play activate audio"
        );
        assert_eq!(logic.last_cash_hack_stolen_amount(), 0);
        assert_eq!(logic.players.get(&1).unwrap().effective_supplies(), 5_000);
    }

    /// Empty coffers is still a successful fire (C++ steal min(amount, money)).
    #[test]
    fn cash_hack_empty_coffers_still_fires() {
        let mut logic = GameLogic::new();
        insert_cc_and_depot(&mut logic);
        logic.players.get_mut(&1).unwrap().resources.supplies = 0;
        let src = logic
            .create_object("ChinaCommandCenter", Team::China, Vec3::ZERO)
            .expect("cc");
        let victim = logic
            .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(80.0, 0.0, 0.0))
            .expect("depot");
        logic.queued_audio_events.clear();
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(victim)),
            Some(0)
        );
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == CASH_HACK_ACTIVATE_AUDIO)
        );
    }

    /// C++ CashHackSpecialPower::findAmountToSteal (CashHackSpecialPower.cpp:87-102):
    /// INI UpgradeMoneyAmount order is first-match-wins (not hardcoded tier max),
    /// and MoneyAmount is the fallback (default 0 when omitted).
    #[test]
    fn cash_hack_uses_authored_ini_upgrade_order_and_modded_amounts() {
        const SOURCE: &str = "\
Object ModdedChinaCC\n\
  KindOf = STRUCTURE COMMANDCENTER\n\
  Body = ActiveBody ModuleTag_Body\n\
    MaxHealth = 2000\n\
    InitialHealth = 2000\n\
  End\n\
  Behavior = CashHackSpecialPower ModuleTag_CashHack\n\
    SpecialPowerTemplate = SuperweaponCashHack\n\
    MoneyAmount = 750\n\
    UpgradeMoneyAmount = SCIENCE_CashHack2 1500\n\
    UpgradeMoneyAmount = SCIENCE_CashHack3 4500\n\
  End\n\
End\n\
Object TargetDepot\n\
  KindOf = STRUCTURE CAPTURABLE FS_SUPPLY_CENTER\n\
  Body = ActiveBody ModuleTag_Body\n\
    MaxHealth = 1000\n\
    InitialHealth = 1000\n\
  End\n\
End\n";
        let mut logic = GameLogic::new();
        logic
            .admit_object_ini_sources([("ModdedCashHack.ini".into(), SOURCE.into())])
            .expect("admit modded cash hack INI");
        logic.start_new_game(GameMode::SinglePlayer).unwrap();
        let mut china = Player::new(0, Team::China, "China", false);
        china.resources.supplies = 0;
        logic.add_player(china);
        let mut usa = Player::new(1, Team::USA, "USA", false);
        usa.resources.supplies = 10_000;
        logic.add_player(usa);

        let cc_tpl = logic
            .templates
            .get("ModdedChinaCC")
            .expect("ModdedChinaCC template");
        let ch = cc_tpl
            .cash_hack_module
            .as_ref()
            .expect("authored CashHackSpecialPower metadata");
        assert_eq!(ch.default_amount_to_steal, 750);
        assert_eq!(
            ch.upgrades,
            vec![
                ("SCIENCE_CashHack2".to_string(), 1500),
                ("SCIENCE_CashHack3".to_string(), 4500),
            ]
        );

        let src = logic
            .create_object_for_player("ModdedChinaCC", 0, Vec3::ZERO)
            .expect("cc");
        let victim = logic
            .create_object_for_player("TargetDepot", 1, Vec3::new(80.0, 0.0, 0.0))
            .expect("depot");

        // No upgrade owned -> authored MoneyAmount (750), not hardcoded 1000.
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(victim)),
            Some(750)
        );

        // Both CashHack2 and CashHack3 owned -> first-matching INI row wins (1500),
        // matching C++ forward vector iteration even when a later entry is higher.
        {
            let p = logic.players.get_mut(&0).unwrap();
            p.unlocked_sciences.insert("SCIENCE_CashHack2".to_string());
            p.unlocked_sciences.insert("SCIENCE_CashHack3".to_string());
        }
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(victim)),
            Some(1500)
        );

        // Only CashHack3 owned -> second INI row matches (4500).
        {
            let p = logic.players.get_mut(&0).unwrap();
            p.unlocked_sciences.remove("SCIENCE_CashHack2");
        }
        assert_eq!(
            logic.activate_cash_hack(0, Some(src), Some(victim)),
            Some(4500)
        );
    }
}

#[cfg(test)]
mod sticky_bomb_exact_team_tests {
    use super::*;
    use crate::game_logic::{GameLogic, GameMode, Player, Team};
    use glam::Vec3;

    #[test]
    fn ability_charge_keeps_nondefault_same_player_team_and_xp_sink() {
        const SOURCE: &str = "Object BoobyTrap\n KindOf = IMMOBILE BOOBY_TRAP\n Body = ActiveBody Body\n MaxHealth = 37\n InitialHealth = 19\n End\n Behavior = StickyBombUpdate Sticky\n End\nEnd\nObject Target\n KindOf = STRUCTURE IMMOBILE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\nEnd\nEnd\nObject Planter\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\nEnd\nEnd\n";
        let mut game = GameLogic::new();
        game.admit_object_ini_sources([("ExactSticky.ini".into(), SOURCE.into())])
            .unwrap();
        game.start_new_game(GameMode::SinglePlayer).unwrap();
        game.add_player(Player::new(0, Team::GLA, "GLA", false));
        game.add_player(Player::new(1, Team::USA, "USA", false));
        let planter = game
            .create_object_for_player("Planter", 0, Vec3::ZERO)
            .unwrap();
        let target = game
            .create_object_for_player("Target", 1, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        let (name, identity) = {
            let mut factory = game.team_factory.lock().unwrap();
            factory
                .init_team_owned(
                    "AlternateGLAChargeTeam".into(),
                    "GLA".into(),
                    false,
                    None,
                    Some(0),
                )
                .unwrap();
            let (team, _) = factory
                .create_inactive_team_with_owned_effects("AlternateGLAChargeTeam")
                .unwrap();
            let team = team.read().unwrap();
            (team.get_name().as_str().to_owned(), team.get_id())
        };
        {
            let planter = game.objects.get_mut(&planter).unwrap();
            planter.team_instance_name = name.clone();
            planter.team_instance_id = Some(identity);
        }
        let mut effects = Default::default();
        let charge = game
            .spawn_booby_trap_special_object_with_effects(
                planter,
                Team::GLA,
                target,
                StickyBombInitPosition::Target,
                &mut effects,
            )
            .expect("charge retains exact alternate Team");
        let charge = game.objects.get(&charge).unwrap();
        assert_eq!(charge.team_instance_name, name);
        assert_eq!(charge.team_instance_id, Some(identity));
        assert_eq!(charge.owner_player_id, Some(0));
        assert_eq!(charge.experience_sink, Some(planter));
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "radar_grid_owner_tests.rs"]
mod radar_grid_owner_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "helix_firestorm_owner_tests.rs"]
mod helix_firestorm_owner_tests;
