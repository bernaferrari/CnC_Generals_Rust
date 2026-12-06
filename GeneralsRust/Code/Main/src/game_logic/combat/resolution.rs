#[path = "projectile_step.rs"]
mod projectile_step;
pub(in crate::game_logic) use projectile_step::accepts_owned_projectile_contact;

/// The source of a projectile callback, in its receiving world's phase order.
#[derive(Clone, Copy)]
pub(in crate::game_logic) enum ProjectileCallback {
    Update(f32),
    ObjectContact { target: ObjectId, pose: Vec3 },
}

// C++ ownership: Weapon.cpp projectile resolution, damage ordering, and impact side effects.

impl Default for CombatSystem {
    fn default() -> Self {
        Self::new()
    }
}
fn dumb_projectile_target_center(target: &Object) -> Vec3 {
    let mut center = target.get_position();
    let geometry = target.geometry_info();
    if geometry.geom_type != crate::game_logic::HostGeometryType::Sphere {
        center.y += geometry.height * 0.5;
    }
    center
}

fn missile_goal_object_facts(
    target: &Object,
) -> generals_sim::combat::missile_goal::MissileGoalObjectFacts {
    generals_sim::combat::missile_goal::MissileGoalObjectFacts {
        position: target.get_position(),
        max_height_above_position: (*target.geometry_info()).max_height_above_position(),
        velocity_magnitude: target.movement.velocity.length()
            * generals_sim::time::LOGIC_FRAME_TIMESTEP,
        direction: target
            .get_transform_matrix()
            .x_axis
            .truncate()
            .normalize_or_zero(),
        // Hand-built legacy fixtures have no receiving template proof; treat
        // their always-present host physics continuation as present rather
        // than inventing absence. Admitted templates use exact module data.
        has_physics: target
            .thing()
            .template
            .receiving_client_template
            .as_ref()
            .map_or(true, |template| {
                template.has_behavior_module("PhysicsBehavior")
            }),
        immobile: target.is_kind_of(KindOf::Immobile),
    }
}

impl CombatSystem {
    pub(crate) fn admit_historic_damage_limit(&mut self, limit: u32) {
        self.historic_damage_limit = limit;
    }

    pub(crate) fn historic_damage_limit(&self) -> u32 {
        self.historic_damage_limit
    }

    pub fn new() -> Self {
        Self {
            projectiles: Default::default(),
            fire_sound_loop_events: Default::default(),
            shots: Default::default(),
            impact_fx: Vec::new(),
            pending_under_attack: Vec::new(),
            pending_on_die: Vec::new(),
            fire_ocl: Vec::new(),
            historic_damage_limit: 0,
            historic_bonus: Default::default(),
        }
    }

    /// Reset all mutable combat state for this receiving match. C++
    /// GameLogic.cpp410–435 destroys projectile Objects and resets allocation;
    /// WeaponStore.cpp1627–1646 clears delayed damage and template history.
    /// Immutable weapon/projectile definitions live on GameLogic, not here.
    pub(crate) fn reset_for_new_game(&mut self) {
        let historic_damage_limit = self.historic_damage_limit;
        *self = Self::new();
        self.historic_damage_limit = historic_damage_limit;
    }

    /// Discard accepted shots only when this owning game resets.
    pub(crate) fn reset_pending_projectiles(&mut self) {
        self.shots.clear_accepted();
        self.fire_sound_loop_events.clear();
    }

    /// Snapshot active projectiles for PresentationFrame freeze (read-only).
    pub fn projectiles_snapshot(&self) -> Vec<&Projectile> {
        self.projectiles.as_map().values().collect()
    }

    /// Drain ProjectileDetonationFX residual events produced by the last update.
    pub fn take_impact_fx(&mut self) -> Vec<ProjectileImpactFx> {
        std::mem::take(&mut self.impact_fx)
    }

    /// Drain victims that took live projectile/area damage this pass.
    pub fn take_pending_under_attack(&mut self) -> Vec<ObjectId> {
        std::mem::take(&mut self.pending_under_attack)
    }
    /// Drain victims killed by projectile or splash this pass (once each).
    pub fn take_pending_on_die(&mut self) -> Vec<ObjectId> {
        std::mem::take(&mut self.pending_on_die)
    }

    pub(in crate::game_logic) fn note_kill_for_on_die(
        &mut self,
        id: ObjectId,
        before_hp: f32,
        killed: bool,
        now_alive: bool,
        already: bool,
    ) {
        let lethal = killed || (before_hp > 0.0 && !now_alive);
        if lethal && !already {
            self.pending_on_die.push(id);
        }
    }

    /// C++ Object.cpp:1847-1849: enqueue only when actual HP was dealt and
    /// the type is not DAMAGE_PENALTY / DAMAGE_HEALING. Local-player,
    /// sourcePlayerMask, and radar-data gates run in
    /// `GameLogic::try_under_attack_from_damage`.
    pub(in crate::game_logic) fn queue_under_attack_if_dealt(
        &mut self,
        victim_id: ObjectId,
        damage_type: DamageType,
        hp_lost: f32,
    ) {
        if hp_lost > 0.0 && !matches!(damage_type, DamageType::Penalty | DamageType::Healing) {
            self.pending_under_attack.push(victim_id);
        }
    }

