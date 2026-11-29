//! Host binding for the sim-owned Object::onDie partition maintenance phase.
//! Shroud/partition storage and scalar cell mutation remain Main effects.
use super::*;
use generals_sim::object_death::{
    ObjectDeathPartitionEffect, ObjectDeathPartitionFacts, ObjectDeathPartitionMaintenanceHost,
    ObjectDeathPartitionMaintenanceOutcome, ObjectDeathPartitionPlayer,
};

struct OwnedObjectDeathPartitionHost<'world> {
    world: &'world mut GameLogic,
    birth: u64,
    epoch: u64,
    /// Main stores C++'s separate value/threat SightingInfo pair as one scalar
    /// receipt. The sim still emits the two semantic add operations in C++
    /// order; this operation-local slot carries the value half until the threat
    /// half arrives so the host can apply the unified receipt exactly once.
    pending_value_add: Option<(f32, u32, u32)>,
}

impl OwnedObjectDeathPartitionHost<'_> {
    fn exact_instance_live(&self, id: ObjectId) -> bool {
        self.world
            .spawn_identity_matches(id, self.birth, self.epoch)
    }

    /// C++ `Player::getRelationship(const Team*)` for another player's default
    /// team: exact team-id override first, then the stored player-index relation.
    /// Lobby `alliance_team` is only a startup input that Main converts into
    /// those stored relations; it is not a runtime fallback in this C++ API.
    fn relationship_to_player_default_team(
        world: &GameLogic,
        controller: u32,
        target: u32,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;
        let Some(source) = world.players.get(&controller) else {
            return Relationship::Neutral;
        };
        if world.players.get(&target).is_none() {
            return Relationship::Neutral;
        }
        let Some(default_team) = world.host_default_team_id(target) else {
            return Relationship::Neutral;
        };
        if let Some(relationship) = source.team_relationship_override(default_team) {
            return relationship;
        }
        if let Some(relationship) = source.map_relationship(target) {
            return relationship;
        }
        // Player::init normally seeds an ALLIES self-relation. Minimal host
        // fixtures do not run that roster initialization, so retain the same
        // default only when no explicit stored self-relation exists.
        if controller == target {
            return Relationship::Allies;
        }
        Relationship::Neutral
    }

    fn shroud_center(position: glam::Vec3) -> glam::Vec3 {
        // Main objects are Y-up; the Common shroud service retains C++'s
        // X/Z-ground-plane Coord3D layout.
        glam::Vec3::new(position.x, position.z, position.y)
    }

    fn unlook(
        world: &mut GameLogic,
        receipts: &mut std::collections::HashMap<ObjectId, (f32, f32, f32, f32, u32)>,
        id: ObjectId,
    ) {
        if let Some(prev) = receipts.remove(&id) {
            let persist =
                crate::game_logic::host_gamedata_lobby_residual::UNLOOK_PERSIST_DURATION_FRAMES_RESIDUAL
                    .max(0) as u32;
            let frame = world.frame;
            let shroud = std::sync::Arc::clone(world.world_services.shroud());
            let mut shroud = shroud.lock().unwrap_or_else(|error| error.into_inner());
            shroud.queue_undo_shroud_reveal(
                &glam::Vec3::new(prev.0, prev.1, prev.2),
                prev.3,
                prev.4,
                persist,
                frame,
            );
        }
    }

    fn apply_look(
        world: &mut GameLogic,
        receipts: &mut std::collections::HashMap<ObjectId, (f32, f32, f32, f32, u32)>,
        id: ObjectId,
        position: glam::Vec3,
        range: f32,
        mask: u32,
    ) {
        Self::unlook(world, receipts, id);
        let center = Self::shroud_center(position);
        let shroud = std::sync::Arc::clone(world.world_services.shroud());
        let mut shroud = shroud.lock().unwrap_or_else(|error| error.into_inner());
        shroud.do_shroud_reveal(&center, range, mask);
        receipts.insert(id, (center.x, center.y, center.z, range, mask));
    }

    fn unshroud(world: &mut GameLogic, id: ObjectId) {
        if let Some(prev) = world.vision_last_shroud.remove(&id) {
            let shroud = std::sync::Arc::clone(world.world_services.shroud());
            let mut shroud = shroud.lock().unwrap_or_else(|error| error.into_inner());
            shroud.undo_shroud_cover(&glam::Vec3::new(prev.0, prev.1, prev.2), prev.3, prev.4);
        }
    }
}

