//! Test access to the controller's turns. A test holds its controller outside
//! the world; these hand it over, run the step a match runs, and take it back.
use super::*;

impl AIPlayer {
    pub(super) fn in_match(
        &mut self,
        world: &mut GameLogic,
        turn: impl FnOnce(&mut GameLogic, u32, &AiDataView),
    ) {
        let (player, data) = (self.player_id, AiDataView::from_world(world));
        let stand_in = AIPlayer::new(player, self.team, AIDifficulty::Medium);
        let held = world.behavior.ai_manager.ai_players.insert(player, std::mem::replace(self, stand_in));
        turn(world, player, &data);
        *self = world.behavior.ai_manager.ai_players.remove(&player).expect("the controller outlives its turn");
        if let Some(held) = held {
            world.behavior.ai_manager.ai_players.insert(player, held);
        }
    }

    /// Base building starts on frame 1, and waits for its own timer.
    pub(super) fn building_turn(&mut self, world: &mut GameLogic, now: f32) {
        world.timing.frame = world.timing.frame.max(1);
        self.next_building_time = 0.0;
        self.in_match(world, |world, player, data| {
            world.update_owned_ai_economy(player, now, data).expect("building turn");
        });
    }

    pub(super) fn military_turn(&mut self, world: &mut GameLogic, now: f32) {
        self.in_match(world, |world, player, data| world.update_owned_ai_military(player, now, data));
    }

    pub(super) fn check_queued_teams(&mut self, world: &mut GameLogic, now: f32) {
        self.in_match(world, |world, player, _| world.check_owned_ai_queued_teams(player, now));
    }

    /// Generals points, then the bridge crew.
    pub(super) fn spending_turn(&mut self, world: &mut GameLogic, now: f32) {
        self.in_match(world, |world, player, data| world.update_owned_ai_postmilitary(player, now, data));
    }
}
