use super::*;

/// Presentation-owned projectile mesh pass input (no live GameLogic).
///
/// Fail-closed: not full W3D projectile drawable / trail GPU instance parity.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectileRenderInput {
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
        let authored_model = logic
            .get_templates()
            .get(&p.projectile_object_name)
            .and_then(|template| template.receiving_draw_models_ref())
            .map(|models| models.first_model_key(condition_bits));
        Self::from_combat_with_model(p, authored_model)
    }

    fn from_combat_with_model(
        p: &crate::game_logic::combat::Projectile,
        authored_model: Option<String>,
    ) -> Self {
        let projectile_object_name = p.projectile_object_name.clone();
        let authored_model_is_invisible = authored_model
            .as_deref()
            .is_some_and(|model| model.is_empty() || model.eq_ignore_ascii_case("NULL"));
        let model_key = authored_model.unwrap_or_else(|| {
            crate::assets::mesh_asset_resolve::model_key_from_projectile_object(
                &projectile_object_name,
            )
        });
        Self {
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
            projectile_object_name,
            model_key,
            model_hidden: p.missile_drawable_hidden() || authored_model_is_invisible,
            exhaust_name: p.exhaust_name.clone(),
        }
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

    #[cfg(feature = "game_client")]
    pub fn from_bridge_submission(
        submission: game_client::render_bridge::ProjectileStreamSubmission,
    ) -> Vec<Self> {
        let texture_name = submission.texture_name;
        let width = Some(submission.width);
        let tile_factor = Some(submission.tile_factor);
        let scroll_rate = Some(submission.scroll_rate);
        submission
            .lines
            .into_iter()
            .filter(|line| line.len() >= 2)
            .map(|line| Self {
                shooter_id: ObjectId(submission.drawable_id),
                stream_name: String::new(),
                // Core W3DProjectileStreamDraw points are C++ Z-up; freeze to Y-up.
                points: line.into_iter().map(|p| (p.x, p.z, p.y)).collect(),
                target_id: None,
                texture_name: texture_name.clone(),
                width,
                tile_factor,
                scroll_rate,
            })
            .collect()
    }
}
