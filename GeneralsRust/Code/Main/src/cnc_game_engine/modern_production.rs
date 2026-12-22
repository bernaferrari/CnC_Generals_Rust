//! Repeat is an input preference local to this match, like planned waypoints.
//! Each purchase still goes through the ordinary order, payment and replay
//! paths. No queue entries, identifiers or save fields are synthesized.
use super::CnCGameEngine;
use crate::game_logic::{GameLogic, ObjectId};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct ProductionLoops {
    session: Option<(u64, u32)>,
    // Stable producer order when several sites compete for the same funds.
    sites: BTreeMap<u32, Repeat>,
}

impl ProductionLoops {
    pub(super) fn needs_tick(&self) -> bool {
        !self.sites.is_empty()
    }
}

struct Repeat {
    template: String,
    retry_at: u64,
}

impl ProductionLoops {
    pub(super) fn enabled(&self, session: (u64, u32), id: ObjectId, template: &str) -> bool {
        self.session == Some(session)
            && self
                .sites
                .get(&id.0)
                .is_some_and(|order| order.template == template)
    }

    pub(super) fn toggle(&mut self, session: (u64, u32), id: ObjectId, template: &str) {
        if self.session != Some(session) {
            self.sites.clear();
            self.session = Some(session);
        }
        if self.enabled(session, id, template) {
            self.stop(id);
        } else {
            self.sites.insert(
                id.0,
                Repeat {
                    template: template.to_owned(),
                    retry_at: 0,
                },
            );
        }
    }

    fn next_purchase(&mut self, world: &GameLogic, player: u32) -> Option<(ObjectId, String)> {
        let tick = world.get_current_frame();
        let mut purchase = None;
        self.sites.retain(|&raw, order| {
            let id = ObjectId(raw);
            let Some(producer) = world
                .host_object(id)
                .filter(|o| o.is_alive() && !o.status.sold && o.owner_player_id == Some(player))
            else {
                return false;
            };
            let Some(building) = producer.building_data.as_ref() else {
                return false;
            };
            let mut copies = building
                .production_queue
                .iter()
                .filter(|item| !item.is_upgrade() && item.template_name == order.template);
            // A repeat is always visible in the queue. Stop if it drained,
            // e.g. insufficient supplies when the final paid batch completed.
            if copies.next().is_none() {
                return false;
            }
            if copies.next().is_some()
                || building.production_paused
                || producer.is_disabled()
                || purchase.is_some()
                || tick < order.retry_at
                || !world.command_queue.is_empty()
            {
                return true;
            }
            // One new purchase at most per logic step. Use the game's complete
            // cost/tech/parking/limit checks, and avoid retrying every frame.
            order.retry_at = tick.saturating_add(10);
            if world.can_make_unit_ok(id, &order.template) {
                purchase = Some((id, order.template.clone()));
            }
            true
        });
        purchase
    }

    pub(super) fn stop(&mut self, id: ObjectId) {
        self.sites.remove(&id.0);
    }
}

impl CnCGameEngine {
    pub(super) fn issue_repeat_training(&mut self) {
        if self.production_loops.sites.is_empty() {
            return;
        }
        let player = self.local_player_id_for_ui();
        if self.production_loops.session != Some((self.host_direct_visual_world_epoch, player))
            || !self.modern_production_enabled()
            || self.presentation_or_boot_in_replay_game()
            || !self.game_logic.player_is_alive(player)
        {
            self.production_loops = Default::default();
            return;
        }
        if !self.host_effective_input_enabled() {
            return;
        }

        let purchase = self
            .production_loops
            .next_purchase(&self.game_logic, player);
        if let Some((id, template)) = purchase {
            let selected = self.ui_selected_ids(player);
            let bracket = selected.as_slice() != [id];
            if bracket {
                self.host_admit_selection_command(player, vec![id], false);
            }
            self.admit_training(player, vec![id], &template, 1);
            if bracket {
                self.host_admit_selection_command(player, selected, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_training_respects_funds_pauses_and_paid_entries_before_issuing_one_order() {
        use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
        let mut world = GameLogic::new();
        let mut player =
            Player::new(0, Team::USA, "TestPlayer", true).with_script_identity("TestPlayer");
        player.resources.supplies = 100;
        player.resources.power = 100;
        player.power_available = 100;
        world.add_player(player);
        let mut barracks = ThingTemplate::new("TestBarracks");
        barracks
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSBarracks)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_health(1000.);
        let mut unit = ThingTemplate::new("TestInfantry");
        unit.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(80.)
            .set_cost(100, 0);
        world
            .get_templates_mut()
            .insert("TestBarracks".into(), barracks);
        world
            .get_templates_mut()
            .insert("TestInfantry".into(), unit);
        let id = world
            .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        assert!(world.enqueue_production(id, "TestInfantry".into()));
        let mut loops = ProductionLoops::default();
        loops.toggle((1, 0), id, "TestInfantry");
        assert_eq!(loops.next_purchase(&world, 0), None);
        assert_eq!(world.get_player(0).unwrap().resources.supplies, 0);
        world.get_player_mut(0).unwrap().resources.supplies = 500;
        world.set_current_frame(15);
        assert!(world.set_production_paused(id, true));
        assert_eq!(loops.next_purchase(&world, 0), None);
        assert!(world.set_production_paused(id, false));
        assert_eq!(
            loops.next_purchase(&world, 0),
            Some((id, "TestInfantry".into()))
        );
        assert_eq!(loops.next_purchase(&world, 0), None);
        assert_eq!(world.get_player(0).unwrap().resources.supplies, 500);
        assert!(world.enqueue_production(id, "TestInfantry".into()));
        world.set_current_frame(30);
        assert_eq!(loops.next_purchase(&world, 0), None);
        assert_eq!(world.get_player(0).unwrap().resources.supplies, 400);
        world.host_object_mut(id).unwrap().owner_player_id = Some(2);
        assert_eq!(loops.next_purchase(&world, 0), None);
        assert!(loops.sites.is_empty());
    }

    #[test]
    fn repeat_training_is_per_factory_and_never_crosses_worlds_or_owners() {
        let mut loops = ProductionLoops::default();
        let a = ObjectId(2);
        let b = ObjectId(1);
        let session = (4, 2);
        loops.toggle(session, a, "A");
        loops.toggle(session, b, "B");
        assert!(loops.enabled(session, a, "A"));
        assert!(loops.enabled(session, b, "B"));
        assert_eq!(loops.sites.keys().copied().collect::<Vec<_>>(), vec![1, 2]);
        loops.toggle(session, a, "B");
        assert!(!loops.enabled(session, a, "A"));
        assert!(loops.enabled(session, a, "B"));
        loops.toggle(session, a, "B");
        assert!(!loops.enabled(session, a, "B"));
        assert!(!loops.enabled((4, 3), b, "B"));
        loops.toggle((5, 2), a, "A");
        assert!(!loops.enabled(session, b, "B"));
        assert!(!loops.enabled((5, 2), b, "B"));
        loops.stop(a);
        assert!(loops.sites.is_empty());
    }
}
