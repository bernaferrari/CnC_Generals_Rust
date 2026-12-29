//! Repeat is an input preference local to this match, like planned waypoints.
//! Each purchase still goes through the ordinary order, payment and replay
//! paths. The native save stores only the repeat intent and its retry frame.
use super::CnCGameEngine;
use crate::game_logic::{GameLogic, ObjectId};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct ProductionLoops {
    session: Option<(u64, u32)>,
    // Stable producer order when several sites compete for the same funds.
    sites: BTreeMap<u32, Repeat>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Repeat {
    template: String,
    retry_at: u64,
}

enum RepeatState {
    Ended,
    Waiting,
    Ready,
}

impl Repeat {
    /// A loop is backed by an actual paid unit in this player's factory.
    /// Use this same rule at purchase time, capture and restoration.
    fn state(&self, world: &GameLogic, player: u32, id: ObjectId) -> RepeatState {
        let Some(producer) = world.host_object(id).filter(|o| {
            o.is_alive() && !o.status.sold && o.owner_player_id == Some(player)
        }) else {
            return RepeatState::Ended;
        };
        let Some(building) = producer.work.building_data.as_ref() else {
            return RepeatState::Ended;
        };
        let mut copies = building.production_queue.iter()
            .filter(|item| !item.is_upgrade() && item.template_name == self.template);
        if copies.next().is_none() {
            return RepeatState::Ended;
        }
        if copies.next().is_some() || building.production_paused || producer.is_disabled() {
            RepeatState::Waiting
        } else {
            RepeatState::Ready
        }
    }
}

/// Archive the stable producer order, never the receiving engine's world epoch.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct SavedProductionLoops {
    player: u32,
    sites: Vec<(u32, Repeat)>,
}

impl SavedProductionLoops {
    pub(super) fn validate(&self) -> Result<(), String> {
        use crate::save_load::snapshot::command_data::MAX_COMMANDS;
        if self.sites.is_empty() || self.sites.len() > MAX_COMMANDS
            || self.sites.windows(2).any(|pair| pair[0].0 >= pair[1].0)
            || self.sites.iter().any(|(id, order)| {
                *id == 0 || order.template.trim().is_empty() || order.template.len() > 4096
                    || order.template.chars().any(char::is_control)
            })
        {
            return Err("invalid repeat production plan".into());
        }
        Ok(())
    }

    pub(super) fn restore(self, world: &GameLogic, session: (u64, u32)) -> ProductionLoops {
        if self.player != session.1 || !world.is_local_player(self.player) {
            return ProductionLoops::default();
        }
        let sites = self.sites.into_iter().filter(|(id, order)| {
            !matches!(order.state(world, self.player, ObjectId(*id)), RepeatState::Ended)
        }).collect();
        ProductionLoops { session: Some(session), sites }
    }
}

impl ProductionLoops {
    pub(super) fn capture(
        &self,
        world: &GameLogic,
        session: (u64, u32),
    ) -> Option<SavedProductionLoops> {
        let player = session.1;
        if self.session != Some(session) || !world.is_local_player(player) {
            return None;
        }
        let sites: Vec<_> = self.sites.iter().filter_map(|(&id, order)| {
            (!matches!(order.state(world, player, ObjectId(id)), RepeatState::Ended))
                .then(|| (id, order.clone()))
        }).collect();
        (!sites.is_empty()).then_some(SavedProductionLoops { player, sites })
    }

    pub(super) fn needs_tick(&self) -> bool {
        !self.sites.is_empty()
    }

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
            match order.state(world, player, id) {
                RepeatState::Ended => return false,
                RepeatState::Waiting => return true,
                RepeatState::Ready => {}
            }
            if purchase.is_some() || tick < order.retry_at || !world.command_queue.is_empty() {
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
        if self.orders.production_loops.sites.is_empty() {
            return;
        }
        let player = self.local_player_id_for_ui();
        if self.orders.production_loops.session != Some((self.render.host_direct_visual_world_epoch, player))
            || !self.modern_production_enabled()
            || self.presentation_or_boot_in_replay_game()
            || !self.game_logic.player_is_alive(player)
        {
            self.orders.production_loops = Default::default();
            return;
        }
        if !self.host_effective_input_enabled() {
            return;
        }

        let purchase = self
            .orders.production_loops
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
pub(super) mod tests {
    use super::*;

    pub(in crate::cnc_game_engine) fn paid_factory() -> (GameLogic, ObjectId, ProductionLoops) {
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
        (world, id, loops)
    }

    #[test]
    fn repeat_training_respects_funds_pauses_and_paid_entries_before_issuing_one_order() {
        let (mut world, id, mut loops) = paid_factory();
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
    fn repeat_training_restores_retry_frame_and_drops_captured_or_drained_factories() {
        let (mut world, id, mut loops) = paid_factory();
        world.set_current_frame(20);
        assert_eq!(loops.next_purchase(&world, 0), None);
        world.get_player_mut(0).unwrap().resources.supplies = 500;
        assert!(world.set_production_paused(id, true));
        assert!(loops.capture(&world, (9, 0)).is_none());
        let saved = loops.capture(&world, (1, 0)).unwrap();
        saved.validate().unwrap();
        assert!(!saved.clone().restore(&world, (2, 1)).needs_tick());
        let mut loaded = saved.clone().restore(&world, (2, 0));
        assert!(!loaded.enabled((1, 0), id, "TestInfantry"));
        assert!(loaded.enabled((2, 0), id, "TestInfantry"));
        assert!(world.set_production_paused(id, false));
        world.set_current_frame(29);
        assert_eq!(loaded.next_purchase(&world, 0), None);
        world.set_current_frame(30);
        assert_eq!(loaded.next_purchase(&world, 0), Some((id, "TestInfantry".into())));
        assert_eq!(loaded.next_purchase(&world, 0), None);
        assert_eq!(world.get_player(0).unwrap().resources.supplies, 500);

        world.host_object_mut(id).unwrap().owner_player_id = Some(1);
        assert!(loops.capture(&world, (1, 0)).is_none());
        assert!(!saved.clone().restore(&world, (2, 0)).needs_tick());
        let producer = world.host_object_mut(id).unwrap();
        producer.owner_player_id = Some(0);
        producer.work.building_data.as_mut().unwrap().production_queue.clear();
        assert!(loops.capture(&world, (1, 0)).is_none());
        assert!(!saved.restore(&world, (2, 0)).needs_tick());
    }

    #[test]
    fn repeat_training_rejects_duplicate_sites_and_invalid_templates() {
        let (world, _, loops) = paid_factory();
        let mut saved = loops.capture(&world, (1, 0)).unwrap();
        saved.sites.push(saved.sites[0].clone());
        assert!(saved.validate().is_err());
        saved.sites.pop();
        saved.sites[0].1.template.clear();
        assert!(saved.validate().is_err());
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
