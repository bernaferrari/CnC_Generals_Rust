//! Looks after squads between the player's own orders. The hurt go to be
//! mended and come back to their friends, wherever those are by then, and new
//! units walk from the factory to the group it feeds. It only ever issues
//! ordinary commands, so recordings and saves know nothing new.
use super::CnCGameEngine;
use crate::command_system::{CommandType, GameCommand};
use crate::game_logic::{GameLogic, KindOf, Object, ObjectId};
use glam::Vec3;

/// Somebody on the way back to friends.
struct Straggler {
    unit: ObjectId,
    friends: Vec<ObjectId>,
    /// Where he left them, should nobody be left.
    home: Vec3,
    /// Gives his present order time to begin.
    after: u32,
}

#[derive(Default)]
pub(super) struct SquadCare {
    away: Vec<Straggler>,
    /// Factories and the control group each one feeds.
    feeds: std::collections::BTreeMap<ObjectId, u8>,
    /// Every unit up to here has been looked at.
    newest: ObjectId,
    epoch: u64,
}

/// Close enough to call it together.
const TOGETHER: f32 = 60.;
const SETTLES: u32 = 20;

impl SquadCare {
    pub(super) fn needs_tick(&self) -> bool { !self.away.is_empty() || !self.feeds.is_empty() }

    /// The player has other plans for them.
    pub(super) fn release(&mut self, units: &[ObjectId]) {
        self.away.retain(|s| !units.contains(&s.unit));
    }

    /// Those free to go back now, and where to.
    fn returning(&mut self, world: &GameLogic) -> Vec<(ObjectId, Vec3)> {
        let now = world.get_current_frame() as u32;
        let mut back = Vec::new();
        self.away.retain(|s| {
            let Some(o) = world.host_object(s.unit).filter(|o| o.is_alive() && world.is_object_locally_controlled(s.unit)) else { return false };
            if now < s.after || o.is_contained() || super::modern_orders::awaiting_order_completion(world, s.unit, false) { return true; }
            let to = gathering(s.friends.iter().filter_map(|id| world.host_object(*id))).unwrap_or(s.home);
            if o.get_position().distance(to) > TOGETHER { back.push((s.unit, to)); }
            false
        });
        back
    }
}

/// Where most of them stand: the one with the most friends around him. The
/// average of a split squad would be a place where nobody is.
fn gathering<'a>(friends: impl Iterator<Item = &'a Object>) -> Option<Vec3> {
    let at: Vec<Vec3> = friends.filter(|o| o.is_alive() && !o.is_contained()).map(Object::get_position).collect();
    at.iter().map(|p| (at.iter().filter(|q| p.distance(**q) < 2. * TOGETHER).count(), p))
        .reduce(|best, next| if next.0 > best.0 { next } else { best }).map(|(_, p)| *p)
}

fn fights(o: &Object) -> bool {
    o.can_move() && !o.is_contained() && !o.is_kind_of(KindOf::Structure) && !o.is_kind_of(KindOf::Aircraft)
        && !o.is_kind_of(KindOf::Dozer) && !o.is_kind_of(KindOf::Harvester)
}

/// The nearest place that mends this unit.
fn mender(world: &GameLogic, places: &[ObjectId], unit: &Object) -> Option<ObjectId> {
    let service = if unit.is_kind_of(KindOf::Infantry) { KindOf::HealPad } else { KindOf::RepairPad };
    places.iter().filter_map(|id| world.host_object(*id)).filter(|o| o.is_kind_of(service))
        .min_by(|a, b| a.get_position().distance_squared(unit.get_position())
            .total_cmp(&b.get_position().distance_squared(unit.get_position())))
        .map(|o| o.id)
}

