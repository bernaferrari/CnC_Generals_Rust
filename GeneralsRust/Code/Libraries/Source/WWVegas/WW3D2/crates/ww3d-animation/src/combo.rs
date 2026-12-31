use glam::{Quat, Vec3};
use std::sync::Arc;

use crate::{HAnimClass, HTreeClass};

/// Per-pivot weight map used when blending animations.
#[derive(Debug, Clone)]
pub struct PivotWeightMap {
    weights: Vec<f32>,
}

impl PivotWeightMap {
    pub fn new(weights: Vec<f32>) -> Self {
        Self { weights }
    }

    pub fn len(&self) -> usize {
        self.weights.len()
    }

    pub fn element(&self, index: usize) -> f32 {
        self.weights.get(index).copied().unwrap_or(1.0)
    }

}

/// Named pivot map resolved lazily against an `HTreeClass`.
#[derive(Debug, Clone)]
pub struct NamedPivotMap {
    pending: Vec<(String, f32)>,
    resolved: PivotWeightMap,
}

impl Default for NamedPivotMap {
    fn default() -> Self {
        Self::new()
    }
}

impl NamedPivotMap {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
            resolved: PivotWeightMap::new(Vec::new()),
        }
    }

    pub fn add(&mut self, name: impl Into<String>, weight: f32) {
        self.pending.push((name.into(), weight));
    }

    pub fn resolve(&mut self, tree: &HTreeClass) {
        let mut weights = vec![1.0; tree.num_pivots()];
        for (name, weight) in &self.pending {
            if let Some(index) = tree.find_pivot_index(name) {
                if index < weights.len() {
                    weights[index] = *weight;
                }
            }
        }
        self.resolved = PivotWeightMap::new(weights);
    }

    pub fn map(&self) -> &PivotWeightMap {
        &self.resolved
    }
}

/// Pivot weight map variants.
#[derive(Debug, Clone)]
pub enum PivotMap {
    Direct(PivotWeightMap),
    Named(NamedPivotMap),
}

impl PivotMap {
    fn resolve_clone(&self, tree: Option<&HTreeClass>) -> PivotWeightMap {
        match self {
            PivotMap::Direct(map) => map.clone(),
            PivotMap::Named(named) => {
                let mut clone = named.clone();
                if let Some(tree) = tree {
                    clone.resolve(tree);
                }
                clone.map().clone()
            }
        }
    }
}

/// Per-animation combo data entry.
#[derive(Debug, Clone)]
pub struct HAnimComboData {
    motion: Option<Arc<HAnimClass>>,
    pivot_map: Option<PivotMap>,
    frame: f32,
    prev_frame: f32,
    weight: f32,
}

impl Default for HAnimComboData {
    fn default() -> Self {
        Self::new()
    }
}

impl HAnimComboData {
    pub fn new() -> Self {
        Self {
            motion: None,
            pivot_map: None,
            frame: 0.0,
            prev_frame: 0.0,
            weight: 1.0,
        }
    }

    pub fn set_motion(&mut self, motion: Option<Arc<HAnimClass>>) {
        self.motion = motion;
    }

    pub fn motion(&self) -> Option<&Arc<HAnimClass>> {
        self.motion.as_ref()
    }

    pub fn set_frame(&mut self, frame: f32) {
        self.prev_frame = self.frame;
        self.frame = frame;
    }

    pub fn advance_frame(&mut self, delta: f32) {
        self.prev_frame = self.frame;
        self.frame += delta;
    }

    pub fn frame(&self) -> f32 {
        self.frame
    }

    pub fn prev_frame(&self) -> f32 {
        self.prev_frame
    }

    pub fn set_weight(&mut self, weight: f32) {
        self.weight = weight.max(0.0);
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }

    pub fn pivot_map(&self) -> Option<&PivotMap> {
        self.pivot_map.as_ref()
    }

    pub fn resolved_pivot_map(&self, tree: Option<&HTreeClass>) -> Option<PivotWeightMap> {
        self.pivot_map.as_ref().map(|map| map.resolve_clone(tree))
    }

}

