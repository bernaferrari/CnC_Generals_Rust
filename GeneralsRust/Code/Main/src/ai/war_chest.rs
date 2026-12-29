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
/// Cash worth of supplies near a center below which it is time for the next.
const RUNNING_OUT: i32 = 14_000;

/// A pile with less than this is as good as gone by the time a new center stands.
const WELL_FILLED: i32 = 8_000;

/// So many piles worth working a player wants by now. Whoever waits until the
/// first runs dry has nothing left to pay for the second.
fn piles_wanted(difficulty: AIDifficulty, frame: u32) -> usize {
    let minutes = frame / (60 * 30);
    match difficulty {
        AIDifficulty::Hard => (1 + minutes / 4).min(3) as usize,
        AIDifficulty::Medium => (1 + minutes / 8).min(2) as usize,
        AIDifficulty::Easy => 1,
    }
}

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
        if world.timing.frame % REVIEW_FRAMES != self.player_id * 7 % REVIEW_FRAMES {
            return;
        }
        if world.rules.motion_rules.enhanced() {
            self.expand(world);
            self.put_to_work(world);
            self.invest(world);
            self.move_sites_to_safety(world);
        }
        let waiting = world.host_objects().registered_values()
            .filter(|unit| world.object_owned_by_player(unit, self.player_id)
                && unit.ai_state() == AIState::Idle && unit.is_mobile() && unit.can_attack()
                && !Self::has_other_duties(|kind| unit.is_kind_of(kind)))
            .count();
        if waiting < MOST_WAITING && !self.general.saves {
            self.buy_soldiers(world);
        }
    }

    /// Workers build and gather. A few stay ready to build, the rest gather.
    fn put_to_work(&mut self, world: &mut GameLogic) {
        const BUILDERS: usize = 3;
        let mut idle: Vec<_> = world.host_objects().registered_values()
            .filter(|o| world.object_owned_by_player(o, self.player_id) && o.is_alive() && o.ai_state() == AIState::Idle
                && !o.is_contained() && o.is_kind_of(KindOf::Harvester) && o.thing().template.docking.supply_truck_metadata.is_some())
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
            .filter_map(|id| world.host_object(id)).map(|o| (o.get_position(), o.identity.template_name.clone())).collect();
        let Some(name) = centers.first().map(|c| c.1.clone())
            .or_else(|| self.building_queue.iter().find(|pad| pad.supply_building).map(|pad| pad.template_name.clone()))
        else { return };
        let piles: Vec<i32> = world.host_objects().registered_values()
            // What lies up on a plateau is not worked from down here.
            .filter(|o| o.is_alive() && o.warehouse_boxes() > 0 && centers.iter().any(|c|
                c.0.distance(o.get_position()) < 400. && (c.0.y - o.get_position().y).abs() < AIPlayer::LEVEL))
            .map(|o| o.warehouse_boxes() * world.supply_box_value()).collect();
        let near: i32 = piles.iter().sum();
        let worked = piles.iter().filter(|&&cash| cash >= WELL_FILLED).count();
        self.general.saves = false;
        self.general.wants_supplies = near < RUNNING_OUT || worked < piles_wanted(self.difficulty, world.timing.frame);
        if !self.general.wants_supplies { return; }
        self.give_up_contested_piles(world, &name);
        let planned = self.building_queue.iter().any(|pad| pad.template_name == name && pad.is_priority
            && pad.object_id.is_none_or(|id| world.host_object(id).is_none_or(|o| o.status.under_construction)));
        // A few boxes are not worth a building.
        const WORTH_IT: i32 = 3_000;
        let worth_it = |ai: &Self| ai.find_supply_center(world, WORTH_IT).and_then(|id| world.host_object(id))
            .is_some_and(|pile| pile.warehouse_boxes() * world.supply_box_value() >= WORTH_IT);
        if !planned && !(worth_it(self) && self.build_by_supplies(world, WORTH_IT, &name)) {
            self.general.wants_supplies = false;
            return;
        }
        // Nothing comes in any more and the new center is out of reach:
        // something that can be spared pays for it.
        if let Some(index) = self.building_queue.iter().position(|pad| pad.template_name == name && pad.is_priority && pad.object_id.is_none()) {
            self.vet_supply_site(world, index);
        }
        let price = world.definitions.templates.get(&name).map_or(0, |t| t.construction.build_cost.supplies);
        let cash = world.get_player(self.player_id).map_or(0, |p| p.resources.supplies);
        let broke = cash < price;
        let unpaid = self.building_queue.iter().any(|pad| pad.template_name == name && pad.is_priority && pad.object_id.is_none());
        // Under attack soldiers and savings take turns, or a side that is
        // pressed all the time would never get to its next pile. With little
        // left to gather there is no choice.
        const TURN: u32 = 40 * 30;
        const LAST_BOXES: i32 = 6_000;
        self.general.saves = unpaid && cash < price + 200
            && (near < LAST_BOXES || (world.timing.frame / TURN).is_multiple_of(2) || !self.general.under_attack(world.timing.frame, &centers));
        if near > 0 || !broke || world.timing.frame % 600 >= REVIEW_FRAMES { return; }
        let spare = world.host_objects().registered_values()
            .filter(|o| world.object_owned_by_player(o, self.player_id) && o.is_alive() && o.is_constructed() && !o.status.sold
                && o.is_kind_of(KindOf::Structure) && o.thing().template.construction.build_cost.supplies >= 500
                && ![KindOf::CommandCenter, KindOf::SupplyCenter, KindOf::FSSupplyCenter, KindOf::PowerPlant, KindOf::FSPower, KindOf::FSBarracks,
                    KindOf::FSWarFactory, KindOf::FSBlackMarket, KindOf::FSInternetCenter, KindOf::FSSupplyDropzone].iter().any(|&k| o.is_kind_of(k)))
            .max_by_key(|o| (o.thing().template.construction.build_cost.supplies, std::cmp::Reverse(o.id))).map(|o| o.id);
        if let Some(id) = spare && let Err(error) = world.start_sell_object_with_effects(id, &mut Default::default()) {
            log::warn!("computer player {} could not sell {id:?}: {error}", self.player_id);
        }
    }

    /// Nobody builds a center beside enemy guns. He takes another pile and
    /// has a second look at this one later.
    fn give_up_contested_piles(&mut self, world: &GameLogic, name: &str) {
        const LATER: u32 = 3 * 60 * 30;
        self.general.left_alone.retain(|_, until| *until > world.timing.frame);
        let Some(template) = world.definitions.templates.get(name) else { return };
        let Some(index) = self.building_queue.iter().position(|pad| pad.template_name == name && pad.is_priority
            && pad.object_id.is_none() && !self.is_location_safe(world, pad.position, Some(template))) else { return };
        let at = self.building_queue[index].position;
        self.leave_piles_alone(world, at, world.timing.frame + LATER);
        self.building_queue.remove(index);
    }

    /// The map draws some factories at the edge of the base. With the enemy
    /// standing there they would never be built, so they move further in.
    fn move_sites_to_safety(&mut self, world: &GameLogic) {
        let safe = |ai: &Self, at: Vec3, template: &crate::game_logic::ThingTemplate| ai.is_location_safe(world, at, Some(template));
        let factory = |t: &crate::game_logic::ThingTemplate| [KindOf::CommandCenter, KindOf::FSBarracks, KindOf::FSWarFactory, KindOf::FSAirfield,
            KindOf::PowerPlant, KindOf::FSPower].iter().any(|&kind| t.is_kind_of(kind));
        let Some((index, template)) = self.building_queue.iter().enumerate()
            .filter(|(_, pad)| pad.is_priority && pad.object_id.is_none())
            .filter_map(|(i, pad)| Some((i, world.definitions.templates.get(&pad.template_name)?)))
            .find(|(i, t)| factory(t) && !safe(self, self.building_queue[*i].position, t)) else { return };
        let threats: Vec<_> = self.general.threats(world.timing.frame).collect();
        let room = |at: Vec3| threats.iter().map(|t| t.distance(at)).fold(1_000., f32::min);
        let homes: Vec<_> = world.host_objects().registered_values()
            .filter(|o| world.object_owned_by_player(o, self.player_id) && o.is_alive() && o.is_kind_of(KindOf::Structure))
            .map(|o| o.get_position()).filter(|at| at.distance(self.base_center) < self.base_radius.max(300.) + 100.).collect();
        // Beside one of our own buildings, whichever is farthest from the enemy.
        let best = homes.into_iter().filter(|&at| safe(self, at, template))
            .max_by(|a, b| room(*a).total_cmp(&room(*b)).then(a.x.total_cmp(&b.x)).then(a.z.total_cmp(&b.z)));
        if let Some(at) = best { self.building_queue[index].position = at; }
    }

    /// More money than the factories can turn into an army: build another.
    /// Which kind depends on how he wants to fight.
    fn invest(&mut self, world: &GameLogic) {
        const PLENTY: u32 = 4_000;
        let cash = world.get_player(self.player_id).map_or(0, |p| p.resources.supplies);
        if cash < reserve(self.difficulty) + PLENTY || self.general.wants_supplies && self.general.saves { return; }
        let mine = |o: &&Object| world.object_owned_by_player(o, self.player_id) && o.is_alive() && !o.status.sold;
        let Some(builder) = world.host_objects().registered_values().filter(mine)
            .filter(|o| o.is_kind_of(KindOf::Dozer) && o.can_construct()).min_by_key(|o| o.id) else { return };
        let makes: Vec<String> = world.build_command_targets(builder).unwrap_or_default().into_iter()
            .filter(|(command, _)| command == "DOZER_CONSTRUCT").map(|(_, name)| name).collect();
        for (kind, most) in self.general.strategy.style.factories() {
            let has = world.host_objects().registered_values().filter(mine).filter(|o| o.is_kind_of(kind)).count();
            let named = |name: &str| world.definitions.templates.get(name).is_some_and(|t| t.is_kind_of(kind));
            // One at a time, and only what this side can build by now.
            if self.building_queue.iter().any(|pad| pad.is_priority && pad.object_id.is_none() && named(&pad.template_name)) { return; }
            if has >= most { continue; }
            let Some(name) = makes.iter().find(|name| named(name) && world.can_make_unit_ok(builder.id, name)).cloned() else { continue };
            self.add_building(&name, self.base_center, 1);
            return;
        }
    }

    /// Whether this side has or can build an airfield.
    pub(super) fn can_fly(&self, world: &GameLogic) -> bool {
        self.building_queue.iter().any(|pad| world.definitions.templates.get(&pad.template_name).is_some_and(|t| t.is_kind_of(KindOf::FSAirfield)))
            || world.host_objects().registered_values().any(|o| world.object_owned_by_player(o, self.player_id) && o.is_kind_of(KindOf::FSAirfield))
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
                    && building.work.building_data.is_some()
                    && building.is_constructed()
                    && Self::factory_is_idle(building)
            })
            .map(|(id, _)| *id)
            .collect();
        factories.sort_unstable();
        for factory in factories {
            let choices = self.soldiers_made_by(world, factory, planes < self.general.strategy.style.planes());
            if choices.is_empty() {
                continue;
            }
            // Dearer units come up more often: a hall of riflemen wins no war.
            // Beyond that he buys to his taste, and against what he has seen.
            let weight = |name: &str, cost: u32| {
                let wanted = if world.rules.motion_rules.enhanced() {
                    world.definitions.templates.get(name).map_or(1., |t| self.general.strategy.wants(world, t))
                } else { 1. };
                ((100 + cost) as f32 * wanted).max(1.) as u32
            };
            let weights: Vec<u32> = choices.iter().map(|(name, cost)| weight(name, *cost)).collect();
            let mut draw = world.timing.logic_random.next_int(0, weights.iter().sum::<u32>() as i32 - 1) as u32;
            let Some((_, (name, cost))) = weights.iter().zip(&choices).find(|(weight, _)| {
                let here = draw < **weight;
                draw = draw.saturating_sub(**weight);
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
                let template = world.definitions.templates.get(&name)?;
                let armed = template.weapons.primary_weapon.is_some() || template.weapons.primary_weapon_name.is_some();
                if !armed || Self::has_other_duties(|kind| template.is_kind_of(kind))
                    || (!planes && template.is_kind_of(KindOf::Aircraft)) {
                    return None;
                }
                let cost = world.modified_build_cost_supplies(
                    self.player_id, &name, template.construction.build_cost.supplies,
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
