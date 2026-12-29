//! Mine, demo trap and charge placement.

use super::*;

impl GameLogic {
    /// Place a residual land mine at `position` for `team`.
    pub fn place_land_mine(
        &mut self,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
    ) -> Option<ObjectId> {
        self.place_land_mine_with_effects(team, position, producer, &mut Default::default())
    }

    pub(crate) fn place_land_mine_with_effects(
        &mut self,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.place_mine_kind_with_effects(
            crate::game_logic::host_mines::HostMineKind::LandMine,
            "TestLandMine",
            team,
            position,
            producer,
            None,
            None,
            effects,
        )
    }

    /// Place a residual GLA demo trap (proximity mode, standard detonation).
    pub fn place_demo_trap(
        &mut self,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
    ) -> Option<ObjectId> {
        self.place_demo_trap_with_effects(team, position, producer, &mut Default::default())
    }

    pub(crate) fn place_demo_trap_with_effects(
        &mut self,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.place_demo_trap_named_with_effects(
            "TestDemoTrap",
            team,
            position,
            producer,
            false,
            effects,
        )
    }

    #[cfg(test)]
    /// Place a residual demo trap with Chem/Demo/Standard profile from template name.
    ///
    /// `has_gamma` applies Chem Gamma death weapon residual when true.
    pub fn place_demo_trap_named(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        has_gamma: bool,
    ) -> Option<ObjectId> {
        self.place_demo_trap_named_with_effects(
            template_name,
            team,
            position,
            producer,
            has_gamma,
            &mut Default::default(),
        )
    }

