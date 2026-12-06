//! Split from `ai/ai_player.rs` for module-size parity.
//! Observable AIPlayer behavior is unchanged.

#![allow(unused_imports)]

use super::*;

use generals_sim::ai_player_snapshot::{AiPlayerContinuation, AiQueuedTeam, AiWorkOrder};

impl AIPlayer {
    /// Read a controller's persisted state without running its original wire codec.
    pub fn capture_continuation(&self) -> AiPlayerContinuation {
        AiPlayerContinuation {
            player_id: self.player_id,
            building_teams: self
                .team_build_queue
                .iter()
                .map(capture_queued_team)
                .collect(),
            ready_teams: self
                .team_ready_queue
                .iter()
                .map(capture_queued_team)
                .collect(),
            ready_to_build_team: self.ready_to_build_team,
            ready_to_build_structure: self.ready_to_build_structure,
            team_timer: self.team_timer,
            structure_timer: self.structure_timer,
            build_delay: self.build_delay,
            team_delay: self.team_delay,
            team_seconds_bits: self.team_seconds.to_bits(),
            current_warehouse_id: self.current_warehouse_id,
            frame_last_building_built: self.frame_last_building_built,
            difficulty: self.difficulty as i32,
            skillset_selector: self.skillset_selector,
            base_center_bits: [self.base_center.x, self.base_center.y, self.base_center.z]
                .map(f32::to_bits),
            base_center_set: self.base_center_set,
            base_radius_bits: self.base_radius.to_bits(),
            structures_to_repair: self.structures_to_repair.to_vec(),
            repair_dozer: self.repair_dozer,
            structures_in_queue: self.structures_in_queue,
            dozer_queued_for_repair: self.dozer_queued_for_repair,
            dozer_is_repairing: self.dozer_is_repairing,
            bridge_timer: self.bridge_timer,
        }
    }
}

fn capture_queued_team(team: &TeamInQueue) -> AiQueuedTeam {
    AiQueuedTeam {
        work_orders: team
            .work_orders
            .iter()
            .map(|order| AiWorkOrder {
                thing_template: order.thing_template.clone(),
                factory_id: order.factory_id,
                num_completed: order.num_completed,
                num_required: order.num_required,
                required: order.required,
                is_resource_gatherer: order.is_resource_gatherer,
            })
            .collect(),
        priority_build: team.priority_build,
        team_id: team
            .team
            .as_ref()
            .and_then(|team| team.read().ok().map(|team| team.get_id())),
        frame_started: team.frame_started,
        sent_to_start_location: team.sent_to_start_location,
        stop_queueing: team.stop_queueing,
        reinforcement: team.reinforcement,
        reinforcement_id: team.reinforcement_id,
    }
}
