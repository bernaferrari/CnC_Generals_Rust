//! Garrison Contain Module
//!
//! Contain module for structures that can be garrisoned. Provides advanced
//! containment functionality including healing, garrison points, and combat positioning.

#[path = "garrison_admission.rs"]
mod admission;

use std::collections::HashMap;
use std::sync::{Arc, RwLock, Weak};

use super::{ContainerIniParse, ContainerInterface, OpenContain};
use crate::ai::the_ai;
use crate::common::{
    CommandSourceType, Coord3D, DisabledType, GameResult, INVALID_ID, KindOf, Matrix3D,
    ModelConditionFlags, ModelConditionState, ObjectID, ObjectStatusMaskType, ObjectStatusTypes,
    PathfindLayerEnum, PlayerMaskType, Relationship, UnsignedInt, WeaponBonusConditionType,
};
use crate::damage::{BodyDamageType, DamageInfo, DamageType, DeathType};
use crate::error::GameLogicError as GameError;
use crate::helpers::{
    FPF_IGNORE_ALLY_OR_NEUTRAL_UNITS, FindPositionOptions, TheGameClient, TheGameLogic,
    TheGlobalData, TheInGameUI, ThePartitionManager, TheTerrainLogic, TheThingFactory,
    get_game_logic_random_value_real,
};
use crate::locomotor::LocomotorSet;
use crate::modules::{
    AIUpdateInterfaceExt, BodyModuleGuardExt, ContainModuleInterface, ContainWant, ExitDoorType,
    UpdateSleepTime,
};
use crate::object::drawable::{Drawable, DrawableArcExt};
use crate::object::{Object, ObjectId};
use crate::player::{Player, ThePlayerList};
use crate::team::Team;
use crate::weapon::{DamageType as WeaponDamageType, Weapon};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleDataHandle, ModuleDataView};
use generals_sim::garrison::{InitialRoster, heal_single_amount, hide_returns_original_controller};
use crate::contain_module_overrides::ContainModuleDataAdapter;

/// Maximum number of garrison points
const MAX_GARRISON_POINTS: usize = 40;

/// Maximum number of garrison point conditions (pristine, damaged, really damaged)
const MAX_GARRISON_POINT_CONDITIONS: usize = 3;
const GARRISON_POINT_PRISTINE: usize = 0;
const GARRISON_POINT_DAMAGED: usize = 1;
const GARRISON_POINT_REALLY_DAMAGED: usize = 2;

/// Muzzle flash lifetime in logic frames
const MUZZLE_FLASH_LIFETIME: u32 = 30 / 7; // LOGICFRAMES_PER_SECOND / 7


include!("garrison_contain/types_and_data.rs");
include!("garrison_contain/containment.rs");
include!("garrison_contain/lifecycle.rs");
include!("garrison_contain/garrison_points.rs");
include!("garrison_contain/healing_and_effects.rs");
include!("garrison_contain/snapshot.rs");
include!("garrison_contain/trait_impls.rs");
include!("garrison_contain/tests.rs");

#[cfg(test)]
#[path = "garrison_query_tests.rs"]
mod garrison_query_tests;
