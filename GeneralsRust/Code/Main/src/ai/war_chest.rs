//! Computer players turn a surplus into an army.
//!
//! The map scripts decide what a skirmish opponent builds and when. When they
//! ask for little, money used to pile up beside idle factories. Whatever is
//! left above a reserve now buys units from the factories' own command sets,
//! and the [`general`](super::general) leads them.
use super::*;

/// How often a computer player looks at its savings.
const REVIEW_FRAMES: u32 = 60;
/// Buying stops here, so a stalled war cannot grow without limit.
const MOST_WAITING: usize = 40;
const MOST_PLANES: usize = 8;
/// Cash worth of supplies near a center below which it is time for the next.
const RUNNING_OUT: i32 = 14_000;

/// Money the map scripts can count on. Easier opponents sit on more of it.
fn reserve(difficulty: AIDifficulty) -> u32 {
    match difficulty {
        AIDifficulty::Hard => 1_500,
        AIDifficulty::Medium => 4_000,
        AIDifficulty::Easy => 10_000,
    }
}

impl AIPlayer {
    pub(super) fn spend_surplus(&mut self, world: &mut GameLogic) {
        if world.frame % REVIEW_FRAMES != self.player_id * 7 % REVIEW_FRAMES {
            return;
        }
        if world.motion_rules.enhanced() {
            self.expand(world);
            self.put_to_work(world);
        }
        let waiting = world.host_objects().registered_values()
            .filter(|unit| world.object_owned_by_player(unit, self.player_id)
                && unit.ai_state() == AIState::Idle && unit.is_mobile() && unit.can_attack()
                && !Self::has_other_duties(|kind| unit.is_kind_of(kind)))
            .count();
        if waiting < MOST_WAITING {
            self.buy_soldiers(world);
        }
    }

    /// Workers build and gather. A few stay ready to build, the rest gather.
    fn put_to_work(&mut self, world: &mut GameLogic) {
        const BUILDERS: usize = 3;
        let mut idle: Vec<_> = world.host_objects().registered_values()
            .filter(|o| world.object_owned_by_player(o, self.player_id) && o.is_alive() && o.ai_state() == AIState::Idle
                && !o.is_contained() && o.is_kind_of(KindOf::Harvester) && o.thing().template.supply_truck_metadata.is_some())
            .map(|o| (o.id, o.get_position(), o.is_kind_of(KindOf::Dozer))).collect();
        idle.sort_unstable_by_key(|(id, ..)| *id);
        let builders = idle.iter().filter(|(.., builds)| *builds).count().min(BUILDERS);
        let mut kept = 0;
        idle.retain(|(.., builds)| { kept += usize::from(*builds); !builds || kept > builders });
        let mut centers = self.live_supply_centers(world);
        for (id, at, _) in idle.into_iter().take(6) {
            let far = |world: &GameLogic, center: &ObjectId| world.host_object(*center).map_or(f32::MAX, |o| o.get_position().distance_squared(at));
            centers.sort_by(|a, b| far(world, a).total_cmp(&far(world, b)).then(a.cmp(b)));
            for &center in &centers {
                if self.route_collector_to_supply_center(world, id, center).unwrap_or(false) { break; }
            }
        }
    }

