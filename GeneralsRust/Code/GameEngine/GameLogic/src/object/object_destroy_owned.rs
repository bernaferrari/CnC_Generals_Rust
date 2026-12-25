//! Original destroy notification and final storage release for admitted native owners.
use super::*;
use crate::object::behavior::auto_heal_behavior::AutoHealBehaviorModule;
use crate::object::behavior::slow_death_behavior::SlowDeathBehavior;
use crate::object::die::DieModuleWrapper;
use crate::object::update::AIUpdateInterfaceModule;

