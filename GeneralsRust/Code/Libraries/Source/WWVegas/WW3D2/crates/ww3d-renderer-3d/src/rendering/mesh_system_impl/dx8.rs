#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;

/// Polygon renderer class - manages GPU rendering for mesh polygons
#[derive(Debug)]
pub struct DX8PolygonRendererClass {
    pub vertex_buffer: Option<wgpu::Buffer>,
    pub index_buffer: Option<wgpu::Buffer>,
    pub vertex_count: u32,
    pub index_count: u32,
    pub primitive_type: wgpu::PrimitiveTopology,
    pub texture_category: Option<Arc<DX8TextureCategoryClass>>,
    pub material_pass: Option<Arc<MaterialPassClass>>,
    pub shader: ShaderClass,
    pub vertex_material: Option<Arc<VertexMaterialClass>>,
    /// C++ `sorting ? BUFFER_TYPE_DYNAMIC_SORTING : BUFFER_TYPE_DYNAMIC_DX8` (3 or 2).
    pub dynamic_buffer_type: u32,
}

impl Default for DX8PolygonRendererClass {
    fn default() -> Self {
        Self::new()
    }
}

impl DX8PolygonRendererClass {
    pub fn new() -> Self {
        Self {
            vertex_buffer: None,
            index_buffer: None,
            vertex_count: 0,
            index_count: 0,
            primitive_type: wgpu::PrimitiveTopology::TriangleList,
            texture_category: None,
            material_pass: None,
            shader: ShaderClass::default(),
            vertex_material: None,
            dynamic_buffer_type: 2,
        }
    }

    pub fn get_texture_category(&self) -> Option<&Arc<DX8TextureCategoryClass>> {
        self.texture_category.as_ref()
    }
}

/// Texture category for organizing rendering by texture/shader combinations
#[derive(Debug)]
pub struct DX8TextureCategoryClass {
    pub pass: u32,
    pub textures: Vec<Option<Arc<TextureClass>>>,
    pub shader: ShaderClass,
    pub material: Option<Arc<VertexMaterialClass>>,
    pub polygon_renderers: Vec<Arc<DX8PolygonRendererClass>>,
    // Native static-sort owners share meshes across threads, so the task queue
    // stays synchronized. Browser meshes retain their GPU handles' auto traits;
    // a mutex alone does not make those handles Send or Sync.
    pub(super) render_tasks: Mutex<Vec<MeshRenderTask>>,
}

impl DX8TextureCategoryClass {
    pub fn new(
        textures: Vec<Option<Arc<TextureClass>>>,
        shader: ShaderClass,
        material: Option<Arc<VertexMaterialClass>>,
        pass: u32,
    ) -> Self {
        Self {
            pass,
            textures,
            shader,
            material,
            polygon_renderers: Vec::new(),
            render_tasks: Mutex::new(Vec::new()),
        }
    }

    /// C++ TextureCategoryClass::Add_Render_Task from a shared category (`&self`).
    pub fn enqueue_render_task(
        &self,
        polygon_renderer: Arc<DX8PolygonRendererClass>,
        mesh: Arc<MeshClass>,
    ) {
        if let Ok(mut guard) = self.render_tasks.lock() {
            guard.push(MeshRenderTask {
                polygon_renderer,
                mesh,
            });
        }
    }

}

/// Render task for mesh rendering
#[derive(Debug, Clone)]
pub struct MeshRenderTask {
    pub polygon_renderer: Arc<DX8PolygonRendererClass>,
    pub mesh: Arc<MeshClass>,
}

/// FVF (Flexible Vertex Format) category container
#[derive(Debug)]
pub struct DX8FVFCategoryContainer {
    pub texture_categories: HashMap<(u32, String), Arc<DX8TextureCategoryClass>>,
    /// C++ `DX8FVFCategoryContainer::Is_Sorting`.
    sorting: bool,
}

impl Default for DX8FVFCategoryContainer {
    fn default() -> Self {
        Self::new()
    }
}

impl DX8FVFCategoryContainer {
    pub fn new() -> Self {
        Self {
            texture_categories: HashMap::new(),
            sorting: false,
        }
    }

    /// `dx8renderer.cpp` Register_Mesh_Type: SORT, sorting enabled, and sort level none.
    pub fn sorting_for_mesh(
        r3d: &crate::process_state::Renderer3dState,
        flags: u32,
        sort_level: u32,
    ) -> bool {
        (flags & MeshGeometryClass::SORT as u32) != 0
            && StaticSortManager::is_sorting_enabled(r3d)
            && sort_level == SORT_LEVEL_NONE
    }

    pub fn with_sorting(sorting: bool) -> Self {
        Self {
            texture_categories: HashMap::new(),
            sorting,
        }
    }

    pub fn is_sorting(&self) -> bool {
        self.sorting
    }

    /// `3` dynamic sorting, `2` dynamic DX8. Passed into the dynamic VB the way skin `Render` does.
    pub fn dynamic_buffer_type(&self) -> u32 {
        if self.sorting { 3 } else { 2 }
    }

}