    /// Drain FireOCL events emitted while pending shots were materialized.
    pub fn take_fire_ocl(&mut self) -> Vec<WeaponFireOcl> {
        std::mem::take(&mut self.fire_ocl)
    }

    pub fn projectile_count(&self) -> usize {
        self.projectiles.as_map().len()
    }

    pub(in crate::game_logic) fn projectiles_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut Projectile> {
        self.projectiles.values_mut()
    }

    pub(in crate::game_logic) fn visit_new_projectile_weapon_bonuses(
        &mut self,
        visit: impl FnMut(&mut Projectile),
    ) {
        self.projectiles.visit_uninitialized_bonuses(visit);
    }

    pub fn projectile_mut(&mut self, id: ObjectId) -> Option<&mut Projectile> {
        self.projectiles.get_mut(&id)
    }

    pub(in crate::game_logic) fn retire_projectile_incarnation(&mut self, id: ObjectId, birth: Option<(u64, u64)>) -> bool {
        self.projectiles.retire_incarnation(id, birth)
    }

    /// Remove one projectile and its pending initialization.
    pub fn remove_projectile(&mut self, id: ObjectId) -> bool {
        self.projectiles.remove(id)
    }

    /// Fire a projectile from one object to another
    pub fn fire_projectile(
        &mut self,
        shooter_pos: Vec3,
        target_pos: Vec3,
        weapon: &Weapon,
        shooter_id: ObjectId,
        target_id: Option<ObjectId>,
        speed: f32,
    ) -> ObjectId {
        self.fire_projectile_ex(
            shooter_pos,
            target_pos,
            weapon,
            shooter_id,
            target_id,
            speed,
            false,
        )
    }

    /// Fire with explicit homing residual.
    pub fn fire_projectile_ex(
        &mut self,
        shooter_pos: Vec3,
        target_pos: Vec3,
        weapon: &Weapon,
        shooter_id: ObjectId,
        target_id: Option<ObjectId>,
        speed: f32,
        is_homing: bool,
    ) -> ObjectId {
        let projectile_id = self.projectiles.allocate_standalone();

        self.fire_projectile_ex_with_id(
            projectile_id,
            shooter_pos,
            target_pos,
            weapon,
            shooter_id,
            target_id,
            speed,
            is_homing,
        )
    }
    /// Main uses its canonical world allocator; this method never invents IDs.
    pub(in crate::game_logic) fn fire_projectile_ex_with_id(
        &mut self,
        projectile_id: ObjectId,
        shooter_pos: Vec3,
        target_pos: Vec3,
        weapon: &Weapon,
        shooter_id: ObjectId,
        target_id: Option<ObjectId>,
        speed: f32,
        is_homing: bool,
    ) -> ObjectId {
        self.projectiles.admit(Projectile::fired(
            projectile_id,
            shooter_pos,
            target_pos,
            weapon.damage,
            weapon.splash_radius,
            shooter_id,
            target_id,
            speed,
            is_homing,
        ));

        projectile_id
    }

    /// Update all projectiles

    fn maybe_record_historic_bonus(
        historic_bonus: &mut generals_sim::combat::historic_damage::HistoricDamageHistory,
        frame: u32,
        historic_damage_limit: u32,
        projectile: &Projectile,
        impact_pos: Vec3,
        objects: HostObjectRead<'_>,
    ) {
        if projectile.historic_bonus_count <= 0 {
            return;
        }
        let peel = crate::game_logic::weapon_bootstrap::HostHistoricBonusPeel {
            time_frames: projectile.historic_bonus_time_frames,
            count: projectile.historic_bonus_count,
            radius: projectile.historic_bonus_radius,
            bonus_weapon: projectile.historic_bonus_weapon.clone(),
        };
        if !peel.is_active() {
            return;
        }
        let team = objects
            .lookup(&projectile.shooter_id)
            .map(|o| o.team)
            .unwrap_or(crate::game_logic::Team::Neutral);
        let key = if projectile.historic_weapon_key.is_empty() {
            "weapon"
        } else {
            projectile.historic_weapon_key.as_str()
        };
        let _ = historic_bonus.record_impact(
            frame,
            historic_damage_limit,
            key,
            &peel,
            impact_pos,
            projectile.shooter_id,
            team,
        );
    }

    #[cfg(test)]
    pub fn update_projectiles(
        &mut self,
        dt: f32,
        objects: &mut crate::game_logic::HostObjectStore,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) -> Vec<ObjectId> {
        self.update_projectiles_with_countermeasures(
            dt,
            objects,
            None,
            0,
            health_events,
            ownership_events,
        )
    }

    /// Refresh homing aim points from registered object positions.
    pub fn refresh_homing_aims(&mut self, objects: HostObjectRead<'_>) {
        for p in self.projectiles.values_mut() {
            if !p.is_homing {
                continue;
            }
            if let Some(tid) = p.target_id {
                if let Some(tgt) = objects.lookup(&tid) {
                    p.target_position = tgt.get_position();
                }
            }
        }
    }