    pub(crate) fn place_demo_trap_named_with_effects(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        has_gamma: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_mines::{HostMineData, HostMineKind, demo_trap_profile};

        self.ensure_mine_template(template_name, HostMineKind::DemoTrap);
        // C++ SpecialAbilityUpdate.cpp:1628 createSpecialObject uses
        // `getObject()->getTeam()` — the demo trap joins the EXACT team of
        // the planter object, so with two same-faction players the owner is
        // the producer's exact controlling player, never a first-faction-match
        // lookup. Unresolved/ownerless producers keep the legacy team-only
        // fallback (residual producer chain links can legitimately be gone).
        let source_owner_player_id = producer.and_then(|pid| {
            let source = self.objects.get(&pid)?;
            if source.owner_player_id.is_some() {
                self.player_owner_for_host_object(source)
            } else {
                None
            }
        });
        let id = self.create_object_for_owner_or_team_with_effects(
            template_name,
            team,
            source_owner_player_id,
            position,
            None,
            effects,
        )?;
        // Bound DemoTrapUpdate templates keep the factory-admitted runtime:
        // C++ createObject + setProducer only — no residual profile, weapon
        // strip, KindOf add, stealth grant, or invented place audio.
        {
            let object = self.objects.get_mut(&id)?;
            if object
                .get_template()
                .modules.receiving_object_definition
                .as_deref()
                .is_some_and(|definition| {
                    definition.behavior_modules.iter().any(|module| {
                        module.class_name.eq_ignore_ascii_case("DemoTrapUpdate")
                    })
                })
            {
                object.work.producer_id = producer;
                if let Some(data) = object
                    .effects.mine_data
                    .as_mut()
                    .filter(|data| data.kind == HostMineKind::DemoTrap)
                {
                    data.producer_id = producer;
                }
                #[cfg(test)] { self.observations.support.mine_places = self.observations.support.mine_places.saturating_add(1); }
                return Some(id);
            }
        }
        let profile = demo_trap_profile(template_name, has_gamma, false);
        let mut data = HostMineData::demo_trap_with_profile(profile);
        if let Some(p) = producer {
            data = data.with_producer(p);
        }
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.effects.mine_data = Some(Box::new(data));
            obj.work.producer_id = producer;

            obj.movement.max_speed = 0.0;
            obj.armament.weapon = None;
            obj.armament.secondary_weapon = None;
            obj.template_mut().add_kind_of(KindOf::DemoTrap);
            obj.apply_mine_innate_stealth();
        }
        #[cfg(test)] { self.observations.support.mine_places = self.observations.support.mine_places.saturating_add(1); }
        self.queue_audio_event(
            AudioEventRequest::new(HostMineKind::DemoTrap.place_audio())
                .with_object(id)
                .with_position(position)
                .with_priority(150),
        );
        Some(id)
    }

    #[cfg(test)]
    /// Place a residual timed demo charge (detonates after delay frames).
    pub fn place_timed_demo_charge(
        &mut self,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        attach_to: Option<ObjectId>,
        delay_frames: Option<u32>,
    ) -> Option<ObjectId> {
        self.place_timed_demo_charge_with_effects(
            team,
            position,
            producer,
            attach_to,
            delay_frames,
            &mut Default::default(),
        )
    }

    pub(crate) fn place_timed_demo_charge_with_effects(
        &mut self,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        attach_to: Option<ObjectId>,
        delay_frames: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_mines::{
            retail_timed_charge_lifetime_frames, retail_timed_charge_template,
            HostMineKind,
        };
        if let Some(placed) = producer.and_then(|planter| {
            self.try_place_charge_from_authored_ability(
                planter,
                HostMineKind::TimedDemoCharge,
                attach_to,
                position,
                effects,
            )
        }) {
            return placed;
        }
        let producer_template =
            producer.and_then(|pid| self.objects.get(&pid).map(|o| o.identity.template_name.clone()));
        let template_name = retail_timed_charge_template(producer_template.as_deref());
        let delay =
            delay_frames.or_else(|| Some(retail_timed_charge_lifetime_frames(template_name)));
        self.place_mine_kind_with_effects(
            crate::game_logic::host_mines::HostMineKind::TimedDemoCharge,
            template_name,
            team,
            position,
            producer,
            attach_to,
            delay,
            effects,
        )
    }

    #[cfg(test)]
    /// Place a residual remote demo charge (no auto-timer; remote detonate only).
    /// Fail-closed: not full StickyBombUpdate attach bones / max-charge list.
    pub fn place_remote_demo_charge(
        &mut self,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        attach_to: Option<ObjectId>,
    ) -> Option<ObjectId> {
        self.place_remote_demo_charge_with_effects(
            team,
            position,
            producer,
            attach_to,
            &mut Default::default(),
        )
    }

    pub(crate) fn place_remote_demo_charge_with_effects(
        &mut self,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        attach_to: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_mines::{
            HostMineKind, BURTON_REMOTE_CHARGE_OBJECT,
        };
        if let Some(placed) = producer.and_then(|planter| {
            self.try_place_charge_from_authored_ability(
                planter,
                HostMineKind::RemoteDemoCharge,
                attach_to,
                position,
                effects,
            )
        }) {
            return placed;
        }
        self.place_mine_kind_with_effects(
            crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge,
            BURTON_REMOTE_CHARGE_OBJECT,
            team,
            position,
            producer,
            attach_to,
            None,
            effects,
        )
    }

    #[cfg(test)]
    /// Detonate all residual remote demo charges planted by any of `producers`.
    /// Matches C++ SPECIAL_REMOTE_CHARGES no-target path (StickyBombUpdate::detonate).
    /// Returns the number of charges detonated.
    pub fn detonate_remote_demo_charges(&mut self, producers: &[ObjectId]) -> generals_sim::GameLogicResult<u32> {
        self.detonate_remote_demo_charges_with_effects(producers, &mut Default::default())
    }

    pub(crate) fn detonate_remote_demo_charges_with_effects(
        &mut self,
        producers: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        use crate::game_logic::host_mines::HostMineDetonateReason;

        if producers.is_empty() {
            return Ok(0);
        }
        let producer_set: std::collections::HashSet<ObjectId> = producers.iter().copied().collect();
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                let producer = obj.remote_charge_planter()?;
                if !producer_set.contains(&producer) {
                    return None;
                }
                Some(*id)
            })
            .collect();

        let mut count = 0u32;
        for mine_id in due {
            if self.detonate_mine_internal_with_effects(
                mine_id,
                HostMineDetonateReason::Manual,
                None,
                effects,
            )? {
                count = count.saturating_add(1);
            }
        }
        if count > 0 {
            self.special_ops.unit_abilities.hero_abilities.record_remote_charge_detonate(count);
        }
        Ok(count)
    }

    /// C++ GenerateMinefieldBehavior::placeMineAt underwater / cliff / under-structure skip.
    pub(super) fn mine_spot_blocked(&self, pos: Vec3) -> bool {
        use crate::game_logic::host_mines::{LAND_MINE_GEOMETRY_RADIUS, mine_spot_under_structure};
        if self.is_underwater_at(pos) || self.terrain_is_cliff_at(pos) {
            return true;
        }
        self.objects.registered_values().any(|obj| {
            obj.is_alive()
                && obj.is_kind_of(KindOf::Structure)
                && mine_spot_under_structure(
                    pos,
                    obj.get_position(),
                    obj.display.selection_radius
                        .max(obj.thing().geometry.radius)
                        .max(1.0),
                    LAND_MINE_GEOMETRY_RADIUS,
                )
        })
    }

    /// Place a named land-mine template (ChinaStandardMine / ChinaClusterMine / EMP).
    pub fn place_land_mine_named(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
    ) -> Option<ObjectId> {
        self.place_land_mine_named_with_effects(
            template_name,
            team,
            position,
            producer,
            &mut Default::default(),
        )
    }

    pub(crate) fn place_land_mine_named_with_effects(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.place_land_mine_named_with_interpreter_and_effects(
            template_name,
            team,
            position,
            producer,
            None,
            effects,
        )
    }

    pub(crate) fn place_land_mine_named_with_interpreter_and_effects(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.place_mine_kind_with_interpreter_and_effects(
            crate::game_logic::host_mines::HostMineKind::LandMine,
            template_name,
            team,
            position,
            producer,
            None,
            None,
            interpreter,
            effects,
        )
    }

    /// C++ GenerateMinefieldBehavior upgradeImplementation + EMP swap update().
    pub(in super::super::super) fn apply_structure_minefield_upgrade_with_interpreter_and_effects(
        &mut self,
        object_id: ObjectId,
        upgrade: &str,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_mines::is_china_standard_mines_upgrade;
        if !is_china_standard_mines_upgrade(upgrade)
            || self.objects.generated_minefield(object_id).is_some()
        {
            return 0;
        }
        let Some(object) = self.objects.get(&object_id) else {
            return 0;
        };
        if !object.is_alive() || !object.is_kind_of(KindOf::Structure) {
            return 0;
        }
        let Some(spec) = structure_minefield_spec(object) else {
            return 0;
        };
        if spec.triggers.is_some_and(|triggers| {
            !triggers.split_whitespace().any(|trigger| trigger.eq_ignore_ascii_case(upgrade))
        }) {
            return 0;
        }
        let template = spec.initial.to_owned();
        let circular = spec.circular;
        self.place_generated_structure_mines(object_id, &template, circular, false, interpreter, effects)
    }

    pub(in crate::game_logic) fn update_generated_minefields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_mines::UPGRADE_CHINA_EMP_MINES;
        if !self.objects.has_generated_minefields() {
            return;
        }
        let ready: Vec<_> = self.objects.registered().filter_map(|(id, object)| {
            let field = self.objects.generated_minefield(*id)?;
            if field.upgraded || !object.is_alive()
                || !object.has_object_upgrade_complete(UPGRADE_CHINA_EMP_MINES)
            {
                return None;
            }
            let spec = structure_minefield_spec(object)?;
            Some((*id, spec.upgraded?.to_owned(), spec.circular))
        }).collect();
        for (generator, template, circular) in ready {
            if self.objects.get(&generator).is_none_or(|object| !object.is_alive()) {
                continue;
            }
            let Some(old) = self.objects.upgrade_generated_minefield(generator) else {
                continue;
            };
            // C++ GenerateMinefieldBehavior::update only destroys IDs in m_mineList.
            for mine in old {
                if self.objects.get(&mine).is_some_and(|object| {
                    object.effects.mine_data.as_ref().is_some_and(|data| data.producer_id == Some(generator))
                }) {
                    let _ = self.destroy_object_with_effects(mine, effects);
                }
            }
            self.place_generated_structure_mines(generator, &template, circular, true, None, effects);
        }
    }

    fn place_generated_structure_mines(
        &mut self,
        generator: ObjectId,
        template: &str,
        circular: bool,
        upgraded: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_mines::structure_minefield_positions_for_geom;
        let Some(object) = self.objects.get(&generator) else {
            return 0;
        };
        let team = object.team;
        let position = object.get_position();
        let geometry = &object.thing().geometry;
        let major = object.display.selection_radius.max(geometry.radius)
            .max(((geometry.bounds_max.x - geometry.bounds_min.x).abs()) * 0.5).max(1.0);
        let minor = geometry.radius
            .max(((geometry.bounds_max.z - geometry.bounds_min.z).abs()) * 0.5).max(1.0);
        let is_box = !circular && (major - minor).abs() > 1.0;

        // C++ latches m_generated even if every attempted spot rejects placement.
        if !upgraded {
            self.objects.replace_generated_minefield(
                generator,
                Some(generals_sim::object::GeneratedMinefield {
                    upgraded: false,
                    mines: Vec::new(),
                }),
            );
        }
        let mut placed = 0u32;
        for mut spot in structure_minefield_positions_for_geom(position, major, minor, is_box) {
            // C++ GenerateMinefieldBehavior.cpp:246,307: snap each ring/line mine
            // to local ground height before placement and collision checks.
            if let Some(ground_y) = self.terrain_height_at(spot) {
                spot.y = ground_y;
            }
            if self.mine_spot_blocked(spot) {
                continue;
            }
            if let Some(mine) = self.place_land_mine_named_with_interpreter_and_effects(
                template, team, spot, Some(generator), interpreter, effects,
            ) {
                self.objects.record_generated_mine(generator, mine);
                placed = placed.saturating_add(1);
            }
        }
        #[cfg(test)] { self.observations.construction.structure_minefield_placements = self.observations.construction.structure_minefield_placements.saturating_add(placed); }
        placed
    }

    /// C++ LandMineInterface::setScootParms(start, dest) after placeMineAt.
    pub(super) fn apply_land_mine_scoot_with_effects(
        &mut self,
        mine_id: ObjectId,
        start: Vec3,
        dest: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.timing.frame;
        let ground_y = self.terrain_height_at(dest).unwrap_or(dest.y);
        let Some(obj) = self.objects.get_mut(&mine_id) else {
            return;
        };
        let Some(md) = obj.effects.mine_data.as_mut() else {
            return;
        };
        if !matches!(
            md.kind,
            crate::game_logic::host_mines::HostMineKind::LandMine
        ) {
            return;
        }
        let spawn = md.set_scoot_parms(start, dest, ground_y);
        let _ = obj;
        self.set_owned_object_position_with_effects(mine_id, spawn, tree_move_frame, effects);
    }

    /// C++ MinefieldBehavior::update scoot integrate.
    pub(super) fn update_land_mine_scoot_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.timing.frame;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                let md = o.effects.mine_data.as_ref()?;
                if md.is_scooting() && o.is_alive() {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for id in ids {
            let pos = match self.objects.get(&id) {
                Some(o) => o.get_position(),
                None => continue,
            };
            let ground_y = self.terrain_height_at(pos).unwrap_or(pos.y);
            if let Some(obj) = self.objects.get_mut(&id) {
                if let Some(md) = obj.effects.mine_data.as_mut() {
                    if let Some(next) = md.tick_scoot(pos, ground_y) {
                        let _ = obj;
                        self.set_owned_object_position_with_effects(id, next, tree_move_frame, effects);
                    }
                }
            }
        }
    }

    pub(in super::super::super) fn ensure_mine_template(
        &mut self,
        template_name: &str,
        kind: crate::game_logic::host_mines::HostMineKind,
    ) {
        if self.definitions.templates.contains_key(template_name) {
            return;
        }
        let mut t = ThingTemplate::new(template_name);
        // Mines are not infantry/vehicles; residual treats them as Neutral objects
        // with mine_data driving behavior. Demo trap is structure-like but residual
        // does not require full structure production path.
        match kind {
            crate::game_logic::host_mines::HostMineKind::DemoTrap => {
                t.add_kind_of(KindOf::Structure)
                    .add_kind_of(KindOf::Selectable)
                    .add_kind_of(KindOf::DemoTrap)
                    .set_health(100.0)
                    .set_cost(400, 0);
            }
            crate::game_logic::host_mines::HostMineKind::LandMine
            | crate::game_logic::host_mines::HostMineKind::TimedDemoCharge
            | crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge => {
                t.add_kind_of(KindOf::Mine).set_health(100.0).set_cost(0, 0);
            }
        }
        self.definitions.templates.insert(template_name.to_string(), t);
    }

    #[cfg(test)]
    pub(in super::super::super) fn place_mine_kind(
        &mut self,
        kind: crate::game_logic::host_mines::HostMineKind,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        attach_to: Option<ObjectId>,
        delay_frames: Option<u32>,
    ) -> Option<ObjectId> {
        self.place_mine_kind_with_effects(
            kind,
            template_name,
            team,
            position,
            producer,
            attach_to,
            delay_frames,
            &mut Default::default(),
        )
    }

    pub(in super::super::super) fn place_mine_kind_with_effects(
        &mut self,
        kind: crate::game_logic::host_mines::HostMineKind,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        attach_to: Option<ObjectId>,
        delay_frames: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.place_mine_kind_with_interpreter_and_effects(
            kind,
            template_name,
            team,
            position,
            producer,
            attach_to,
            delay_frames,
            None,
            effects,
        )
    }

    pub(in super::super::super) fn place_mine_kind_with_interpreter_and_effects(
        &mut self,
        kind: crate::game_logic::host_mines::HostMineKind,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: Option<ObjectId>,
        attach_to: Option<ObjectId>,
        delay_frames: Option<u32>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let tree_move_frame = self.timing.frame;
        use crate::game_logic::host_mines::{
            BURTON_UNIQUE_CHARGE_TARGETS, HostMineData, HostMineKind, can_place_remote_charge,
            can_place_timed_charge,
        };

        // C++ MaxSpecialObjects + UniqueSpecialObjectTargets (Burton C4).
        if matches!(
            kind,
            HostMineKind::TimedDemoCharge | HostMineKind::RemoteDemoCharge
        ) {
            if let Some(pid) = producer {
                let mut timed_n = 0u32;
                let mut remote_n = 0u32;
                for o in self.objects.registered_values() {
                    if !o.is_alive() {
                        continue;
                    }
                    let Some(md) = o.effects.mine_data.as_ref() else {
                        continue;
                    };
                    if md.detonated {
                        continue;
                    }
                    // C++ counts the planter's live special objects by the
                    // mine_data bond; generic ProducerID is the charge's
                    // target now, not the planter.
                    let owned = md.producer_id == Some(pid);
                    if !owned {
                        continue;
                    }
                    match md.kind {
                        HostMineKind::TimedDemoCharge => timed_n = timed_n.saturating_add(1),
                        HostMineKind::RemoteDemoCharge => remote_n = remote_n.saturating_add(1),
                        _ => {}
                    }
                }
                match kind {
                    HostMineKind::TimedDemoCharge if !can_place_timed_charge(timed_n) => {
                        return None;
                    }
                    HostMineKind::RemoteDemoCharge if !can_place_remote_charge(remote_n) => {
                        return None;
                    }
                    _ => {}
                }
            }
            if BURTON_UNIQUE_CHARGE_TARGETS {
                if let Some(tid) = attach_to {
                    let dup = self.objects.registered_values().any(|o| {
                        o.is_alive()
                            && o.effects.mine_data
                                .as_ref()
                                .map(|m| {
                                    !m.detonated
                                        && matches!(
                                            m.kind,
                                            HostMineKind::TimedDemoCharge
                                                | HostMineKind::RemoteDemoCharge
                                        )
                                        && m.attached_to == Some(tid)
                                })
                                .unwrap_or(false)
                    });
                    if dup {
                        return None;
                    }
                }
            }
        }

        // A bound Object template is the authored special object:
        // SpecialAbilityUpdate.cpp:1610-1647 newObject on the planter's team +
        // StickyBombUpdate.cpp:76-135 initStickyBomb handle pose, ProducerID
        // and the authored sound. An unbound timed name still manufactures
        // the residual fixture charge; remote charges require authored content.
        let is_sticky = matches!(
            kind,
            HostMineKind::TimedDemoCharge | HostMineKind::RemoteDemoCharge
        );
        if is_sticky
            && self
                .definitions.templates
                .get(template_name)
                .is_some_and(|template| template.modules.receiving_object_definition.is_some())
        {
            return self.place_authored_sticky_charge(
                kind,
                template_name,
                team,
                position,
                producer,
                attach_to,
                interpreter,
                effects,
            );
        }
        if kind == HostMineKind::RemoteDemoCharge {
            return None;
        }
        self.ensure_mine_template(template_name, kind);
        // C++ GenerateMinefieldBehavior.cpp:229/291/319/384 placeMines uses
        // `obj->getControllingPlayer()->getDefaultTeam()` and
        // SpecialAbilityUpdate.cpp:1628 createSpecialObject uses
        // `getObject()->getTeam()` — both join the new mine/charge to the
        // EXACT team of the generating object, so with two same-faction
        // players the owner is the producer's exact controlling player, never
        // a first-faction-match lookup. A named producer that is already gone
        // cannot generate anything in C++ (its behavior object is gone too), so
        // fail closed instead of re-owning the output to another same-faction
        // player. When the object is present, prefer its live Team controller;
        // `owner_player_id` is only a cached projection of that controller.
        let source = producer.and_then(|pid| self.objects.get(&pid));
        if producer.is_some() && source.is_none() {
            return None;
        }
        let source_owner_player_id = source.and_then(|source| {
            self.player_owner_for_host_object(source).or_else(|| {
                let team_id = source.identity.team_instance_id?;
                let team = self
                    .team_factory
                    .lock()
                    .ok()?
                    .instances()
                    .find_by_id(team_id)?;
                team.read()
                    .ok()?
                    .get_controlling_player_id()
                    .filter(|player_id| self.roster.players.contains_key(player_id))
            })
        });
        let id = self.create_object_for_owner_or_team_with_effects(
            template_name,
            team,
            source_owner_player_id,
            position,
            interpreter,
            effects,
        )?;

        // C++ GenerateMinefieldBehavior::placeMineAt (cpp:199-211): the factory
        // births the authored template; producer + LandMineInterface scoot are
        // the only placement mutations. Bound pads keep the MinefieldBehavior
        // admission made at create (charges/regen/thresh/scoot), their weapons,
        // and their authored KindOf set — no synthetic data or flag install.
        if kind == HostMineKind::LandMine
            && self
                .host_object(id)
                .is_some_and(|object| {
                    object
                        .get_template()
                        .modules.receiving_object_definition
                        .as_deref()
                        .is_some_and(|definition| {
                            definition.behavior_modules.iter().any(|module| {
                                module.class_name.eq_ignore_ascii_case("MinefieldBehavior")
                            })
                        })
                })
        {
            let start =
                producer.and_then(|pid| self.host_object(pid).map(Object::get_position));
            let mine = self.objects.get_mut(&id)?;
            mine.work.producer_id = producer;
            if let Some(data) = mine
                .effects.mine_data
                .as_mut()
                .filter(|data| data.kind == HostMineKind::LandMine)
            {
                data.producer_id = producer;
            }
            if let Some(start) = start {
                self.apply_land_mine_scoot_with_effects(id, start, position, effects);
            }
            #[cfg(test)] { self.observations.support.mine_places = self.observations.support.mine_places.saturating_add(1); }
            return Some(id);
        }

        // GenerateMinefieldBehavior.cpp:199-211 performs no residual mine
        // manufacture for an authored lookalike. Without a MinefieldBehavior
        // module there is no LandMineInterface to scoot and no mine runtime;
        // the factory object still receives only its producer bond.
        if kind == HostMineKind::LandMine
            && self.host_object(id).is_some_and(|object| {
                object
                    .get_template()
                    .modules.receiving_object_definition
                    .is_some()
            })
        {
            let mine = self.objects.get_mut(&id)?;
            mine.work.producer_id = producer;
            #[cfg(test)] { self.observations.support.mine_places = self.observations.support.mine_places.saturating_add(1); }
            return Some(id);
        }

        let mut data = match kind {
            crate::game_logic::host_mines::HostMineKind::LandMine => {
                HostMineData::land_mine_for_template(template_name)
            }
            crate::game_logic::host_mines::HostMineKind::DemoTrap => HostMineData::demo_trap(),
            crate::game_logic::host_mines::HostMineKind::TimedDemoCharge => {
                let mut d = HostMineData::timed_demo_charge(self.timing.frame);
                if let Some(delay) = delay_frames {
                    d = d.with_lifetime_frames(self.timing.frame, delay);
                }
                d
            }
            crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge => {
                // Ruled out above: remote charges require authored content.
                return None;
            }
        };
        if let Some(p) = producer {
            data = data.with_producer(p);
        }
        if let Some(t) = attach_to {
            data = data.with_attach(t);
        }

        let planter_owner =
            producer.and_then(|pid| self.objects.get(&pid).and_then(|o| o.owner_player_id));
        let producer_pos =
            producer.and_then(|pid| self.objects.get(&pid).map(|o| o.get_position()));
        let dest_ground = self.terrain_height_at(position).unwrap_or(position.y);
        let sink_to_planter = kind == crate::game_logic::host_mines::HostMineKind::TimedDemoCharge;

        if let Some(obj) = self.objects.get_mut(&id) {
            obj.effects.mine_data = Some(Box::new(data));
            obj.work.producer_id = producer;
            // C++ SpecialAbilityUpdate::createSpecialObject setExperienceSink(planter).
            // Charges are untrainable; without a sink scoreTheKill drops the XP.
            if sink_to_planter {
                if let Some(p) = producer {
                    obj.set_experience_sink(Some(p));
                }
                if let Some(owner) = planter_owner {
                    obj.owner_player_id = Some(owner);
                }
            }

            // Mines/charges are not combat movers.
            obj.movement.max_speed = 0.0;
            obj.armament.weapon = None;
            obj.armament.secondary_weapon = None;
            match kind {
                crate::game_logic::host_mines::HostMineKind::DemoTrap => {
                    obj.template_mut().add_kind_of(KindOf::DemoTrap);
                }
                _ => {
                    obj.template_mut().add_kind_of(KindOf::Mine);
                }
            }
            obj.apply_mine_innate_stealth();
            if matches!(kind, crate::game_logic::host_mines::HostMineKind::LandMine) {
                if let Some(start) = producer_pos {
                    if let Some(md) = obj.effects.mine_data.as_mut() {
                        let spawn = md.set_scoot_parms(start, position, dest_ground);
                        let _ = obj;
                        if !self.set_owned_object_position_with_effects(id, spawn, tree_move_frame, effects) {
                            return None;
                        }
                    }
                }
            }
        }

        #[cfg(test)] { self.observations.support.mine_places = self.observations.support.mine_places.saturating_add(1); }
        self.queue_audio_event(
            AudioEventRequest::new(kind.place_audio())
                .with_object(id)
                .with_position(position)
                .with_priority(150),
        );
        if kind == crate::game_logic::host_mines::HostMineKind::TimedDemoCharge {
            // C++ StickyBombUpdate::initStickyBomb: getPerUnitSound("StickyBombCreated") at bomb pos.
            self.queue_resolved_per_unit_sound(
                id,
                crate::game_logic::host_mines::STICKY_BOMB_CREATED_AUDIO,
                false,
                true,
                None,
                155,
            );
        }
        Some(id)
    }

    /// C++ SpecialAbilityUpdate::createSpecialObject
    /// (SpecialAbilityUpdate.cpp:1610-1647) + StickyBombUpdate::initStickyBomb
    /// (StickyBombUpdate.cpp:76-135) for a bound timed/remote charge template.
    /// Births on the planter's exact team, applies the bomber pose and XP
    /// sink, stores the TARGET in generic ProducerID, keeps the planter bond
    /// in mine_data, lands an immobile target's charge at the bomber's feet,
    /// and queues the authored StickyBombCreated sound at the final pose.
    /// No synthetic data, weapon strip, stealth grant, or invented flags.
    /// C++ `SpecialAbilityUpdate.cpp:1599-1647`: the authored
    /// `SpecialAbilityUpdate` declaration names `SpecialObject` and enforces
    /// `MaxSpecialObjects` per planter + charge kind + selected template —
    /// persistent at the cap is a no-op, non-persistent raw-destroys the
    /// previous entries first. `UniqueSpecialObjectTargets` is parsed but
    /// never read in GeneralsMD, so no global target exclusion applies.
    /// `None` = no matching authored declaration (compatibility fallback
    /// proceeds); `Some(None)` = an authored no-op.
    fn try_place_charge_from_authored_ability(
        &mut self,
        planter_id: ObjectId,
        kind: crate::game_logic::host_mines::HostMineKind,
        target: Option<ObjectId>,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<Option<ObjectId>> {
        let planter = self.objects.get(&planter_id)?;
        let template = planter.get_template();
        let definition = template.modules.receiving_object_definition.as_ref()?;
        let ability = match kind {
            crate::game_logic::host_mines::HostMineKind::TimedDemoCharge => {
                template.charge_plant_ability_for_timed()
            }
            crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge => {
                template.charge_plant_ability_for_remote()
            }
            _ => None,
        }?;
        // Fixture-pushed metadata alone does not prove authorship: require
        // the original SpecialAbilityUpdate declaration whose
        // SpecialPowerTemplate first token matches.
        let authored = definition.behavior_modules.iter().any(|module| {
            module.class_name.eq_ignore_ascii_case("SpecialAbilityUpdate")
                && module
                    .attribute("SpecialPowerTemplate")
                    .and_then(|value| value.split_whitespace().next())
                    .is_some_and(|name| {
                        name.eq_ignore_ascii_case(&ability.special_power_template)
                    })
        });
        if !authored {
            return None;
        }
        let Some(name) = ability.special_object.clone() else {
            return Some(None);
        };
        let team = planter.team;
        let limit = ability.max_special_objects;
        let persistent = ability.special_objects_persistent;
        let planter_birth =
            std::sync::Arc::downgrade(&planter.display.visual_draw_identity_token);
        let target_birth = target.and_then(|id| {
            self.objects
                .get(&id)
                .map(|object| std::sync::Arc::downgrade(&object.display.visual_draw_identity_token))
        });
        if limit == 0
            || !self
                .definitions.templates
                .get(&name)
                .is_some_and(|template| template.sticky_bomb_offset_z().is_some())
        {
            return Some(None);
        }
        // The original keeps each entry until the object is actually
        // removed; no HP/detonated filtering.
        let roster: Vec<(ObjectId, std::sync::Weak<()>)> = self
            .objects
            .registered()
            .filter(|(_, object)| {
                object.identity.template_name.eq_ignore_ascii_case(&name)
                    && object.effects.mine_data.as_ref().is_some_and(|data| {
                        data.kind == kind && data.producer_id == Some(planter_id)
                    })
            })
            .map(|(id, object)| {
                (*id, std::sync::Arc::downgrade(&object.display.visual_draw_identity_token))
            })
            .collect();
        if roster.len() >= limit as usize {
            if persistent {
                return Some(None);
            }
            for (id, birth) in roster {
                if self.object_birth_matches(id, &birth) {
                    let _ = self.destroy_object_with_effects(id, effects);
                }
            }
            // A destroy callback may retire the planter or target.
            let live = self.object_birth_matches(planter_id, &planter_birth)
                && target
                    .zip(target_birth.as_ref())
                    .is_none_or(|(id, birth)| self.object_birth_matches(id, birth));
            if !live {
                return Some(None);
            }
        }
        Some(self.place_authored_sticky_charge(
            kind,
            &name,
            team,
            position,
            Some(planter_id),
            target,
            None,
            effects,
        ))
    }

    fn place_authored_sticky_charge(
        &mut self,
        kind: crate::game_logic::host_mines::HostMineKind,
        template_name: &str,
        team: Team,
        position: Vec3,
        planter_id: Option<ObjectId>,
        target_id: Option<ObjectId>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_mines::{
            HostMineKind, STICKY_BOMB_CREATED_AUDIO, UNIT_BOMB_PING_FRAMES,
        };

        // The typed immutable offset projection doubles as the
        // StickyBombUpdate-authored gate: without it there is nothing to run.
        self.definitions.templates.get(template_name)?.sticky_bomb_offset_z()?;

        let participant_birth = |id| match id {
            Some(id) => {
                let object = self.objects.get(&id)?;
                Some(Some((
                    id,
                    std::sync::Arc::downgrade(&object.display.visual_draw_identity_token),
                )))
            }
            None => Some(None),
        };
        let planter_birth = participant_birth(planter_id)?;
        let target_birth = participant_birth(target_id)?;
        let planter = planter_id.and_then(|id| self.objects.get(&id));
        let owner_player_id =
            planter.and_then(|object| self.player_owner_for_host_object(object));
        let exact_team = planter
            .filter(|object| !object.identity.team_instance_name.is_empty())
            .and_then(|object| {
                Some((
                    object.team,
                    object.identity.team_instance_name.clone(),
                    object.identity.team_instance_id?,
                ))
            });
        let birth_position = if planter_birth.is_some() {
            // C++ newObject(thing, Team*) returns before callers set any pose.
            Vec3::ZERO
        } else {
            position
        };
        let creation = match exact_team {
            Some((planter_team, name, identity)) => self
                .create_object_for_exact_team_with_birth_checked(
                    template_name,
                    planter_team,
                    owner_player_id,
                    &name,
                    identity,
                    birth_position,
                    interpreter,
                    effects,
                ),
            None => self.create_object_for_owner_or_team_with_birth_checked(
                template_name,
                team,
                owner_player_id,
                birth_position,
                interpreter,
                effects,
            ),
        };
        let (id, birth) = match creation {
            Ok(Some(receipt)) => receipt,
            Ok(None) => return None,
            Err(error) => {
                if let Some((created_id, created_birth)) = error.committed {
                    if self.spawn_identity_matches(created_id, created_birth.0, created_birth.1) {
                        let _ = self.destroy_object_with_effects(created_id, effects);
                    }
                }
                log::error!("Failed to create StickyBombUpdate charge: {}", error.error);
                return None;
            }
        };

        // Factory callbacks can replace a participant mid-call; continue only
        // with the births C++ initStickyBomb would see.
        let participants_match = |world: &Self| {
            world.spawn_identity_matches(id, birth.0, birth.1)
                && planter_birth
                    .as_ref()
                    .is_none_or(|(pid, birth)| world.object_birth_matches(*pid, birth))
                && target_birth
                    .as_ref()
                    .is_none_or(|(tid, birth)| world.object_birth_matches(*tid, birth))
        };
        let initialized = (|| {
            if !participants_match(self) {
                return None;
            }
            if let Some((pid, _)) = &planter_birth {
                // SpecialAbilityUpdate::createSpecialObject: setPosition,
                // setOrientation, then setExperienceSink after newObject.
                // Re-read the planter between pose operations because pose
                // callbacks can run.
                let planter_position = self.objects.get(pid)?.get_position();
                if !self.set_owned_object_position_with_effects(
                    id,
                    planter_position,
                    self.timing.frame,
                    effects,
                ) {
                    return None;
                }
                if !participants_match(self) {
                    return None;
                }
                let angle = self.objects.get(pid)?.get_orientation();
                self.objects
                    .get_mut(&id)?
                    .set_orientation_with_partition_owner(angle, &mut self.partition_manager);
                if !participants_match(self) {
                    return None;
                }
            }
            let charge = self.objects.get_mut(&id)?;
            // Timed ping rounds the remaining native lifetime down to whole
            // seconds; remote pings one second out (StickyBombUpdate.cpp:83-104).
            let next_ping = match kind {
                HostMineKind::TimedDemoCharge => {
                    let deadline =
                        charge.life.native_lifecycle.as_ref()?.first_lifetime_deadline()?;
                    self.timing.frame
                        .wrapping_add(deadline.wrapping_sub(self.timing.frame) % UNIT_BOMB_PING_FRAMES)
                }
                HostMineKind::RemoteDemoCharge => {
                    self.timing.frame.wrapping_add(UNIT_BOMB_PING_FRAMES)
                }
                _ => return None,
            };
            let data = charge.effects.mine_data.as_mut().filter(|data| data.kind == kind)?;
            // StickyBombUpdate.cpp:76-135: generic ProducerID is the TARGET;
            // the planter bond lives in mine_data.
            data.producer_id = planter_id;
            data.attached_to = target_id;
            data.next_ping_frame = Some(next_ping);
            charge.set_experience_sink(planter_id);
            charge.work.producer_id = target_id;
            if let Some((tid, _)) = &target_birth {
                let offset = self
                    .objects
                    .get(&id)?
                    .get_template()
                    .sticky_bomb_offset_z()?;
                let target = self.objects.get(tid)?;
                // initStickyBomb: an exact IMMOBILE target keeps the charge at
                // the bomber's XZ snapped to terrain; otherwise it rides the
                // target at the authored OffsetZ.
                let pose = match (target.is_kind_of(KindOf::Immobile), planter_id) {
                    (true, Some(planter)) => {
                        let pos = self.objects.get(&planter)?.get_position();
                        Vec3::new(
                            pos.x,
                            self.terrain_ground_height_at(pos).unwrap_or(0.0),
                            pos.z,
                        )
                    }
                    _ => crate::game_logic::host_mines::sticky_vehicle_follow_pos(
                        target.get_position(),
                        offset,
                    ),
                };
                if !self.set_owned_object_position_with_effects(id, pose, self.timing.frame, effects) {
                    return None;
                }
                if !participants_match(self) {
                    return None;
                }
                // getPerUnitSound("StickyBombCreated") at the bomb's final
                // position; unauthored slots stay silent.
                self.queue_resolved_per_unit_sound(
                    id,
                    STICKY_BOMB_CREATED_AUDIO,
                    false,
                    true,
                    None,
                    155,
                );
            }
            Some(())
        })()
        .is_some();
        if !initialized {
            if self.spawn_identity_matches(id, birth.0, birth.1) {
                let _ = self.destroy_object_with_effects(id, effects);
            }
            return None;
        }
        #[cfg(test)] { self.observations.support.mine_places = self.observations.support.mine_places.saturating_add(1); }
        Some(id)
    }
}

