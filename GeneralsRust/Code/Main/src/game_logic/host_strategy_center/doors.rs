use super::*;

// --- Pack/unpack door animation residual (BattlePlanUpdate) ---

/// Retail BombardmentPlanAnimationTime / HoldTheLine / SearchAndDestroy (ms).
pub const BATTLE_PLAN_ANIMATION_TIME_MS: u32 = 7000;

/// AnimationTime → frames at 30 FPS (7000 / (1000/30) = 210).
pub const BATTLE_PLAN_ANIMATION_FRAMES: u32 = 210;

/// Retail TransitionIdleTime (ms → frames; retail = 0).
pub const BATTLE_PLAN_TRANSITION_IDLE_FRAMES: u32 = 0;

/// C++ TransitionStatus residual for BattlePlanUpdate door matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostBattlePlanTransition {
    /// TRANSITIONSTATUS_IDLE — no plan / between pack and unpack.
    #[default]
    Idle = 0,
    /// TRANSITIONSTATUS_UNPACKING — door OPENING residual (AnimationTime frames).
    Unpacking = 1,
    /// TRANSITIONSTATUS_ACTIVE — door WAITING_TO_CLOSE residual.
    Active = 2,
    /// TRANSITIONSTATUS_PACKING — door CLOSING residual (AnimationTime frames).
    Packing = 3,
}

/// C++ MODELCONDITION_DOOR_* residual for Strategy Center battle-plan doors.
///
/// DOOR_1 = Bombardment, DOOR_2 = HoldTheLine, DOOR_3 = SearchAndDestroy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HostBattlePlanDoor {
    #[default]
    None = 0,
    Door1Opening,
    Door1WaitingToClose,
    Door1Closing,
    Door2Opening,
    Door2WaitingToClose,
    Door2Closing,
    Door3Opening,
    Door3WaitingToClose,
    Door3Closing,
}

/// Absolute frame when pack/unpack animation residual completes.
pub fn battle_plan_animation_ready_frame(current_frame: u32) -> u32 {
    current_frame.saturating_add(BATTLE_PLAN_ANIMATION_FRAMES.max(1))
}

/// Convert AnimationTime ms → logic frames (30 FPS residual).
pub fn battle_plan_animation_frames_from_ms(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / BATTLE_PLAN_LOGIC_FPS)).round() as u32
}

/// Door residual lifecycle event for delayed setBattlePlan / audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostBattlePlanDoorEvent {
    /// TRANSITIONSTATUS_UNPACKING — radar blip + initiation message + announcement audio
    /// (`BattlePlanUpdate.cpp:513-578`).
    BeganUnpacking {
        center_id: ObjectId,
        player_id: u32,
        plan: HostBattlePlan,
    },
    /// TRANSITIONSTATUS_ACTIVE — apply setBattlePlan(plan) residual.
    BecameActive {
        center_id: ObjectId,
        player_id: u32,
        plan: HostBattlePlan,
    },
    /// TRANSITIONSTATUS_PACKING — apply setBattlePlan(NONE) + paralyze residual.
    BeganPacking { center_id: ObjectId, player_id: u32 },
    /// Pack/unpack audio residual to queue.
    Audio {
        center_id: ObjectId,
        event: &'static str,
    },
    /// Bombardment turret recenter residual started (pack deferred).
    BeganRecenter { center_id: ObjectId, player_id: u32 },
}

/// Per-Strategy-Center pack/unpack door residual bookkeeping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostBattlePlanDoorState {
    pub center_id: ObjectId,
    pub player_id: u32,
    pub status: HostBattlePlanTransition,
    /// Plan whose door residual is currently animating / active.
    pub door_plan: Option<HostBattlePlan>,
    pub door: HostBattlePlanDoor,
    /// Frame when current OPENING/CLOSING/recenter residual completes.
    pub next_ready_frame: u32,
    /// Desired plan waiting after pack residual (plan switch residual).
    pub desired_plan: Option<HostBattlePlan>,
    /// Bombardment turret recenter residual in progress before pack.
    #[serde(default)]
    pub centering_turret: bool,
}

impl HostBattlePlanDoorState {
    pub fn new(center_id: ObjectId, player_id: u32) -> Self {
        Self {
            center_id,
            player_id,
            status: HostBattlePlanTransition::Idle,
            door_plan: None,
            door: HostBattlePlanDoor::None,
            next_ready_frame: 0,
            desired_plan: None,
            centering_turret: false,
        }
    }