    fn splash_area_event(
        projectile: &Projectile,
        objects: HostObjectRead<'_>,
        position: Vec3,
        moving_projectile: bool,
    ) -> DamageEvent {
        let live = objects.lookup(&projectile.shooter_id);
        let radius_source_present = moving_projectile || live.is_some();
        let radius_source_id = if moving_projectile {
            projectile.id
        } else {
            projectile.shooter_id
        };
        // Both authored flight modules call WeaponStore::handleProjectileDetonation
        // with a position. Weapon::fireProjectileDetonationWeapon passes a null
        // victim, so every candidate is subject to RadiusDamageAffects.
        let primary_victim = if moving_projectile && projectile.flight.is_some() {
            None
        } else {
            projectile.target_id
        };
        // A moving projectile is created on the firing player's default team
        // (Weapon.cpp:1080). Neutral is a real team, not a missing value:
        // looking up the launcher here can bind a later object with the same ID.
        let shooter_team = if moving_projectile {
            projectile.source_team
        } else {
            live.map(|o| o.team).unwrap_or(projectile.source_team)
        };
        DamageEvent::Area {
            position,
            damage_status_type: projectile.damage_status_type,
            damage: projectile.damage,
            damage_type: projectile.damage_type,
            death_type: projectile.death_type,

            radius: projectile.explosion_radius,
            shooter_id: projectile.shooter_id,
            secondary_damage: projectile.secondary_damage,
            secondary_radius: projectile.secondary_damage_radius,
            shock_wave_amount: projectile.shock_wave_amount,
            shock_wave_radius: projectile.shock_wave_radius,
            shock_wave_taper_off: projectile.shock_wave_taper_off,
            radius_damage_affects: projectile.radius_damage_affects,
            shooter_team,
            shooter_owner_player_id: if moving_projectile {
                projectile.source_owner_player_id
            } else {
                live.and_then(|o| o.owner_player_id)
            },
            shooter_team_instance_name: if moving_projectile {
                String::new()
            } else {
                live.map(|o| o.team_instance_name.clone())
                    .unwrap_or_default()
            },
            shooter_template: if moving_projectile {
                projectile.projectile_object_name.clone()
            } else {
                live.map(|o| o.template_name.clone()).unwrap_or_default()
            },
            radius_source_present,
            radius_source_id,
            radius_source_producer: if moving_projectile {
                Some(projectile.shooter_id)
            } else {
                live.and_then(|o| o.producer_id)
            },
            radius_source_team_id: if moving_projectile {
                projectile.source_projectile_team_id
            } else {
                live.and_then(|o| o.team_instance_id)
            },
            radius_source_pose: moving_projectile.then_some((
                projectile.position,
                (projectile.velocity.x, projectile.velocity.z),
            )),
            primary_victim,
            radius_weapon_name: projectile.historic_weapon_key.clone(),
        }
    }

    /// C++ MissileAIUpdate::detonate: after handleProjectileDetonation, MissileCallsOnDie
    /// applies UNRESISTABLE / DETONATED / maxHealth to the **projectile** so its Die
    /// modules run. Victim splash keeps the weapon DeathType.
    fn collect_virtual_projectile_death(
        projectile: &Projectile,
        receiving_objects: Option<&crate::assets::ReceivingObjectDefinitions>,
    ) -> Option<VirtualProjectileDeath> {
        // Canonical objects finish their own death through the world Body
        // path; this shim is only for virtual projectiles.
        if !projectile.die_on_detonate || projectile.projectile_actor_birth.is_some() {
            return None;
        }
        let name = projectile.projectile_object_name.trim();
        if name.is_empty() {
            return None;
        }
        let Some(definition) = receiving_objects
            .and_then(|definitions| definitions.get(name))
            .map(std::sync::Arc::as_ref)
        else {
            // A receiving catalog miss is authoritative. In particular, an
            // application AssetManager row with the same name cannot supply
            // another session's projectile Die modules.
            return None;
        };
        let mut die_effects = Vec::new();
        for module in &definition.behavior_modules {
            let attrs: Vec<(&str, &str)> = module
                .attributes
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect();
            match module.class_name.to_ascii_lowercase().as_str() {
                "fxlistdie" => {
                    let mut data =
                        crate::game_logic::host_fx_list_die::fx_list_die_from_behavior_attrs(
                            &attrs,
                        );
                    for hit in data.collect_applicable_mux_hits(
                        &[],
                        crate::game_logic::host_usa_pilot::HostDeathType::Detonated,
                        generals_sim::object::VeterancyLevel::Regular,
                        0,
                    ) {
                        if hit.death_fx.is_some() || hit.death_audio.is_some() {
                            die_effects.push(ProjectileDieEffect::Fx {
                                name: hit.death_fx.unwrap_or_default(),
                                audio: hit.death_audio,
                                orient_to_object: hit.orient_to_object,
                            });
                        }
                    }
                }
                "createobjectdie" => {
                    let mux = crate::game_logic::host_fx_list_die::fx_list_die_from_behavior_attrs(
                        &attrs,
                    );
                    if !mux.leftover_die_mux_allows(
                        crate::game_logic::host_usa_pilot::HostDeathType::Detonated,
                        generals_sim::object::VeterancyLevel::Regular,
                        0,
                    ) {
                        continue;
                    }
                    if let Some(ocl) = module
                        .attribute("CreationList")
                        .map(str::trim)
                        .filter(|ocl| !ocl.is_empty() && !ocl.eq_ignore_ascii_case("None"))
                    {
                        die_effects.push(ProjectileDieEffect::Ocl(ocl.to_owned()));
                    }
                }
                _ => {}
            }
        }
        (!die_effects.is_empty()).then(|| VirtualProjectileDeath {
            projectile: VirtualProjectileImpact::capture(projectile),
            effects: die_effects,
        })
    }

