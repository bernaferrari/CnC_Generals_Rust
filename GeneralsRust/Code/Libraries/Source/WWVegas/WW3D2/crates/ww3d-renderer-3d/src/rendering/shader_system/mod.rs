pub mod shader;

pub use shader::*;

pub(crate) const OPAQUE_MESH_SOURCE: &str = concat!(
    include_str!("opaque.wgsl"),
    include_str!("surface_lighting.wgsl"),
);

pub(crate) const ALPHA_MESH_SOURCE: &str = concat!(
    include_str!("alpha.wgsl"),
    include_str!("surface_lighting.wgsl"),
);

pub(crate) const SKINNED_MESH_SOURCE: &str = concat!(
    include_str!("skinned.wgsl"),
    include_str!("surface_lighting.wgsl"),
);
