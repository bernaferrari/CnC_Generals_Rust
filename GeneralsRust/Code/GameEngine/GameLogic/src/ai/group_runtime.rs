//! AiGroup owned fields and inert construction.
//! Behavior remains in the parent module; public identity stays crate::ai::AiGroup.
use super::{ObjectId, Real};

#[derive(Debug)]
pub(crate) struct AiGroup {
    pub(super) id: u32,
    pub(super) member_list: Vec<ObjectId>,
    pub(super) speed: Real,
    pub(super) dirty: bool,
}

impl AiGroup {
}
