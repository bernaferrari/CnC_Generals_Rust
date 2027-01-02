//! World-space box a view draws from.

#[derive(Debug, Clone, Copy)]
pub struct ViewAabb {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl ViewAabb {
    pub fn contains(self, pos: [f32; 3]) -> bool {
        pos[0] >= self.lo[0]
            && pos[0] <= self.hi[0]
            && pos[1] >= self.lo[1]
            && pos[1] <= self.hi[1]
            && pos[2] >= self.lo[2]
            && pos[2] <= self.hi[2]
    }

    pub fn unbounded() -> Self {
        Self {
            lo: [f32::MIN, f32::MIN, f32::MIN],
            hi: [f32::MAX, f32::MAX, f32::MAX],
        }
    }
}
