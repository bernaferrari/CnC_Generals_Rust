//! One borrowed native UI overlay, submitted after the scene on the same frame.
#[cfg(feature = "game_client")]
use game_client::core::game_client::NativeDisplayOverlay;
#[cfg(feature = "game_client")]
use game_client::gui::{ui_renderer::UIRenderer, ui_state::UiOwner};
use ww3d_renderer_3d::RendererResult;

pub(crate) type NativeUiOverlay<'a> = dyn FnMut(
        &mut ww3d_engine::RenderFrame,
        Option<&super::ui_radar::NativeRadarFrame>,
    ) -> RendererResult<()>
    + 'a;

/// This receiver cannot outlive the driving GameClient's renderer loan.
#[cfg(feature = "game_client")]
pub(crate) struct NativeUiDraw<'a> {
    #[cfg(gpui_menu_native)]
    surface: Option<&'a mut crate::cnc_game_engine::gpui_menu_host::surface::Surface>,
    renderer: &'a mut UIRenderer,
    ui: &'a UiOwner,
    mouse: Option<&'a mut game_client::input::Mouse>,
    hints: Vec<game_client::gui::command_hints::CommandHint>,
    client_frame: u32,
    overlay: NativeDisplayOverlay<'a>,
    windowed: bool,
    caption_scale: Option<f32>,
}
#[cfg(feature = "game_client")]
impl<'a> NativeUiDraw<'a> {
    pub(crate) fn for_scene(
        parts: game_client::core::game_client::NativeUiParts<'a>,
        windowed: bool,
        text_scale: f32,
        caption_scale: Option<f32>,
    ) -> Self {
        parts.renderer.set_construction_text_scale(text_scale);
        Self {
            #[cfg(gpui_menu_native)]
            surface: None,
            renderer: parts.renderer,
            ui: parts.windows,
            mouse: parts.mouse,
            hints: parts.hints,
            client_frame: parts.frame,
            overlay: parts.overlay,
            windowed,
            caption_scale,
        }
    }

    #[cfg(gpui_menu_native)]
    pub(crate) fn with_gpui_surface(
        mut self,
        surface: &'a mut crate::cnc_game_engine::gpui_menu_host::surface::Surface,
    ) -> Self {
        self.surface = Some(surface);
        self
    }
    pub(crate) fn flush(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        radar: Option<&super::ui_radar::NativeRadarFrame>,
    ) -> RendererResult<()> {
        self.renderer.begin_presentation_overlay_frame();
        let mut cleanup = UiFrameCleanup::new(&mut *self.renderer);
        let renderer = &mut *cleanup.renderer;
        let (width, height) = renderer.screen_size();
        if width > 0 && height > 0 {
            self.ui.update(|ui| ui.set_screen_size(width as i32, height as i32));
        }
        let target_size = frame.size();
        // The scene, world labels and selection geometry are already queued.
        #[cfg(gpui_menu_native)]
        if let Some(surface) = self.surface.as_mut() {
            renderer.begin_window_projection();
            surface.prepare();
        }
        // W3DInGameUI.cpp:388-391: issued-order hints are drawn first.
        if let Some(camera) = radar {
            for hint in &self.hints {
                let elapsed = self.client_frame.wrapping_sub(hint.creation_frame);
                if elapsed > 40 {
                    continue;
                }
                let Some(center) = camera.project_hint(hint.position) else {
                    continue;
                };
                let t = elapsed as f32 / 40.0;
                let (rgb, base) = match hint.kind {
                    game_client::gui::command_hints::CommandHintKind::Attack => {
                        ([1.0, 0.25, 0.2], 15.0)
                    }
                    _ => ([0.2, 1.0, 0.2], 19.0),
                };
                let color = [rgb[0], rgb[1], rgb[2], 0.15 + 0.75 * (1.0 - t)];
                let radius = 3.0 + base * (1.0 - 0.6 * t);
                for index in 0..16 {
                    let a = index as f32 * std::f32::consts::TAU / 16.0;
                    let b = (index + 1) as f32 * std::f32::consts::TAU / 16.0;
                    renderer.draw_line(
                        center + glam::Vec2::new(a.cos(), a.sin()) * radius,
                        center + glam::Vec2::new(b.cos(), b.sin()) * radius,
                        2.0,
                        color,
                        0.0,
                    );
                }
                renderer.draw_rect(
                    game_client::gui::ui_renderer::UIRect::new(
                        center.x - 1.5,
                        center.y - 1.5,
                        3.0,
                        3.0,
                    ),
                    color,
                    0.0,
                );
            }
        }
        // W3DMouse.cpp:565-567: draw the receiving mouse tooltip last.
        if let Some(mouse) = self.mouse.as_deref_mut() {
            if !game_client::gui::ui_globals::cursor_tooltip_already_submitted_from_mouse(mouse) {
                game_client::gui::ui_globals::tick_cursor_tooltip_from_mouse(mouse);
            }
            game_client::gui::ui_globals::submit_cursor_tooltip_from_mouse(renderer, mouse);
        }
        self.overlay.draw_with_caption_scale(renderer, self.windowed, self.caption_scale);
        #[cfg(gpui_menu_native)]
        if let Some(surface) = self.surface.as_mut() {
            surface.collect(renderer);
        }
        if renderer.queued_draw_command_count() > 0 {
            let color = frame.color_view_arc();
            frame.note_render_pass();
            let mut pass = frame
                .encoder()
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("receiving native UI overlay"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: color.as_ref(),
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            renderer
                .render_with_target_size(&mut pass, target_size)
                .map_err(|error| ww3d_renderer_3d::Error::GenericError(error.to_string()))?;
        }
        renderer.end_frame();
        cleanup.disarm();
        Ok(())
    }
}

trait UiFrameLifecycle {
    fn is_frame_open(&self) -> bool;
    fn end_frame(&mut self);
}
#[cfg(feature = "game_client")]
impl UiFrameLifecycle for UIRenderer {
    fn is_frame_open(&self) -> bool {
        UIRenderer::is_frame_open(self)
    }
    fn end_frame(&mut self) {
        UIRenderer::end_frame(self);
    }
}
/// Ordinary exclusive cleanup: unwind never reacquires a lock or selects a peer.
struct UiFrameCleanup<'a, T: UiFrameLifecycle> {
    renderer: &'a mut T,
    armed: bool,
}
impl<'a, T: UiFrameLifecycle> UiFrameCleanup<'a, T> {
    fn new(renderer: &'a mut T) -> Self {
        Self {
            renderer,
            armed: true,
        }
    }
    fn disarm(&mut self) {
        self.armed = false;
    }
}
impl<T: UiFrameLifecycle> Drop for UiFrameCleanup<'_, T> {
    fn drop(&mut self) {
        if self.armed && self.renderer.is_frame_open() {
            self.renderer.end_frame();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct TestFrame {
        open: bool,
        ends: usize,
    }
    impl UiFrameLifecycle for TestFrame {
        fn is_frame_open(&self) -> bool {
            self.open
        }
        fn end_frame(&mut self) {
            self.open = false;
            self.ends += 1;
        }
    }
    #[test]
    fn unfinished_frame_is_discarded_on_callback_unwind() {
        let mut frame = TestFrame {
            open: true,
            ends: 0,
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _cleanup = UiFrameCleanup::new(&mut frame);
            panic!("draw unwind");
        }));
        assert!(result.is_err());
        assert!(!frame.open);
        assert_eq!(frame.ends, 1);
    }
}
