//! Upgrade Prerequisites System (minimal stub; `TechTree` held on `EngineStores`).

use crate::common::*;

#[derive(Debug, Clone)]
pub enum PrerequisiteType {
    Building(AsciiString),
    Upgrade(NameKeyType),
    Science(AsciiString),
    Rank(u32),
    Faction(AsciiString),
}

#[derive(Debug, Clone)]
pub struct Prerequisite {
    pub prereq_type: PrerequisiteType,
    pub required: bool,
}

impl Prerequisite {
    pub fn building(name: AsciiString, required: bool) -> Self {
        Self { prereq_type: PrerequisiteType::Building(name), required }
    }

    pub fn upgrade(key: NameKeyType, required: bool) -> Self {
        Self { prereq_type: PrerequisiteType::Upgrade(key), required }
    }

    pub fn science(name: AsciiString, required: bool) -> Self {
        Self { prereq_type: PrerequisiteType::Science(name), required }
    }

    pub fn rank(rank: u32) -> Self {
        Self { prereq_type: PrerequisiteType::Rank(rank), required: true }
    }

    pub fn faction(name: AsciiString) -> Self {
        Self { prereq_type: PrerequisiteType::Faction(name), required: true }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UpgradePrerequisites;

impl UpgradePrerequisites {
    pub fn new() -> Self {
        Self
    }

    pub fn add(&mut self, _prereq: Prerequisite) {}

    pub fn add_building(&mut self, _name: AsciiString, _required: bool) {}

    pub fn add_upgrade(&mut self, _key: NameKeyType, _required: bool) {}

    pub fn add_science(&mut self, _name: AsciiString, _required: bool) {}
}

pub trait PrerequisiteChecker {
    fn check(&self, prereq: &Prerequisite) -> bool;
    fn has_building(&self, building_name: &str) -> bool;
    fn has_upgrade(&self, upgrade_key: NameKeyType) -> bool;
    fn has_science(&self, science_name: &str) -> bool;
    fn get_rank(&self) -> u32;
    fn get_faction(&self) -> &str;
}

impl PrerequisiteChecker for Player {
    fn check(&self, _prereq: &Prerequisite) -> bool { false }
    fn has_building(&self, _building_name: &str) -> bool { false }
    fn has_upgrade(&self, _upgrade_key: NameKeyType) -> bool { false }
    fn has_science(&self, _science_name: &str) -> bool { false }
    fn get_rank(&self) -> u32 { 0 }
    fn get_faction(&self) -> &str { "" }
}

#[derive(Default)]
pub struct TechTree;

impl TechTree {
    pub fn new() -> Self {
        Self
    }
}
