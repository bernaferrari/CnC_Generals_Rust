//! What foul ground sounds like. The land itself is the only source: a patch
//! starts to hum when enough dust or gas lies on it, and falls silent when it
//! has cooled, blown away or been washed. No weapon starts a loop of its own.
use super::{AudioEventRequest, GameLogic, ObjectId};
use glam::{Vec2, Vec3};
use std::collections::BTreeMap;

const PATCH: f32 = 130.;
const EVERY: u32 = 15;
/// Voices per kind on the whole map. The loudest patches win.
const VOICES: usize = 2;
const STARTS: f32 = 6.;
const ENDS: f32 = 2.;
/// Ids no object ever gets, so the mixer can find the loop again.
const FIRST_ID: u32 = 0xF7A0_0000;
const LOOPS: [&str; 2] = ["RadiationPoolAmbientLoop", "ToxicPoolAmbientLoop"];
const REPLACED: &str = "AnthraxPoolAmbientLoop";

#[derive(Clone, Copy, Debug)]
struct Voice { kind: usize, patch: (i32, i32), id: ObjectId }

#[derive(Default)]
pub(crate) struct HazardHum { voices: Vec<Voice>, issued: u32 }

impl HazardHum {
    pub(super) fn clear(&mut self) { *self = Self::default(); }

    /// Loops the weapons used to start themselves, and could never stop.
    pub(super) fn owns(event: &AudioEventRequest) -> bool {
        event.object_id.is_none_or(|id| id.0 < FIRST_ID)
            && (event.event_type == REPLACED || LOOPS.contains(&event.event_type.as_str()))
    }
}

impl GameLogic {
    pub(super) fn tick_hazard_hum(&mut self) {
        if !self.rules.motion_rules.enhanced() || !self.timing.frame.is_multiple_of(EVERY) { return; }
        if self.battle.environment.landscape.ground.is_empty() && self.battle.environment.hazard_hum.voices.is_empty() { return; }
        // Dose and its middle, by kind and patch.
        let mut doses: BTreeMap<(usize, i32, i32), (f32, Vec2)> = BTreeMap::new();
        for (at, cell) in self.battle.environment.landscape.ground.iter() {
            for (kind, dose) in [cell.fallout, cell.gas + 0.5 * cell.dissolved].into_iter().enumerate() {
                if dose < 0.05 { continue; }
                let p = (at / PATCH).floor();
                let entry = doses.entry((kind, p.x as i32, p.y as i32)).or_default();
                entry.0 += dose;
                entry.1 += at * dose;
            }
        }
        let dose = |v: &Voice| doses.get(&(v.kind, v.patch.0, v.patch.1)).map_or(0., |d| d.0);
        let (kept, ended): (Vec<_>, Vec<_>) = std::mem::take(&mut self.battle.environment.hazard_hum.voices).into_iter().partition(|v| dose(v) > ENDS);
        for v in ended {
            self.queue_audio_event(AudioEventRequest::new(LOOPS[v.kind]).with_object(v.id).stopping_object_loop());
        }
        self.battle.environment.hazard_hum.voices = kept;
        let mut loud: Vec<_> = doses.into_iter().filter(|(_, d)| d.0 > STARTS).collect();
        loud.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        for ((kind, x, y), (dose, sum)) in loud {
            let voices = &self.battle.environment.hazard_hum.voices;
            // A neighbour that already hums is heard here too.
            if voices.iter().filter(|v| v.kind == kind).count() >= VOICES
                || voices.iter().any(|v| v.kind == kind && (v.patch.0 - x).abs() <= 1 && (v.patch.1 - y).abs() <= 1) { continue; }
            let id = ObjectId(FIRST_ID + self.battle.environment.hazard_hum.issued % 0x1_0000);
            self.battle.environment.hazard_hum.issued += 1;
            self.battle.environment.hazard_hum.voices.push(Voice { kind, patch: (x, y), id });
            let at = sum / dose;
            let mut at = Vec3::new(at.x, 0., at.y);
            at.y = self.terrain_ground_height_at(at).unwrap_or_default();
            self.queue_audio_event(AudioEventRequest::new(LOOPS[kind]).with_object(id).with_position(at).with_priority(150).looping());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::environment::landscape::Deposit;

    #[test]
    fn foul_ground_hums_until_it_is_clean() {
        let mut world = GameLogic::new();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        for i in 0..40 {
            world.battle.environment.landscape.ground.deposit(Vec2::new(100. + 6. * (i % 8) as f32, 100. + 6. * (i / 8) as f32), Deposit::Fallout, 1.);
        }
        world.timing.frame = EVERY;
        world.tick_hazard_hum();
        assert_eq!(world.battle.environment.hazard_hum.voices.len(), 1);
        world.timing.frame += EVERY;
        world.tick_hazard_hum();
        assert_eq!(world.queued_audio_event_count_for_test(), 1, "one loop, started once");
        world.battle.environment.landscape = Default::default();
        world.timing.frame += EVERY;
        world.tick_hazard_hum();
        assert!(world.battle.environment.hazard_hum.voices.is_empty());
        assert_eq!(world.queued_audio_event_count_for_test(), 2, "and stopped");
        world.queue_audio_event(AudioEventRequest::new(REPLACED));
        assert_eq!(world.queued_audio_event_count_for_test(), 2, "no weapon hums by itself");
    }
}
