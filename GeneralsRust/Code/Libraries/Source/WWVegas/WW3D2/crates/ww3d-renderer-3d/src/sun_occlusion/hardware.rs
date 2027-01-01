//! Opt-in Enhanced shadows on an already ray-query-enabled native device.
use super::{
    SunOcclusion, SunOcclusionFrame, SunShadowMask, acceleration::SunAcceleration,
    receiver::ReceiverPass,
};

const QUERY: &str = include_str!("hardware.wgsl");

struct RayShadows {
    acceleration: SunAcceleration,
    receivers: ReceiverPass,
}

impl crate::Renderer {
    /// Install rigid sun rays for Enhanced views. Returns false and preserves
    /// the current provider if the host did not enable the required features
    /// and limits. Use `set_sun_occlusion(None)` to return to stencil.
    #[must_use]
    pub fn try_enable_ray_shadows(&mut self) -> bool {
        let device = self.gpu_device().wgpu_device();
        if !ReceiverPass::supported(&device.limits()) {
            return false;
        }
        let Some(acceleration) = SunAcceleration::new(device) else {
            return false;
        };
        let receivers = ReceiverPass::new(device, QUERY);
        self.set_sun_occlusion(Some(Box::new(RayShadows {
            acceleration,
            receivers,
        })));
        true
    }
}

impl SunOcclusion for RayShadows {
    fn record(
        &mut self,
        frame: SunOcclusionFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<&SunShadowMask> {
        let (scene, toward_sun) = self.acceleration.prepare(&frame, encoder)?;
        Some(self.receivers.record(
            &frame,
            encoder,
            toward_sun,
            wgpu::BindingResource::AccelerationStructure(scene),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decline_devices_without_full_attachment_compute() {
        let mut limits = wgpu::Limits::default();
        assert!(ReceiverPass::supported(&limits));
        limits.max_compute_workgroups_per_dimension =
            limits.max_texture_dimension_2d.div_ceil(8) - 1;
        assert!(!ReceiverPass::supported(&limits));
        assert!(!ReceiverPass::supported(
            &wgpu::Limits::downlevel_webgl2_defaults()
        ));
    }

    #[test]
    fn assembled_shader_requires_only_ray_query_over_baseline() {
        use naga::valid::{Capabilities, ValidationFlags, Validator};
        let source = super::super::receiver::shader_source(QUERY);
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|err| panic!("{}", err.emit_to_string(&source)));
        let validate = |caps| Validator::new(ValidationFlags::all(), caps).validate(&module);
        assert!(validate(Capabilities::default()).is_err());
        validate(Capabilities::default() | Capabilities::RAY_QUERY).unwrap();
    }
}
