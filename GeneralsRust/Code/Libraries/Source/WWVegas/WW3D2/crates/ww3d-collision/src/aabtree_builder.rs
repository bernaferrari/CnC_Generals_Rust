/// Triangle index (matches C++ TriIndex)
#[derive(Debug, Clone, Copy)]
pub struct TriIndex {
    pub i: u32,
    pub j: u32,
    pub k: u32,
}

impl TriIndex {
    pub fn new(i: u32, j: u32, k: u32) -> Self {
        Self { i, j, k }
    }

    pub fn get(&self, index: usize) -> u32 {
        match index {
            0 => self.i,
            1 => self.j,
            2 => self.k,
            _ => panic!("Triangle index out of bounds"),
        }
    }
}

/// Axis-aligned plane
#[derive(Debug, Clone, Copy)]
pub enum AAPlaneAxis {
    X = 0,
    Y = 1,
    Z = 2,
}

#[derive(Debug, Clone)]
pub struct AAPlane {
    pub axis: AAPlaneAxis,
    pub dist: f32,
}

impl AAPlane {
    pub fn new(axis: AAPlaneAxis, dist: f32) -> Self {
        Self { axis, dist }
    }

}
