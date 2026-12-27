//! Behavior suite extracted from `ocl_and_bombs`.
use super::*;

/// 31-damage no-projectile blast used by the authored DemoTrap tests.
const AUTHORED_TRAP_BLAST_INI: &str = "Weapon AuthoredTrapBlast\n PrimaryDamage = 31\n PrimaryDamageRadius = 20\n WeaponSpeed = 999999\n DamageType = UNRESISTABLE\n RadiusDamageAffects = ENEMIES\n ProjectileObject = NONE\nEnd\n";

mod transport_and_mines;
mod demolition_traps;
mod mine_clearance;
mod stealth_and_auto_fire;
mod assisted_targeting;
