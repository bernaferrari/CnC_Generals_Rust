//! Closest-enemy scanning and partition stealth/disguise/garrison visibility filtering.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;
use super::Volley;

impl GameLogic {
    pub fn find_closest_enemy(
        &self,
        unit_id: ObjectId,
        range: f32,
        qualifiers: u32,
    ) -> Option<ObjectId> {
        self.scan_enemy(unit_id, range, qualifiers, None)
    }

    pub(super) fn scan_enemy(
        &self,
        unit_id: ObjectId,
        range: f32,
        qualifiers: u32,
        volley: Option<&Volley>,
    ) -> Option<ObjectId> {
        use find_enemy_flags::*;
        let Some(me) = self.objects.get(&unit_id) else {
            return None;
        };
        if !me.is_alive() {
            return None;
        }
        if (qualifiers & CAN_ATTACK) != 0 && !me.can_attack() {
            return None;
        }
        let me_team = me.team;
        let attack_buildings = (qualifiers & ATTACK_BUILDINGS) != 0;
        let within_ar = (qualifiers & WITHIN_ATTACK_RANGE) != 0;
        let need_los = (qualifiers & CAN_SEE) != 0;
        let unfogged = (qualifiers & UNFOGGED) != 0;
        let ignore_insig = (qualifiers & IGNORE_INSIGNIFICANT_BUILDINGS) != 0;
        // AI.cpp PartitionFilterLiveMapEnemies compares the stored OFF_MAP
        // status, including boundary callbacks and sub-threshold movement.
        let me_off = me.status.off_map;
        // C++ AIAttackSquadState::chooseVictim: script flag forces DIFFICULTY_NORMAL
        // (closest), so Easy/Hard AI pick the same target.
        let force_normal = self.receiving_choose_victim_uses_normal();
        let prio = if force_normal {
            None
        } else {
            self.attack_priority_info_for(unit_id)
        };

        // Authored priorities and forced closest-target scripts always win.
        let volley = volley.filter(|_| !force_normal && prio.is_none());
        let mut best_dist: Option<(ObjectId, f32)> = None;
        let mut best_prio: Option<(ObjectId, i32, i32)> = None; // id, eff, actual
        // Lock the shroud manager at most ONCE per enemy scan instead of on every candidate.
        let shroud_guard = if unfogged {
            me.owner_player_id.and_then(|pid| {
                self.world_services
                    .shroud()
                    .lock()
                    .ok()
                    .map(|mgr| (pid, mgr))
            })
        } else {
            None
        };

        for (&oid, obj) in self.objects.registered() {
            if oid == unit_id {
                continue;
            }
            // C++ AI.cpp:492 PartitionFilterLiveMapEnemies: status bit only.
            if obj.status.effectively_dead || me_off != obj.status.off_map {
                continue;
            }
            // Cheap 2D bounding distance reject BEFORE acquiring TeamFactory RwLock
            // inside object_relationship — eliminates the dominant cost in large battles.
            let dist = me.distance_to_object(obj);
            // Nearest-only scans keep the first tie. Once a legal target is
            // known, farther candidates need no ownership, fog or weapon checks.
            // Script priorities can still promote a farther target.
            if dist > range || best_dist.is_some_and(|(_, best)| dist >= best) {
                continue;
            }
            if !self.candidate_is_enemy(me, me_team, obj) {
                continue;
            }
            let is_bldg = obj.is_kind_of(crate::game_logic::KindOf::Structure)
                || obj.object_type == crate::game_logic::ObjectType::Building;
            if !attack_buildings && !self.host_reject_buildings_allows(unit_id, obj) {
                continue;
            }
            // C++ PartitionFilterInsignificantBuildings: drop non-FS structures
            // that are not MP_COUNT_FOR_VICTORY (civilian huts).
            if ignore_insig
                && is_bldg
                && obj.is_non_faction_structure()
                && !obj.is_kind_of(crate::game_logic::KindOf::MpCountForVictory)
            {
                continue;
            }
            let opos = obj.get_position();
            if within_ar
                && !me.is_within_attack_range_with_solo_set(obj, &self.solo_weapon_bonus_set)
            {
                continue;
            }
            if need_los && self.attack_view_blocked(unit_id, Some(oid), opos) {
                continue;
            }
            if unfogged {
                // C++ PartitionFilterFreeOfFog: human idle AI only acquires
                // OBJECTSHROUD_CLEAR targets (AIUpdate.cpp:4608-4619).
                let clear = shroud_guard
                    .as_ref()
                    .and_then(|(pid, mgr)| mgr.get_host_object_shroud_status(*pid, oid.0))
                    .is_some_and(|status| {
                        matches!(status, generals_sim::object::ObjectShroudStatus::Clear)
                    });
                if !clear {
                    continue;
                }
            }
            if (qualifiers & CAN_ATTACK) != 0 {
                let r = self.get_able_to_attack_specific_object(
                    unit_id,
                    oid,
                    AbleToAttackType::NewTarget,
                    false,
                );
                if !matches!(
                    r,
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                ) {
                    continue;
                }
            }
            if self.partition_target_is_hidden(me, obj) {
                continue;
            }

            if let Some(info) = prio {
                let cur = self.attack_priority_for_target(info, obj);
                if cur == 0 {
                    continue; // C++ skip zero priority
                }
                let step = self.effective_attack_priority_distance_modifier();
                let modifier = (dist / step) as i32;
                let mod_pri = (cur - modifier).max(1);
                match best_prio {
                    Some((_, eff, act)) if mod_pri > eff || (mod_pri == eff && cur > act) => {
                        best_prio = Some((oid, mod_pri, cur));
                    }
                    None => best_prio = Some((oid, mod_pri, cur)),
                    _ => {}
                }
            } else {
                // The rank can only increase, so the cheap distance rejection
                // above remains valid and the real weapon range never changes.
                let dist = volley.map_or(dist, |v| v.rank(me, obj, dist));
                match best_dist {
                    Some((_, bd)) if dist < bd => best_dist = Some((oid, dist)),
                    None => best_dist = Some((oid, dist)),
                    _ => {}
                }
            }
        }
        if prio.is_some() {
            best_prio.map(|(id, _, _)| id)
        } else {
            best_dist.map(|(id, _)| id)
        }
    }

