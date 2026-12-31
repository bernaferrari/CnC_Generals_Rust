use super::*;

/// The two simulations allocate IDs independently. Only host projectiles
/// can also own a Drawable in Main's object roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProjectileDriver {
    #[default]
    Host,
    Legacy,
}

/// Presentation-owned projectile mesh pass input (no live GameLogic).
///
/// Fail-closed: not full W3D projectile drawable / trail GPU instance parity.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectileRenderInput {
    pub driver: ProjectileDriver,
    pub id: ObjectId,
    pub projectile_object_name: String,
    pub model_key: String,
    pub position: Vec3,
    pub velocity: Vec3,
    pub target_position: Vec3,
    pub is_homing: bool,
    pub mesh_scale: f32,
}

impl ProjectileRenderInput {
    pub fn from_presentation(p: &PresentationProjectile) -> Option<Self> {
        let model_key = p.visible_model_key()?.into_owned();
        Some(Self {
            driver: p.driver,
            id: p.id,
            projectile_object_name: p.projectile_object_name.clone(),
            model_key,
            position: p.position,
            velocity: p.velocity,
            target_position: p.target_position,
            is_homing: p.is_homing,
            mesh_scale: 1.0,
        })
    }

    /// Orient projectile mesh along velocity (fallback toward target).
    pub fn world_matrix(&self) -> glam::Mat4 {
        Self::flight_matrix(
            self.position,
            self.velocity,
            self.target_position,
            self.mesh_scale,
        )
    }

    pub(super) fn flight_matrix(
        position: glam::Vec3,
        velocity: glam::Vec3,
        target_position: glam::Vec3,
        mesh_scale: f32,
    ) -> glam::Mat4 {
        // W3D's nose is local +X. Use the same basis as the flight pose,
        // including when the tangent is vertical or the projectile has stopped.
        let dir = velocity
            .try_normalize()
            .or_else(|| (target_position - position).try_normalize())
            .unwrap_or(Vec3::X);
        let scale = if mesh_scale.is_finite() && mesh_scale > 0.0 {
            mesh_scale
        } else {
            1.0
        };
        generals_sim::combat::projectile_flight::projectile_forward_transform(position, dir)
            * glam::Mat4::from_scale(glam::Vec3::splat(scale))
    }
}

/// Snapshot-owned in-flight projectile for presentation/client observe path.
/// Fail-closed: not full W3D projectile mesh / trail GPU parity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationProjectile {
    #[serde(default)]
    pub driver: ProjectileDriver,
    pub id: ObjectId,
    pub position: Vec3,
    pub velocity: Vec3,
    pub target_position: Vec3,
    pub shooter_id: ObjectId,
    pub target_id: Option<ObjectId>,
    pub damage: f32,
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub is_homing: bool,
    /// C++ ProjectileObject (W3D mesh key / template name).
    pub projectile_object_name: String,
    /// Resolved W3D model key residual from ProjectileObject (empty = trail-only).
    pub model_key: String,
    /// MissileAIUpdate::detonate hides the drawable but retains its trail owner.
    #[serde(default)]
    pub model_hidden: bool,
    /// C++ Weapon.ini ProjectileExhaust residual PSys name (empty = none).
    #[serde(default)]
    pub exhaust_name: String,
}

