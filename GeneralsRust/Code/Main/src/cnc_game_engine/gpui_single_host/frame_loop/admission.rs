//! Advance startup and save/map admission before the next simulation tick.
use super::*;

impl GeneralsGpuiHostView {
    pub(super) fn advance_startup(&mut self, cx: &mut Context<Self>) -> FrameStep {
        // Advance background startup loading while keeping the window responsive.
        if let Some(engine) = self.engine.as_mut()
            && matches!(
                engine.startup.load_state,
                StartupLoadState::InProgress { .. }
            )
        {
            if engine.control.game_client.host_startup_notice_active() {
                cx.notify();
                return Break(Wait);
            }
            if let Err(err) = engine.update_startup_loading() {
                error!("GPUI single-host startup loading error: {err:#}");
                return Break(Failed(format!("{err:#}")));
            }
            cx.notify();
            return Break(Wait);
        }
        Continue(())
    }

    pub(super) fn advance_restore(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FrameStep<bool> {
        // The chosen file is fixed by the original handler, including Ctrl+L.
        // Let GPUI present its preview before entering synchronous map admission.
        let Some(engine) = self.engine.as_mut() else {
            return Continue(false);
        };
        let Some(restore) = engine
            .application
            .gpui_menu
            .as_mut()
            .and_then(|host| host.restore.as_mut())
        else {
            return Continue(false);
        };
        self.menu_events.try_iter().for_each(drop);
        if !restore.waiting() {
            return Continue(true);
        }
        let Some(slot) = restore.begin(Instant::now()) else {
            cx.notify();
            return Break(Wait);
        };
        let popup = restore.popup_confirmation;
        let result = engine.load_game_from_ui(&slot);
        // Time spent decoding a save is not elapsed simulation time.
        self.last_frame_start = None;
        self.budget_monitor.reset();
        if let Some(eligible) = popup {
            engine.finish_popup_restore(&slot, eligible, result.clone());
        }
        if let Err(error) = &result {
            error!("GPUI restore failed: {error}");
            if engine.transition.current_state == crate::cnc_game_engine::GameState::Exiting {
                return Break(Failed(error.clone()));
            }
        }
        cx.notify();
        if let Some(host) = engine.application.gpui_menu.as_mut() {
            if result.is_ok() && host.restore.as_ref().is_some_and(|r| r.accepted()) {
                // Publish the admitted roster before the first new world frame.
                return Break(Wait);
            }
            // Rejection or a campaign checkpoint that queued a fresh start.
            if let Some(restore) = host.restore.take() {
                restore.retire(window);
            }
        }
        // This frame still belongs to the restore even if it just retired.
        Continue(true)
    }

    pub(super) fn admit_map_or_menu(
        &mut self,
        restoring: bool,
        cx: &mut Context<Self>,
    ) -> FrameStep {
        // Let GPUI resolve the image paths requested by the first paint.
        // Bound this wait even when AppKit stops painting a hidden window.
        if let Some(queued) = self.deployment_paint {
            if queued.elapsed() < Duration::from_millis(80) {
                cx.notify();
                return Break(Wait);
            }
            self.deployment_paint = None;
        }
        if let Some(engine) = self.engine.as_mut()
            && let Some(prepared) = engine
                .application
                .gpui_menu
                .as_mut()
                .and_then(|host| host.prepared_map.take())
        {
            self.menu_events.try_iter().for_each(drop);
            if let Err(error) = engine.load_prepared_map(prepared) {
                return Break(Failed(error));
            }
            self.last_frame_start = None;
            self.budget_monitor.reset();
        } else if !restoring && let Err(err) = self.drain_and_apply_menu_events(cx) {
            error!("GPUI menu action failed: {err}");
            // A failed retirement can invalidate the old world. Never keep
            // ticking or forwarding input into a partially dismantled session.
            if self.engine.as_ref().is_some_and(|engine| {
                engine.transition.current_state == crate::cnc_game_engine::GameState::Exiting
            }) {
                return Break(Failed(err));
            }
        }

        if self.engine.as_deref().is_some_and(restore_waiting) {
            cx.notify();
            return Break(Wait);
        }
        Continue(())
    }
}
