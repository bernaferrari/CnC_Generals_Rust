//! Immediate bridge callbacks, driven by the world that admitted the impact.
//! CPP ActiveBody585–653, BridgeBehavior409–487/600–678, BridgeTower68–214.
use super::super::*;
use crate::game_logic::combat::DamageType;
use crate::game_logic::host_usa_pilot::HostDeathType;
use crate::game_logic::object::{BridgeBodyCallbacks, DamageHitContext};
use generals_sim::GameLogicResult;
use generals_sim::object::BodyDamageType;
use generals_sim::pathfinding::{LAYER_Z_CLOSE_ENOUGH_F, PATHFIND_CELL_SIZE_F, PathfindLayerEnum};
use generals_sim::terrain::Region2D;
use glam::Vec3 as Coord3D;

use crate::{read_or_recover, write_or_recover};

impl GameLogic {
    /// ActiveBody.cpp:1350-1384. The span changes first, followed by each
    /// attached tower body in BridgeTowerType order. Towers do not mirror back.
    pub fn set_object_indestructible(&mut self, id: ObjectId, indestructible: bool) {
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        object.set_indestructible(indestructible);
        if object.is_kind_of(KindOf::Bridge)
            || generals_sim::bridge_behavior::is_bridge_span_template(&object.identity.template_name)
        {
            self.mirror_indestructible_to_bridge_towers(id, indestructible);
        }
    }

    pub fn mirror_indestructible_to_bridge_towers(
        &mut self,
        bridge_id: ObjectId,
        indestructible: bool,
    ) {
        let Some(span) = self.economy.infrastructure.bridge_behavior.span(bridge_id) else {
            return;
        };
        for id in span.tower_ids {
            if id != ObjectId(0)
                && let Some(tower) = self.objects.get_mut(&id)
            {
                tower.set_indestructible(indestructible);
            }
        }
    }


    pub(in crate::game_logic) fn complete_owned_bridge_body_callbacks_with_effects(
        &mut self,
        callbacks: BridgeBodyCallbacks,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        if callbacks.health_changed {
            self.propagate_owned_bridge_body_change_with_effects(callbacks, presentation_effects)?;
        }
        // Nested onDamage/onHealing callbacks finish first. Original ActiveBody
        // compares the live body with its captured old state after that chain.
        let Some(state) = self
            .objects
            .get(&callbacks.victim)
            .map(|o| o.active_body_ledger.body_damage_state)
        else {
            return Ok(());
        };
        if state == callbacks.old_state
            || self
                .economy
                .infrastructure
                .bridge_behavior
                .span(callbacks.victim)
                .is_none()
        {
            return Ok(());
        }
        self.economy
            .infrastructure
            .bridge_behavior
            .note_body_state(callbacks.victim, state.ordinal());
        self.play_bridge_body_transition_with_effects(
            callbacks.victim,
            callbacks.old_state.ordinal(),
            state.ordinal(),
            presentation_effects,
        )?;
        let result = self.update_owned_bridge_damage_states(|owner, occupant| {
            let context =
                DamageHitContext::new(owner.objects.get(&occupant), None, DamageType::Falling);
            owner.apply_owned_damage_with_effects(
                occupant,
                generals_sim::bridge_behavior::BRIDGE_SPLAT_DAMAGE,
                Some(occupant),
                DamageType::Falling,
                HostDeathType::Splatted,
                None,
                &context,
                presentation_effects,
            )?;
            Ok(())
        });
        if state == BodyDamageType::Rubble || callbacks.old_state == BodyDamageType::Rubble {
            self.host_radar_queue_terrain_refresh();
        }
        result
    }