impl PresentationProjectile {
    /// Rendering needs an owned key. Interpolation only needs to know whether
    /// a mesh exists, so reuse the key frozen with this shot when available.
    fn visible_model_key(&self) -> Option<std::borrow::Cow<'_, str>> {
        if self.model_hidden {
            return None;
        }
        if !self.model_key.is_empty() {
            return Some(self.model_key.as_str().into());
        }
        let key = crate::assets::mesh_asset_resolve::model_key_from_projectile_object(
            &self.projectile_object_name,
        );
        (!key.is_empty()).then(|| key.into())
    }

    pub(super) fn visible_root(&self) -> Option<glam::Mat4> {
        self.visible_model_key()?;
        Some(ProjectileRenderInput::flight_matrix(
            self.position,
            self.velocity,
            self.target_position,
            1.0,
        ))
    }

    pub(super) fn from_receiving_combat(
        p: &crate::game_logic::combat::Projectile,
        logic: &GameLogic,
        condition_bits: u128,
    ) -> Self {
        Self {
            driver: ProjectileDriver::Host,
            id: p.id,
            position: p.position,
            velocity: p.velocity,
            target_position: p.target_position,
            shooter_id: p.shooter_id,
            target_id: p.target_id,
            damage: p.damage,
            lifetime: p.lifetime,
            max_lifetime: p.max_lifetime,
            is_homing: p.is_homing,
            projectile_object_name: p.projectile_object_name.clone(),
            model_key: String::new(),
            model_hidden: p.missile_drawable_hidden(),
            exhaust_name: p.exhaust_name.clone(),
        }
        .resolve_model(logic, condition_bits)
    }

    pub(super) fn from_legacy(
        shot: gamelogic::weapon::VisibleProjectile,
        logic: &GameLogic,
        condition_bits: u128,
    ) -> Self {
        Self {
            driver: ProjectileDriver::Legacy,
            id: ObjectId(shot.id),
            position: shot.position,
            velocity: shot.velocity,
            target_position: shot.goal,
            shooter_id: ObjectId(shot.shooter),
            target_id: shot.target.map(ObjectId),
            damage: shot.damage,
            lifetime: shot.age,
            max_lifetime: shot.max_lifetime,
            is_homing: shot.homing,
            projectile_object_name: shot.object_name,
            model_key: String::new(),
            model_hidden: false,
            exhaust_name: shot.exhaust_name,
        }
        .resolve_model(logic, condition_bits)
    }

    fn resolve_model(mut self, logic: &GameLogic, condition_bits: u128) -> Self {
        let name = &self.projectile_object_name;
        let authored = match self.driver {
            ProjectileDriver::Host => logic
                .get_templates()
                .get(name)
                .and_then(|template| template.receiving_draw_models_ref())
                .map(|models| models.first_model_key(condition_bits)),
            ProjectileDriver::Legacy => Self::legacy_model(logic, name, condition_bits),
        };
        if let Some(model) = authored {
            self.model_hidden |= model.is_empty()
                || model.eq_ignore_ascii_case("NULL")
                || model.eq_ignore_ascii_case("NONE");
            self.model_key = model;
        } else {
            self.model_key = crate::assets::mesh_asset_resolve::model_key_from_projectile_object(
                &self.projectile_object_name,
            );
        }
        self
    }

    /// Core owns its Draw catalog independently. A host template with the
    /// same name must never replace a Core skin or reveal an explicit NONE.
    fn legacy_model(logic: &GameLogic, name: &str, bits: u128) -> Option<String> {
        use game_engine::common::model_condition::ModelConditionFlags;
        use game_engine::common::thing::draw_module_data::W3DModelDrawModuleData;
        let template = logic
            .services
            .world_services
            .common()
            .thing_factory
            .try_lock()?
            .as_ref()?
            .find_effective_template(name)?;
        let conditions = ModelConditionFlags::from_bits_retain(bits);
        template.get_draw_module_info().iter().find_map(|entry| {
            let data = entry.data.read();
            let model = data.downcast_ref::<W3DModelDrawModuleData>()?;
            let state = model.find_best_info(&conditions)?;
            Some(state.model_name.as_str().to_owned())
        })
    }
}

/// Immutable feed for GameClient / renderer after each authoritative logic step.
/// C++ ProjectileStreamUpdate + W3DProjectileStreamDraw frozen for presentation trail draw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationProjectileStream {
    pub shooter_id: ObjectId,
    pub stream_name: String,
    pub points: Vec<(f32, f32, f32)>,
    pub target_id: Option<ObjectId>,
    /// Authored `W3DProjectileStreamDraw` texture name (empty = untextured).
    #[serde(default)]
    pub texture_name: String,
    /// Authored `W3DProjectileStreamDraw` line width (`Some` when authored draw data exists).
    #[serde(default)]
    pub width: Option<f32>,
    /// Authored `W3DProjectileStreamDraw` tile factor (`Some` when authored draw data exists).
    #[serde(default)]
    pub tile_factor: Option<f32>,
    /// Authored `W3DProjectileStreamDraw` UV scroll rate (`Some` when authored draw data exists).
    #[serde(default)]
    pub scroll_rate: Option<f32>,
}

impl PresentationProjectileStream {
    pub fn has_authored_draw(&self) -> bool {
        self.width.is_some() || self.tile_factor.is_some() || self.scroll_rate.is_some()
    }

    pub(super) fn from_legacy(
        ribbon: gamelogic::weapon::VisibleProjectileStream,
    ) -> impl Iterator<Item = Self> {
        let geometry = ribbon.geometry;
        Self {
            shooter_id: ObjectId(ribbon.shooter_id),
            stream_name: ribbon.stream_name,
            points: Vec::new(),
            target_id: ribbon.target_id.map(ObjectId),
            texture_name: geometry.texture_name.as_str().to_owned(),
            width: Some(geometry.width),
            tile_factor: Some(geometry.tile_factor),
            scroll_rate: Some(geometry.scroll_rate),
        }
        .segments(geometry.lines)
    }

    #[cfg(feature = "game_client")]
    pub fn from_bridge_submission(
        submission: game_client::render_bridge::ProjectileStreamSubmission,
    ) -> Vec<Self> {
        Self {
            shooter_id: ObjectId(submission.drawable_id),
            stream_name: String::new(),
            points: Vec::new(),
            target_id: None,
            texture_name: submission.texture_name,
            width: Some(submission.width),
            tile_factor: Some(submission.tile_factor),
            scroll_rate: Some(submission.scroll_rate),
        }
        .segments(submission.lines)
        .collect()
    }

    /// A retarget or dead projectile splits the W3D polyline. Convert each
    /// continuous run from C++ Z-up without reconnecting the gaps.
    fn segments(self, lines: Vec<Vec<Vec3>>) -> impl Iterator<Item = Self> {
        lines
            .into_iter()
            .filter(|line| line.len() >= 2)
            .map(move |line| Self {
                points: line.into_iter().map(|p| (p.x, p.z, p.y)).collect(),
                ..self.clone()
            })
    }
}