    /// Look for new supplies while there is still money to get at them.
    fn expand(&mut self, world: &mut GameLogic) {
        let centers: Vec<_> = self.live_supply_centers(world).into_iter()
            .filter_map(|id| world.host_object(id)).map(|o| (o.get_position(), o.template_name.clone())).collect();
        let Some(name) = centers.first().map(|c| c.1.clone())
            .or_else(|| self.building_queue.iter().find(|pad| pad.supply_building).map(|pad| pad.template_name.clone()))
        else { return };
        let near: i32 = world.host_objects().registered_values()
            .filter(|o| o.is_alive() && centers.iter().any(|c| c.0.distance(o.get_position()) < 400.))
            .map(|o| o.warehouse_boxes()).sum();
        self.general.wants_supplies = near * world.supply_box_value() < RUNNING_OUT;
        if !self.general.wants_supplies { return; }
        let planned = self.building_queue.iter().any(|pad| pad.template_name == name && pad.is_priority
            && pad.object_id.is_none_or(|id| world.host_object(id).is_none_or(|o| o.status.under_construction)));
        if !planned && !self.build_by_supplies(world, 3_000, &name) {
            self.general.wants_supplies = false;
            return;
        }
        // Nothing comes in any more and the new center is out of reach:
        // something that can be spared pays for it.
        let price = world.templates.get(&name).map_or(0, |t| t.build_cost.supplies);
        let broke = world.get_player(self.player_id).is_some_and(|p| p.resources.supplies < price);
        if near > 0 || !broke || world.frame % 600 >= REVIEW_FRAMES { return; }
        let spare = world.host_objects().registered_values()
            .filter(|o| world.object_owned_by_player(o, self.player_id) && o.is_alive() && o.is_constructed() && !o.status.sold
                && o.is_kind_of(KindOf::Structure) && o.thing().template.build_cost.supplies >= 500
                && ![KindOf::CommandCenter, KindOf::SupplyCenter, KindOf::FSSupplyCenter, KindOf::PowerPlant, KindOf::FSPower, KindOf::FSBarracks,
                    KindOf::FSWarFactory, KindOf::FSBlackMarket, KindOf::FSInternetCenter, KindOf::FSSupplyDropzone].iter().any(|&k| o.is_kind_of(k)))
            .max_by_key(|o| (o.thing().template.build_cost.supplies, std::cmp::Reverse(o.id))).map(|o| o.id);
        if let Some(id) = spare && let Err(error) = world.start_sell_object_with_effects(id, &mut Default::default()) {
            log::warn!("computer player {} could not sell {id:?}: {error}", self.player_id);
        }
    }

    /// Every idle factory starts one unit while the savings stay above the reserve.
    fn buy_soldiers(&self, world: &mut GameLogic) {
        let reserve = reserve(self.difficulty) + if self.general.wants_supplies { 1_500 } else { 0 };
        let savings = |world: &GameLogic| {
            world.get_player(self.player_id).map_or(0, |player| player.resources.supplies)
        };
        if savings(world) <= reserve {
            return;
        }
        let mine = |world: &GameLogic, o: &Object| world.object_owned_by_player(o, self.player_id) && o.is_alive();
        let planes = world.host_objects().registered_values()
            .filter(|o| mine(world, o) && o.is_kind_of(KindOf::Aircraft) && o.can_attack()).count();
        let mut factories: Vec<_> = world
            .host_objects()
            .registered()
            .filter(|(_, building)| {
                mine(world, building)
                    && building.building_data.is_some()
                    && building.is_constructed()
                    && Self::factory_is_idle(building)
            })
            .map(|(id, _)| *id)
            .collect();
        factories.sort_unstable();
        for factory in factories {
            let choices = self.soldiers_made_by(world, factory, planes < MOST_PLANES);
            if choices.is_empty() {
                continue;
            }
            // Dearer units come up more often: a hall of riflemen wins no war.
            let total: u32 = choices.iter().map(|(_, cost)| 100 + cost).sum();
            let mut draw = world.logic_random.next_int(0, total as i32 - 1) as u32;
            let Some((name, cost)) = choices.iter().find(|(_, cost)| {
                let here = draw < 100 + cost;
                draw = draw.saturating_sub(100 + cost);
                here
            }) else { continue };
            if savings(world) >= reserve + cost {
                world.enqueue_production(factory, name.clone());
            }
        }
    }

    /// Armed units this factory may start right now, with their prices.
    fn soldiers_made_by(&self, world: &GameLogic, factory: ObjectId, planes: bool) -> Vec<(String, u32)> {
        let Some(targets) = world
            .host_object(factory)
            .and_then(|building| world.build_command_targets(building))
        else {
            return Vec::new();
        };
        targets
            .into_iter()
            .filter(|(command, _)| command == "UNIT_BUILD")
            .filter_map(|(_, name)| {
                let template = world.templates.get(&name)?;
                let armed = template.primary_weapon.is_some() || template.primary_weapon_name.is_some();
                if !armed || Self::has_other_duties(|kind| template.is_kind_of(kind))
                    || (!planes && template.is_kind_of(KindOf::Aircraft)) {
                    return None;
                }
                let cost = world.modified_build_cost_supplies(
                    self.player_id, &name, template.build_cost.supplies,
                );
                world.can_make_unit_ok(factory, &name).then_some((name, cost))
            })
            .collect()
    }

    /// Builders and collectors have work to do.
    pub(super) fn has_other_duties(is: impl Fn(KindOf) -> bool) -> bool {
        [KindOf::Dozer, KindOf::Harvester, KindOf::Worker, KindOf::Structure]
            .into_iter()
            .any(is)
    }
}
