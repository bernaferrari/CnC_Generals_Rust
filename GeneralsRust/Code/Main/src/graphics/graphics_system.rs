use crate::assets::{W3DMaterial, W3DMesh, W3DModel, W3DVertex};
use anyhow::Result;
use glam::{Mat4, Vec3};
use log::info;
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) const UNIT_BEACON: &str = "__unit_beacon__";
const FALLBACK_CUBE_DIFFUSE: [f32; 4] = [0.58, 0.58, 0.58, 1.0];
const FALLBACK_CUBE_SHADOW_DIFFUSE: [f32; 4] = [0.46, 0.46, 0.46, 1.0];

/// Main graphics subsystem - equivalent to C++ SAGE GraphicsSystem
pub struct GraphicsSystem {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    color_format: wgpu::TextureFormat,
    depth_format: Option<wgpu::TextureFormat>,

    // Retained frames still resolve HTree palettes and uncached meshes while
    // the worker admits new assets. Share the table until a writer changes it.
    loaded_models: Arc<HashMap<String, Arc<W3DModel>>>,
    model_revision: u64,

    // Global lighting defaults (CPU state only; no GPU buffer consumes it)
    global_uniforms: GlobalUniforms,

    // Statistics
    frame_count: u64,
    triangles_rendered: u64,
    draw_calls: u64,
}

/// Global shader uniforms - equivalent to C++ GlobalShaderResources
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlobalUniforms {
    pub view_projection: [[f32; 4]; 4],
    pub view_matrix: [[f32; 4]; 4],
    pub projection_matrix: [[f32; 4]; 4],
    pub camera_position: [f32; 4],
    pub time: f32,
    pub _time_padding: [f32; 3],
    pub ambient_light: [f32; 3],
    pub _ambient_padding: f32,
    pub sun_direction: [f32; 3],
    pub _sun_dir_padding: f32,
    pub sun_color: [f32; 3],
    pub _sun_color_padding: f32,
}

impl GraphicsSystem {
    /// Initialize graphics system - equivalent to C++ GraphicsSystem::Initialize()
    pub fn new(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        color_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
    ) -> Result<Self> {
        info!("Initializing GraphicsSystem (C++ SAGE equivalent)");

        // Create global uniforms
        let global_uniforms = GlobalUniforms {
            view_projection: Mat4::IDENTITY.to_cols_array_2d(),
            view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            projection_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            camera_position: [0.0, 0.0, 0.0, 1.0],
            time: 0.0,
            _time_padding: [0.0, 0.0, 0.0],
            ambient_light: [0.3, 0.3, 0.3], // Slightly brighter ambient to match C++ better
            _ambient_padding: 0.0,
            sun_direction: [-0.5, -1.0, -0.5],
            _sun_dir_padding: 0.0,
            sun_color: [1.0, 0.9, 0.8],
            _sun_color_padding: 0.0,
        };

        let mut loaded_models = HashMap::new();

        // Cache a neutral fallback cube for explicit missing-model diagnostics.
        // The normal render path does not substitute it for missing retail W3D assets.
        {
            let fallback = Self::create_fallback_cube_model();
            loaded_models.insert("__fallback_cube__".to_string(), Arc::new(fallback));
            info!("GraphicsSystem: neutral fallback cube model cached for diagnostics");
        }

        loaded_models.insert(UNIT_BEACON.to_owned(), Arc::new(Self::unit_beacon()));

        info!("GraphicsSystem initialized successfully and ready for first frame");

        Ok(Self {
            device,
            queue,
            color_format,
            loaded_models: Arc::new(loaded_models),
            model_revision: 0,
            global_uniforms,
            frame_count: 0,
            triangles_rendered: 0,
            draw_calls: 0,
            depth_format,
        })
    }

