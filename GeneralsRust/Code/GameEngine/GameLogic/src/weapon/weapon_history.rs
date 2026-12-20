//! Weapon.cpp:1169–1251 mutable hit history belongs to the receiving match.
//! Definitions and their clones share immutable identity; their hits never do.
use super::{HistoricWeaponDamageInfo, WeaponTemplate};
use crate::common::Coord3D;
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct WeaponHistory {
    identity: Arc<()>,
    hits: VecDeque<HistoricWeaponDamageInfo>,
}
#[derive(Default, Debug)]
pub(super) struct WeaponHistories {
    rows: Vec<WeaponHistory>,
}
impl WeaponHistories {
    fn row_mut(&mut self, template: &WeaponTemplate) -> &mut WeaponHistory {
        if let Some(index) = self
            .rows
            .iter()
            .position(|row| Arc::ptr_eq(&row.identity, template.history_identity()))
        {
            return &mut self.rows[index];
        }
        let index = self.rows.len();
        self.rows.push(WeaponHistory {
            identity: template.history_identity().clone(),
            hits: VecDeque::new(),
        });
        &mut self.rows[index]
    }
    pub(super) fn trim(&mut self, template: &WeaponTemplate, frame: u32, limit: u32) {
        let row = self.row_mut(template);
        while row.hits.front().is_some_and(|hit| {
            !generals_sim::combat::damage_admission::historic_sample_retained(
                hit.frame, frame, limit,
            )
        }) {
            row.hits.pop_front();
        }
    }
    /// True requests a synchronous bonus fire. Clear only after that callback.
    /// Weapon.cpp:1216-1251 threshold/count/record ordering is sim-owned; this
    /// row is only the receiving match's mutable sample list.
    pub(super) fn observe(
        &mut self,
        template: &WeaponTemplate,
        position: &Coord3D,
        frame: u32,
        limit: u32,
        bonus_is_self: bool,
    ) -> bool {
        self.trim(template, frame, limit);
        let active = template.historic_bonus_count > 0 && !bonus_is_self;
        let row = self.row_mut(template);
        let samples = row.hits.iter().map(|hit| {
            generals_sim::combat::damage_admission::HistoricDamageSample {
                frame: hit.frame,
                ground_x: hit.location.x,
                ground_y: hit.location.y,
            }
        });
        match generals_sim::combat::damage_admission::evaluate_historic_bonus(
            active,
            template.historic_bonus_count,
            template.historic_bonus_time,
            template.historic_bonus_radius,
            frame,
            position.x,
            position.y,
            samples,
        ) {
            generals_sim::combat::damage_admission::HistoricDamageDecision::FireBonusAndClear => {
                true
            }
            generals_sim::combat::damage_admission::HistoricDamageDecision::RecordSample => {
                row.hits
                    .push_back(HistoricWeaponDamageInfo::new(frame, *position));
                false
            }
            generals_sim::combat::damage_admission::HistoricDamageDecision::Inactive => false,
        }
    }
    pub(super) fn clear(&mut self, template: &WeaponTemplate) {
        self.row_mut(template).hits.clear();
    }
    pub(super) fn len(&self, template: &WeaponTemplate) -> usize {
        self.rows
            .iter()
            .find(|row| Arc::ptr_eq(&row.identity, template.history_identity()))
            .map_or(0, |row| row.hits.len())
    }
}
