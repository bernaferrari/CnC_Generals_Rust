const LOCO_BIGNUM: Real = 99999.0;
const LOCO_DEFAULT_SPEED_LIMIT_Z: Real = 999999.0;

fn loco_is_condition_better(a: BodyDamageType, b: BodyDamageType) -> bool {
    (a as u8) < (b as u8)
}

fn heal_damaged_stat(damaged: Real, undamaged: Real) -> Real {
    if damaged < 0.0 { undamaged } else { damaged }
}

fn movement_penalty_damage_state() -> BodyDamageType {
    game_engine::common::ini::get_global_data()
        .map(|data| data.read().balance.movement_penalty_damage_state)
        .unwrap_or(BodyDamageType::ReallyDamaged)
}

pub(crate) type LocomotorSurfaceTypeMask = u32;

pub(crate) use generals_sim::object::locomotor_definition::LocomotorAppearance;
pub(crate) use generals_sim::object::locomotor_definition::LocomotorBehaviorZ;
pub(crate) use generals_sim::object::BodyDamageType;
pub(crate) use generals_sim::pathfinding::SURFACE_AIR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LocomotorPriority {
    Back = 0,
    Middle = 1,
    Front = 2,
}
