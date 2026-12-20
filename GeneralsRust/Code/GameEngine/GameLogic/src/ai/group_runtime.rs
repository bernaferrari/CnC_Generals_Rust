//! AiGroup owned fields and inert construction.
//! Behavior remains in the parent module; public identity stays crate::ai::AiGroup.
use super::{ObjectId, PathId, Real};

#[allow(dead_code)]
#[derive(Debug)]
pub struct AiGroup {
    pub(super) id: u32,
    pub(super) member_list: Vec<ObjectId>,
    pub(super) speed: Real,
    pub(super) dirty: bool,
    pub(super) ground_path: Option<PathId>,
}

impl AiGroup {
    pub fn new(id: u32) -> Self {
        Self {
            id,
            member_list: Vec::new(),
            speed: 0.0,
            dirty: true,
            ground_path: None,
        }
    }

    /// C++ `AIGroup::crc` (`AIGroup.cpp:3252-3276`).
    pub fn write_crc(&self, crc: &mut game_engine::common::crc::WordCrc) {
        for &id in &self.member_list {
            crc.write_u32(id);
        }
        crc.write_u32(self.member_list.len() as u32);
        crc.write_u32(crate::common::INVALID_ID);
        crc.write_f32(self.speed);
        crc.write_bool(self.dirty);
        crc.write_u32(self.id);
    }

    #[inline]
    pub(super) fn observe_speed_member(&mut self, _member: ObjectId) {}

    #[inline]
    pub(super) fn observe_borrowed_speed_hit(&mut self) {}
}
