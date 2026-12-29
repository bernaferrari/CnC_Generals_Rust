//! Clear the exit lane of a factory without disturbing unrelated orders.
use super::*;
use crate::game_logic::pathfinding::line_cells;
use game_engine::common::{fast_hash::FxHashSet, game_common::Relationship};

impl GameLogic {
    /// Inspect each body once, including newly produced units that have not
    /// yet appeared in the partition. Only bodies on the same floor can yield.
    pub fn move_allies_away_from_destination(&mut self, unit_id: ObjectId, destination: Vec3) {
        let Some(unit) = self.objects.get(&unit_id) else {
            return;
        };
        let from = unit.get_position();
        let grid = &self.pathfinding_system.grid;
        let start = grid.world_to_grid(from);
        let end = grid.world_to_grid(destination);
        if !from.is_finite()
            || !destination.is_finite()
            || !grid.is_valid_pos(start)
            || !grid.is_valid_pos(end)
        {
            return;
        }

        // The corridor iterator can include an extra clearance cell after
        // the destination. A parked unit beyond the exit can stay put.
        let lane: FxHashSet<_> = line_cells(start, end)
            .take_while(|&p| p != end)
            .chain(std::iter::once(end))
            .collect();
        let legacy = unit.owner_player_id.is_none()
            && unit.team != Team::Neutral
            && (self.get_players().is_empty()
                || self.unique_player_id_for_team(unit.team).is_some())
            && self.uses_legacy_team_ownership_fallback();
        let mut nudged = Vec::new();
        for obj in self.objects.registered_values() {
            if obj.id == unit_id
                || unit.motion.blocking.ignored_obstacle_id == Some(obj.id)
                || unit.motion.pathfind_layer != obj.motion.pathfind_layer
                || !lane.contains(&grid.world_to_grid(obj.get_position()))
            {
                continue;
            }
            let allied = match (unit.owner_player_id, obj.owner_player_id) {
                (Some(a), Some(b)) => {
                    a == b || self.player_relationship(a, b) == Relationship::Allies
                }
                (None, None) => legacy && unit.team == obj.team,
                _ => false,
            };
            if allied
                && obj.is_alive()
                && !obj.is_contained()
                && !obj.is_significantly_above_terrain()
                && obj.movement.path.is_empty()
                && obj.movement.target_position.is_none()
                && obj.physical_velocity().length_squared() <= 0.25
                && !obj.status.attacking
                && !obj.status.using_ability
                && !obj.squad.deploy_style.as_ref().is_some_and(|d| d.is_busy())
            {
                nudged.push(obj.id);
            }
        }
        for ally in nudged {
            if let Some(obj) = self.objects.get_mut(&ally) {
                obj.ai_move_away_from_unit(unit_id, from);
            }
        }
    }
}

#[test]
fn factory_exit_respects_alliances_floors_and_active_destinations() {
    let mut world = GameLogic::new();
    for (id, team, alliance) in [(0, Team::USA, 1), (1, Team::USA, 2), (2, Team::China, 1)] {
        let mut player = Player::new(id, team, &format!("Factory{id}"), id == 0);
        player.alliance_team = alliance;
        world.add_player(player);
    }
    let mut template = ThingTemplate::new("ExitInfantry");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    world.definitions.templates.insert(template.name.clone(), template);
    let [mover, enemy, ally, deck, busy] =
        [(0, 5.), (1, 15.), (2, 25.), (0, 35.), (0, 45.)].map(|(id, x)| {
            world
                .create_object_for_player("ExitInfantry", id, Vec3::new(x, 0., 5.))
                .unwrap()
        });
    world.host_object_mut(deck).unwrap().motion.pathfind_layer =
        generals_sim::pathfinding::PathfindLayerEnum::Top as u8;
    world
        .host_object_mut(busy)
        .unwrap()
        .movement
        .target_position = Some(Vec3::Z * 100.);
    world.move_allies_away_from_destination(mover, Vec3::new(55., 0., 5.));
    let yielded = |id| world.host_object(id).unwrap().motion.movement_yield.move_away_from;
    assert_eq!(yielded(ally), Some(mover));
    for id in [enemy, deck, busy] {
        assert_eq!(yielded(id), None);
    }
}