    /// C++ `FXList::doFXObj(d->m_garrisonHitKillFX, other, NULL)` on the
    /// building. Must not go through `ProjectileImpactFx` / Weapon.cpp
    /// `doFXPos` detonation (shooter matrix + overrideRadius).
    fn play_garrison_hit_kill_fx(
        objects: HostObjectRead<'_>,
        building_id: ObjectId,
        fx_name: &str,
        fx: &mut dyn FnMut(&str, ProjectileFxObject<'_>),
    ) {
        if !fx_name.is_empty() {
            if let Some(building) = objects.lookup(&building_id) {
                fx(fx_name, ProjectileFxObject::Object(building));
            }
        }
    }

    /// Projectile step with optional America Countermeasures diversion residual.
    #[cfg(test)]
    pub fn update_projectiles_with_countermeasures(
        &mut self,
        dt: f32,
        objects: &mut crate::game_logic::HostObjectStore,
        countermeasures: Option<
            &mut generals_sim::combat::countermeasures::CountermeasuresRegistry,
        >,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) -> Vec<ObjectId> {
        self.update_projectiles_with_relationships(
            dt,
            objects,
            countermeasures,
            frame,
            None,
            None,
            health_events,
            ownership_events,
        )
    }

    /// Projectile step that applies RadiusDamageAffects via GameWorld player relationships.

    #[cfg(test)]
    pub fn update_projectiles_with_relationships(
        &mut self,
        dt: f32,
        objects: &mut crate::game_logic::HostObjectStore,
        countermeasures: Option<
            &mut generals_sim::combat::countermeasures::CountermeasuresRegistry,
        >,
        frame: u32,
        players: Option<&HashMap<u32, crate::game_logic::Player>>,
        team_factory: Option<&gamelogic::team::TeamFactoryHandle>,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) -> Vec<ObjectId> {
        self.update_projectiles_with_relationships_and_terrain(
            dt,
            objects,
            countermeasures,
            frame,
            players,
            team_factory,
            health_events,
            None,
            ownership_events,
        )
    }

    #[cfg(test)]
    pub(crate) fn update_projectiles_with_relationships_and_terrain(
        &mut self,
        dt: f32,
        objects: &mut crate::game_logic::HostObjectStore,
        countermeasures: Option<
            &mut generals_sim::combat::countermeasures::CountermeasuresRegistry,
        >,
        frame: u32,
        players: Option<&HashMap<u32, crate::game_logic::Player>>,
        team_factory: Option<&gamelogic::team::TeamFactoryHandle>,
        health_events: &mut crate::game_logic::HostHealthEvents,
        terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) -> Vec<ObjectId> {
        let ids = self.projectile_update_ids();
        let limit = self.historic_damage_limit();
        let mut countermeasures = countermeasures;
        let mut retired = Vec::new();
        for id in ids {
            let (damage_events, removals) = self.prepare_projectile_impact(
                id,
                dt,
                objects,
                countermeasures.as_deref_mut(),
                frame,
                terrain,
                ownership_events,
                limit,
            );
            self.apply_damage_events(
                &damage_events,
                objects,
                players,
                team_factory,
                frame,
                health_events,
                ownership_events,
            );
            retired.extend(removals);
        }
        self.retire_projectile_impacts(&retired);
        retired
    }

    /// Test-only flight collection for fixtures that supply no Body callbacks.
    #[cfg(test)]
    pub(in crate::game_logic) fn prepare_projectile_impacts(
        &mut self,
        dt: f32,
        objects: &mut crate::game_logic::HostObjectStore,
        mut countermeasures: Option<
            &mut generals_sim::combat::countermeasures::CountermeasuresRegistry,
        >,
        frame: u32,
        terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) -> (Vec<DamageEvent>, Vec<ObjectId>) {
        let ids = self.projectile_update_ids();
        let limit = self.historic_damage_limit();
        let mut events = Vec::new();
        let mut retired = Vec::new();
        for id in ids {
            let (hits, removals) = self.prepare_projectile_impact(
                id,
                dt,
                objects,
                countermeasures.as_deref_mut(),
                frame,
                terrain,
                ownership_events,
                limit,
            );
            events.extend(hits);
            retired.extend(removals);
        }
        (events, retired)
    }

    /// Stable encounter order for the current projectile pass. Impacts mutate
    /// actors immediately, including kills and veterancy, so the lookup map's
    /// randomized iteration order cannot drive callbacks. The original
    /// UpdateModule heap's equal-priority ordering is tracked in hq-om90a.
    pub(in crate::game_logic) fn projectile_update_ids(&self) -> Vec<ObjectId> {
        let mut ids: Vec<_> = self.projectiles.as_map().keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Existing physical removal boundary after all selected callbacks complete.
    #[cfg(test)]
    pub(in crate::game_logic) fn retire_projectile_impacts(
        &mut self,
        projectiles_to_remove: &[ObjectId],
    ) {
        // CPP destroyObject marks destruction before later physical removal.
        // Full per-module deletion phases remain tracked in hq-om90a.
        // The observation importer discovers retirement from this canonical map.
        for proj_id in projectiles_to_remove {
            self.remove_projectile(*proj_id);
        }
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn apply_damage_events(
        &mut self,
        damage_events: &[DamageEvent],
        objects: &mut crate::game_logic::HostObjectStore,
        players: Option<&HashMap<u32, crate::game_logic::Player>>,
        team_factory: Option<&gamelogic::team::TeamFactoryHandle>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) {
        for hit in damage_events {
            match hit {
                DamageEvent::Direct {
                    target_id,
                    damage,
                    damage_type,
                    death_type,
                    shooter_id,
                    damage_status_type,
                    ..
                } => {
                    let context = crate::game_logic::object::DamageHitContext::new(
                        objects.get(shooter_id),
                        None,
                        *damage_type,
                    )
                    .with_damage_status(*damage_status_type);
                    if let Some(target) = objects.get_mut(target_id) {
                        let before = target.health.current;
                        let destroyed = target.take_damage_with_context(
                            *damage,
                            Some(*shooter_id),
                            *damage_type,
                            *death_type,
                            None,
                            frame,
                            &context,
                            health_events,
                            Some(ownership_events),
                        );
                        let hp_lost = (before - target.health.current).max(0.0);
                        self.note_kill_for_on_die(
                            *target_id,
                            before,
                            destroyed,
                            target.health.is_alive(),
                            target.status.on_die_started,
                        );
                        self.queue_under_attack_if_dealt(*target_id, *damage_type, hp_lost);
                        if destroyed {
                            log::debug!(
                                "Projectile destroyed object {} (damage: {:.1}, type: {:?})",
                                target_id,
                                damage,
                                damage_type,
                            );
                        }
                    }
                }
                DamageEvent::Area {
                    position,
                    damage,
                    damage_type,
                    death_type,
                    damage_status_type,
                    radius,
                    secondary_damage,
                    secondary_radius,
                    shock_wave_amount,
                    shock_wave_radius,
                    shock_wave_taper_off,
                    shooter_id,
                    radius_damage_affects,
                    radius_source_present,
                    radius_source_id,
                    radius_source_producer,
                    radius_source_team_id,
                    radius_source_pose,
                    shooter_owner_player_id,
                    shooter_team_instance_name,
                    shooter_template,
                    primary_victim,
                    radius_weapon_name,
                    shooter_team,
                } => {
                    let context = crate::game_logic::object::DamageHitContext::new(
                        objects.get(shooter_id),
                        None,
                        *damage_type,
                    )
                    .with_damage_status(*damage_status_type);
                    let primary_r = *radius;
                    let secondary_r = (*secondary_radius).max(0.0);
                    let outer = primary_r.max(secondary_r);
                    let shooter_pos = radius_source_pose
                        .map(|(position, _)| position)
                        .or_else(|| objects.get(shooter_id).map(|s| s.get_position()));
                    let shooter_producer = *radius_source_producer;
                    let shooter_dir_xz = radius_source_pose
                        .map(|(_, direction)| direction)
                        .or_else(|| objects.get(shooter_id).map(|s| s.unit_direction_xz()));
                    let radius_damage_angle = leftover_radius_damage_angle(radius_weapon_name);
                    for (vid, obj) in objects.registered_mut() {
                        let op = obj.get_position();
                        let distance_squared = splash_distance_squared(*position, obj);
                        if distance_squared >= outer * outer {
                            continue;
                        }
                        let is_primary = *primary_victim == Some(*vid);
                        let victim_relationship = match players {
                            Some(map) if team_factory.is_some() => {
                                crate::game_logic::GameLogic::object_relationship_from_identities(
                                    team_factory.expect("guarded Some"),
                                    map,
                                    obj.owner_player_id,
                                    obj.team_instance_id,
                                    &obj.team_instance_name,
                                    *shooter_owner_player_id,
                                    *radius_source_team_id,
                                    shooter_team_instance_name,
                                )
                            }
                            // C++ curVictim->getRelationship(source) is
                            // ownership-driven; the live host falls back to
                            // the frozen launch teams when no player registry
                            // is wired into this combat pass.
                            Some(_map) if obj.owner_player_id == *shooter_owner_player_id => {
                                game_engine::common::game_common::Relationship::Allies
                            }
                            Some(map) => {
                                let _ = map;
                                if obj.team == *shooter_team {
                                    game_engine::common::game_common::Relationship::Allies
                                } else {
                                    game_engine::common::game_common::Relationship::Neutral
                                }
                            }
                            None if obj.team == *shooter_team => {
                                game_engine::common::game_common::Relationship::Allies
                            }
                            None => game_engine::common::game_common::Relationship::Neutral,
                        };
                        // Weapon.cpp:1313-1376. Sim owns primary-victim
                        // exemption, KILLS_SELF precedence, self/producer,
                        // similar/airborne gates, and relationship-mask order.
                        let admission = generals_sim::combat::damage_admission::evaluate_radius_victim_admission(
                            *radius_damage_affects,
                            *radius_source_present,
                            *radius_source_id,
                            *vid,
                            is_primary,
                            shooter_producer,
                            || {
                                crate::game_logic::weapon_bootstrap::splash_templates_equivalent(
                                    shooter_template,
                                    &obj.template_name,
                                )
                            },
                            || victim_relationship,
                            || obj.is_significantly_above_terrain(),
                            || victim_relationship,
                        );
                        let kills_self = match admission {
                            generals_sim::combat::damage_admission::RadiusVictimAdmission::Admit => false,
                            generals_sim::combat::damage_admission::RadiusVictimAdmission::KillSelf => true,
                            generals_sim::combat::damage_admission::RadiusVictimAdmission::Skip => continue,
                        };
                        let host_to_cpp = |v: Vec3| Vec3::new(v.x, v.z, v.y);
                        let cpp_to_host = |v: Vec3| Vec3::new(v.x, v.z, v.y);
                        let source_position = shooter_pos.map(host_to_cpp);
                        let source_x_axis =
                            shooter_dir_xz.map(|(x, z)| host_to_cpp(Vec3::new(x, 0.0, z)));
                        if !generals_sim::combat::damage_admission::radius_damage_cone_allows(
                            radius_damage_angle,
                            source_position,
                            source_x_axis,
                            host_to_cpp(op),
                        ) {
                            continue;
                        }
                        // Weapon.cpp:1378-1468 amount/shock/attribution input
                        // construction is sim-owned. This legacy resolver already
                        // transports launcher attribution as shooter_id.
                        let hit = generals_sim::combat::damage_admission::build_damage_victim_hit(
                            *vid,
                            host_to_cpp(op),
                            distance_squared,
                            kills_self,
                            if *radius_source_present {
                                source_position.map(|position| {
                                    generals_sim::combat::damage_admission::DamageSourceFacts {
                                        position,
                                        x_axis: source_x_axis.unwrap_or(Vec3::ZERO),
                                        producer_id: shooter_producer,
                                        controlling_player_mask: 0,
                                        projectile_launcher_id: (*shooter_id != *radius_source_id)
                                            .then_some(*shooter_id),
                                    }
                                })
                            } else {
                                None
                            },
                            generals_sim::combat::damage_admission::DamageHitWeaponFacts {
                                source_id: *radius_source_id,
                                primary_damage: *damage,
                                secondary_damage: *secondary_damage,
                                primary_radius: primary_r,
                                shock_wave_amount: *shock_wave_amount,
                                shock_wave_radius: *shock_wave_radius,
                                shock_wave_taper_off: *shock_wave_taper_off,
                            },
                        );
                        let before = obj.health.current;
                        let destroyed = obj.take_damage_with_context(
                            hit.amount,
                            Some(*shooter_id),
                            *damage_type,
                            *death_type,
                            None,
                            frame,
                            &context,
                            health_events,
                            Some(ownership_events),
                        );
                        let hp_lost = (before - obj.health.current).max(0.0);
                        self.note_kill_for_on_die(
                            *vid,
                            before,
                            destroyed,
                            obj.health.is_alive(),
                            obj.status.on_die_started,
                        );
                        self.queue_under_attack_if_dealt(*vid, *damage_type, hp_lost);
                        if let Some(force) =
                            generals_sim::combat::damage_admission::evaluate_shockwave_force(
                                hit.shock_wave_vector,
                                *shock_wave_amount,
                                *shock_wave_radius,
                                *shock_wave_taper_off,
                            )
                            .map(cpp_to_host)
                        {
                            let _ = obj.apply_shock_wave_impulse(force);
                        }
                    }
                }
            }
        }
    }

    #[cfg(test)]
    fn apply_projectileless_delayed_shot(
        &mut self,
        shot: &LiveProjectilelessDelayedDamage,
        objects: &mut crate::game_logic::HostObjectStore,
        players: Option<&HashMap<u32, crate::game_logic::Player>>,
        frame: u32,
        historic_damage_limit: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) {
        let events = self.prepare_projectileless_delayed_shot(
            shot,
            objects.read(),
            frame,
            historic_damage_limit,
            leftover_radius_damage_angle(&shot.pending.historic_weapon_key),
        );
        self.apply_damage_events(
            &events,
            objects,
            players,
            None,
            frame,
            health_events,
            ownership_events,
        );
    }

    /// Prepare just this impact; the owner completes it before preparing another.
    pub(in crate::game_logic) fn prepare_projectileless_delayed_shot(
        &mut self,
        shot: &LiveProjectilelessDelayedDamage,
        objects: HostObjectRead<'_>,
        frame: u32,
        historic_damage_limit: u32,
        radius_damage_angle: f32,
    ) -> Vec<DamageEvent> {
        let p = &shot.pending;
        let mut proj = Projectile::new(
            ObjectId(0),
            p.shooter_pos,
            shot.damage_pos,
            p.damage,
            p.damage_type,
            p.shooter_id,
            shot.damage_id,
        );
        proj.death_type = p.death_type;
        proj.explosion_radius = p.splash_radius.max(0.0);
        proj.secondary_damage = p.secondary_damage;
        proj.secondary_damage_radius = p.secondary_damage_radius;
        proj.shock_wave_amount = p.shock_wave_amount;
        proj.shock_wave_radius = p.shock_wave_radius;
        proj.shock_wave_taper_off = p.shock_wave_taper_off;
        proj.radius_damage_affects = p.radius_damage_affects;
        proj.source_team = p
            .source_context
            .map(|c| c.source_team)
            .unwrap_or(crate::game_logic::Team::Neutral);
        proj.source_owner_player_id = p
            .source_context
            .and_then(|c| c.source_owner_player_id)
            .or_else(|| {
                objects
                    .lookup(&p.shooter_id)
                    .and_then(|o| o.owner_player_id)
            });
        proj.source_team_instance_name = objects
            .lookup(&p.shooter_id)
            .map(|o| o.team_instance_name.clone())
            .unwrap_or_default();
        proj.source_veterancy = p
            .source_context
            .map(|c| c.source_veterancy)
            .unwrap_or(crate::game_logic::VeterancyLevel::Rookie);
        proj.historic_weapon_key = p.historic_weapon_key.clone();
        proj.damage_status_type = p.damage_status_type;
        proj.historic_bonus_time_frames = p.historic_bonus_time_frames;
        proj.historic_bonus_count = p.historic_bonus_count;
        proj.historic_bonus_radius = p.historic_bonus_radius;
        proj.historic_bonus_weapon = p.historic_bonus_weapon.clone();
        proj.detonation_fx_name = p.detonation_fx_name.clone();
        proj.detonation_ocl_name = p.detonation_ocl_name.clone();

        Self::maybe_record_historic_bonus(
            &mut self.historic_bonus,
            frame,
            historic_damage_limit,
            &proj,
            shot.damage_pos,
            objects,
        );
        // C++ dealDamageInternal resolves the victim's live position at impact;
        // the stored position is only the fallback for a victim already gone.
        let victim = shot.damage_id.and_then(|id| objects.lookup(&id));
        let position = victim.map_or(shot.damage_pos, Object::get_position);
        let mut events = Vec::new();
        if proj.explosion_radius > 0.0 || proj.secondary_damage_radius > 0.0 {
            events.push(Self::splash_area_event(&proj, objects, position, false));
        } else if let Some(target) = victim {
            // RadiusDamageAngle gates even the radius-zero direct victim
            // (Weapon.cpp cone check runs before both damage paths).
            let (source_pos, facing) = splash_cone_source(objects.lookup(&p.shooter_id));
            if radius_damage_cone_allows(radius_damage_angle, source_pos, facing, position) {
                events.push(DamageEvent::Direct {
                    target_id: target.id,
                    position,
                    damage: proj.damage,
                    damage_type: proj.damage_type,
                    death_type: proj.death_type,
                    shooter_id: proj.shooter_id,
                    damage_status_type: proj.damage_status_type,
                });
            }
        }
        if !proj.detonation_fx_name.is_empty() || !proj.detonation_ocl_name.is_empty() {
            self.impact_fx.push(ProjectileImpactFx {
                position: shot.damage_pos,
                shooter_id: proj.shooter_id,
                detonation_source: ProjectileDetonationSource::DelayedDamage,
                target_id: shot.damage_id,
                detonation_fx_name: proj.detonation_fx_name.clone(),
                detonation_ocl_name: proj.detonation_ocl_name.clone(),
                source_team: proj.source_team,
                source_veterancy: proj.source_veterancy,
                source_orientation: 0.0,
                source_velocity: Vec3::ZERO,
            });
        }
        events
    }

    /// Get all active projectiles
    pub fn get_projectiles(&self) -> &HashMap<ObjectId, Projectile> {
        self.projectiles.as_map()
    }

    pub(in crate::game_logic) fn take_historic_bonus_firestorms(
        &mut self,
    ) -> Vec<generals_sim::combat::historic_damage::PendingHistoricFirestorm> {
        self.historic_bonus.drain_pending_firestorms()
    }

    /// Clear all projectiles
    pub fn clear(&mut self) {
        self.projectiles.clear();
    }
}

/// Lazy host object/registry facts for the sim-owned missile decoy decision.
struct HostCountermeasureDiversionWorld<'objects, 'registry> {
    objects: HostObjectRead<'objects>,
    registry: &'registry generals_sim::combat::countermeasures::CountermeasuresRegistry,
}

impl generals_sim::combat::countermeasure_diversion::CountermeasureDiversionWorld
    for HostCountermeasureDiversionWorld<'_, '_>
{
    fn victim_exists(&mut self, victim_id: ObjectId) -> bool {
        self.objects.lookup(&victim_id).is_some()
    }

    fn select_diversion_target(&mut self, victim_id: ObjectId) -> Option<(ObjectId, Vec3)> {
        use generals_sim::combat::countermeasures::calculate_countermeasure_to_divert_to;

        let victim = self.objects.lookup(&victim_id)?;
        let victim_pos = victim.get_position();
        let aircraft_xz = (victim_pos.x, victim_pos.z);
        let flare_xz: Vec<(ObjectId, f32, f32)> = self
            .objects
            .registered()
            .filter(|(_, object)| {
                // C++ `findObjectByID` does not screen the flare's health or
                // death state; CountermeasuresBehavior removes IDs only after
                // the object itself can no longer be resolved.
                object.countermeasure_flare && object.producer_id == Some(victim_id)
            })
            .map(|(id, object)| {
                let position = object.get_position();
                (*id, position.x, position.z)
            })
            .collect();
        let flare_id = calculate_countermeasure_to_divert_to(
            self.registry,
            victim_id,
            aircraft_xz,
            &flare_xz,
        )?;
        self.objects
            .lookup(&flare_id)
            .map(|flare| (flare_id, flare.get_position()))
    }
}

/// Weapon.cpp:1144-1155 reporting is complete at launch. This update half is
/// only MissileAIUpdate.cpp:638-660. The timer gate, no-damage ordering,
/// tracked-victim requirement, retarget state mutation, and newest-volley
/// selection rule are sim-owned; this adapter supplies lazy receiving-world
/// object facts and performs no decision of its own.
fn apply_countermeasure_report_and_decoy(
    projectile: &mut Projectile,
    _proj_id: ObjectId,
    objects: HostObjectRead<'_>,
    reg: &mut generals_sim::combat::countermeasures::CountermeasuresRegistry,
    frame: u32,
) {
    projectile.countermeasure_diversion_step(
        frame,
        &mut HostCountermeasureDiversionWorld {
            objects,
            registry: reg,
        },
    );
}

/// Weapon.cpp's FROM_BOUNDINGSPHERE_3D measures from the impact coordinate
/// to the victim's geometry center, then subtracts the bounding sphere.
pub(crate) fn splash_distance_squared(impact: Vec3, victim: &Object) -> f32 {
    let position = victim.get_position();
    let dx = position.x - impact.x;
    let dy = position.z - impact.z;
    let dz = position.y + victim.geometry_info().center_height() - impact.y;
    let center_distance_squared = dx * dx + dy * dy + dz * dz;
    generals_sim::object::sphere_edge_distance_squared(
        center_distance_squared,
        victim_splash_sphere_radius(victim),
    )
}

/// Mine trigger distance with the caller's supplied sphere radius.
pub(crate) fn splash_from_bounding_sphere_3d(
    center: Vec3,
    victim_pos: Vec3,
    victim_sphere: f32,
) -> f32 {
    let center_dist = victim_pos.distance(center);
    let sphere = victim_sphere.max(0.0);
    if center_dist <= sphere {
        0.0
    } else {
        center_dist - sphere
    }
}

pub(crate) fn victim_splash_sphere_radius(obj: &Object) -> f32 {
    let geom = &(*obj.geometry_info());
    crate::game_logic::host_battlemaster::leftover_horde_bounding_sphere_radius(
        geom.authored,
        geom.bounding_sphere_radius(),
        obj.selection_radius,
    )
}

/// Leftover `WeaponTemplate::radius_damage_angle`. Missing name / store miss → C++ PI (full circle).
pub(crate) fn leftover_radius_damage_angle(weapon_name: &str) -> f32 {
    if weapon_name.is_empty() {
        return std::f32::consts::PI;
    }
    crate::game_logic::weapon_bootstrap::with_host_weapon_store(|store| {
        store
            .find_weapon_template(weapon_name)
            .map(|wt| wt.radius_damage_angle)
    })
    .ok()
    .flatten()
    .unwrap_or(std::f32::consts::PI)
}

/// Live source pose/facing pair for the leftover damage cone, using the
/// transform X vector (Weapon.cpp reads sourceObj->getTransform()->Get_X_Vector(),
/// so a pitched source matters). A missing source yields `(None, None)`,
/// which the cone check rejects for `angle < PI`.
pub(in crate::game_logic) fn splash_cone_source(
    source: Option<&Object>,
) -> (Option<Vec3>, Option<Vec3>) {
    (
        source.map(Object::get_position),
        source.map(|object| object.get_transform_matrix().x_axis.truncate()),
    )
}

/// Leftover `dealDamageInternal` cone (Weapon.cpp:1393-1408).
/// `allowed_angle < PI` gates damage to the source facing cone; missing
/// source pose or direction skips the victim.
pub(in crate::game_logic) fn radius_damage_cone_allows(
    allowed_angle: f32,
    source_pos: Option<Vec3>,
    source_direction: Option<Vec3>,
    victim_pos: Vec3,
) -> bool {
    if allowed_angle >= std::f32::consts::PI {
        return true;
    }
    let Some(source_pos) = source_pos else {
        return false;
    };
    let Some(source_dir) = source_direction else {
        return false;
    };
    let damage_dir = victim_pos - source_pos;
    let source_n = source_dir.normalize_or_zero();
    let damage_n = damage_dir.normalize_or_zero();
    source_n.dot(damage_n) >= allowed_angle.cos()
}

/// Leftover `deal_damage_internal` cone (Weapon.cpp:1393-1408).
/// `allowed_angle < PI` gates splash to the source facing cone; missing source skips the victim.
pub(crate) fn leftover_radius_damage_cone_allows(
    allowed_angle: f32,
    source_pos: Option<Vec3>,
    source_dir_xz: Option<(f32, f32)>,
    victim_pos: Vec3,
) -> bool {
    radius_damage_cone_allows(
        allowed_angle,
        source_pos,
        source_dir_xz.map(|(x, z)| Vec3::new(x, 0.0, z)),
        victim_pos,
    )
}
