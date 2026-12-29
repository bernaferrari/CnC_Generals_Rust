//! Immutable camera observation for the native post-scene effect draw.
//! The session has already applied terrain/HAG, FX pitch and camera shake.
use game_client::display::shadow_pass::VisibleBox;
use game_client::effects::particle_renderer::ParticleUniforms;
use glam::{Mat4, Vec3};

#[derive(Clone)]
pub struct NativeParticleFrame {
    pub(super) use_heat: bool,
    pub(super) enhance_scene: bool,
    pub(super) scene: game_client::effects::particle_renderer::ParticleRenderFrame,
    pub(super) mirror: Option<game_client::effects::particle_renderer::ParticleRenderFrame>,
}

impl NativeParticleFrame {
    pub(crate) fn refresh_camera(
        &mut self,
        view: Mat4,
        projection: Mat4,
        position: Vec3,
        time: f32,
        min_height: f32,
    ) {
        if let Some(camera) = ParticleCamera::capture(view, projection, position, time, min_height)
        {
            self.scene.set_uniforms(camera.uniforms);
        }
    }

    pub(crate) fn use_gas(&mut self, light: game_client::effects::particle_renderer::GasLight) {
        self.scene.use_gas(light);
    }

    pub(crate) fn has_bursts(&self) -> bool {
        self.scene.has_bursts()
    }

    pub(crate) fn settle_gas(&mut self) {
        self.scene.settle_gas();
    }

    pub(crate) fn add_airborne_effects(
        &mut self,
        scene: &crate::presentation_frame::PresentationFrame,
        step: Option<&crate::presentation_frame::StepEffects>,
        tick: u32,
        replaced: &[(Vec3, u32)],
        blasts: &[game_client::effects::particle_renderer::GroundBlast],
        lag: f32,
        gentle: bool,
        pickup: impl Fn(Vec3) -> (f32, game_client::effects::particle_renderer::PickupSurface),
        undisturbed: impl Fn(Vec3) -> (f32, game_client::effects::particle_renderer::PickupSurface),
        transmission: impl Fn(Vec3, Vec3) -> f32,
    ) {
        self.scene.add_airborne_effects(
            self.mirror.as_mut(), step.map_or(&scene.effects.nuclear_bursts, |s| &s.bursts),
            step.map_or(&scene.effects.airborne, |s| &s.airborne).as_ref(), replaced, blasts, tick, lag,
            step.map_or(scene.world_env.terrain_motion, |s| s.motion).wind(), gentle, pickup, undisturbed, transmission,
        );
    }

    /// Environment effects can be present even without authored emitters.
    pub(crate) fn for_environment(
        view: Mat4, projection: Mat4, position: Vec3, time: f32, min_height: f32,
    ) -> Option<Self> {
        let camera = ParticleCamera::capture(view, projection, position, time, min_height)?;
        let scene = game_client::effects::particle_renderer::ParticleRenderFrame::prepare_owned(
            &[], &camera.uniforms, false, &mut |_, _| unreachable!("empty particle source"),
        );
        Some(Self { scene, mirror: None, use_heat: false, enhance_scene: true })
    }

    pub(crate) fn apply_impact_surfaces(
        &mut self,
        material: impl Fn(Vec3) -> (game_client::terrain::scorch_mesh::ImpactSurface, Option<f32>),
    ) {
        self.scene.apply_impact_contacts(&material);
        if let Some(mirror) = &mut self.mirror {
            mirror.apply_impact_contacts(material);
        }
    }

    pub(crate) fn add_surface_transport(
        &mut self,
        scene: &crate::presentation_frame::PresentationFrame,
        patches: &[generals_sim::environment::transport::Patch],
        attached: &[generals_sim::environment::landscape::AttachedFire],
        cells: &[(glam::Vec2, generals_sim::environment::landscape::Cell)],
    ) {
        if self.enhance_scene {
            self.scene.add_surface_transport(
                self.mirror.as_mut(),
                patches,
                attached,
                cells,
                |at| {
                    scene.fow_shell_bypass
                        || scene.visibility.fow_grid.state_at_world_xy(at.x, at.z)
                            == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE
                });
        }
    }

