use super::Team;
use std::time::Duration;

/// Outcome state for a player at the end of a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerOutcome {
    Won,
    Lost,
    Draw,
}

/// Aggregated result information for a single player.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerResult {
    pub player_id: u32,
    pub player_name: String,
    pub faction: Team,
    pub units_built: u32,
    pub units_destroyed: u32,
    pub units_lost: u32,
    pub structures_built: u32,
    pub structures_destroyed: u32,
    pub structures_lost: u32,
    pub resources_collected: u32,
    pub resources_spent: u32,
    /// C++ `ScoreKeeper::calculateScore`.
    pub score: u32,
    pub outcome: PlayerOutcome,
}

/// Overall victory summary that mirrors the C++ score screen payload.
#[derive(Debug, Clone, PartialEq)]
pub struct VictorySummary {
    pub mission_name: Option<String>,
    pub duration: Option<Duration>,
    pub player_results: Vec<PlayerResult>,
}

impl Default for VictorySummary {
    fn default() -> Self {
        Self::new()
    }
}

impl VictorySummary {
    pub fn new() -> Self {
        Self {
            mission_name: None,
            duration: None,
            player_results: Vec::new(),
        }
    }
}

pub fn format_duration(duration: Duration) -> String {
    let total_secs = duration.as_secs();
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{:02}:{:02}:{:02}", hours, minutes, seconds)
    } else {
        format!("{:02}:{:02}", minutes, seconds)
    }
}

// Victory outcome judgment is owned by generals-sim. Keep this established
// import path stable for score-screen and script consumers.
pub use generals_sim::victory_conditions::VictoryCondition;

/// Which C++ branch initiated Player::killPlayer. A script can remove a whole
/// army before the ordinary victory pass detects the resulting empty base.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum EliminationSource {
    Victory { rules: super::VictoryType },
    PlayerKill { target: String, current_player: Option<String> },
}

/// Diagnostic snapshot before army cleanup. This is neither a kill credit nor
/// an input to victory evaluation, and is discarded on reset or load.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PlayerElimination {
    pub player_id: u32,
    pub frame: u32,
    pub cause: EliminationSource,
    pub live_structures: u32,
    pub victory_buildings: u32,
}

/// Frozen presentation/diagnostic result of a completed victory update.
/// C++ keeps match completion latched separately from live winner queries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct VictoryObservation {
    pub(crate) match_over: bool,
    pub(crate) outcome: Option<VictoryCondition>,
}
