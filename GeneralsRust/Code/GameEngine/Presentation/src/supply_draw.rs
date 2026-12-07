//! Authored public bone selections and per-Drawable W3DSupplyDraw stock.

use std::sync::Arc;

/// Frozen from the receiving template after its Draw declarations are admitted.
#[derive(Debug)]
pub struct SupplyDrawPlan {
    pub listeners: Box<[SupplyDrawListener]>,
    /// Known Draw classes without public bones are omitted. Unsupported
    /// classes retain their name in the original declaration order.
    pub pristine_models: Box<[Result<SupplyPublicBonePalette, String>]>,
}

#[derive(Debug)]
pub struct SupplyDrawListener {
    pub module_index: usize,
    pub prefix: Result<Arc<str>, &'static str>,
}

#[derive(Debug)]
pub struct SupplyPublicBonePalette {
    pub ignored_conditions: u128,
    pub default_state: usize,
    pub module_bones: Box<[String]>,
    pub states: Box<[SupplyPublicBoneState]>,
}

#[derive(Debug)]
pub struct SupplyPublicBoneState {
    pub conditions: Box<[u128]>,
    pub model: String,
    pub bones: Box<[String]>,
}

impl SupplyPublicBonePalette {
    pub fn selected_state(&self, condition_bits: u128) -> Option<&SupplyPublicBoneState> {
        super::draw::best_draw_condition_state(
            condition_bits & !self.ignored_conditions,
            self.states.iter().enumerate().flat_map(|(index, state)| {
                state.conditions.iter().map(move |&mask| (index, mask))
            }),
        )
        .map_or_else(
            || self.states.get(self.default_state).or_else(|| self.states.first()),
            |index| self.states.get(index),
        )
    }
}

/// C++ W3DSupplyDraw owns one count for the lifetime of the Drawable module.
#[derive(Debug, Clone, PartialEq)]
pub struct SupplyBoneLatch {
    pub prefix: Arc<str>,
    pub total: i32,
    pub shown: i32,
}

pub struct SupplyBoneVisibility {
    pub ordinals: std::ops::RangeInclusive<i32>,
    pub hidden: bool,
}

impl SupplyBoneLatch {
    pub fn new(prefix: Arc<str>, total: i32) -> Self {
        Self { prefix, total, shown: total }
    }

    /// W3DSupplyDraw.cpp:60–80. Preserve the signed range and skip an undefined conversion.
    pub fn apply_stock(&mut self, maximum: i32, current: i32) -> Option<SupplyBoneVisibility> {
        let next = (self.total as f32 * (current as f32 / maximum as f32)).ceil();
        if !(-2_147_483_648.0..2_147_483_648.0).contains(&next) {
            return None;
        }
        let next = (next as i32).min(self.total);
        let previous = self.shown;
        if next == previous {
            return None;
        }
        self.shown = next;
        Some(SupplyBoneVisibility {
            ordinals: (previous.min(next) + 1)..=previous.max(next),
            hidden: next < previous,
        })
    }
}
