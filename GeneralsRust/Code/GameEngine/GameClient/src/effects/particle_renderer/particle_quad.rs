//! Coordinate-aware expansion of the particle vertex shader's quad.
use super::{Mat4, ParticleUniforms, ParticleVertex};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_particle_shader_accepts_both_coordinate_domains() {
        crate::test_support::ensure_ambient_host();
        let source = concat!(
            include_str!("../../shaders/surface_lights.wgsl"),
            include_str!("../shaders/particle_view.wgsl"), "\n",
            include_str!("../shaders/particle_vertex.wgsl"),
        );
        for shader in [
            source,
            include_str!("../shaders/decal.wgsl"),
            include_str!("../shaders/particle_heat_haze.wgsl"),
        ] {
            let module = naga::front::wgsl::parse_str(shader).expect("live effect shader");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("valid live effect shader");
        }
        assert!(source.contains("if uniforms.source_z_up != 0u"));
        assert!(source.contains("up = vec3<f32>(0.0, 1.0, 0.0)"));
        assert!(source.contains("up = vec3<f32>(0.0, 0.0, 1.0)"));
        assert_eq!(std::mem::size_of::<ParticleUniforms>(), 160);
    }
}
