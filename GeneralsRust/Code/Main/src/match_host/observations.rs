//! Optional presentation observations. The native frame and command-only
//! previews do not pay for scenery resolution or armor sampling.

use super::HeadlessSkirmish;
use crate::game_logic::{KindOf, ObjectId, armor::adjust_damage, combat::DamageType};
use crate::presentation_frame::{SceneCapture, UnitRenderInput};
use game_engine::map_object::{FLAG_BRIDGE_FLAGS, FLAG_ROAD_FLAGS};
use std::collections::HashMap;

/// Authored coordinates remain in map space (X/Y horizontal, Z elevation).
pub struct SceneryPlacement<'a> {
    pub template: &'a str,
    pub position: [f32; 3],
    pub rotation: Option<f32>,
    pub model: Option<&'a str>,
    pub asset_scale: f32,
    pub shrubbery: bool,
}

/// Damage from one point of each damage type at the captured pose.
pub struct PreviewDefense {
    pub explosion: f32,
    pub flame: f32,
    pub radiation: f32,
    pub toxin: f32,
    pub airborne: bool,
    pub center_height: Option<f32>,
    pub sphere_radius: Option<f32>,
}

/// A standalone interactive preview needs the defenses of the exact draw
/// roster, including resident direct drawables that still have a host object.
pub struct PreviewScene {
    pub scene: SceneCapture,
    pub unit_inputs: Vec<UnitRenderInput>,
    pub defenses: HashMap<ObjectId, PreviewDefense>,
}

impl HeadlessSkirmish {
    /// Resolve authored rows in map order. GameLogic.cpp handles road and
    /// bridge geometry separately. Match exact names before case folding.
    pub fn scenery_placements(&self) -> impl Iterator<Item = SceneryPlacement<'_>> {
        let templates = &self.logic.definitions.templates;
        let folded: HashMap<_, _> = templates
            .iter()
            .map(|(name, template)| (name.to_ascii_lowercase(), template))
            .collect();
        self.logic.map_placements().iter().filter_map(move |row| {
            if row.flags & (FLAG_BRIDGE_FLAGS | FLAG_ROAD_FLAGS) != 0 {
                return None;
            }
            let template = templates
                .get(&row.template)
                .or_else(|| folded.get(&row.template.to_ascii_lowercase()).copied());
            Some(SceneryPlacement {
                template: &row.template,
                position: [row.position.x, row.position.y, row.position.z],
                rotation: row.rotation,
                model: template.map(|t| t.get_model_name()),
                asset_scale: template.map_or(1.0, |t| t.asset_scale),
                shrubbery: template.is_some_and(|t| t.is_kind_of(KindOf::Shrubbery)),
            })
        })
    }

    /// Capture and sample together so a caller cannot supply another world's
    /// IDs or obtain armor for objects outside this player's draw roster.
    pub fn capture_preview_scene(
        &mut self,
        player: u32,
        selected: Vec<ObjectId>,
    ) -> Result<PreviewScene, String> {
        let scene = self.capture_scene(player, selected)?;
        let unit_inputs = scene.commands().frame().unit_render_inputs();
        let mut defenses = HashMap::with_capacity(unit_inputs.len());
        for unit in &unit_inputs {
            if unit.conditions.destroyed {
                continue;
            }
            let Some(object) = self.logic.host_object(unit.id) else {
                continue;
            };
            let shape = object.thing().geometry.shape.as_ref();
            defenses.insert(
                unit.id,
                PreviewDefense {
                    explosion: adjust_damage(object, DamageType::Explosive, 1.0),
                    flame: adjust_damage(object, DamageType::Flame, 1.0),
                    radiation: adjust_damage(object, DamageType::Radiation, 1.0),
                    toxin: adjust_damage(object, DamageType::Toxin, 1.0),
                    airborne: object.is_significantly_above_terrain(),
                    center_height: shape.map(|g| g.center_height()),
                    sphere_radius: shape.map(|g| g.bounding_sphere_radius()),
                },
            );
        }
        Ok(PreviewScene {
            scene,
            unit_inputs,
            defenses,
        })
    }
}