impl ObjectDeathPartitionMaintenanceHost for OwnedObjectDeathPartitionHost<'_> {
    fn object_death_partition_facts(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathPartitionFacts> {
        let id = ObjectId(object_id);
        let object = self.world.objects.get(&id)?;
        let controlling_player = self.world.player_owner_for_host_object(object);
        let mut player_ids: Vec<u32> = self.world.players.keys().copied().collect();
        player_ids.sort_unstable();
        let players = controlling_player
            .map(|controller| {
                player_ids
                    .iter()
                    .copied()
                    .map(|player| ObjectDeathPartitionPlayer {
                        player_index: player,
                        player_mask: 1u32 << player.min(31),
                        relationship_to_controller: Self::relationship_to_player_default_team(
                            self.world, controller, player,
                        ),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let container_garrisonable = object
            .contained_by
            .and_then(|container_id| self.world.objects.get(&container_id))
            .is_none_or(|container| {
                container.thing().template.contain_module.kind
                    == crate::game_logic::ContainModuleKind::None
                    || container.is_garrison_contain()
            });
        let scalar_stamp_present = object.partition_last_affect.is_some();
        let template = object.get_template();
        Some(ObjectDeathPartitionFacts {
            exact_instance_live: self.exact_instance_live(id),
            on_die_started: object.status.on_die_started,
            position: object.get_position(),
            controlling_player_mask: controlling_player.map(|player| 1u32 << player.min(31)),
            controlling_player_index: controlling_player,
            players,
            vision_spied_mask: object.vision_spied_mask,
            destroyed: object.status.destroyed,
            effectively_dead: object.status.effectively_dead,
            under_construction: object.status.under_construction,
            stealthed: object.status.stealthed,
            detected: object.status.detected,
            disguised: object.status.disguised,
            contained: object.contained_by.is_some(),
            container_garrisonable,
            shroud_clearing_range: object.get_shroud_clearing_range(),
            vision_range: object.vision_range,
            shroud_range: object.shroud_range,
            shroud_reveal_to_all_range: template.shroud_reveal_to_all_range,
            reveal_to_all: template.reveal_to_all,
            build_cost: object.partition_cash_value,
            threat_value: object.partition_threat_value,
            look_stamp_present: self.world.vision_last_looks.contains_key(&id),
            reveal_all_stamp_present: self.world.vision_last_reveal_all.contains_key(&id),
            shroud_stamp_present: self.world.vision_last_shroud.contains_key(&id),
            value_stamp_present: scalar_stamp_present,
            threat_stamp_present: scalar_stamp_present,
        })
    }

    fn apply_object_death_partition_effect(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
        effect: ObjectDeathPartitionEffect,
    ) -> generals_sim::GameLogicResult<()> {
        let id = ObjectId(object_id);
        match effect {
            ObjectDeathPartitionEffect::PublishPosition { .. } => {
                // Main has no second object-position index behind C++ ObjectManager:
                // collision COI publication is dirty-partition work already owned by
                // transform admission, and readers observe the exact Object position.
                // The sim still emits this first because the engine representation
                // performs its position publication before all receipt refreshes.
            }
            ObjectDeathPartitionEffect::UndoLook => {
                let mut receipts = std::mem::take(&mut self.world.vision_last_looks);
                Self::unlook(self.world, &mut receipts, id);
                self.world.vision_last_looks = receipts;
            }
            ObjectDeathPartitionEffect::UndoRevealAllLook => {
                let mut receipts = std::mem::take(&mut self.world.vision_last_reveal_all);
                Self::unlook(self.world, &mut receipts, id);
                self.world.vision_last_reveal_all = receipts;
            }
            ObjectDeathPartitionEffect::UndoShroudCover => {
                Self::unshroud(self.world, id);
            }
            ObjectDeathPartitionEffect::ApplyShroudCover {
                position,
                range,
                mask,
            } => {
                Self::unshroud(self.world, id);
                let center = Self::shroud_center(position);
                let shroud = std::sync::Arc::clone(self.world.world_services.shroud());
                let mut shroud = shroud.lock().unwrap_or_else(|error| error.into_inner());
                shroud.do_shroud_cover(&center, range, mask);
                drop(shroud);
                self.world
                    .vision_last_shroud
                    .insert(id, (center.x, center.y, center.z, range, mask));
            }
            ObjectDeathPartitionEffect::ApplyLook {
                position,
                range,
                mask,
            } => {
                let mut receipts = std::mem::take(&mut self.world.vision_last_looks);
                Self::apply_look(self.world, &mut receipts, id, position, range, mask);
                self.world.vision_last_looks = receipts;
            }
            ObjectDeathPartitionEffect::ApplyRevealAllLook {
                position,
                range,
                mask,
            } => {
                let mut receipts = std::mem::take(&mut self.world.vision_last_reveal_all);
                Self::apply_look(self.world, &mut receipts, id, position, range, mask);
                self.world.vision_last_reveal_all = receipts;
            }
            ObjectDeathPartitionEffect::UndoValueAffect => {
                self.pending_value_add = None;
                if let Some(object) = self.world.objects.get_mut(&id) {
                    object.unstamp_partition_value_threat_with_partition_owner(
                        &mut self.world.partition_manager,
                    );
                }
            }
            ObjectDeathPartitionEffect::ApplyValueAffect {
                range, mask, value, ..
            } => {
                self.pending_value_add = Some((range, mask, value));
            }
            ObjectDeathPartitionEffect::UndoThreatAffect => {
                // The unified scalar receipt was already retired at UndoValue.
                // Value and threat cell arrays are disjoint in C++, and their
                // gates/ranges/masks are identical, so this coalescing has no
                // externally visible ordering difference.
            }
            ObjectDeathPartitionEffect::ApplyThreatAffect {
                position,
                range,
                mask,
                threat,
            } => {
                let (value_range, value_mask, value) =
                    self.pending_value_add.take().unwrap_or_else(|| {
                        (
                            range,
                            mask,
                            self.world
                                .objects
                                .get(&id)
                                .map_or(0, |object| object.partition_cash_value),
                        )
                    });
                // C++ uses the same position, vision range and controller mask
                // for value and threat. Main's unified receipt is applied once
                // at the second semantic add boundary.
                debug_assert_eq!(value_range, range);
                debug_assert_eq!(value_mask, mask);
                let stamp = crate::game_logic::partition_manager::HostPartitionAffectStamp {
                    x: position.x,
                    z: position.z,
                    range,
                    value,
                    threat,
                    mask,
                };
                let applied = self
                    .world
                    .partition_manager
                    .apply_scalar_stamp(&stamp, true);
                if let Some(object) = self.world.objects.get_mut(&id) {
                    object.partition_last_affect = Some(stamp);
                    object.partition_last_affect_applied = applied;
                }
            }
        }
        Ok(())
    }
}

impl GameLogic {
    /// Execute C++ Object::onDie's partition/shroud/value/threat maintenance
    /// after spawn notification and before team notification. Sim owns the
    /// admission, mask, gate, and effect ordering decisions.
    pub(super) fn execute_owned_object_death_partition_maintenance(
        &mut self,
        id: ObjectId,
        birth: u64,
        epoch: u64,
    ) -> generals_sim::GameLogicResult<ObjectDeathPartitionMaintenanceOutcome> {
        let mut host = OwnedObjectDeathPartitionHost {
            world: self,
            birth,
            epoch,
            pending_value_add: None,
        };
        generals_sim::object_death::execute_object_death_partition_maintenance(&mut host, id.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    const PROBE: &str = "DeathPartitionProbe";

    fn probe_world(shroud_clearing_range: f32, reveal_all_range: f32) -> GameLogic {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "owner", true));
        world.add_player(Player::new(1, Team::China, "other", false));
        let mut template = ThingTemplate::new(PROBE);
        template.add_kind_of(KindOf::Vehicle).set_health(100.0);
        template.sight_range = 100.0;
        template.shroud_clearing_range = shroud_clearing_range;
        template.shroud_reveal_to_all_range = reveal_all_range;
        template.threat_value = 90;
        template.build_cost.supplies = 700;
        world.templates.insert(PROBE.into(), template);
        {
            let shroud = std::sync::Arc::clone(world.world_services.shroud());
            let mut shroud = shroud.lock().unwrap();
            shroud
                .init_shroud_grid_at_origin_with_cell_size([0.0, 0.0], 400.0, 400.0, 40.0)
                .unwrap();
            world.partition_manager.configure_grid_from_shroud(&shroud);
        }
        world
    }

    fn scalar_cell(
        world: &GameLogic,
        which: gamelogic::object::collide::partition_manager::ValueOrThreat,
    ) -> u32 {
        world
            .world_services
            .shroud()
            .lock()
            .unwrap()
            .host_scalar_value_at(&Vec3::ZERO, 0, which)
            .unwrap()
    }

    #[test]
    fn death_partition_maintenance_retires_look_cover_and_scalar_receipts() {
        use gamelogic::object::collide::partition_manager::ValueOrThreat;
        let mut world = probe_world(80.0, 40.0);
        let id = world
            .create_object_for_player(PROBE, 0, Vec3::ZERO)
            .unwrap();
        world.host_object_mut(id).unwrap().shroud_range = 30.0;
        world.update_main_crate_vision();
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        assert!(world.vision_last_looks.contains_key(&id));
        assert!(world.vision_last_reveal_all.contains_key(&id));
        assert!(world.vision_last_shroud.contains_key(&id));
        assert!(
            world
                .host_object(id)
                .unwrap()
                .partition_last_affect
                .is_some()
        );
        assert_eq!(scalar_cell(&world, ValueOrThreat::ThreatValue), 90);
        assert_eq!(scalar_cell(&world, ValueOrThreat::CashValue), 700);

        // Fatal damage reaches Object::onDie with EFFECTIVELY_DEAD already set.
        world.host_object_mut(id).unwrap().health.current = 0.0;
        world.host_object_mut(id).unwrap().status.effectively_dead = true;
        world.mark_object_for_destruction(id, None).unwrap();

        assert!(!world.vision_last_looks.contains_key(&id));
        assert!(!world.vision_last_reveal_all.contains_key(&id));
        assert!(!world.vision_last_shroud.contains_key(&id));
        assert!(
            world
                .host_object(id)
                .unwrap()
                .partition_last_affect
                .is_none()
        );
        assert_eq!(scalar_cell(&world, ValueOrThreat::ThreatValue), 0);
        assert_eq!(scalar_cell(&world, ValueOrThreat::CashValue), 0);
    }

    #[test]
    fn death_partition_maintenance_destroyed_without_effective_death_reapplies_cover_and_scalars_but_not_look() {
        use gamelogic::object::collide::partition_manager::ValueOrThreat;
        let mut world = probe_world(80.0, 40.0);
        let id = world
            .create_object_for_player(PROBE, 0, Vec3::ZERO)
            .unwrap();
        world.host_object_mut(id).unwrap().shroud_range = 30.0;
        world.update_main_crate_vision();
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();

        world.mark_object_for_destruction(id, None).unwrap();

        assert!(!world.vision_last_looks.contains_key(&id));
        assert!(!world.vision_last_reveal_all.contains_key(&id));
        assert!(
            world.vision_last_shroud.contains_key(&id),
            "C++ shroud/value/threat gates use EFFECTIVELY_DEAD, not DESTROYED"
        );
        assert!(
            world
                .host_object(id)
                .unwrap()
                .partition_last_affect
                .is_some()
        );
        assert_eq!(scalar_cell(&world, ValueOrThreat::ThreatValue), 90);
        assert_eq!(scalar_cell(&world, ValueOrThreat::CashValue), 700);
    }

    #[test]
    fn death_partition_maintenance_preserves_cpp_nested_reveal_all_undo_gate() {
        let mut world = probe_world(0.0, 40.0);
        let id = world
            .create_object_for_player(PROBE, 0, Vec3::ZERO)
            .unwrap();
        world.update_main_crate_vision();
        assert!(!world.vision_last_looks.contains_key(&id));
        assert!(world.vision_last_reveal_all.contains_key(&id));

        world.mark_object_for_destruction(id, None).unwrap();

        assert!(
            world.vision_last_reveal_all.contains_key(&id),
            "C++ Object::unlook returns before reveal-all undo when the ordinary look receipt is invalid"
        );
    }
}
