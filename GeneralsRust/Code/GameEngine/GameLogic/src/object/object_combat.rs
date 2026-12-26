//! Split-out inherent `combat (damage, weapons, firing, armor, health)` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;

mod damage_healing;
mod experience;
mod targeting_countermeasures;
mod weapon_firing;
mod weapon_state;
