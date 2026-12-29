//! Behavior suite extracted from `superweapons_and_plans`.
use super::*;

/// Retail StrategyCenter TurretAI rests at NaturalTurretAngle/Pitch; a hand-built
/// center authors no Turret, so place the instance's turret in that stated pose.
fn rest_strategy_center_turret_at_natural_pose(logic: &mut GameLogic, sc_id: crate::game_logic::ObjectId) {
    use crate::game_logic::host_strategy_center::{
        STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG, STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
        STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME,
    };
    let sc = logic.host_object_mut(sc_id).expect("strategy center");
    sc.turrets.turret_ai.turret_angle_deg = STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
    sc.turrets.turret_ai.turret_pitch_deg = STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG;
    // Retail AIUpdate Turret TurretTurnRate = 60 deg/sec (FactionBuilding.ini:305826).
    sc.turrets.turret_ai.turret_turn_rate_rad = STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME.to_radians();
}

const STRATEGY_CENTER_GUN_WEAPON_INI: &str = "Weapon StrategyCenterGun\n PrimaryDamage = 200.0\n PrimaryDamageRadius = 25.0\n ScatterRadius = 15.0\n ScatterRadiusVsInfantry = 15.0\n AttackRange = 400.0\n MinimumAttackRange = 100.0\n DamageType = EXPLOSION\n DeathType = EXPLODED\n WeaponSpeed = 150\n ProjectileObject = StrategyCenterArtilleryShell\n FireSound = StrategyCenter_ArtilleryRound\n DelayBetweenShots = 7000\n ClipSize = 0\nEnd\n";

mod strategy_center;
mod pilot_parachutes;
mod repair_and_support;
mod reconnaissance;
mod payload_delivery;
mod battle_plan_membership;