/// Animation combo container matching the legacy `HAnimComboClass` behaviour.
#[derive(Debug, Default, Clone)]
pub struct HAnimCombo {
    entries: Vec<HAnimComboData>,
}

impl HAnimCombo {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
        }
    }

    fn ensure_entry(&mut self, index: usize) -> &mut HAnimComboData {
        while self.entries.len() <= index {
            self.entries.push(HAnimComboData::new());
        }
        &mut self.entries[index]
    }

    pub fn num_anims(&self) -> usize {
        self.entries.len()
    }

    pub fn set_motion(&mut self, index: usize, motion: Option<Arc<HAnimClass>>) {
        self.ensure_entry(index).set_motion(motion);
    }

    pub fn peek_motion(&self, index: usize) -> Option<&Arc<HAnimClass>> {
        self.entries.get(index).and_then(|entry| entry.motion())
    }

    pub fn set_frame(&mut self, index: usize, frame: f32) {
        self.ensure_entry(index).set_frame(frame);
    }

    pub fn get_frame(&self, index: usize) -> Option<f32> {
        self.entries.get(index).map(|entry| entry.frame())
    }

    pub fn set_prev_frame(&mut self, index: usize, frame: f32) {
        self.ensure_entry(index).prev_frame = frame;
    }

    pub fn get_prev_frame(&self, index: usize) -> Option<f32> {
        self.entries.get(index).map(|entry| entry.prev_frame())
    }

    pub fn set_weight(&mut self, index: usize, weight: f32) {
        self.ensure_entry(index).set_weight(weight);
    }

    pub fn entries(&self) -> &[HAnimComboData] {
        &self.entries
    }

    pub fn remove_entry(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Blend the registered animations into the provided buffers.
    pub fn blend_into(
        &self,
        tree: &HTreeClass,
        translations: &mut [Vec3],
        rotations: &mut [Quat],
        mut visibility: Option<&mut [bool]>,
    ) {
        let pivot_count = tree.num_pivots();
        for vec in translations.iter_mut().take(pivot_count) {
            *vec = Vec3::ZERO;
        }
        for quat in rotations.iter_mut().take(pivot_count) {
            *quat = Quat::IDENTITY;
        }
        if let Some(flags) = visibility.as_mut() {
            for vis in (*flags).iter_mut().take(pivot_count) {
                *vis = true;
            }
        }

        let mut translation_weights = vec![0.0f32; pivot_count];
        let mut rotation_weights = vec![0.0f32; pivot_count];

        for entry in &self.entries {
            let Some(motion) = entry.motion() else {
                continue;
            };
            let weight = entry.weight();
            if weight <= 0.0 {
                continue;
            }

            let per_pivot_weights = entry.resolved_pivot_map(Some(tree));

            for pivot in 0..pivot_count {
                let pivot_weight = per_pivot_weights
                    .as_ref()
                    .map(|map| map.element(pivot))
                    .unwrap_or(1.0);
                if pivot_weight <= 0.0 {
                    continue;
                }
                let total_weight = weight * pivot_weight;
                if total_weight <= 0.0 {
                    continue;
                }

                let translation = motion.get_translation(pivot, entry.frame());
                translations[pivot] += translation * total_weight;
                translation_weights[pivot] += total_weight;

                let rotation = motion.get_orientation(pivot, entry.frame());
                let current = rotations[pivot];
                let accum_weight = rotation_weights[pivot];
                if accum_weight <= f32::EPSILON {
                    rotations[pivot] = rotation;
                    rotation_weights[pivot] = total_weight;
                } else {
                    let factor = total_weight / (accum_weight + total_weight);
                    rotations[pivot] = current.slerp(rotation, factor).normalize();
                    rotation_weights[pivot] += total_weight;
                }

                if let Some(flags) = visibility.as_mut() {
                    if let Some(vis) = (*flags).get_mut(pivot) {
                        let visible = motion.get_visibility(pivot, entry.frame());
                        *vis &= visible;
                    }
                }
            }
        }

        for (index, sum) in translation_weights.iter().enumerate() {
            if *sum > f32::EPSILON {
                translations[index] /= *sum;
            }
        }
    }
}
