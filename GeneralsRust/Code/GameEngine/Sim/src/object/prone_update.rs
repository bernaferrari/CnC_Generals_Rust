//! ProneUpdate.cpp damage-to-frames conversion and countdown.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProneUpdateState {
    pub prone_frames: i32,
    pub damage_to_frames_ratio: f32,
    pub model_prone: bool,
    pub no_attack: bool,
}

impl ProneUpdateState {
    pub fn new(damage_to_frames_ratio: f32) -> Self {
        Self {
            prone_frames: 0,
            damage_to_frames_ratio,
            model_prone: false,
            no_attack: false,
        }
    }

    pub fn is_prone(&self) -> bool {
        self.prone_frames > 0
    }

    /// Returns true when the prone effects start.
    pub fn go_prone_damage(&mut self, actual_damage: f32) -> bool {
        let was_prone = self.is_prone();
        self.prone_frames = frames_after_damage(
            self.prone_frames,
            actual_damage as i32,
            self.damage_to_frames_ratio,
        );
        let started = !was_prone && self.is_prone();
        if started {
            self.model_prone = true;
            self.no_attack = true;
        }
        started
    }

    /// Returns true on the recovery frame.
    pub fn tick(&mut self) -> bool {
        let recovered = tick_frames(&mut self.prone_frames);
        if recovered {
            self.model_prone = false;
            self.no_attack = false;
        }
        recovered
    }
}

pub fn frames_after_damage(frames: i32, actual_damage: i32, ratio: f32) -> i32 {
    (frames as f32 + actual_damage as f32 * ratio) as i32
}

pub fn tick_frames(frames: &mut i32) -> bool {
    if *frames <= 0 {
        return false;
    }
    *frames -= 1;
    *frames == 0
}