    /// Freeze the exact model generation used to collect the current items.
    /// A new model or alias admitted by the worker belongs to its next scene.
    pub(crate) fn retained_view(&self) -> Self {
        Self {
            device: Arc::clone(&self.device),
            queue: Arc::clone(&self.queue),
            color_format: self.color_format,
            depth_format: self.depth_format,
            loaded_models: Arc::clone(&self.loaded_models),
            model_revision: self.model_revision,
            global_uniforms: self.global_uniforms,
            frame_count: 0,
            triangles_rendered: 0,
            draw_calls: 0,
        }
    }

    // Only model admission is published by the tick. Keep display counters,
    // camera uniforms, lighting and device handles on the receiving renderer.
    pub(crate) fn publish_models(&mut self, admitted: Self) {
        self.loaded_models = admitted.loaded_models;
        self.model_revision = admitted.model_revision;
    }

    /// Retained for the render-pipeline call site; no GPU buffer consumes the
    /// camera globals, so there is nothing to update.
    pub fn update_global_uniforms(
        &mut self,
        _view_matrix: &Mat4,
        _projection_matrix: &Mat4,
        _camera_position: Vec3,
        _time: f32,
    ) {
    }

    /// Read the current global lighting defaults used by the renderer.
    pub fn current_lighting(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        (
            self.global_uniforms.ambient_light,
            self.global_uniforms.sun_color,
            self.global_uniforms.sun_direction,
        )
    }

    /// Override global lighting values from map/environment metadata.
    pub fn set_lighting(
        &mut self,
        ambient: Option<[f32; 3]>,
        sun_color: Option<[f32; 3]>,
        sun_direction: Option<[f32; 3]>,
        sky_color: Option<[f32; 3]>,
    ) {
        if let Some(a) = ambient {
            self.global_uniforms.ambient_light = a;
        }
        if let Some(c) = sun_color {
            self.global_uniforms.sun_color = c;
        }
        if let Some(dir) = sun_direction {
            self.global_uniforms.sun_direction = dir;
        }
        if let Some(sky) = sky_color {
            // Approximate clear color from sky for terrain background.
            self.global_uniforms.sun_color = [
                (self.global_uniforms.sun_color[0] + sky[0]) * 0.5,
                (self.global_uniforms.sun_color[1] + sky[1]) * 0.5,
                (self.global_uniforms.sun_color[2] + sky[2]) * 0.5,
            ];
        }
    }

    /// Cache W3D model - equivalent to C++ ModelCache::CacheModel()
    pub(crate) fn cache_model_aliases(
        &mut self,
        resolved: &str,
        alias: &str,
        model: &Arc<W3DModel>,
    ) {
        if !self.loaded_models.contains_key(resolved) {
            self.cache_shared_model(resolved.to_owned(), Arc::clone(model));
        }
        if alias != resolved && !self.loaded_models.contains_key(alias) {
            let model = Arc::clone(&self.loaded_models[resolved]);
            Arc::make_mut(&mut self.loaded_models).insert(alias.to_owned(), model);
        }
    }

    pub fn cache_model(&mut self, model_name: String, model: W3DModel) {
        self.cache_shared_model(model_name, Arc::new(model));
    }

    /// File spelling aliases must share mesh buffers and pose-cache identity.
    pub(crate) fn cache_shared_model(&mut self, model_name: String, model: Arc<W3DModel>) {
        Arc::make_mut(&mut self.loaded_models).insert(model_name, model);
        self.model_revision += 1;
        // Note: Mesh buffer creation is handled by MeshRenderer when needed
    }

    pub(crate) fn model_revision(&self) -> u64 {
        self.model_revision
    }

    /// Get cached model - equivalent to C++ ModelCache::GetModel()
    pub fn get_model(&self, model_name: &str) -> Option<&Arc<W3DModel>> {
        self.loaded_models.get(model_name)
    }

    /// Get all cached models - used for texture preloading
    pub fn get_all_models(&self) -> impl Iterator<Item = (&String, &Arc<W3DModel>)> {
        self.loaded_models.iter()
    }

