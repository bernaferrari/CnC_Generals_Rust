//! Propaganda / Speaker Tower pulse scan, healing, and weapon bonus flags.
use super::*;

impl GameLogic {
    #[cfg(test)]
    /// Host China Propaganda / Speaker Tower: heal + weapon buff in radius.
    ///
    /// C++ PropagandaTowerBehavior on ChinaSpeakerTower ModuleTag_06:
    /// Radius=150, HealPercentEachSecond=2% (4% upgraded), ENTHUSIASTIC / SUBLIMINAL.
    /// Membership follows `m_scanDelayInFrames` (2000ms). Sold / disabled /
    /// double-contained sources `removeAllInfluence`; a single-contained vehicle
    /// source returns from doScan but keeps existing influence. ALLOW_ALLIES.
    /// SCORE + hasAnyDamageWeapon.
    /// Enclosed riders (`contained_by`) are not partition-registered
    /// (C++ OpenContain::addToContain → unRegisterObject); live snaps them
    /// to the hull so they must be excluded from the radius scan.
    /// Each tower dispatches scan removals, then its inside list in C++ order.
    /// Every changed condition synchronously restarts the receiving weapon clock;
    /// overlapping towers do not union their flags or erase each other's events.
    pub fn update_propaganda_tower_pulse(&mut self, dt: f32) -> generals_sim::GameLogicResult<()> {
        self.update_propaganda_tower_pulse_with_effects(
            dt,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_propaganda_tower_pulse_with_effects(
        &mut self,
        dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_propaganda::{
            PropagandaTowerRules, host_has_any_damage_weapon, in_propaganda_radius_2d,
            is_legal_propaganda_target, is_propaganda_score_kind, is_propaganda_tower,
            is_subliminal_upgrade_active, propaganda_applies_weapon_bonus,
            propaganda_double_contained, propaganda_scan_suppressed_in_container,
            should_play_propaganda_pulse_fx,
        };
        use game_engine::common::game_common::Relationship;

        if dt <= 0.0 {
            return Ok(());
        }

        struct TowerSnap {
            id: ObjectId,
            team: Team,
            x: f32,
            z: f32,
            upgraded: bool,
            rules: PropagandaTowerRules,
            owner: Option<u32>,
            stealthed: bool,
            detected: bool,
            contained_by: Option<ObjectId>,
            off_map: bool,
            inactive: bool,
            scan_suppressed: bool,
            clears_influence: bool,
        }

        let mut towers: Vec<TowerSnap> = Vec::new();
        for (id, obj) in self.objects.registered() {
            let tmpl = obj.get_template();
            let is_source = match tmpl.classification.has_propaganda_tower_behavior {
                Some(has) => has,
                None => {
                    obj.authors_behavior_module("PropagandaTowerBehavior")
                        || (tmpl.modules.receiving_object_definition.is_none()
                            && obj.plays(crate::game_logic::Role::PropagandaTower))
                }
            };
            if !is_source {
                continue;
            }
            let container_nested = obj
                .transit.contained_by
                .and_then(|cid| self.objects.get(&cid))
                .and_then(|c| c.transit.contained_by)
                .is_some();
            let double_contained =
                propaganda_double_contained(obj.transit.contained_by.is_some(), container_nested);
            let scan_suppressed = propaganda_scan_suppressed_in_container(
                obj.transit.contained_by.is_some(),
                obj.is_kind_of(KindOf::Vehicle),
                obj.is_kind_of(KindOf::PortableStructure),
            );
            let inactive = !obj.is_alive()
                || obj.status.under_construction
                || obj.status.sold
                || obj.has_disabled_type_except_held()
                || double_contained;
            let overlord_style =
                obj.is_kind_of(KindOf::PortableStructure) || obj.authors_innate_propaganda_tower();
            let rules = obj
                .thing()
                .template
                .modules.receiving_object_definition
                .as_deref()
                .and_then(|definition| {
                    definition.behavior_modules.iter().find(|module| {
                        module
                            .class_name
                            .eq_ignore_ascii_case("PropagandaTowerBehavior")
                    })
                })
                .map(PropagandaTowerRules::from_module)
                .unwrap_or_else(|| {
                    PropagandaTowerRules::fixture_residual(&obj.identity.template_name, overlord_style)
                });
            let controlling = obj.owner_player_id.and_then(|pid| {
                self.roster.players
                    .get(&pid)
                    .filter(|p| p.is_alive && p.team == obj.team)
            });
            // C++ Player::hasUpgradeComplete tests only m_upgradesCompleted;
            // sciences are not implicit upgrades. Retail subliminal messaging
            // is a PLAYER upgrade, so the controlling player's completed set is
            // the key. Object-upgrade keying remains a documented residual.
            let player_has_upgrade = !rules.upgrade_required.is_empty()
                && controlling.is_some_and(|p| {
                    p.completed_upgrades
                        .iter()
                        .any(|s| s == &rules.upgrade_required)
                });
            let upgraded = is_subliminal_upgrade_active(player_has_upgrade);
            let pos = obj.get_position();
            towers.push(TowerSnap {
                id: *id,
                team: obj.team,
                x: pos.x,
                z: pos.z,
                upgraded,
                rules,
                owner: obj.owner_player_id,
                stealthed: obj.status.stealthed,
                detected: obj.status.detected,
                contained_by: obj.transit.contained_by,
                off_map: obj.status.off_map,
                inactive,
                scan_suppressed,
                clears_influence: obj.status.sold
                    || obj.has_disabled_type_except_held()
                    || double_contained,
            });
        }

        let frame = self.timing.frame;
        let local_pid = self.local_player_id();
        let mut heal_ticks: u32 = 0;
        let mut buff_ticks: u32 = 0;
        for tower in &towers {
            if tower.inactive {
                // SOLD, non-HELD disabled, and double-contain call
                // removeAllInfluence. Under-construction and death merely
                // return; death influence is cleared by the onDie path.
                if tower.clears_influence {
                    self.remove_propaganda_tower_influence(tower.id);
                }
                continue;
            }
            if self
                .logistics.healing.propaganda_scan
                .should_scan(tower.id, frame, tower.rules.scan_delay_frames)
            {
                // doScan plays its FX before membership removals.
                let container = tower.contained_by.and_then(|cid| self.objects.get(&cid));
                let do_fx = should_play_propaganda_pulse_fx(
                    local_pid.is_some() && local_pid == tower.owner,
                    tower.stealthed,
                    tower.detected,
                    tower.contained_by.is_some(),
                    container.is_some_and(|c| c.status.stealthed),
                    container.is_some_and(|c| c.status.detected),
                );
                if tower.scan_suppressed {
                    // doScan returns before FX/membership, but update still
                    // records the scan frame and existing influence persists.
                    self.logistics.healing.propaganda_scan.mark_scanned(tower.id, frame);
                } else {
                    if do_fx {
                        let fx = if tower.upgraded {
                            tower.rules.upgraded_pulse_fx.as_str()
                        } else {
                            tower.rules.pulse_fx.as_str()
                        };
                        if !fx.is_empty() {
                            let _ = self.dispatch_fx_list_at_host_object_with_effects(
                                fx,
                                tower.id,
                                None,
                                presentation_effects,
                            );
                        }
                    }

                    let candidates = self.partition_manager.ids_in_radius_iterator_order(
                        tower.x,
                        tower.z,
                        tower.rules.radius,
                        |_| true,
                    );
                    let mut new_inside = Vec::new();
                    for raw in candidates {
                        let target_id = ObjectId(raw);
                        let Some(target) = self.objects.get(&target_id) else {
                            continue;
                        };
                        // Enclosed riders are not eligible partition scan members.
                        if target.transit.contained_by.is_some() {
                            continue;
                        }
                        // PartitionFilterSameMapStatus: an off-map emitter cannot
                        // affect on-map objects, or vice versa.
                        if target.status.off_map != tower.off_map {
                            continue;
                        }
                        let is_ally = match (tower.owner, target.owner_player_id) {
                            (Some(a), Some(b)) => {
                                self.player_relationship(a, b) == Relationship::Allies
                            }
                            _ => tower.team == target.team && tower.team != Team::Neutral,
                        };
                        if !is_legal_propaganda_target(
                            target.is_kind_of(KindOf::Structure),
                            target.is_alive(),
                            is_ally,
                            target_id == tower.id && !tower.rules.affects_self,
                        ) {
                            continue;
                        }
                        let pos = target.get_position();
                        if in_propaganda_radius_2d(
                            (tower.x, tower.z),
                            (pos.x, pos.z),
                            tower.rules.radius,
                        ) {
                            new_inside.push(target_id);
                        }
                    }
                    // C++ prepends each partition result to newInsideList.
                    new_inside.reverse();
                    for index in 0..self.logistics.healing.propaganda_scan.inside(tower.id).len() {
                        let target_id = self.logistics.healing.propaganda_scan.inside(tower.id)[index];
                        if !new_inside.contains(&target_id) {
                            self.set_propaganda_weapon_conditions(target_id, false, false);
                        }
                    }
                    self.logistics.healing.propaganda_scan.set_inside(tower.id, new_inside);
                    self.logistics.healing.propaganda_scan.mark_scanned(tower.id, frame);
                }
            }

            // effectLogic grants ENTHUSIASTIC, then (only when upgraded)
            // SUBLIMINAL, then heals. A base tower never clears SUBLIMINAL.
            for index in 0..self.logistics.healing.propaganda_scan.inside(tower.id).len() {
                let target_id = self.logistics.healing.propaganda_scan.inside(tower.id)[index];
                let Some(target) = self.objects.get(&target_id) else {
                    continue;
                };
                if !target.is_alive()
                    || !is_propaganda_score_kind(
                        target.is_kind_of(KindOf::Score),
                        target.is_kind_of(KindOf::ScoreCreate),
                        target.is_kind_of(KindOf::ScoreDestroy),
                        target.is_kind_of(KindOf::MpCountForVictory),
                    )
                {
                    continue;
                }
                let unarmed_worker = target.is_kind_of(KindOf::Dozer)
                    || target.is_kind_of(KindOf::Worker)
                    || target.is_kind_of(KindOf::Harvester);
                let authored = target.thing().template.weapons.primary_weapon_name.is_some()
                    || target.thing().template.weapons.secondary_weapon_name.is_some()
                    || target.thing().template.weapons.tertiary_weapon_name.is_some();
                let bound_damage = [0u8, 1, 2]
                    .into_iter()
                    .any(|slot| target.armament.slot(slot).is_some_and(|w| w.damage > 0.0));
                if propaganda_applies_weapon_bonus(host_has_any_damage_weapon(
                    bound_damage,
                    unarmed_worker,
                    authored,
                )) && self.set_propaganda_weapon_conditions(target_id, true, tower.upgraded)
                {
                    buff_ticks = buff_ticks.saturating_add(1);
                }
                // Preserve continuous healing and the sole-benefactor claim:
                // later towers cannot heal until the first claim expires.
                let heal = {
                    let Some(target) = self.objects.get_mut(&target_id) else {
                        continue;
                    };
                    let max_hp = target.active_body_ledger.health.maximum.max(target.active_body_ledger.max_health);
                    let percent = if tower.upgraded {
                        tower.rules.upgraded_heal_percent_per_second
                    } else {
                        tower.rules.heal_percent_per_second
                    };
                    let heal_amt = percent * max_hp * dt;
                    if !target.claim_healing_benefactor(
                        tower.id,
                        tower.rules.scan_delay_frames,
                        frame,
                    ) {
                        continue;
                    }
                    (heal_amt > 0.0 && target.active_body_ledger.health.current + 0.01 < target.active_body_ledger.health.maximum)
                        .then_some((heal_amt, target.active_body_ledger.health.current))
                };
                if let Some((heal_amt, before)) = heal {
                    let healed = self
                        .apply_owned_healing_with_effects(
                            target_id,
                            heal_amt,
                            Some(tower.id),
                            presentation_effects,
                        )?
                        .is_some()
                        && self
                            .objects
                            .get(&target_id)
                            .is_some_and(|target| target.active_body_ledger.health.current > before + 0.0001);
                    if healed {
                        heal_ticks = heal_ticks.saturating_add(1);
                    }
                }
            }
        }

        for _ in 0..heal_ticks {
            self.record_propaganda_heal();
        }
        for _ in 0..buff_ticks {
            self.record_propaganda_buff();
        }
        Ok(())
    }

    /// PropagandaTowerBehavior::onDie/onDelete/removeAllInfluence.
    pub(in crate::game_logic) fn remove_propaganda_tower_influence(&mut self, tower: ObjectId) {
        for target in self.logistics.healing.propaganda_scan.take_tower(tower) {
            self.set_propaganda_weapon_conditions(target, false, false);
        }
    }

    fn set_propaganda_weapon_conditions(
        &mut self,
        target_id: ObjectId,
        giving: bool,
        upgraded: bool,
    ) -> bool {
        let mut changed = false;
        // effectLogic clears in the same order as it grants. Each bit change
        // is a separate WeaponSet callback, including unchanged numeric ROF.
        for subliminal in [false, true] {
            if giving && subliminal && !upgraded {
                continue;
            }
            let Some(target) = self.objects.get_mut(&target_id) else {
                break;
            };
            let bit = if subliminal {
                &mut target.armament.bonuses.subliminal
            } else {
                &mut target.armament.bonuses.enthusiastic
            };
            if *bit == giving {
                continue;
            }
            *bit = giving;
            self.notify_owned_weapon_bonus_change(target_id);
            changed = true;
        }
        changed
    }
}