    /// Begin UNPACKING residual for `plan` at `frame` (door OPENING).
    pub fn begin_unpack(&mut self, plan: HostBattlePlan, frame: u32) {
        self.status = HostBattlePlanTransition::Unpacking;
        self.door_plan = Some(plan);
        self.door = plan.door_opening();
        self.next_ready_frame = battle_plan_animation_ready_frame(frame);
        self.desired_plan = Some(plan);
        self.centering_turret = false;
    }

    /// Begin PACKING residual for current door plan at `frame` (door CLOSING).
    ///
    /// Returns true when packing actually started (caller should emit BeganPacking).
    pub fn begin_pack(&mut self, frame: u32, desired: Option<HostBattlePlan>) -> bool {
        self.centering_turret = false;
        if let Some(plan) = self.door_plan {
            self.status = HostBattlePlanTransition::Packing;
            self.door = plan.door_closing();
            self.next_ready_frame = battle_plan_animation_ready_frame(frame);
            self.desired_plan = desired;
            true
        } else {
            // No prior door residual — go idle then unpack desired.
            self.status = HostBattlePlanTransition::Idle;
            self.door = HostBattlePlanDoor::None;
            self.next_ready_frame = frame.saturating_add(BATTLE_PLAN_TRANSITION_IDLE_FRAMES);
            self.desired_plan = desired;
            false
        }
    }

    /// Begin Bombardment turret recenter residual (pack deferred).
    ///
    /// `frames` is angle-based or busy-coast residual (see
    /// `strategy_center_turret_recenter_frames`).
    pub fn begin_recenter(&mut self, frame: u32, desired: Option<HostBattlePlan>, frames: u32) {
        self.centering_turret = true;
        self.desired_plan = desired;
        self.next_ready_frame = frame.saturating_add(frames.max(1));
        // Stay ACTIVE / WAITING_TO_CLOSE while recentering.
        self.status = HostBattlePlanTransition::Active;
    }

    /// Advance door residual when `frame >= next_ready_frame`.
    ///
    /// Returns residual events (BecameActive / BeganPacking / Audio).
    pub fn tick(&mut self, frame: u32) -> Vec<HostBattlePlanDoorEvent> {
        if frame < self.next_ready_frame {
            return Vec::new();
        }
        let mut events = Vec::new();
        match self.status {
            HostBattlePlanTransition::Unpacking => {
                // OPENING complete → ACTIVE / WAITING_TO_CLOSE + setBattlePlan(plan).
                if let Some(plan) = self.door_plan {
                    self.status = HostBattlePlanTransition::Active;
                    self.door = plan.door_waiting();
                    self.next_ready_frame = frame; // stay active until pack
                    self.centering_turret = false;
                    events.push(HostBattlePlanDoorEvent::BecameActive {
                        center_id: self.center_id,
                        player_id: self.player_id,
                        plan,
                    });
                }
            }
            HostBattlePlanTransition::Packing => {
                // CLOSING complete → IDLE (TransitionIdleTime = 0).
                self.status = HostBattlePlanTransition::Idle;
                self.door = HostBattlePlanDoor::None;
                self.door_plan = None;
                self.next_ready_frame = frame.saturating_add(BATTLE_PLAN_TRANSITION_IDLE_FRAMES);
                // C++ setStatus(PACKING) ends in TRANSITIONSTATUS_IDLE for this
                // update. Even with TransitionIdleTime 0 the next update frame
                // is what copies desired→current and begins UNPACKING; do not
                // cascade both transitions in one tick.

            }
            HostBattlePlanTransition::Idle => {
                if let Some(desired) = self.desired_plan {
                    let audio = desired.unpack_audio();
                    self.begin_unpack(desired, frame);
                    events.push(HostBattlePlanDoorEvent::BeganUnpacking {
                        center_id: self.center_id,
                        player_id: self.player_id,
                        plan: desired,
                    });
                    events.push(HostBattlePlanDoorEvent::Audio {
                        center_id: self.center_id,
                        event: audio,
                    });
                }
            }
            HostBattlePlanTransition::Active => {
                // Recenter complete → begin PACKING residual.
                if self.centering_turret {
                    let desired = self.desired_plan;
                    let pack_audio = self.door_plan.map(|p| p.pack_audio());
                    if self.begin_pack(frame, desired) {
                        events.push(HostBattlePlanDoorEvent::BeganPacking {
                            center_id: self.center_id,
                            player_id: self.player_id,
                        });
                        if let Some(event) = pack_audio {
                            events.push(HostBattlePlanDoorEvent::Audio {
                                center_id: self.center_id,
                                event,
                            });
                        }
                    }
                }
            }
        }
        events
    }
}
