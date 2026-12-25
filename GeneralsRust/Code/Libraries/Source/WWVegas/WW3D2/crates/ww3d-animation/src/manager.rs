use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::HAnimClass;

/// Runtime animation cache equivalent to the legacy HAnimManagerClass.
#[derive(Default)]
pub struct HAnimManager {
    animations: HashMap<String, Arc<HAnimClass>>,
    missing: HashSet<String>,
}

impl HAnimManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert an animation into the manager. Existing entries are replaced.
    pub fn add_anim(&mut self, anim: Arc<HAnimClass>) {
        self.animations.insert(anim.get_name().to_string(), anim);
    }

    pub fn contains(&self, name: &str) -> bool {
        self.animations.contains_key(name)
    }

    pub fn len(&self) -> usize {
        self.animations.len()
    }

    pub fn is_empty(&self) -> bool {
        self.animations.is_empty()
    }

    pub fn is_missing(&self, name: &str) -> bool {
        self.missing.contains(name)
    }

    /// Iterate over loaded animation names.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Arc<HAnimClass>)> {
        self.animations.iter()
    }
}
