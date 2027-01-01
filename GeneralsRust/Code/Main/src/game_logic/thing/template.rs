use super::*;
use generals_sim::crate_pickup::power_plant_sabotage::PowerPlantSabotageRule;
use std::sync::Arc;

mod core_methods;
mod draw_models;
mod receiving_client;
mod roles;
mod rules;
mod weapons;

pub(crate) use draw_models::ReceivingDrawModels;
pub(crate) use receiving_client::ReceivingClientTemplate;
pub(crate) use roles::Role;
pub(crate) use rules::{BodyKind, LegacyTemplateTraits};
pub use rules::{
    HordeUpdateRules, ModelConditionUpgradeRule, SubObjectsUpgradeRule, UpgradeMuxTriggers,
};

impl ThingTemplate {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn with_body_kind(mut self, kind: BodyKind) -> Self {
        self.body.body_kind = Some(kind);
        self
    }
}

include!("template_parts.rs");

#[derive(Debug, Clone)]
pub struct ThingTemplate {
    pub name: String,
    pub(crate) classification: TemplateClassification,
    pub display_name: String,
    pub kind_of: crate::game_logic::KindOfSet,
    pub draw: TemplateDraw,
    pub modules: TemplateModules,
    pub power_plant: PowerPlantRules,
    pub body: TemplateBody,
    pub weapons: TemplateWeapons,
    pub vision: TemplateVision,
    pub construction: TemplateConstruction,
    pub model_name: Option<String>,
    /// C++ `ThingTemplate::m_assetScale` from Object INI `Scale`.
    pub asset_scale: f32,
    pub docking: TemplateDocking,
    pub audio: TemplateAudio,
    pub transport: TemplateTransport,
    pub stealth: TemplateStealth,
    pub ai: TemplateAi,
    pub destruction: TemplateDestruction,
    pub powers: TemplatePowers,
    pub capture: TemplateCapture,
    pub upgrades: TemplateUpgrades,
    pub veterancy: TemplateVeterancy,
    pub locomotion: TemplateLocomotion,
    pub physics: TemplatePhysics,
    pub geometry: TemplateGeometry,
    /// CPP isEquivalentTo: reskins and authored build variations.
    pub(crate) reskinned_from: Option<String>,
}

include!("template_archive.rs");

fn default_template_min_fall_height() -> Option<f32> {
    Some(40.0)
}

#[cfg(test)]
#[path = "template_ai_source_tests.rs"]
mod template_ai_source_tests;