    pub(crate) fn apply_airflow(
        &mut self, air: &game_client::terrain::terrain_visual::SurfaceAirflow,
        clear: impl Fn(Vec3, Vec3) -> bool,
        thermal: impl Fn(Vec3) -> Option<generals_sim::environment::EnvSample>,
        sample: impl Fn(Vec3) -> Option<(f32, game_client::effects::particle_renderer::RotorSurface)>,
    ) {
        for frame in std::iter::once(&mut self.scene).chain(self.mirror.iter_mut()) {
            frame.apply_environment(air, &clear, &thermal);
        }
        self.scene.lift_surface_particles(self.mirror.as_mut(), air, clear, sample);
    }

    pub(crate) fn stir_gas(&mut self, air: &game_client::terrain::terrain_visual::SurfaceAirflow) {
        self.scene.stir_gas(air);
    }

    pub(crate) fn soften_surface_contacts(
        &mut self,
        sample: impl Fn(Vec3) -> game_client::effects::particle_manager::ParticleSurface,
        crossing: impl Fn(Vec3, Vec3) -> Option<game_client::effects::particle_manager::DeckHit>,
    ) {
        for frame in std::iter::once(&mut self.scene).chain(self.mirror.iter_mut()) {
            frame.shelter_plumes(&crossing);
            frame.soften_surface_contacts(&sample);
        }
    }

    /// Enhanced only: scale impact dust by the remembered ground, let rain
    /// settle dust and shorten smoke, and add collapse dust clouds and the
    /// material sprayed by sliding wheels and tracks. Original
    /// and gentle presentation leave the authored batches as they are and
    /// grow no cloud: the batch is added after the preference pass, so
    /// without this gate Classic would still show an Enhanced dust effect.
    pub(crate) fn apply_ground_memory(
        &mut self,
        sample: impl Fn(glam::Vec3) -> generals_sim::environment::EnvSample,
        rain: f32,
        collapses: &[game_client::effects::particle_renderer::CollapseDust],
        slides: &[game_client::effects::particle_renderer::SlideSpray],
    ) {
        if !self.enhance_scene {
            return;
        }
        for frame in std::iter::once(&mut self.scene).chain(self.mirror.iter_mut()) {
            frame.apply_ground_memory(&sample, rain);
        }
        self.scene.add_collapse_dust(self.mirror.as_mut(), collapses, &sample, rain);
        self.scene.add_slide_spray(self.mirror.as_mut(), slides, &sample, rain);
    }

    /// Enhanced only: sparks, flakes and clods a wreck throws as it strikes
    /// the ground. Original and gentle presentation show none.
    pub(crate) fn add_crash_breakup(
        &mut self,
        sources: &[game_client::effects::particle_renderer::CrashBreakup],
        sample: impl Fn(glam::Vec3) -> generals_sim::environment::EnvSample,
    ) {
        if !self.enhance_scene {
            return;
        }
        self.scene.add_crash_breakup(self.mirror.as_mut(), sources, sample);
    }

    /// Enhanced only: smoke follows energy and damage.
    pub(crate) fn hang_banks(&mut self, banks: &mut game_client::effects::particle_renderer::GasBanks, time: f32, wind: glam::Vec2) {
        self.scene.hang_banks(banks, time, wind);
    }

    pub(crate) fn weigh(
        &mut self,
        charges: &[game_client::effects::particle_renderer::Charge],
        hulls: &[game_client::effects::particle_renderer::SmokingHull],
        wakes: &[game_client::effects::particle_renderer::Wake],
        tick: u32,
        lag: f32,
        wind: glam::Vec2,
    ) {
        // The sprites of the great bombs are gone at every detail level, so
        // the clouds that stand for them must be there at every level too.
        self.scene.weigh_bursts(charges);
        if self.enhance_scene {
            self.scene.add_wakes(wakes, tick as f32 - lag, wind);
            self.scene.add_hull_smoke(hulls, tick, lag, wind);
        }
    }

    /// Enhanced only: work on everything that is being built.
    pub(crate) fn add_worksites(
        &mut self,
        sites: &[game_client::effects::particle_renderer::Worksite],
        time: f32, wind: glam::Vec2,
        ground: impl Fn(glam::Vec3) -> game_client::effects::particle_renderer::PickupSurface,
    ) {
        if self.enhance_scene { self.scene.add_worksites(sites, time, wind, ground); }
    }

    /// Enhanced only: pulses, burning ground and fire whirls.
    pub(crate) fn add_zones(
        &mut self,
        zones: &[game_client::effects::particle_renderer::Zone],
        time: f32, wind: glam::Vec2, floor: impl Fn(glam::Vec3) -> f32,
    ) {
        if self.enhance_scene { self.scene.add_zones(zones, time, wind, floor); }
    }

