//! Production and structure sale progress at the simulation update rate.

use crate::time::LOGIC_FRAMES_PER_SECOND;
use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

pub const SALE_SCAFFOLD_FRAMES: u32 = (LOGIC_FRAMES_PER_SECOND * 1.5) as u32;
pub const SALE_ANIMATION_FRAMES: u32 = (LOGIC_FRAMES_PER_SECOND * 3.0) as u32;

#[derive(Clone, Copy, Debug)]
pub struct StructureSale {
    pub object_id: ObjectId,
    pub sell_frame: u32,
}

pub struct StructureSaleStep {
    pub construction_percent: f32,
    pub reached_ground: bool,
    finished: bool,
}

impl StructureSale {
    /// BuildAssistant.cpp advances construction in presentation units of 0..100.
    /// The simulation's equivalent range is 0..1.
    pub fn step(self, frame: u32, previous: f32) -> StructureSaleStep {
        let construction_percent = if frame.saturating_sub(self.sell_frame) >= SALE_SCAFFOLD_FRAMES
        {
            previous - (1.0 / SALE_ANIMATION_FRAMES as f32)
        } else {
            previous
        };
        StructureSaleStep {
            construction_percent,
            reached_ground: previous > 0.0 && construction_percent <= 0.0,
            finished: construction_percent <= -0.5,
        }
    }
}

/// Ordered per-world BuildAssistant sales. Each tick visits the newest sale
/// first, as in the authored deque. Main applies effects using its Object store.
#[derive(Clone, Debug, Default)]
pub struct StructureSales {
    pending: Vec<StructureSale>,
}

impl StructureSales {
    pub fn contains(&self, object_id: ObjectId) -> bool {
        self.pending.iter().any(|sale| sale.object_id == object_id)
    }

    pub fn enqueue(&mut self, object_id: ObjectId, sell_frame: u32) {
        self.pending.insert(
            0,
            StructureSale {
                object_id,
                sell_frame,
            },
        );
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }

    pub fn pending(&self) -> &[StructureSale] {
        &self.pending
    }

    pub fn restore(&mut self, entries: &[(ObjectId, u32)]) {
        self.pending = entries
            .iter()
            .map(|&(object_id, sell_frame)| StructureSale {
                object_id,
                sell_frame,
            })
            .collect();
    }

    /// Advance the queue in order. The caller returns no step for an Object
    /// that was removed or killed since its sale started.
    pub fn advance(
        &mut self,
        mut step: impl FnMut(StructureSale) -> Option<StructureSaleStep>,
    ) -> Vec<ObjectId> {
        let mut finished = Vec::new();
        self.pending.retain(|sale| match step(*sale) {
            Some(step) if step.finished => {
                finished.push(sale.object_id);
                false
            }
            Some(_) => true,
            None => false,
        });
        finished
    }
}

#[cfg(test)]
mod sale_tests {
    use super::*;

    #[test]
    fn sale_queue_waits_for_scaffolding_and_retires_in_order() {
        let mut sales = StructureSales::default();
        let first = ObjectId(1);
        let second = ObjectId(2);
        let missing = ObjectId(3);
        let start = 12;
        let first_step = start + SALE_SCAFFOLD_FRAMES;
        for object in [first, second, missing] {
            sales.enqueue(object, start);
        }
        let initial = 1.0 / SALE_ANIMATION_FRAMES as f32;
        assert!(
            sales
                .advance(|sale| {
                    if sale.object_id == missing {
                        return None;
                    }
                    let step = sale.step(first_step - 1, initial);
                    assert_eq!(step.construction_percent, initial);
                    assert!(!step.reached_ground);
                    Some(step)
                })
                .is_empty()
        );
        assert!(!sales.contains(missing));

        let mut percent = initial;
        for frame in first_step.. {
            let finished = sales.advance(|sale| {
                let step = sale.step(frame, percent);
                assert_eq!(step.reached_ground, frame == first_step);
                Some(step)
            });
            percent -= 1.0 / SALE_ANIMATION_FRAMES as f32;
            if percent <= -0.5 {
                assert_eq!(finished, [second, first]);
                assert!(sales.pending().is_empty());
                break;
            }
            assert!(finished.is_empty());
        }
    }
}

/// Receiving-world identity retained while a special-power construction
/// button is in placement mode. C++ stores the CommandButton pointer on the
/// producer's ProductionUpdate; the simulation roster records the exact
/// admitted button and target. ProductionUpdate.h marks that pointer
/// `NO NEED TO SAVE DATA ON THIS FIELD`, so this analogue has no serde codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSpecialPowerConstructionButton {
    pub command_button_name: String,
    pub template_name: String,
    pub special_power_name: String,
    pub options_bits: u32,
}

/// The four C++ ProductionUpdate doors and the exit reserved for this cycle.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProductionDoorState {
    /// DoorInfo phase per exit (0 idle, 1 opening, 2 waiting open, 4 closing).
    pub phases: [u8; 4],
    /// Absolute frame at which each door's phase reaches its deadline.
    pub phase_end_frames: [u32; 4],
    /// Reserved ExitDoorType index, starting at DOOR_1.
    pub active_index: u8,
    /// Per-exit DoorInfo::m_holdOpen.
    pub hold_opens: [bool; 4],
}

/// C++ `ProductionUpdate` recomputes this integer threshold on every update.
///
/// Units use `ThingTemplate::calcTimeToBuild`, which divides the integer base
/// frame count by the current low-power penalty rate and truncates.  Upgrades
/// use `UpgradeTemplate::calcTimeToBuild`, whose retail implementation ignores
/// power.  A zero authored duration remains immediately complete; positive
/// sub-frame durations use one update so the queue cannot divide by zero.
pub fn production_total_logic_frames(total_time: f32, is_upgrade: bool, power_factor: f32) -> u32 {
    if !total_time.is_finite() || total_time <= 0.0 {
        return 0;
    }

    // C++ assigns the product into an Int before applying the later modifiers.
    let base_frames = (total_time * LOGIC_FRAMES_PER_SECOND)
        .trunc()
        .clamp(1.0, u32::MAX as f32) as u32;
    if is_upgrade {
        return base_frames;
    }

    // ThingTemplate::calcTimeToBuild clamps the penalty rate to at least .01
    // and C++ `Int /= Real` truncates the resulting threshold.
    let rate = power_factor.clamp(0.01, 1.0);
    ((base_frames as f32 / rate)
        .trunc()
        .clamp(1.0, u32::MAX as f32)) as u32
}

/// Recover an integer counter from old float-only snapshots exactly once.
/// New queue entries have both zero progress and zero construction frames, so
/// this cannot turn a newly queued item into a partially complete one.
pub fn production_frames_from_legacy_progress(
    progress: f32,
    total_time: f32,
    total_frames: u32,
) -> u32 {
    if total_frames == 0 || !progress.is_finite() || !total_time.is_finite() || total_time <= 0.0 {
        return 0;
    }
    if progress >= total_time {
        return total_frames;
    }
    ((progress.max(0.0) / total_time).clamp(0.0, 1.0) * total_frames as f32).floor() as u32
}

/// Presentation/UI seconds retained for compatibility with existing queue
/// consumers.  Authority always uses the integer counter and threshold above.
pub fn production_progress_from_logic_frames(
    construction_frames: u32,
    total_frames: u32,
    total_time: f32,
) -> f32 {
    if !total_time.is_finite() || total_time <= 0.0 || total_frames == 0 {
        return total_time.max(0.0);
    }
    total_time * (construction_frames.min(total_frames) as f32 / total_frames as f32)
}