struct StructureMinefieldSpec<'a> {
    initial: &'a str,
    upgraded: Option<&'a str>,
    triggers: Option<&'a str>,
    circular: bool,
}

fn structure_minefield_spec(object: &crate::game_logic::Object) -> Option<StructureMinefieldSpec<'_>> {
    use crate::game_logic::host_mines::{CHINA_EMP_MINE_TEMPLATE, CHINA_STANDARD_MINE_TEMPLATE};

    let Some(source) = &object.get_template().modules.receiving_object_definition else {
        return Some(StructureMinefieldSpec {
            initial: CHINA_STANDARD_MINE_TEMPLATE,
            upgraded: Some(CHINA_EMP_MINE_TEMPLATE),
            triggers: None,
            circular: false,
        });
    };
    let module = source.behavior_modules.iter().find(|module| {
        module.class_name.eq_ignore_ascii_case("GenerateMinefieldBehavior")
    })?;
    let upgraded = module.attribute("Upgradable").is_some_and(|value| value.eq_ignore_ascii_case("Yes"));
    Some(StructureMinefieldSpec {
        initial: module.attribute("MineName")?,
        upgraded: if upgraded { module.attribute("UpgradedMineName") } else { None },
        triggers: module.attribute("TriggeredBy"),
        circular: module.attribute("AlwaysCircular").is_some_and(|value| value.eq_ignore_ascii_case("Yes")),
    })
}