impl CnCGameEngine {
    /// R: the hurt go to be mended and come back. Shift+R: everybody leaves
    /// for the base, and stays. False when a builder is meant instead.
    pub(super) fn tend_squad(&mut self, all: bool) -> bool {
        if !self.modern_production_enabled() || self.presentation_or_boot_in_replay_game() || self.live_multiplayer.is_some() { return false; }
        let player = self.current_player_id;
        let selected = self.ui_selected_ids(player);
        let world = &self.game_logic;
        let squad: Vec<ObjectId> = selected.iter().copied()
            .filter(|id| world.is_object_locally_controlled(*id) && world.host_object(*id).is_some_and(fights)).collect();
        if squad.is_empty() { return false; }
        let base: Vec<ObjectId> = self.last_presentation_frame.iter().flat_map(|f| f.objects.iter().filter(|o| {
            o.is_structure && !o.destroyed && f.is_owned_by_local(o) && !o.construction.under_construction
        })).map(|o| o.id).collect();
        let mut orders = Vec::new();
        let mut hurt = Vec::new();
        for &id in &squad {
            let Some(o) = world.host_object(id) else { continue };
            let health = &o.active_body_ledger.health;
            let mended = (health.current < health.maximum * 0.95).then(|| mender(world, &base, o)).flatten();
            if let Some(target_id) = mended {
                hurt.push(id);
                orders.push((id, if o.is_kind_of(KindOf::Infantry) { CommandType::GetHealed { target_id } } else { CommandType::GetRepaired { target_id } }));
            } else if all && let Some(home) = base.iter().filter_map(|b| world.host_object(*b))
                .min_by(|a, b| a.get_position().distance_squared(o.get_position()).total_cmp(&b.get_position().distance_squared(o.get_position())))
            {
                // This side of the nearest building, not on its roof.
                let to = home.get_position();
                let away = (o.get_position() - to).with_y(0.).normalize_or(Vec3::X);
                orders.push((id, CommandType::MoveTo { destination: to + away * (home.display.selection_radius + 30.), waypoints: Vec::new() }));
            }
        }
        if orders.is_empty() {
            let hurt = squad.iter().filter_map(|id| world.host_object(*id))
                .any(|o| o.active_body_ledger.health.current < o.active_body_ledger.health.maximum * 0.95);
            self.host_push_info_message(if hurt { "Nowhere to get repaired. Build a repair pad or barracks." } else { "Nobody here is hurt." });
            return true;
        }
        let friends: Vec<ObjectId> = squad.iter().copied().filter(|id| !hurt.contains(id)).collect();
        let now = world.get_current_frame() as u32;
        let homes: Vec<Option<Vec3>> = hurt.iter().map(|id| world.host_object(*id).map(Object::get_position)).collect();
        let count = orders.len();
        self.order_each(player, orders, selected);
        if !all {
            for (unit, home) in hurt.into_iter().zip(homes) {
                let Some(home) = home else { continue };
                self.current_squad_care().away.push(Straggler { unit, friends: friends.clone(), home, after: now + SETTLES });
            }
        }
        self.host_push_info_message(&if all { "Falling back".to_owned() }
            else if count == 1 { "1 going for repairs, then back".to_owned() }
            else { format!("{count} going for repairs, then back") });
        true
    }

    /// Nothing from an earlier match counts in this one.
    fn current_squad_care(&mut self) -> &mut SquadCare {
        let epoch = self.render.host_direct_visual_world_epoch;
        let care = &mut self.orders.squad_care;
        if care.epoch != epoch { *care = SquadCare { epoch, ..Default::default() }; }
        care
    }

    /// The same match goes on in a world loaded anew.
    pub(super) fn carry_squad_care_over(&mut self) {
        self.orders.squad_care.epoch = self.render.host_direct_visual_world_epoch;
    }

    /// One order per unit, with the player's selection as it was.
    fn order_each(&mut self, player: u32, orders: Vec<(ObjectId, CommandType)>, selected: Vec<ObjectId>) {
        for (index, (id, command_type)) in orders.into_iter().enumerate() {
            self.host_admit_selection_command(player, vec![id], false);
            let command = GameCommand { command_type, player_id: player, command_id: 0,
                timestamp: game_engine::common::clock::wall_time(), selected_units: vec![id], modifier_keys: Default::default() };
            // One voice answers for all of them.
            if index == 0 { self.host_play_input_command_voice(&command); }
            self.orders.planned_orders.clear_for(&[id]);
            self.orders.squad_care.release(&[id]);
            self.queue_ground_order(command);
        }
        self.host_admit_selection_command(player, selected, false);
    }

