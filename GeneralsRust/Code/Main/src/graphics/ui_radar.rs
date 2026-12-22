//! One native UI draw's radar input and receiving receipt sink.
//! Camera/radar facts are immutable; draw admission borrows the receiving UI.
use super::radar_view::RadarCamera;
#[cfg(feature = "game_client")]
use game_client::{
    core::subsystems::InGameUISubsystem,
    gui::{
        w3d_gadget_draw::{RadarDrawContext, RadarViewCorners},
        window_manager::WindowManager,
    },
};
use game_engine::common::system::radar::{Coord3D, RadarPresentation, RadarSystem};
use std::sync::Arc;

#[derive(Clone)]
pub struct NativeRadarFrame {
    camera: RadarCamera,
    radar: Option<Arc<RadarPresentation>>,
}
impl NativeRadarFrame {
    #[cfg(feature = "game_client")]
    pub(crate) fn capture(
        camera: RadarCamera,
        owner: &RadarSystem,
        ui: Option<&InGameUISubsystem>,
    ) -> Self {
        let radar = ui
            .as_ref()
            .and_then(|ui| ui.radar_presentation())
            .filter(|radar| owner.owns_presentation(radar));
        Self { camera, radar }
    }
    #[cfg(feature = "game_client")]
    pub(crate) fn capture_with_owner(
        camera: RadarCamera,
        owner_identity: &Arc<()>,
        ui: Option<&InGameUISubsystem>,
    ) -> Self {
        let radar = ui
            .as_ref()
            .and_then(|ui| ui.radar_presentation())
            .filter(|radar| Arc::ptr_eq(owner_identity, radar.identity()));
        Self { camera, radar }
    }
    pub(crate) fn with_matrices(&self, view: glam::Mat4, projection: glam::Mat4) -> Self {
        Self {
            camera: self.camera.with_matrices(view, projection),
            ..self.clone()
        }
    }
    pub(crate) fn project_hint(&self, position: glam::Vec3) -> Option<glam::Vec2> {
        self.camera.project_world(position)
    }
    #[cfg(gpui_menu_native)]
    pub(crate) fn presentation(&self) -> Option<&RadarPresentation> {
        self.radar.as_deref()
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn view_box(&self) -> Option<RadarViewCorners> {
        let z_up = |v: glam::Vec3| Coord3D::new(v.x, v.z, v.y);
        self.camera.corners().map(|corners| RadarViewCorners {
            origin_world: z_up(corners[0]),
            corners: corners.map(z_up),
        })
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn admit(radar: &RadarPresentation, ui: Option<&mut InGameUISubsystem>) {
        if let Some(ui) = ui {
            for _ in 0..ui.admit_radar_draw(radar) {
                game_engine::common::system::radar::play_radar_event_chirp();
            }
        }
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn draw_windows(
        &self,
        windows: &mut WindowManager,
        draw: &mut game_client::gui::window_draw_context::WindowDrawContext<'_>,
        mut ui: Option<&mut InGameUISubsystem>,
    ) {
        let mut admit = |radar: &RadarPresentation| Self::admit(radar, ui.as_deref_mut());
        windows.draw_all_with_radar(
            &mut RadarDrawContext {
                radar: self.radar.as_deref(),
                view_box: self.view_box(),
                admit: &mut admit,
            },
            draw,
        );
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "ui_radar_tests.rs"]
mod tests;
