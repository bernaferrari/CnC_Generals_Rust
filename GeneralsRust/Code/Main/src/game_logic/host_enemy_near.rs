//! EnemyNear admission and presentation for host Object templates.
pub use generals_sim::object::proximity_updates::{
    ENEMY_NEAR_MODEL_CONDITION, EnemyNearUpdateState as HostEnemyNearData,
};

pub(in crate::game_logic) fn enemy_near_for_template(
    name: &str,
    vision_range: f32,
) -> Option<HostEnemyNearData> {
    is_enemy_near_template(name).then(|| HostEnemyNearData::new(vision_range))
}

/// Defensive wall / props that carry EnemyNearUpdate.
pub fn is_enemy_near_template(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("wall")
        || n.contains("fence")
        || n.contains("bunker") && n.contains("china")
        || n.contains("enemynear")
}

impl crate::game_logic::Object {
    pub(crate) fn shows_enemy_near(&self) -> bool {
        self.model_condition_bits & enemy_near_model_mask() != 0
    }

    pub(crate) fn set_enemy_near_model_condition(&mut self, near: bool) {
        let bit = enemy_near_model_mask();
        if near {
            self.model_condition_bits |= bit;
        } else {
            self.model_condition_bits &= !bit;
        }
    }
}

fn enemy_near_model_mask() -> u128 {
    1u128 << crate::game_logic::host_enum_table_residual::enemynear_model_bit()
}