    /// Begin frame - equivalent to C++ GraphicsSystem::BeginFrame()
    pub fn begin_frame(&mut self) {
        self.frame_count += 1;
        self.triangles_rendered = 0;
        self.draw_calls = 0;
    }

    /// Try to get a cached model by name.
    ///
    /// The diagnostic fallback cube is returned only when requested by its explicit
    /// sentinel name; arbitrary missing retail W3D names must remain misses.
    pub fn get_model_or_fallback(&self, model_name: &str) -> Option<Arc<W3DModel>> {
        Self::lookup_model_or_explicit_fallback(&self.loaded_models, model_name)
    }

    fn lookup_model_or_explicit_fallback(
        loaded_models: &HashMap<String, Arc<W3DModel>>,
        model_name: &str,
    ) -> Option<Arc<W3DModel>> {
        if let Some(model) = loaded_models.get(model_name) {
            return Some(Arc::clone(model));
        }

        if Self::is_fallback_model(model_name) {
            return loaded_models.get("__fallback_cube__").map(Arc::clone);
        }

        None
    }

    /// Check whether a model is the built-in fallback cube.
    pub fn is_fallback_model(model_name: &str) -> bool {
        model_name == "__fallback_cube__"
    }

    /// Create a simple unit cube W3D model for use as a fallback placeholder.
    /// The cube is centered at the origin, extends +/-5.0 on each axis, and uses
    /// neutral gray shading so missing assets remain visible without startup glare.
    fn create_fallback_cube_model() -> W3DModel {
        // 8 corners of a unit cube centered at origin
        let s = 5.0; // half-extent in world units (visible from gameplay camera)
        let vertices = vec![
            // Front face (z = +s)
            W3DVertex {
                position: [-s, -s, s],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 0.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [s, -s, s],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 0.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [s, s, s],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 1.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [-s, s, s],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 1.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            // Back face (z = -s)
            W3DVertex {
                position: [s, -s, -s],
                normal: [0.0, 0.0, -1.0],
                uv: [0.0, 0.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [-s, -s, -s],
                normal: [0.0, 0.0, -1.0],
                uv: [1.0, 0.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [-s, s, -s],
                normal: [0.0, 0.0, -1.0],
                uv: [1.0, 1.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [s, s, -s],
                normal: [0.0, 0.0, -1.0],
                uv: [0.0, 1.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            // Top face (y = +s)
            W3DVertex {
                position: [-s, s, s],
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [s, s, s],
                normal: [0.0, 1.0, 0.0],
                uv: [1.0, 0.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [s, s, -s],
                normal: [0.0, 1.0, 0.0],
                uv: [1.0, 1.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [-s, s, -s],
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 1.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            // Bottom face (y = -s)
            W3DVertex {
                position: [-s, -s, -s],
                normal: [0.0, -1.0, 0.0],
                uv: [0.0, 0.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [s, -s, -s],
                normal: [0.0, -1.0, 0.0],
                uv: [1.0, 0.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [s, -s, s],
                normal: [0.0, -1.0, 0.0],
                uv: [1.0, 1.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [-s, -s, s],
                normal: [0.0, -1.0, 0.0],
                uv: [0.0, 1.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            // Right face (x = +s)
            W3DVertex {
                position: [s, -s, s],
                normal: [1.0, 0.0, 0.0],
                uv: [0.0, 0.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [s, -s, -s],
                normal: [1.0, 0.0, 0.0],
                uv: [1.0, 0.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [s, s, -s],
                normal: [1.0, 0.0, 0.0],
                uv: [1.0, 1.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            W3DVertex {
                position: [s, s, s],
                normal: [1.0, 0.0, 0.0],
                uv: [0.0, 1.0],
                color: FALLBACK_CUBE_DIFFUSE,
            },
            // Left face (x = -s)
            W3DVertex {
                position: [-s, -s, -s],
                normal: [-1.0, 0.0, 0.0],
                uv: [0.0, 0.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [-s, -s, s],
                normal: [-1.0, 0.0, 0.0],
                uv: [1.0, 0.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [-s, s, s],
                normal: [-1.0, 0.0, 0.0],
                uv: [1.0, 1.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
            W3DVertex {
                position: [-s, s, -s],
                normal: [-1.0, 0.0, 0.0],
                uv: [0.0, 1.0],
                color: FALLBACK_CUBE_SHADOW_DIFFUSE,
            },
        ];

        // Two triangles per face, 6 faces = 36 indices
        let indices: Vec<u32> = vec![
            0, 1, 2, 0, 2, 3, // front
            4, 5, 6, 4, 6, 7, // back
            8, 9, 10, 8, 10, 11, // top
            12, 13, 14, 12, 14, 15, // bottom
            16, 17, 18, 16, 18, 19, // right
            20, 21, 22, 20, 22, 23, // left
        ];

        let mut material = W3DMaterial::default();
        material.name = "__fallback_material__".to_string();
        material.diffuse_color = Vec3::new(0.58, 0.58, 0.58);
        material.emissive_color = Vec3::ZERO;

        Self::solid_model("__fallback_cube__", "__fallback_cube_mesh__", vertices, indices, material)
    }

    /// A faceted, team-coloured diamond. Its point marks the selectable
    /// footprint without implying a unit shape, facing or weapon.
    fn unit_beacon() -> W3DModel {
        let rim = [Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z];
        let mut vertices = Vec::with_capacity(24);
        for (i, &a) in rim.iter().enumerate() {
            let b = rim[(i + 1) % rim.len()];
            for tri in [[Vec3::Y, b, a], [-Vec3::Y, a, b]] {
                let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize();
                vertices.extend(tri.map(|point| W3DVertex {
                    position: point.to_array(),
                    normal: normal.to_array(),
                    color: [1.; 4],
                    uv: [0.; 2],
                }));
            }
        }
        let material = W3DMaterial {
            name: UNIT_BEACON.to_owned(),
            diffuse_color: Vec3::ONE,
            emissive_color: Vec3::splat(0.12),
            ..Default::default()
        };
        Self::solid_model(UNIT_BEACON, "HOUSECOLORBeacon", vertices, (0..24).collect(), material)
    }

    fn solid_model(
        key: &str,
        mesh_name: &str,
        vertices: Vec<W3DVertex>,
        indices: Vec<u32>,
        material: W3DMaterial,
    ) -> W3DModel {
        let (min, max) = vertices.iter().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(min, max), vertex| {
                let point = Vec3::from(vertex.position);
                (min.min(point), max.max(point))
            },
        );
        let mesh = W3DMesh {
            name: mesh_name.to_owned(),
            container_name: String::new(),
            vertices,
            indices,
            material,
            transform: Mat4::IDENTITY,
            header: None,
            source_object_bounds: None,
            stage_texcoords: Vec::new(),
            passes: Vec::new(),
            per_pass_stage_texture_ids: Vec::new(),
            per_pass_stage_texture_names: Vec::new(),
            per_pass_vertex_material_ids: Vec::new(),
            per_pass_shader_ids: Vec::new(),
            per_pass_dcg_colors: Vec::new(),
            per_pass_dig_colors: Vec::new(),
            vertex_materials: Vec::new(),
            shaders: Vec::new(),
            vertex_influences: None,
            vertex_shade_indices: None,
            per_stage_face_texcoord_ids: Vec::new(),
            stage_uv_channels: Vec::new(),
            texture_library: Vec::new(),
            vertex_mappers: Vec::new(),
            vertices_in_render_space: true,
            has_explicit_vertex_colors: true,
            source_attributes: 0,
        };

        W3DModel {
            name: key.to_owned(),
            meshes: vec![mesh],
            materials: HashMap::new(),
            texture_names: Vec::new(),
            ww3d_mesh_models: HashMap::new(),
            bounding_box_min: min,
            bounding_box_max: max,
            hierarchy: None,
            hierarchies: Vec::new(),
            hlods: Vec::new(),
            hmodels: Vec::new(),
            emitters: Vec::new(),
            dazzles: Vec::new(),
            boxes: Vec::new(),
            rings: Vec::new(),
            spheres: Vec::new(),
            nulls: Vec::new(),
            collections: Vec::new(),
            aggregates: Vec::new(),
            dist_lods: Vec::new(),
            hlod_parse_failed: false,
            animations: Vec::new(),
        }
    }

    /// End frame - equivalent to C++ GraphicsSystem::EndFrame()
    pub fn end_frame(&self) {
        // Frame statistics logging would go here
    }

    /// Get rendering statistics
    pub fn get_statistics(&self) -> GraphicsStatistics {
        GraphicsStatistics {
            frame_count: self.frame_count,
            triangles_rendered: self.triangles_rendered,
            draw_calls: self.draw_calls,
            models_cached: self.loaded_models.len(),
            materials_cached: 0,
        }
    }

    /// Access the underlying wgpu device.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Clone the Arc-wrapped device for systems that need shared ownership.
    pub fn device_arc(&self) -> Arc<wgpu::Device> {
        Arc::clone(&self.device)
    }

    /// Access the wgpu queue.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Clone the Arc-wrapped queue for systems that need shared ownership.
    pub fn queue_arc(&self) -> Arc<wgpu::Queue> {
        Arc::clone(&self.queue)
    }

    /// Back buffer color format provided by the WW3D engine.
    pub fn color_format(&self) -> wgpu::TextureFormat {
        self.color_format
    }

    /// Depth format used by the swapchain if available.
    pub fn depth_format(&self) -> Option<wgpu::TextureFormat> {
        self.depth_format
    }
}

/// Graphics statistics - equivalent to C++ GraphicsSystem::Statistics
#[derive(Debug, Clone)]
pub struct GraphicsStatistics {
    pub frame_count: u64,
    pub triangles_rendered: u64,
    pub draw_calls: u64,
    pub models_cached: usize,
    pub materials_cached: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_beacon_faces_outward_and_takes_the_house_colour() {
        let model = GraphicsSystem::unit_beacon();
        assert_eq!((model.bounding_box_min, model.bounding_box_max), (-Vec3::ONE, Vec3::ONE));
        let mesh = &model.meshes[0];
        assert!(crate::graphics::render_item::mesh_uses_house_color_vertex_material(&mesh.name));
        assert_eq!(mesh.indices.len(), 24);
        for vertex in &mesh.vertices {
            assert!(Vec3::from(vertex.position).dot(Vec3::from(vertex.normal)) > 0.);
        }
    }

    #[test]
    fn test_fallback_cube_is_neutral_not_magenta() {
        let fallback = GraphicsSystem::create_fallback_cube_model();
        let material = &fallback.meshes[0].material;

        assert_eq!(material.diffuse_color, Vec3::new(0.58, 0.58, 0.58));
        assert_eq!(material.emissive_color, Vec3::ZERO);
    }

    #[test]
    fn test_fallback_model_name_marker_stays_stable() {
        assert!(GraphicsSystem::is_fallback_model("__fallback_cube__"));
        assert!(!GraphicsSystem::is_fallback_model("unit_tank"));
    }

    #[test]
    fn test_missing_retail_model_does_not_resolve_to_diagnostic_cube() {
        let fallback = Arc::new(GraphicsSystem::create_fallback_cube_model());
        let mut loaded_models = HashMap::new();
        loaded_models.insert("__fallback_cube__".to_string(), Arc::clone(&fallback));

        assert!(
            GraphicsSystem::lookup_model_or_explicit_fallback(&loaded_models, "unit_tank")
                .is_none(),
            "normal missing model lookups must not synthesize diagnostic cube geometry"
        );
        assert!(Arc::ptr_eq(
            &GraphicsSystem::lookup_model_or_explicit_fallback(&loaded_models, "__fallback_cube__")
                .expect("explicit fallback lookup should return the diagnostic cube"),
            &fallback
        ));
    }
}
