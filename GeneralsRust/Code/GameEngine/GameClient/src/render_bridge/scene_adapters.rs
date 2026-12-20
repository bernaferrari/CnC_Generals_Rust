use super::*;

/// GameLogic's per-instance scene-submission sink (registered on the world's
/// services by `GameClient::init_display_subsystems`). Logic-side draw
/// modules (C++ `Add_Render_Object` for SegLine / models / streams) land in
/// the receiving GameClient's own `RenderBridge`; there is no process bridge.
pub struct LiveClientSceneSubmission;

/// Ownerless sink: GameLogic modules hold this through a process-registered
/// trait object with no receiving `GameClient` reachable, so every submission
/// is declined (identical to native, where the former live slot was never
/// registered). A client-owned inbox would be needed to land them.
impl SceneSubmissionTrait for LiveClientSceneSubmission {
    fn submit_line(
        &self,
        drawable_id: u32,
        _desc: &game_engine::common::system::scene_submission::SceneLineDesc,
    ) -> Option<game_engine::common::system::scene_submission::SceneLineId> {
        log::debug!("SceneSubmission::submit_line drawable_id={drawable_id} declined: no owner");
        None
    }

    fn update_line(
        &self,
        id: game_engine::common::system::scene_submission::SceneLineId,
        _desc: &game_engine::common::system::scene_submission::SceneLineDesc,
    ) {
        log::debug!("SceneSubmission::update_line id={} declined: no owner", id);
    }

    fn remove_line(&self, id: game_engine::common::system::scene_submission::SceneLineId) {
        log::debug!("SceneSubmission::remove_line id={} declined: no owner", id);
    }

    fn submit_model(&self, _desc: SceneModelDesc) {}

    fn submit_projectile_stream(&self, _desc: SceneProjectileStreamDesc) {}

    fn begin_logic_frame(&self) {}

    fn end_logic_frame(&self) {}
}

impl DrawSubmission {
    fn from_scene_model_desc(desc: SceneModelDesc) -> Self {
        let condition_flags = RenderConditionFlags::from_bits_truncate(desc.condition_flags);
        let render_state = RenderStateOverrides::from_condition_flags(condition_flags);

        let world_transform = game_logic_matrix3d_to_glam(&desc.world_transform);

        let bone_overrides = desc
            .bone_overrides
            .into_iter()
            .map(|b| BoneOverride {
                bone_index: b.bone_index,
                bone_name: b.bone_name,
                transform: game_logic_matrix3d_to_glam(&b.transform),
            })
            .collect();

        let mesh_uv_overrides = desc
            .mesh_uv_overrides
            .into_iter()
            .map(|uv| MeshUvOverride {
                mesh_name_prefix: uv.mesh_name_prefix,
                u_offset: uv.u_offset,
                v_offset: uv.v_offset,
            })
            .collect();

        let bs_center = ww3d_core::glam::Vec3::new(
            desc.bounding_sphere_center.x,
            desc.bounding_sphere_center.y,
            desc.bounding_sphere_center.z,
        );

        Self {
            drawable_id: DrawableId(desc.drawable_id),
            capture_window_generation: None,
            owner_object_id: None,
            shroud_status_object_id: None,
            legacy_model_draw_source: None,
            legacy_weapon_bone_bindings: None,
            legacy_render_object_transform: None,
            legacy_render_object_scale: None,
            legacy_render_object_color: None,
            model_name: desc.model_name,
            world_transform,
            condition_flags,
            render_state,
            bone_overrides,
            mesh_uv_overrides,
            sub_object_visibility: Vec::new(),
            animation_name: desc.animation_name,
            animation_mode: None,
            animation_time: desc.animation_time,
            bounding_sphere: BoundingSphere::new(bs_center, desc.bounding_sphere_radius),
            bounding_box: AABox::zero(),
            sort_level: desc.sort_level,
            opaque: !desc.transparent,
            transparent: desc.transparent,
            cast_shadow: desc.cast_shadow,
        }
    }
}

impl ProjectileStreamSubmission {
    fn from_scene_desc(desc: SceneProjectileStreamDesc) -> Self {
        let lines = desc
            .lines
            .into_iter()
            .map(|line| {
                line.into_iter()
                    .map(|c| glam::Vec3::new(c.x, c.y, c.z))
                    .collect()
            })
            .collect();

        Self {
            drawable_id: desc.drawable_id,
            lines,
            texture_name: desc.texture_name,
            width: desc.width,
            tile_factor: desc.tile_factor,
            scroll_rate: desc.scroll_rate,
        }
    }
}

fn game_logic_matrix3d_to_glam(m: &game_engine::common::system::geometry::Matrix3D) -> glam::Mat4 {
    let mut cols = [0.0f32; 16];
    for i in 0..4 {
        for j in 0..4 {
            cols[j * 4 + i] = m.m[i][j];
        }
    }
    glam::Mat4::from_cols_array(&cols)
}

