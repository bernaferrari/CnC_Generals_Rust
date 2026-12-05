//! Typed observations of the AI player fields transferred by C++ AIPlayer::xfer.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiPlayerContinuation {
    pub player_id: u32,
    pub building_teams: Vec<AiQueuedTeam>,
    pub ready_teams: Vec<AiQueuedTeam>,
    pub ready_to_build_team: bool,
    pub ready_to_build_structure: bool,
    pub team_timer: u32,
    pub structure_timer: u32,
    pub build_delay: u32,
    pub team_delay: u32,
    pub team_seconds_bits: u32,
    pub current_warehouse_id: Option<u32>,
    pub frame_last_building_built: u32,
    pub difficulty: i32,
    pub skillset_selector: i32,
    pub base_center_bits: [u32; 3],
    pub base_center_set: bool,
    pub base_radius_bits: u32,
    pub structures_to_repair: Vec<Option<u32>>,
    pub repair_dozer: Option<u32>,
    pub structures_in_queue: i32,
    pub dozer_queued_for_repair: bool,
    pub dozer_is_repairing: bool,
    pub bridge_timer: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiQueuedTeam {
    pub work_orders: Vec<AiWorkOrder>,
    pub priority_build: bool,
    pub team_id: Option<u32>,
    pub frame_started: u32,
    pub sent_to_start_location: bool,
    pub stop_queueing: bool,
    pub reinforcement: bool,
    pub reinforcement_id: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiWorkOrder {
    pub thing_template: String,
    pub factory_id: Option<u32>,
    pub num_completed: i32,
    pub num_required: i32,
    pub required: bool,
    pub is_resource_gatherer: bool,
}
