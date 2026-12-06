//! Split from `ai/ai_player.rs` for module-size parity.
//! Observable AIPlayer behavior is unchanged.

#![allow(unused_imports)]

use super::*;

/// Team in the build/ready queue
#[derive(Debug)]
pub struct TeamInQueue {
    pub work_orders: Vec<WorkOrder>, // List of work orders for this team
    pub priority_build: bool,        // True if specifically requested
    pub team_name: Option<String>,   // Team that units go into
    /// C++ `TeamInQueue::m_team` — concrete team instance (not just name).
    pub team: Option<Arc<RwLock<crate::team::Team>>>,
    pub frame_started: u32,                 // Frame we started building
    pub sent_to_start_location: bool,       // Has team been sent to start location
    pub stop_queueing: bool,                // True to stop building new units
    pub reinforcement: bool,                // True if reinforcing existing team
    pub reinforcement_id: Option<ObjectID>, // Object being reinforced
}

impl TeamInQueue {
    pub fn new() -> Self {
        Self {
            work_orders: Vec::new(),
            priority_build: false,
            team_name: None,
            team: None,
            frame_started: 0,
            sent_to_start_location: false,
            stop_queueing: false,
            reinforcement: false,
            reinforcement_id: None,
        }
    }

    /// Returns true if all units in the team have finished building
    pub fn is_all_built(&self) -> bool {
        self.work_orders
            .iter()
            .all(|order| order.num_completed >= order.num_required)
    }

    /// Returns true if minimum required units have been built.
    ///
    /// C++ `TeamInQueue::isMinimumBuilt`: counts an assigned factory as +1 completed.
    pub fn is_minimum_built(&self) -> bool {
        for order in self.work_orders.iter().filter(|o| o.required) {
            let mut count = order.num_completed;
            if order.factory_id.is_some() {
                count += 1; // one currently building
            }
            if order.num_required > count {
                return false;
            }
        }
        true
    }

    /// C++ `TeamInQueue::includesADozer` — any work order KINDOF_DOZER.
    /// C++ `TeamInQueue::includesADozer`:
    /// KINDOF_DOZER and not a resource-gatherer work order (GLA workers are both).
    pub fn includes_a_dozer(&self) -> bool {
        self.work_orders.iter().any(|order| {
            // C++: isKindOf(DOZER) && !order->m_isResourceGatherer
            if order.is_resource_gatherer {
                return false;
            }
            if TheThingFactory::find_template(&order.thing_template)
                .map(|t| t.is_kind_of(KindOf::Dozer))
                .unwrap_or(false)
            {
                return true;
            }
            // Residual name heuristic when templates lack KindOf flags (unit tests /
            // early boot). Prefer "dozer"; "worker" only if no template was found.
            let n = order.thing_template.to_ascii_lowercase();
            if n.contains("dozer") {
                return true;
            }
            TheThingFactory::find_template(&order.thing_template).is_none() && n.contains("worker")
        })
    }

    /// Returns true if all factory builds are complete.
    ///
    /// C++ `TeamInQueue::areBuildsComplete`: true when no work order still has a factory.
    pub fn are_builds_complete(&self) -> bool {
        self.work_orders
            .iter()
            .all(|order| order.factory_id.is_none())
    }

    /// C++ `TeamInQueue::isBuildTimeExpired`.
    ///
    /// Uses team prototype `initial_idle_frames` as the build-time budget.
    /// `< 1` means unlimited (never expires).
    pub fn is_build_time_expired(&self) -> bool {
        // C++ uses m_team->getPrototype()->m_initialIdleFrames.
        let team_name = self
            .team
            .as_ref()
            .and_then(|arc| arc.read().ok().map(|tg| tg.get_name().to_string()))
            .or_else(|| self.team_name.clone());
        let Some(team_name) = team_name else {
            return false;
        };
        let published_team_factory = get_team_factory();
        let Ok(factory) = published_team_factory.lock() else {
            return false;
        };
        let Some(prototype) = factory.find_team_prototype(&team_name) else {
            return false;
        };
        let idle_frames = prototype.get_initial_idle_frames();
        if idle_frames < 1 {
            return false; // unlimited
        }
        let now = TheGameLogic::get_frame();
        now > self.frame_started.saturating_add(idle_frames as u32)
    }

    /// Disbands the team: transfers units to the default team, deletes non-singleton teams.
    ///
    /// Matches C++ AIPlayer.cpp:3554 TeamInQueue::disband.
    /// Prefers `m_team` handle; name lookup is fallback for legacy/xfer entries.
    pub fn disband(&mut self) -> Result<(), AiError> {
        let team_name = self.team_name.clone().unwrap_or_default();
        log::debug!("{} - team disbanded, build time expired.", team_name);

        // Prefer concrete m_team handle (C++); name lookup is fallback only.
        let team_arc = if let Some(arc) = self.team.clone() {
            arc
        } else if !team_name.is_empty() {
            let published_team_factory = get_team_factory();
            let Ok(mut factory) = published_team_factory.lock() else {
                self.work_orders.clear();
                return Ok(());
            };
            let Some(arc) = factory.find_team(&team_name) else {
                self.work_orders.clear();
                return Ok(());
            };
            drop(factory);
            arc
        } else {
            self.work_orders.clear();
            return Ok(());
        };

        let Ok(mut team_guard) = team_arc.write() else {
            self.work_orders.clear();
            return Ok(());
        };

        let Some(controlling_player_id) = team_guard.get_controlling_player_id() else {
            self.work_orders.clear();
            return Ok(());
        };

        let __player_list_arc = player_list();
            let default_team = __player_list_arc.read()
            .ok()
            .and_then(|list| list.get_player(controlling_player_id as i32).cloned())
            .and_then(|player_arc| player_arc.read().ok().and_then(|p| p.get_default_team()));

        let Some(default_team_arc) = default_team else {
            self.work_orders.clear();
            return Ok(());
        };

        if team_guard.get_id()
            == default_team_arc
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(0)
        {
            self.work_orders.clear();
            return Ok(());
        }

        let Ok(mut default_team_guard) = default_team_arc.write() else {
            self.work_orders.clear();
            return Ok(());
        };

        team_guard.transfer_units_to(&mut default_team_guard);

        // PARITY_NOTE: C++ calls m_team->deleteInstance() if !getIsSingleton().
        // In Rust, delete_team destroys all remaining members and marks the team for cleanup.
        // Since units were already transferred, the team should have no remaining members.
        if !(*team_guard).is_singleton() {
            team_guard.delete_team(false);
        }
        drop(team_guard);

        // C++ m_team = NULL after disband so ~TeamInQueue will not setActive.
        self.team = None;
        self.work_orders.clear();
        Ok(())
    }

    /// Stop queueing new units, just finish current ones
    pub fn stop_queueing(&mut self) {
        self.stop_queueing = true;
    }
}

/// C++ `~TeamInQueue`: if m_team remains, activate it (empty active teams are
/// cleaned up by Team). `disband` nulls the handle so Drop will not re-activate.
impl Drop for TeamInQueue {
    fn drop(&mut self) {
        if let Some(team_arc) = self.team.take() {
            if let Ok(mut tg) = team_arc.write() {
                tg.set_active();
            }
        }
    }
}