    /// Bounded synchronous bridge delivery. Every recipient borrow ends before
    /// its callback; later slots and bodies are resolved after that callback.
    pub(in crate::game_logic) fn visit_owned_bridge_mirror_recipients(
        &mut self,
        callbacks: BridgeBodyCallbacks,
        mut deliver: impl FnMut(&mut Self, ObjectId, f32) -> GameLogicResult<()>,
    ) -> GameLogicResult<()> {
        if callbacks.input_amount <= 0.0 || !callbacks.input_amount.is_finite() {
            return Ok(());
        }
        let Some(span) = self
            .economy
            .infrastructure
            .bridge_behavior
            .span_id_for(callbacks.victim)
        else {
            return Ok(());
        };
        // CPP reads Body::getMaxHealth when this module callback starts,
        // after any earlier body callback, not when damage was admitted.
        let Some(maximum) = self
            .objects
            .get(&callbacks.victim)
            .map(|o| o.active_body_ledger.health.maximum)
        else {
            return Ok(());
        };
        if maximum <= 0.0 || !maximum.is_finite() {
            return Ok(());
        }
        let fraction = callbacks.input_amount / maximum;
        let source = callbacks.source.and_then(|id| self.objects.get(&id));
        // A span suppresses only tower-origin changes; a tower suppresses
        // both span- and tower-origin changes (not template-name guesses).
        let suppressed = source.is_some_and(|o| {
            o.is_kind_of(KindOf::BridgeTower)
                || (callbacks.victim != span && o.is_kind_of(KindOf::Bridge))
        });
        if suppressed {
            return Ok(());
        }
        if !(0..5).any(|slot| {
            self.economy
                .infrastructure
                .bridge_behavior
                .callback_target_at(span, callbacks.victim, slot)
                .is_some()
        }) {
            return Ok(());
        }
        self.economy
            .infrastructure
            .bridge_behavior
            .record_mirror_applied();
        for slot in 0..5 {
            let Some(target) = self
                .economy
                .infrastructure
                .bridge_behavior
                .callback_target_at(span, callbacks.victim, slot)
            else {
                continue;
            };
            // Original resolves every recipient afresh, in tower slot order;
            // a tower's span is visited only after all sibling towers.
            let Some(maximum) = self
                .objects
                .get(&target)
                .map(|o| o.active_body_ledger.health.maximum)
            else {
                continue;
            };
            deliver(self, target, fraction * maximum)?;
        }
        Ok(())
    }

    fn propagate_owned_bridge_body_change_with_effects(
        &mut self,
        callbacks: BridgeBodyCallbacks,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        self.visit_owned_bridge_mirror_recipients(callbacks, |owner, target, amount| {
            if callbacks.damage_type == DamageType::Healing {
                owner.apply_owned_healing_with_effects(
                    target,
                    amount,
                    Some(callbacks.victim),
                    presentation_effects,
                )?;
            } else {
                let context = DamageHitContext::new(
                    owner.objects.get(&callbacks.victim),
                    None,
                    callbacks.damage_type,
                );
                owner.apply_owned_damage_with_effects(
                    target,
                    amount,
                    Some(callbacks.victim),
                    callbacks.damage_type,
                    callbacks.death_type,
                    None,
                    &context,
                    presentation_effects,
                )?;
            }
            Ok(())
        })
    }

    /// Keep the terrain loan local to stamping. Damage and death callbacks
    /// may themselves change the terrain, including another bridge.
    pub(in crate::game_logic) fn stamp_owned_bridge_layer(&mut self, layer: u8, destroyed: bool) {
        let terrain = read_or_recover(self.services.world_services.terrain());
        let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            terrain.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        self.pathfinding_system
            .grid
            .stamp_reserved_bridge_layer(layer, destroyed, &ground);
    }

    pub(super) fn update_owned_bridge_damage_states(
        &mut self,
        mut splat: impl FnMut(&mut Self, ObjectId) -> GameLogicResult<()>,
    ) -> GameLogicResult<()> {
        let owner = self.services.world_services.terrain().clone();
        let mut ids = Vec::new();
        read_or_recover(&owner)
            .for_each_bridge(|bridge| ids.push(bridge.get_bridge_info().bridge_object_id));
        let result = ids.into_iter().try_for_each(|raw_id| {
            let id = ObjectId(raw_id);
            let state = self
                .objects
                .get(&id)
                .map(|o| o.active_body_ledger.body_damage_state);
            let transition = {
                let mut terrain = write_or_recover(&owner);
                let mut layer = None;
                terrain.for_each_bridge(|record| {
                    if record.get_bridge_info().bridge_object_id == raw_id {
                        layer = Some(record.get_layer());
                    }
                });
                layer.zip(terrain.observe_host_bridge_body(raw_id, state))
            };
            let Some((layer, (_, old, new))) = transition else {
                return Ok(());
            };
            if new == BodyDamageType::Rubble {
                self.stamp_owned_bridge_layer(layer as u8, true);
                self.economy
                    .infrastructure
                    .bridge_behavior
                    .on_enter_rubble(id, &[]);
                self.visit_owned_bridge_splat_recipients(raw_id, layer, &mut splat)?;
            }
            if old == BodyDamageType::Rubble {
                self.economy
                    .infrastructure
                    .bridge_behavior
                    .on_leave_rubble(id);
                if !self
                    .economy
                    .infrastructure
                    .bridge_behavior
                    .is_scaffold_present(id)
                {
                    self.stamp_owned_bridge_layer(layer as u8, false);
                }
            }
            Ok(())
        });
        // The terrain transition is already committed even if an occupant's
        // callback fails. Publish the frame's query gate before returning it.
        write_or_recover(&owner).finish_host_bridge_damage_scan();
        result
    }

