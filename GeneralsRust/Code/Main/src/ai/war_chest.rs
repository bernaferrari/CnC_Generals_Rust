//! Computer players turn a surplus into an army.
//!
//! The map scripts decide what a skirmish opponent builds and when. When they
//! ask for little, money used to pile up beside idle factories. Whatever is
//! left above a reserve now buys units from the factories' own command sets,
//! and those units march together once enough of them have gathered.
use super::*;

/// How often a computer player looks at its savings and its idle units.
const REVIEW_FRAMES: u32 = 60;
/// Units that must have gathered before they march.
const WAVE: usize = 12;
/// Units that stay behind to hold the base when a wave leaves.
const HOME_GUARD: usize = 4;
/// Gathering stops here, so a stalled war cannot grow without limit.
const MOST_WAITING: usize = 40;

/// Money the map scripts can count on. Easier opponents sit on more of it.
fn reserve(difficulty: AIDifficulty) -> u32 {
    match difficulty {
        AIDifficulty::Hard => 4_000,
        AIDifficulty::Medium => 10_000,
        AIDifficulty::Easy => 25_000,
    }
}

impl AIPlayer {
    pub(super) fn spend_surplus(&mut self, world: &mut GameLogic, current_time: f32) {
        // Players take turns, so their reviews never land on the same frame.
        if world.frame % REVIEW_FRAMES != self.player_id * 7 % REVIEW_FRAMES {
            return;
        }
        let waiting = self.waiting_soldiers(world);
        if waiting.len() < MOST_WAITING {
            self.buy_soldiers(world);
        }
        let enemy_lives = self
            .enemy_player_id
            .is_some_and(|enemy| world.get_player(enemy).is_some_and(|player| player.is_alive));
        if enemy_lives && waiting.len() >= WAVE + HOME_GUARD {
            // The oldest units go first; the newest hold the base.
            // The scripted teams keep their own raid clock.
            let raid = (self.attack_in_progress, self.last_attack_time);
            self.attack_move_units(world, &waiting[..waiting.len() - HOME_GUARD], current_time);
            (self.attack_in_progress, self.last_attack_time) = raid;
        }
    }

    /// Idle ground fighters that belong to no scripted team, oldest first.
    fn waiting_soldiers(&self, world: &GameLogic) -> Vec<ObjectId> {
        let mut soldiers: Vec<_> = world
            .host_objects()
            .registered()
            .filter(|(_, unit)| {
                world.object_owned_by_player(unit, self.player_id)
                    && unit.ai_state() == AIState::Idle
                    && unit.is_mobile()
                    && unit.can_attack()
                    && !unit.is_contained()
                    && !Self::has_other_duties(|kind| unit.is_kind_of(kind))
                    && Self::source_is_default_team(world, unit)
            })
            .map(|(id, _)| *id)
            .collect();
        soldiers.sort_unstable();
        soldiers
    }

    /// Every idle factory starts one unit while the savings stay above the reserve.
    fn buy_soldiers(&self, world: &mut GameLogic) {
        let reserve = reserve(self.difficulty);
        let savings = |world: &GameLogic| {
            world.get_player(self.player_id).map_or(0, |player| player.resources.supplies)
        };
        if savings(world) <= reserve {
            return;
        }
        let mut factories: Vec<_> = world
            .host_objects()
            .registered()
            .filter(|(_, building)| {
                world.object_owned_by_player(building, self.player_id)
                    && building.building_data.is_some()
                    && building.is_constructed()
                    && Self::factory_is_idle(building)
            })
            .map(|(id, _)| *id)
            .collect();
        factories.sort_unstable();
        for factory in factories {
            let choices = self.soldiers_made_by(world, factory);
            if choices.is_empty() {
                continue;
            }
            let pick = world.logic_random.next_int(0, choices.len() as i32 - 1) as usize;
            let (name, cost) = &choices[pick];
            if savings(world) >= reserve + cost {
                world.enqueue_production(factory, name.clone());
            }
        }
    }

    /// Armed ground units this factory may start right now, with their prices.
    fn soldiers_made_by(&self, world: &GameLogic, factory: ObjectId) -> Vec<(String, u32)> {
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
                if !armed || Self::has_other_duties(|kind| template.is_kind_of(kind)) {
                    return None;
                }
                let cost = world.modified_build_cost_supplies(
                    self.player_id, &name, template.build_cost.supplies,
                );
                world.can_make_unit_ok(factory, &name).then_some((name, cost))
            })
            .collect()
    }

    /// Builders and collectors have work to do, and aircraft fly from their pads.
    fn has_other_duties(is: impl Fn(KindOf) -> bool) -> bool {
        [KindOf::Dozer, KindOf::Harvester, KindOf::Worker, KindOf::Aircraft, KindOf::Structure]
            .into_iter()
            .any(is)
    }
}