    fn candidate_is_enemy(&self, me: &Object, me_team: Team, obj: &Object) -> bool {
        if me.is_undetected_defector() || obj.is_undetected_defector() {
            // C++ Object::getRelationship: self undetected → Neutral,
            // that undetected → Allies. Neither is ENEMIES.
            false
        } else if self.has_object_ownership_provenance(me, obj) {
            self.object_relationship(me, obj)
                == game_engine::common::game_common::Relationship::Enemies
        } else {
            obj.is_targetable_by_enemy_of(me_team)
        }
    }

    fn effective_attack_priority_distance_modifier(&self) -> f32 {
        let value = self.ai_definitions.data().attack_priority_distance_modifier;
        if value > 0.0 {
            value
        } else {
            ATTACK_PRIORITY_DISTANCE_MODIFIER
        }
    }

    fn partition_target_is_hidden(&self, source: &Object, target: &Object) -> bool {
        use std::convert::Infallible;

        let hidden = generals_sim::object::stealth_update::partition_stealth_hides(
            target.status.stealthed,
            target.status.detected,
            target.is_kind_of(KindOf::Disguiser),
            || Ok::<_, Infallible>(self.partition_disguise_is_enemy(source, target)),
            || Ok(self.partition_container_hides_enemy_occupants(source, target)),
        );
        hidden.unwrap_or_else(|never| match never {})
    }

    fn partition_disguise_is_enemy(&self, source: &Object, target: &Object) -> Option<bool> {
        if !target.status.disguised || target.disguise_as_template.is_none() {
            return None;
        }
        let observer = source.owner_player_id?;
        let apparent = target.disguise_as_player_id?;
        self.players.get(&observer)?;
        let apparent_team = self.players.get(&apparent)?.default_team_id;
        let relationship = Self::object_relationship_from_owner_to_team_identity(
            &self.team_factory,
            &self.players,
            Some(observer),
            Some(apparent),
            apparent_team,
            "",
        );
        Some(relationship == game_engine::common::game_common::Relationship::Enemies)
    }

    fn partition_container_hides_enemy_occupants(&self, source: &Object, target: &Object) -> bool {
        use game_engine::common::game_common::Relationship;
        if !target.is_garrison_contain() {
            return false;
        }
        let occupants = target.contained_units();
        let Some(first) = occupants.first().and_then(|id| self.objects.get(id)) else {
            return false;
        };
        if first.status.detected
            || !occupants.iter().all(|id| {
                self.objects
                    .get(id)
                    .is_some_and(|member| member.status.stealthed)
            })
        {
            return false;
        }
        let (Some(observer), Some(controller)) = (source.owner_player_id, target.owner_player_id)
        else {
            return false;
        };
        let Some(observer_player) = self.players.get(&observer) else {
            return false;
        };
        let Some(controller_player) = self.players.get(&controller) else {
            return false;
        };
        let Some(apparent) = self.apparent_garrison_controller(
            observer,
            controller,
            observer_player.default_team_id,
            target,
        ) else {
            return false;
        };
        let apparent_player = if apparent == controller {
            controller_player
        } else if let Some(player) = self.players.get(&apparent) {
            player
        } else {
            return false;
        };
        Self::object_relationship_from_identities(
            &self.team_factory,
            &self.players,
            Some(observer),
            source.team_instance_id,
            "",
            Some(apparent),
            apparent_player.default_team_id,
            "",
        ) == Relationship::Enemies
    }

    fn apparent_garrison_controller(
        &self,
        observer: u32,
        controller: u32,
        observer_default_team_id: Option<u32>,
        target: &Object,
    ) -> Option<u32> {
        let Some(garrison) = &target.building_data else {
            return Some(controller);
        };
        let returns_original = generals_sim::garrison::hide_returns_original_controller(
            garrison.hide_garrisoned_state,
            garrison.original_team_instance_id.is_some() || garrison.original_team.is_some(),
            true,
            true,
            Self::object_relationship_from_owner_to_team_identity(
                &self.team_factory,
                &self.players,
                Some(controller),
                Some(observer),
                observer_default_team_id,
                "",
            ),
        );
        if !returns_original {
            return Some(controller);
        }
        if let Some(team_id) = garrison.original_team_instance_id {
            self.team_factory
                .with_read_without_flushing(|factory| factory.instances().find_by_id(team_id))
                .ok()
                .flatten()
                .and_then(|team| team.read().ok()?.get_controlling_player_id())
        } else {
            garrison.original_garrison_player_id
        }
    }
}