    /// Ctrl+Shift+number with a factory selected: whatever it makes from now
    /// on joins that group. The same again ends it.
    pub(super) fn feed_group_from_factory(&mut self, slot: u8) -> bool {
        if !self.modern_production_enabled() || self.live_multiplayer.is_some() { return false; }
        let factories: Vec<ObjectId> = self.ui_selected_ids(self.current_player_id).into_iter().filter(|id| {
            self.game_logic.is_object_locally_controlled(*id) && self.game_logic.host_object(*id).is_some_and(|o| {
                [KindOf::FSBarracks, KindOf::FSWarFactory, KindOf::FSAirfield].into_iter().any(|k| o.is_kind_of(k))
            })
        }).collect();
        if factories.is_empty() { return false; }
        let newest = self.last_presentation_frame.as_ref().and_then(|f| f.objects.iter().map(|o| o.id).max()).unwrap_or_default();
        let care = self.current_squad_care();
        if care.feeds.is_empty() { care.newest = newest; }
        let ends = factories.iter().all(|id| care.feeds.get(id) == Some(&slot));
        for id in factories {
            if ends { care.feeds.remove(&id); } else { care.feeds.insert(id, slot); }
        }
        self.host_push_info_message(&if ends { format!("New units no longer join group {slot}") } else { format!("New units join group {slot}") });
        true
    }

    /// Group this factory feeds, for its badge.
    pub(super) fn factory_feeds(&self, id: ObjectId) -> Option<u8> { self.orders.squad_care.feeds.get(&id).copied() }

    pub(super) fn tick_squad_care(&mut self) {
        if !self.orders.squad_care.needs_tick() || !self.host_effective_input_enabled() || !self.game_logic.command_queue.is_empty() { return; }
        if !self.current_squad_care().needs_tick() { return; }
        let player = self.local_player_id_for_ui();
        if self.presentation_or_boot_in_replay_game() || !self.modern_production_enabled() || self.live_multiplayer.is_some() {
            self.orders.squad_care = Default::default();
            return;
        }
        let selected = self.ui_selected_ids(player);
        let now = self.game_logic.get_current_frame() as u32;
        // New units first, so they too can be on their way back below.
        let world = &self.game_logic;
        let care = &mut self.orders.squad_care;
        care.feeds.retain(|id, _| world.is_object_locally_controlled(*id) && world.host_object(*id).is_some_and(|o| o.is_alive()));
        let mut joined = None;
        if !care.feeds.is_empty() && let Some(frame) = &self.last_presentation_frame {
            for o in frame.objects.iter().filter(|o| o.id > care.newest && o.is_mobile && !o.destroyed) {
                let Some(slot) = world.host_object(o.id).and_then(|o| o.work.producer_id).and_then(|id| care.feeds.get(&id)) else { continue };
                joined = Some((o.id, *slot, o.position));
                break;
            }
            // One at a time. The rest wait for the next step.
            care.newest = joined.map(|(id, ..)| id).or_else(|| frame.objects.iter().map(|o| o.id).max()).unwrap_or(care.newest).max(care.newest);
        }
        if let Some((unit, slot, home)) = joined {
            let friends = world.pending_hotkey_squad(player, slot).unwrap_or_default();
            if let Some(units) = world.reinforced_hotkey_squad(player, slot, &[unit]) {
                self.host_queue_command(GameCommand { command_type: CommandType::CreateTeamSlot { slot, units }, player_id: player, command_id: 0,
                    timestamp: game_engine::common::clock::wall_time(), selected_units: Vec::new(), modifier_keys: Default::default() });
                if !friends.is_empty() {
                    self.orders.squad_care.away.push(Straggler { unit, friends, home, after: now + SETTLES });
                }
            }
            return;
        }
        let back = self.orders.squad_care.returning(&self.game_logic);
        if back.is_empty() { return; }
        let orders = back.into_iter().map(|(id, destination)| (id, CommandType::AttackMoveTo { destination, max_shots: -1 })).collect();
        self.order_each(player, orders, selected);
    }
}
