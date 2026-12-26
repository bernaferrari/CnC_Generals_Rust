//! Actual event filename/play state with supplied configuration, no audio globals.
use super::*;

struct Selection;
impl AudioEventSelection for Selection {
    fn index(&mut self, _: bool, _: usize) -> usize {
        0
    }
    fn real(&mut self, low: f32, _: f32) -> f32 {
        low
    }
}