    /// TerrainLogic.cpp:852–905 walks the installed Object list. Births
    /// prepend and physical removal is deferred. Capture identities only,
    /// then recheck live pose, shape and layer after every earlier callback.
    pub(super) fn visit_owned_bridge_splat_recipients(
        &mut self,
        bridge_id: u32,
        layer: PathfindLayerEnum,
        mut deliver: impl FnMut(&mut Self, ObjectId) -> GameLogicResult<()>,
    ) -> GameLogicResult<()> {
        if layer == PathfindLayerEnum::Ground {
            return Ok(());
        }
        let recipients: Vec<_> = self
            .objects
            .registered_keys()
            .filter_map(|&id| self.objects.handle(id))
            .collect();
        for actor in recipients {
            let Some(object) = self.objects.resolve(&actor) else {
                continue;
            };
            if object.motion.pathfind_layer != layer as u8 {
                continue;
            }
            let position = object.get_position();
            let location = Coord3D::new(position.x, position.z, position.y);
            let radius = object.geometry_info().minor_radius + PATHFIND_CELL_SIZE_F * 0.5;
            let bounds = Region2D {
                lo: glam::Vec2::new(location.x - radius, location.y - radius),
                hi: glam::Vec2::new(location.x + radius, location.y + radius),
            };
            let mut interacts = false;
            read_or_recover(self.services.world_services.terrain()).for_each_bridge(|bridge| {
                if bridge.get_bridge_info().bridge_object_id == bridge_id {
                    interacts = (bridge.is_point_on_bridge(&location)
                        || bridge.is_cell_on_end(&bounds))
                        && (position.y - bridge.get_bridge_height(&location, None)).abs()
                            <= LAYER_Z_CLOSE_ENOUGH_F;
                }
            });
            if interacts {
                let kills = &mut self.economy.infrastructure.bridge_behavior.splat_kills;
                *kills = kills.saturating_add(1);
                deliver(self, actor.id())?;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    /// CPP tower onDie kills the span; span onDie kills towers in slot order.
    /// Existing onDie admission prevents recursive linked kills from repeating.
    pub(in crate::game_logic) fn apply_owned_bridge_death_links(
        &mut self,
        victim: ObjectId,
    ) -> GameLogicResult<()> {
        self.apply_owned_bridge_death_links_with_effects(
            victim,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in crate::game_logic) fn apply_owned_bridge_death_links_with_effects(
        &mut self,
        victim: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let is_span = self
            .economy
            .infrastructure
            .bridge_behavior
            .span_id_for(victim)
            == Some(victim);
        self.visit_owned_bridge_death_recipients(victim, |owner, target| {
            owner.apply_owned_kill_with_effects(
                target,
                DamageType::Unresistable,
                HostDeathType::Normal,
                presentation_effects,
            )?;
            Ok(())
        })?;
        if is_span {
            self.handle_owned_objects_on_bridge_on_die(victim, presentation_effects)?;
            self.economy
                .infrastructure
                .bridge_behavior
                .mark_death(victim, self.timing.frame);
        }
        Ok(())
    }

    pub(in crate::game_logic) fn visit_owned_bridge_death_recipients(
        &mut self,
        victim: ObjectId,
        mut deliver: impl FnMut(&mut Self, ObjectId) -> GameLogicResult<()>,
    ) -> GameLogicResult<()> {
        let Some(span) = self
            .economy
            .infrastructure
            .bridge_behavior
            .span_id_for(victim)
        else {
            return Ok(());
        };
        self.economy
            .infrastructure
            .bridge_behavior
            .record_death_link_applied();
        // Span onDie rereads each tower slot after the preceding immediate
        // kill; tower onDie addresses only its originally resolved span.
        let slots = if span == victim { 0..4 } else { 4..5 };
        for slot in slots {
            let Some(target) = self
                .economy
                .infrastructure
                .bridge_behavior
                .callback_target_at(span, victim, slot)
            else {
                continue;
            };
            deliver(self, target)?;
        }
        Ok(())
    }

    /// BridgeBehavior.cpp822–940 is a distinct onDie operation after tower
    /// kills. TerrainLogic's earlier Rubble splat is not a replacement for it.
    fn handle_owned_objects_on_bridge_on_die(
        &mut self,
        bridge_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        self.visit_owned_bridge_on_die_recipients(bridge_id, |owner, id, physics| {
            // setLayer precedes getPhysics/kill in the original callback.
            owner.set_owned_pathfinder_layer(id, PathfindLayerEnum::Ground as u8);
            if physics {
                if let Some(object) = owner.objects.get_mut(&id) {
                    object.motion.physics_motion.allow_to_fall = true;
                }
            } else {
                owner.apply_owned_kill_with_effects(
                    id,
                    DamageType::Unresistable,
                    HostDeathType::Normal,
                    effects,
                )?;
            }
            Ok(())
        })
    }

    /// The partition iterator freezes only its candidate pointers/range filter
    /// before callbacks. Kind, airborne, height, polygon, layer and Physics
    /// presence are read at the actual later visit, matching original onDie.
    pub(in crate::game_logic) fn visit_owned_bridge_on_die_recipients(
        &mut self,
        bridge_id: ObjectId,
        mut deliver: impl FnMut(&mut Self, ObjectId, bool) -> GameLogicResult<()>,
    ) -> GameLogicResult<()> {
        let Some(position) = self.objects.get(&bridge_id).map(Object::get_position) else {
            return Ok(());
        };
        let (layer, polygon) = {
            let terrain = read_or_recover(self.services.world_services.terrain());
            let point = Coord3D::new(position.x, position.z, position.y);
            let Some(record) = terrain.find_bridge_at(&point) else {
                return Ok(());
            };
            let info = record.get_bridge_info();
            (
                record.get_layer() as u8,
                [info.from_left, info.from_right, info.to_right, info.to_left],
            )
        };
        let low = polygon
            .iter()
            .map(|point| point.z)
            .fold(polygon[0].z, f32::min);
        let dx = polygon[3].x - position.x;
        let dz = polygon[3].y - position.z;
        let radius = (dx * dx + dz * dz).sqrt();
        // Original FROM_CENTER_2D uses strict less-than before iterator insert.
        let ids = self.partition_manager.ids_in_radius_iterator_order(
            position.x,
            position.z,
            radius,
            |raw_id| {
                self.objects.get(&ObjectId(raw_id)).is_some_and(|object| {
                    let point = object.get_position();
                    let dx = point.x - position.x;
                    let dz = point.z - position.z;
                    dx * dx + dz * dz < radius * radius
                })
            },
        );
        let recipients: Vec<_> = ids
            .into_iter()
            .filter_map(|raw_id| self.objects.handle(ObjectId(raw_id)))
            .collect();
        for actor in recipients {
            let Some(object) = self.objects.resolve(&actor) else {
                continue;
            };
            let point = object.get_position();
            if object.is_kind_of(KindOf::Bridge)
                || object.is_kind_of(KindOf::BridgeTower)
                || object.is_above_terrain()
                || point.y < low
                || object.motion.pathfind_layer != layer
                || !point_inside_original_bridge_polygon(point, &polygon)
            {
                continue;
            }
            // Actual admitted module declaration, never active residual values
            // or a vehicle/infantry/name heuristic. Legacy no-module is absent.
            let physics = object
                .thing()
                .template
                .modules
                .receiving_object_definition
                .as_ref()
                .is_some_and(|definition| {
                    definition
                        .behavior_modules
                        .iter()
                        .any(|module| module.class_name.eq_ignore_ascii_case("PhysicsBehavior"))
                });
            deliver(self, actor.id(), physics)?;
        }
        Ok(())
    }

    pub(in crate::game_logic) fn attempt_owned_healing_from_sole_benefactor_with_effects(
        &mut self,
        victim: ObjectId,
        amount: f32,
        source: ObjectId,
        duration_frames: u32,
        frame: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        if !self.objects.contains_key(&source) {
            return Ok(false);
        }
        if !self
            .objects
            .get_mut(&victim)
            .is_some_and(|o| o.claim_healing_benefactor(source, duration_frames, frame))
        {
            return Ok(false);
        }
        self.apply_owned_healing_with_effects(victim, amount, Some(source), presentation_effects)?;
        Ok(true)
    }
}

/// Literal Line2D.cpp209–239/297–313; its finite ray and inclusive segment
/// endpoints intentionally differ from the usual horizontal-ray shortcut.
fn point_inside_original_bridge_polygon(point: glam::Vec3, polygon: &[Coord3D; 4]) -> bool {
    let a = [point.x, point.z];
    let b = [1_000_000_f32, 1_000_000_f32];
    let mut intersections = 0;
    for index in 0..4 {
        let c = [polygon[index].x, polygon[index].y];
        let d = [polygon[(index + 1) % 4].x, polygon[(index + 1) % 4].y];
        let denominator = (b[0] - a[0]) * (d[1] - c[1]) - (b[1] - a[1]) * (d[0] - c[0]);
        if denominator == 0. {
            continue;
        }
        let r = ((a[1] - c[1]) * (d[0] - c[0]) - (a[0] - c[0]) * (d[1] - c[1])) / denominator;
        let s = ((a[1] - c[1]) * (b[0] - a[0]) - (a[0] - c[0]) * (b[1] - a[1])) / denominator;
        if (0. ..=1.).contains(&r) && (0. ..=1.).contains(&s) {
            intersections += 1;
        }
    }
    intersections % 2 == 1
}
