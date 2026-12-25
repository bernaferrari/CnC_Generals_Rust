use super::*;
use ww3d_assets::assets::RenderObj as _;

/// Adapter that wraps a `ww3d_assets::RenderObj` as a `ww3d_core::RenderObject`.
#[derive(Debug)]
pub(super) struct WrapRenderObj {
    pub(super) inner: Box<dyn ww3d_assets::assets::RenderObj>,
    /// The class registry is the only authoritative class source currently
    /// available at this boundary.  Keep it optional so ghost capture can
    /// reject an asset whose source metadata was not registered.
    pub(super) class_id: Option<ww3d_core::RenderObjClassId>,
}

impl RenderObject for WrapRenderObj {
    fn class_id(&self) -> ww3d_core::RenderObjClassId {
        // Preserve the renderer's legacy fallback for ordinary draw calls.
        // Exact ghost capture calls `materialize_exact_ghost_snapshot`, which
        // requires the optional registry value and never reaches this branch.
        self.class_id.unwrap_or(ww3d_core::RenderObjClassId::Mesh)
    }

    fn name(&self) -> &str {
        self.inner.get_name()
    }

    fn set_name(&mut self, name: String) {
        self.inner.set_name(&name);
    }

    fn clone_object(&self) -> Box<dyn RenderObject> {
        Box::new(WrapRenderObj {
            inner: self.inner.clone_box(),
            class_id: self.class_id,
        })
    }

    fn render(&mut self, _info: &RenderInfo) -> ww3d_core::errors::W3DResult<()> {
        self.inner.render();
        Ok(())
    }

    fn get_obj_space_bounding_sphere(&self) -> BoundingSphere {
        self.inner
            .get_obj_space_bounding_sphere()
            .map(|(center, radius)| BoundingSphere::new(center, radius))
            .unwrap_or(BoundingSphere::zero())
    }

    fn get_obj_space_bounding_box(&self) -> AABox {
        self.inner
            .get_obj_space_bounding_box()
            .map(|(min, max)| AABox { min, max })
            .unwrap_or(AABox {
                min: glam::Vec3::ZERO,
                max: glam::Vec3::ZERO,
            })
    }

    fn get_transform(&self) -> ww3d_core::glam::Mat4 {
        *self.inner.get_transform()
    }

    fn set_transform(&mut self, transform: ww3d_core::glam::Mat4) {
        self.inner.set_transform(transform);
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