    /// Enhanced only: burning fuel, poison and water from a nozzle.
    pub(crate) fn add_spouts(&mut self, spouts: &[game_client::effects::particle_renderer::Spout], time: f32) {
        if self.enhance_scene { self.scene.add_spouts(spouts, time); }
    }

    /// Enhanced only: beams from orbit.
    pub(crate) fn add_sky_beams(
        &mut self,
        beams: &[game_client::effects::particle_renderer::SkyBeam],
        time: f32, wind: glam::Vec2,
        ground: impl Fn(glam::Vec3) -> game_client::effects::particle_renderer::PickupSurface,
    ) {
        if self.enhance_scene { self.scene.add_sky_beams(beams, time, wind, ground); }
    }

    /// Enhanced only: every bullet from its flash to its dust.
    pub(crate) fn add_gunfire(
        &mut self,
        rounds: &[game_client::effects::particle_renderer::GunRound],
        motors: &[game_client::effects::particle_renderer::Motor],
        time: f32,
        sample: impl Fn(glam::Vec3) -> generals_sim::environment::EnvSample,
    ) {
        if self.enhance_scene {
            self.scene.add_gunfire(self.mirror.as_mut(), rounds, motors, time, sample);
        }
    }

    pub(crate) fn apply_sprite_preferences(&mut self, original: bool, gentle: bool) {
        self.enhance_scene = !original && !gentle;
        self.scene.apply_sprite_preferences(original, gentle);
        if let Some(mirror) = &mut self.mirror {
            mirror.apply_sprite_preferences(original, gentle);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ParticleCamera {
    pub(super) uniforms: ParticleUniforms,
    pub(super) visible: VisibleBox,
}

impl ParticleCamera {
    /// Effects draw in full-attachment passes, while opaque geometry uses the
    /// tactical viewport. Map NDC into that rectangle without changing Z or W.
    pub(super) fn attachment_projection(
        projection: Mat4,
        min: glam::Vec2,
        max: glam::Vec2,
    ) -> Mat4 {
        let extent = max - min;
        let offset = min + max - glam::Vec2::ONE;
        let mut clip = Mat4::from_scale(Vec3::new(extent.x, extent.y, 1.0));
        clip.w_axis.x = offset.x;
        clip.w_axis.y = -offset.y;
        clip * projection
    }

    pub(super) fn sea_mirror(
        view: Mat4,
        projection: Mat4,
        position: Vec3,
        time: f32,
        level: f32,
    ) -> Option<Self> {
        let (reflection, flip) = ww3d_renderer_3d::Renderer::sea_mirror_transforms(level);
        // The virtual eye looks up through the ground. Clipping its far
        // corners at terrain height would remove the reflected sky volume.
        let mut camera = Self::capture(
            view * reflection,
            flip * projection,
            reflection.transform_point3(position),
            time,
            f32::MIN,
        )?;
        camera.uniforms.screen_size =
            [game_client::terrain::w3d_overlay_mesh::SEA_REFLECTION_SIZE as f32; 2];
        Some(camera)
    }

    /// Convert legacy Z-up positions into the receiving native Y-up view.
    /// C++ W3DParticleSys::doParticles uses rinfo.Camera, including its frustum;
    /// BaseHeightMap::getMaximumVisibleBox clips its four depth edges to terrain.
    pub(super) fn capture(
        view: Mat4,
        projection: Mat4,
        camera_position: Vec3,
        time: f32,
        min_height: f32,
    ) -> Option<Self> {
        let axis = super::terrain_to_main_axis_matrix();
        let particle_view = view * axis;
        if !camera_position.is_finite() {
            return None;
        }
        let visible = game_client::display::shadow_pass::clipped_visible_box_z_up(
            particle_view,
            projection,
            min_height,
        )?;
        let camera = axis.transform_point3(camera_position);
        Some(Self {
            uniforms: ParticleUniforms {
                view_matrix: particle_view.to_cols_array_2d(),
                projection_matrix: projection.to_cols_array_2d(),
                camera_position: camera.to_array(),
                time,
                source_z_up: 1,
                ..ParticleUniforms::default()
            },
            visible,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_attachment_matches_offset_tactical_view_and_keeps_depth() {
        use glam::{Vec2, Vec4};
        let proj = Mat4::perspective_rh(0.8, 1.6, 10., 12000.);
        assert_eq!(ParticleCamera::attachment_projection(proj, Vec2::ZERO, Vec2::ONE), proj);
        let min = Vec2::new(0.1, 0.05);
        let max = Vec2::new(0.9, 0.75);
        let adjusted = ParticleCamera::attachment_projection(proj, min, max);
        for z in [-32., -450., -6000.] {
            let point = Vec4::new(7., -5., z, 1.);
            let pixel = |p: Vec4| Vec2::new(1. + p.x / p.w, 1. - p.y / p.w) * 0.5;
            let original = proj * point;
            let mapped = adjusted * point;
            assert_eq!((original.z, original.w), (mapped.z, mapped.w));
            assert!(pixel(mapped).abs_diff_eq(min + pixel(original) * (max - min), 1e-6));
        }
    }

    #[test]
    fn sea_particle_camera_reflects_above_water_and_applies_clip_flip() {
        let eye = Vec3::new(120., 475., -240.);
        let target = Vec3::new(170., 85., 130.);
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let projection = Mat4::perspective_rh(0.8, 1.6, 10., 12_000.);
        let camera = ParticleCamera::sea_mirror(view, projection, eye, 7., 85.).unwrap();
        assert_eq!(camera.uniforms.camera_position, [120., -240., -305.]);
        assert_eq!(camera.uniforms.screen_size, [256.; 2]);
        assert!(camera.visible.center[2] + camera.visible.extent[2] > 155.);
        let actual = Mat4::from_cols_array_2d(&camera.uniforms.projection_matrix)
            * Mat4::from_cols_array_2d(&camera.uniforms.view_matrix)
            * Vec3::new(170., 130., 155.).extend(1.);
        let mut expected = projection * view * Vec3::new(170., 15., 130.).extend(1.);
        expected.y *= -1.;
        assert!(actual.abs_diff_eq(expected, 0.001));
    }

    #[test]
    fn collapse_dust_is_bounded_by_sprite_preferences() {
        use game_client::effects::particle_renderer::CollapseDust;
        let frame = |original: bool, gentle: bool| {
            let mut camera = NativeParticleFrame::for_environment(
                Mat4::look_at_rh(Vec3::new(0., -90., 60.), Vec3::ZERO, Vec3::Z),
                Mat4::perspective_rh(0.8, 1.6, 10., 12_000.),
                Vec3::ZERO,
                1.,
                0.,
            )
            .expect("a camera over open ground");
            camera.apply_sprite_preferences(original, gentle);
            camera.apply_ground_memory(
                |_| generals_sim::environment::EnvSample::default(),
                0.,
                &[CollapseDust {
                    center: glam::Vec2::ZERO,
                    ground: 0.,
                    radius: 20.,
                    age: 1.,
                    seed: 3,
                    height: 30.,
                    depth: 8.,
                    opening: glam::Vec2::ZERO,
                }],
                &[],
            );
            // The empty downwash frame has no soft-depth particles; a grown
            // alpha-plume collapse cloud reports them for the render pass.
            camera.scene.needs_soft_depth()
        };
        assert!(frame(false, false), "full Enhanced grows the collapse cloud");
        assert!(!frame(true, false), "original presentation grows no Enhanced cloud");
        assert!(!frame(false, true), "gentle presentation grows no cloud either");
    }

    fn observation(eye: Vec3, target: Vec3, ground: f32) -> ParticleCamera {
        ParticleCamera::capture(
            Mat4::look_at_rh(eye, target, Vec3::Y),
            Mat4::perspective_rh(0.8, 1.6, 10., 12_000.),
            eye,
            7.,
            ground,
        )
        .unwrap()
    }

    #[test]
    fn legacy_particles_project_through_the_exact_receiving_camera() {
        let eye = Vec3::new(120., 475., -240.);
        let target = Vec3::new(170., 85., 130.);
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let projection = Mat4::perspective_rh(0.8, 1.6, 10., 12_000.);
        let captured = observation(eye, target, 85.);
        let particle_view = Mat4::from_cols_array_2d(&captured.uniforms.view_matrix);
        let axis = super::super::terrain_to_main_axis_matrix();
        for point in [
            target,
            Vec3::new(-50., 110., 30.),
            eye + Vec3::new(20., -70., 60.),
        ] {
            let legacy = axis.transform_point3(point);
            let expected = projection * view * point.extend(1.);
            let actual = projection * particle_view * legacy.extend(1.);
            assert!(
                actual.abs_diff_eq(expected, 0.001),
                "{actual:?} != {expected:?}"
            );
        }
        assert_eq!(captured.uniforms.camera_position, [120., -240., 475.]);
        assert_eq!(captured.uniforms.source_z_up, 1);
        // The axis reflection is intentional. Billboard axes remain orthonormal
        // and map to camera X/Y; the particle pipeline disables backface culling.
        let inverse = particle_view.inverse();
        assert!(
            particle_view
                .transform_vector3(inverse.x_axis.truncate())
                .abs_diff_eq(Vec3::X, 1e-5)
        );
        assert!(
            particle_view
                .transform_vector3(inverse.y_axis.truncate())
                .abs_diff_eq(Vec3::Y, 1e-5)
        );
    }

    #[test]
    fn captured_particle_camera_survives_peer_changes_and_keeps_terrain_plane() {
        let a = observation(
            Vec3::new(120., 475., -240.),
            Vec3::new(170., 85., 130.),
            85.,
        );
        let before = (a.uniforms, a.visible);
        let peer = observation(
            Vec3::new(-1500., 800., 1400.),
            Vec3::new(-1600., 210., 1000.),
            210.,
        );
        assert_ne!(a.uniforms.view_matrix, peer.uniforms.view_matrix);
        assert_ne!(a.visible.center, peer.visible.center);
        assert_eq!(a.uniforms, before.0);
        assert_eq!(a.visible.center, before.1.center);
        assert_eq!(a.visible.extent, before.1.extent);
        let minimum_z = a.visible.center[2] - a.visible.extent[2];
        assert!((minimum_z - 85.).abs() < 0.01, "{minimum_z}");
        assert_eq!(a.uniforms.time, 7.);
    }

    #[test]
    fn receiving_session_hag_fx_and_encoded_restore_feed_the_same_draw_observation() {
        use crate::presentation_frame::{SessionView, camera::continuation::SessionCameraState};
        fn capture(view: &SessionView) -> ParticleCamera {
            ParticleCamera::capture(
                view.camera.view_matrix,
                view.camera.projection_matrix,
                view.camera.camera_position,
                9.,
                85.,
            )
            .unwrap()
        }
        let mut view = SessionView::default();
        view.target = Vec3::new(170., 85., 130.);
        view.camera
            .native_camera
            .initialize_map(85., 390., 37.5, 0.);
        view.camera.projection_matrix = Mat4::perspective_rh(0.8, 1.6, 10., 12_000.);
        view.camera.camera_zoom = 0.9;
        view.camera.camera_fx_pitch = 0.7;
        view.camera.camera_shake_rotation = Vec3::new(0.02, -0.03, 0.01);
        view.commit_orbit_pose();
        let before = capture(&view);
        let saved_view = view.capture();
        let saved_camera =
            serde_json::to_string(&SessionCameraState::capture(&view.camera)).unwrap();
        let mut peer = SessionView::default();
        peer.target = Vec3::new(-300., 40., 500.);
        peer.camera
            .native_camera
            .initialize_map(40., 800., 45., 15.);
        peer.commit_orbit_pose();
        assert_ne!(
            capture(&peer).uniforms.view_matrix,
            before.uniforms.view_matrix
        );
        peer = SessionView::default();
        assert_ne!(
            capture(&peer).uniforms.view_matrix,
            before.uniforms.view_matrix
        );
        let mut restored = SessionView::default();
        restored.admit(saved_view).unwrap();
        serde_json::from_str::<SessionCameraState>(&saved_camera)
            .unwrap()
            .admit(&mut restored.camera);
        let after = capture(&restored);
        assert_eq!(after.uniforms, before.uniforms);
        assert_eq!(after.visible.center, before.visible.center);
        assert_eq!(after.visible.extent, before.visible.extent);
        let unchanged =
            serde_json::to_string(&SessionCameraState::capture(&restored.camera)).unwrap();
        for _ in 0..120 {
            assert_eq!(capture(&restored).uniforms, after.uniforms);
        }
        assert_eq!(
            serde_json::to_string(&SessionCameraState::capture(&restored.camera)).unwrap(),
            unchanged
        );
    }

    #[test]
    fn singular_particle_camera_is_rejected_without_an_ambient_fallback() {
        assert!(ParticleCamera::capture(Mat4::ZERO, Mat4::IDENTITY, Vec3::ZERO, 0., 0.).is_none());
    }
}