/// Submit a scene line to the live RenderBridge (C++ `Add_Render_Object` for SegLine).
pub fn submit_bridge_scene_line(
    desc: &game_engine::common::system::scene_submission::SceneLineDesc,
) -> Option<game_engine::common::system::scene_submission::SceneLineId> {
    use game_engine::common::system::scene_submission::SceneSubmission;
    LiveClientSceneSubmission.submit_line(0, desc)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

pub(super) fn distance_sq_to_camera(submission: &DrawSubmission, camera: &Camera) -> f32 {
    let obj_pos = submission
        .world_transform
        .transform_point3(glam::Vec3::ZERO);
    let cam_pos = ww_to_game_vec3(camera.position());
    (obj_pos - cam_pos).length_squared()
}

pub(super) fn stable_render_fingerprint(
    stats: &RenderBridgeStats,
    objects: &[RenderObjectStateSummary],
    projectile_streams: &[ProjectileStreamStateSummary],
) -> u64 {
    let mut hash = Fnv1a64::new();
    hash.write_usize(stats.submissions_received);
    hash.write_usize(stats.culled);
    hash.write_usize(stats.rendered);
    hash.write_usize(stats.opaque_draws);
    hash.write_usize(stats.transparent_draws);
    hash.write_usize(stats.hidden);

    for object in objects {
        hash.write_u32(object.drawable_id);
        hash.write_str(&object.model_name);
        hash.write_str(&object.layer_name);
        hash.write_bool(object.transparent);
        hash.write_i32(object.sort_level);
        hash.write_u64(object.condition_bits);
        hash.write_u32(object.opacity_bits);
        hash.write_u32(object.damage_overlay_bits);
        hash.write_bool(object.selected);
        hash.write_bool(object.night);
        hash.write_bool(object.snow);
        hash.write_bool(object.hidden);
        hash.write_usize(object.mesh_uv_override_count);
        for uv_override in &object.mesh_uv_overrides {
            hash.write_str(&uv_override.mesh_name_prefix);
            hash.write_u32(uv_override.u_offset_bits);
            hash.write_u32(uv_override.v_offset_bits);
        }
        hash.write_usize(object.sub_object_visibility_count);
        for visibility in &object.sub_object_visibility {
            hash.write_str(&visibility.sub_object_name);
            hash.write_bool(visibility.hidden);
        }
        hash.write_usize(object.bone_override_count);
        if let Some(animation_name) = &object.animation_name {
            hash.write_bool(true);
            hash.write_str(animation_name);
        } else {
            hash.write_bool(false);
        }
        for bits in object.world_translation_bits {
            hash.write_u32(bits);
        }
        hash.write_u32(object.bounding_radius_bits);
    }

    for stream in projectile_streams {
        hash.write_u32(stream.drawable_id);
        hash.write_usize(stream.line_count);
        hash.write_usize(stream.point_count);
        hash.write_str(&stream.texture_name);
        hash.write_u32(stream.width_bits);
        hash.write_u32(stream.tile_factor_bits);
        hash.write_u32(stream.scroll_rate_bits);
    }

    hash.finish()
}

struct Fnv1a64(u64);

impl Fnv1a64 {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;

    fn new() -> Self {
        Self(Self::OFFSET)
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    fn write_bool(&mut self, value: bool) {
        self.write_bytes(&[value as u8]);
    }

    fn write_i32(&mut self, value: i32) {
        self.write_bytes(&value.to_le_bytes());
    }

    fn write_u32(&mut self, value: u32) {
        self.write_bytes(&value.to_le_bytes());
    }

    fn write_u64(&mut self, value: u64) {
        self.write_bytes(&value.to_le_bytes());
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }

    fn write_str(&mut self, value: &str) {
        self.write_usize(value.len());
        self.write_bytes(value.as_bytes());
    }

    fn finish(self) -> u64 {
        self.0
    }
}

#[inline]
pub(super) fn ww_to_game_vec3(v: ww3d_core::glam::Vec3) -> glam::Vec3 {
    glam::Vec3::new(v.x, v.y, v.z)
}

#[inline]
pub(super) fn game_to_ww_vec3(v: glam::Vec3) -> ww3d_core::glam::Vec3 {
    ww3d_core::glam::Vec3::new(v.x, v.y, v.z)
}

#[inline]
pub(super) fn glam_to_ww_mat4(m: glam::Mat4) -> ww3d_core::glam::Mat4 {
    let cols = m.to_cols_array();
    ww3d_core::glam::Mat4::from_cols_array(&cols)
}

#[inline]
pub(super) fn ww_to_glam_mat4(m: ww3d_core::glam::Mat4) -> glam::Mat4 {
    let cols = m.to_cols_array();
    glam::Mat4::from_cols_array(&cols)
}

#[inline]
pub fn game_logic_to_wwvegas_transform(m: glam::Mat4) -> glam::Mat4 {
    m
}

#[inline]
pub fn game_logic_to_wwvegas_vec3(v: glam::Vec3) -> glam::Vec3 {
    v
}

pub fn apply_render_state_to_material(
    _material: &mut VertexMaterial,
    _overrides: &RenderStateOverrides,
) {
}

pub fn projectile_stream_to_flat_points(
    submission: &ProjectileStreamSubmission,
) -> Vec<glam::Vec3> {
    let zero = glam::Vec3::ZERO;
    let mut flat = Vec::new();
    for (i, line) in submission.lines.iter().enumerate() {
        if i > 0 {
            flat.push(zero);
        }
        flat.extend_from_slice(line);
    }
    flat
}

pub fn create_default_game_scene() -> Scene {
    SceneBuilder::new("Game World".to_string()).build()
}
