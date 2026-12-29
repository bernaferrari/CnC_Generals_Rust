//! Modern GPUI planning is owned by one engine and match. Copying, staging and
//! undoing plans never enqueue simulation commands. Only explicit confirmation
//! goes through the same builder picker and placement checks as ordinary play.
mod blueprint;
pub(in crate::cnc_game_engine) use blueprint::SavedBlueprintPlans;
use super::native_commands::HudTip;
use super::*;
use glam::Vec3;
use gpui::FontWeight;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Building {
    template: String,
    facing: f32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Site {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    jobs: Vec<blueprint::Job>,
    building: Building,
    position: Vec3,
}

#[derive(Default)]
pub(in crate::cnc_game_engine) struct BuildPlans {
    session: Option<(u64, u32)>,
    last_tick: u32,
    library: Library,
    schedule: blueprint::Schedule,
    // Dynamic prices and prerequisites must come from a completed world.
    displayed_orders: Vec<blueprint::PlannedIcon>,
    displayed_estimate: Option<(String, String)>,
    loaded: bool,
    naming: Option<String>,
    saved_index: usize,
    layouts: Vec<Vec<Site>>,
    current: usize,
    staged: Vec<Site>,
    // Only unissued sites belong here. The order queue has its own undo.
    undo: Vec<Vec<Site>>,
    redo: Vec<Vec<Site>>,
}

// Use the plan's ground coordinates, independent of the live camera.
#[derive(Clone)]
struct LayoutTip {
    name: String,
    points: Vec<(f32, f32)>,
    help: String,
}

impl BuildPlans {
    /// Laid out or handed back, and not given to a builder yet.
    pub(in crate::cnc_game_engine) fn waiting(&self) -> impl Iterator<Item = (String, Vec3, f32)> + '_ {
        self.staged.iter().map(|s| (s.building.template.clone(), s.position, s.building.facing))
    }
}

fn layout_points(sites: &[Site]) -> Vec<(f32, f32)> {
    let Some(first) = sites.first() else {
        return Vec::new();
    };
    let (mut lo, mut hi) = (first.position, first.position);
    for site in sites {
        lo = lo.min(site.position);
        hi = hi.max(site.position);
    }
    let center = (lo + hi) * 0.5;
    let size = hi - lo;
    let scale = (160.0 / size.x.max(1.)).min(70.0 / size.z.max(1.));
    sites
        .iter()
        .map(|site| {
            let d = (site.position - center) * scale;
            (90. + d.x, 45. - d.z)
        })
        .collect()
}

impl Render for LayoutTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut map = div()
            .relative()
            .w(px(190.))
            .h(px(100.))
            .bg(rgba(0x06131dff))
            .rounded_sm();
        // Draw the gold anchor last, so it remains visible on dense layouts.
        for (i, &(x, y)) in self.points.iter().enumerate().rev() {
            map = map.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .size(px(10.))
                    .rounded_sm()
                    .border_1()
                    .border_color(rgba(0x082237ff))
                    .bg(rgba(if i == 0 { 0xffce75ff } else { 0x7bd3edff })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(216.))
            .p(px(12.))
            .bg(rgba(0x0b1b2afa))
            .rounded_md()
            .border_1()
            .border_color(rgba(0x416579ff))
            .text_size(px(12.))
            .text_color(rgba(0xb9d4e6ff))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffce75ff))
                    .child(self.name.clone()),
            )
            .child(map)
            .child(self.help.clone())
    }
}

fn available(engine: &CnCGameEngine) -> bool {
    engine.native_bar_visible()
        && engine.modern_production_enabled()
        && engine.lookat_input_enabled()
        && !engine.presentation_or_boot_in_replay_game()
        && !engine.control.chat_panel.is_open()
        && !engine.control.game_client.diplomacy().is_active()
        && !engine.control.control_bar.get_science_state().is_visible
        && engine.orders.pending_map_command.is_none()
        && !engine
            .control.game_client
            .in_game_ui_subsystem()
            .is_some_and(|ui| ui.is_in_attack_move_to_mode())
        && engine
            .last_presentation_frame
            .as_ref()
            .is_some_and(|f| f.local.is_alive)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    CancelJobs,
    Share,
    Save,
    Library,
    Pin(usize),
    Recall(usize),
    Unpin(usize),
    Rotate(bool),
    Flip(bool),
    Prioritize(usize),
    Browse(bool),
    Redo,
    Queue,
    Copy,
    Stage,
    Undo,
    UndoQueued,
    Build,
    Clear,
    Skip,
}

fn shortcut(key: &str, mods: gpui::Modifiers) -> Option<Action> {
    if mods.platform {
        return None;
    }
    match (mods.control, mods.alt, mods.shift, key) {
        (true, false, false, "z") => Some(Action::Undo),
        (true, false, true, "z") => Some(Action::Redo),
        (false, false, reverse, "r") => Some(Action::Rotate(reverse)),
        (false, false, vertical, "f") => Some(Action::Flip(vertical)),
        (true, true, false, "[") => Some(Action::Browse(true)),
        (true, true, false, "]") => Some(Action::Browse(false)),
        (true, true, false, "s") => Some(Action::Save),
        (true, true, false, "l") => Some(Action::Library),
        (true, true, false, "c") => Some(Action::Copy),
        (true, true, false, "v") => Some(Action::Stage),
        (ctrl, true, shift, "1" | "2" | "3" | "4") if ctrl != shift => {
            let i = usize::from(key.as_bytes()[0] - b'1');
            Some(if ctrl {
                Action::Pin(i)
            } else {
                Action::Recall(i)
            })
        }
        _ => None,
    }
}

impl BuildPlans {
    fn refresh_display(&mut self, engine: &CnCGameEngine) {
        if self.schedule.count() == 0 {
            self.displayed_orders.clear();
        } else {
            self.displayed_orders = self.schedule.icons(engine);
        }
        self.displayed_estimate = (!self.staged.is_empty())
            .then(|| blueprint::estimate(engine, &self.staged));
    }

    fn observe(&mut self, epoch: u64, player: u32, tick: u32) {
        if self.session != Some((epoch, player)) || tick < self.last_tick {
            *self = Self {
                session: Some((epoch, player)),
                ..Self::default()
            };
        }
        self.last_tick = tick;
    }

    fn copy(&mut self, sites: Vec<Site>) {
        // The first building is the anchor, so pasting preserves even a
        // hand-spaced arrangement when the new anchor snaps to the grid.
        if !sites.is_empty() {
            let sites = normalize_sites(sites);
            self.staged.clear();
            self.undo.clear();
            self.redo.clear();
            self.layouts.retain(|layout| *layout != sites);
            self.layouts.insert(0, sites);
            self.layouts.truncate(8);
            self.current = 0;
        }
    }

    fn stage(&mut self, origin: Vec3, height: impl Fn(Vec3) -> f32) {
        self.undo.clear();
        self.redo.clear();
        self.staged.clone_from(&self.layouts[self.current]);
        self.transform(origin, |x, z, yaw| (x, z, yaw), height);
    }

    fn transform(
        &mut self,
        anchor: Vec3,
        project: impl Fn(f32, f32, f32) -> (f32, f32, f32),
        height: impl Fn(Vec3) -> f32,
    ) {
        let Some(original) = self.staged.first().map(|s| s.position) else {
            return;
        };
        for site in &mut self.staged {
            let delta = site.position - original;
            let (x, z, yaw) = project(delta.x, delta.z, site.building.facing);
            site.position = Vec3::new(anchor.x + x, 0., anchor.z + z);
            site.position.y = height(site.position);
            site.building.facing = yaw.rem_euclid(std::f32::consts::TAU);
        }
    }

    fn remember(&mut self) {
        // A bounded match-local history. Committing even one site is a barrier.
        if self.undo.len() == 16 {
            self.undo.remove(0);
        }
        self.undo.push(self.staged.clone());
        self.redo.clear();
    }

    fn edit(&mut self, action: Action, height: impl Fn(Vec3) -> f32) -> bool {
        use std::f32::consts::{FRAC_PI_2, PI};
        if action == Action::Redo {
            let Some(next) = self.redo.pop() else {
                return false;
            };
            self.undo.push(std::mem::replace(&mut self.staged, next));
            return true;
        }
        if action == Action::Undo {
            if self.staged.is_empty() && self.undo.is_empty() {
                return false;
            }
            if self.redo.len() == 16 {
                self.redo.remove(0);
            }
            let previous = self.undo.pop().unwrap_or_else(|| {
                // Immediately after pasting, Undo trims the last unissued site.
                self.staged[..self.staged.len() - 1].to_vec()
            });
            self.redo
                .push(std::mem::replace(&mut self.staged, previous));
            return true;
        }
        let Some(anchor) = self.staged.first().map(|s| s.position) else {
            return false;
        };
        if action == Action::Clear {
            self.staged.clear();
            self.undo.clear();
            self.redo.clear();
            return true;
        }
        if let Action::Browse(backwards) = action {
            let count = self.layouts.len();
            if count < 2 {
                return false;
            }
            self.current = (self.current + if backwards { count - 1 } else { 1 }) % count;
            self.stage(anchor, height);
            return true;
        }
        if let Action::Prioritize(i) = action
            && (i == 0 || i >= self.staged.len())
        {
            return false;
        }
        self.remember();
        match action {
            // Same Y-up yaw as the single-building preview. Use exact quarter
            // turns to preserve grid coordinates through repeated edits.
            Action::Rotate(false) => {
                self.transform(anchor, |x, z, yaw| (-z, x, yaw - FRAC_PI_2), height)
            }
            Action::Rotate(true) => {
                self.transform(anchor, |x, z, yaw| (z, -x, yaw + FRAC_PI_2), height)
            }
            Action::Flip(false) => self.transform(anchor, |x, z, yaw| (-x, z, PI - yaw), height),
            Action::Flip(true) => self.transform(anchor, |x, z, yaw| (x, -z, -yaw), height),
            Action::Prioritize(i) => self.staged[..=i].rotate_right(1),
            Action::Skip => {
                self.staged.remove(0);
            }
            _ => unreachable!("only plan edits use the local history"),
        }
        true
    }

    fn remove_issued(&mut self, issued: &[bool]) {
        if issued.iter().any(|sent| *sent) {
            self.undo.clear();
            self.redo.clear();
            let mut flags = issued.iter().copied();
            self.staged.retain(|_| !flags.next().unwrap_or(false));
        }
    }

    pub(super) fn key(&mut self, engine: &mut CnCGameEngine, key: &gpui::Keystroke) -> bool {
        let Some(action) = shortcut(&key.key, key.modifiers) else {
            return false;
        };
        if !available(engine) {
            return false;
        }
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        self.observe(
            engine.render.host_direct_visual_world_epoch,
            frame.local.player_id,
            frame.frame.0,
        );
        self.ensure_library(engine);
        self.apply_at(engine, action, None)
    }

    #[cfg(debug_assertions)]
    pub(super) fn probe_queue(&mut self, engine: &mut CnCGameEngine) {
        let staged = self.staged.len();
        self.apply(engine, Action::Queue);
        log::info!(
            "Blueprint probe: staged={staged} remaining={} deferred={}",
            self.staged.len(),
            self.schedule.count()
        );
    }

    fn apply(&mut self, engine: &mut CnCGameEngine, action: Action) -> bool {
        // A toolbar click is over the HUD. Put the preview in the usable viewport.

        let anchor = if self.staged.is_empty() && self.saved_layout_index(action).is_some() {
            let (x, y, w, h) = engine.displayed_camera().viewport.pixel_rect();
            engine
                .mouse_world_position_at_screen((x + w * 0.5, y + h * 0.5))
                .map(|p| engine.align_build_point(p))
        } else {
            None
        };
        self.apply_at(engine, action, anchor)
    }

    /// Resolve the same layout for hover previews and activation. A stale
    /// pin can still fall back to a building from an older profile.
    fn saved_layout_index(&self, action: Action) -> Option<usize> {
        let layouts = &self.library.layouts;
        match action {
            Action::Library => self.saved_index.checked_rem(layouts.len()),
            Action::Recall(index) => {
                let title = self.library.pinned_layouts.get(index)?.as_ref()?;
                layouts.iter().position(|(name, _)| name == title)
            }
            _ => None,
        }
    }

    fn recall_layout(
        &mut self,
        engine: &mut CnCGameEngine,
        i: usize,
        anchor: Option<Vec3>,
    ) -> bool {
        if engine.orders.pending_structure_placement.is_some() {
            return false;
        }
        let (name, sites) = self.library.layouts[i].clone();
        self.saved_index = (i + 1) % self.library.layouts.len();
        let anchor = self
            .staged
            .first()
            .map(|s| s.position)
            .or(anchor)
            .unwrap_or_else(|| engine.placement_origin(None));
        self.copy(sites);
        self.stage(anchor, |p| engine.sample_presentation_height_under(p));
        engine.host_push_info_message(&format!(
            "{name} · {} / {}",
            i + 1,
            self.library.layouts.len()
        ));

        true
    }

    fn pin(&mut self, engine: &mut CnCGameEngine, index: usize) {
        let title = if !self.staged.is_empty()
            && engine.orders.pending_structure_placement.is_none()
        {
            let sites = relative_sites(&self.staged);
            let Some((title, _)) = self.library.layouts.iter().find(|(_, s)| *s == sites) else {
                engine.host_push_info_message("Save the layout before pinning it · Ctrl + Alt + S");
                return;
            };
            self.library.pinned_layouts[index] = Some(title.clone());
            self.library.favorites[index] = None;

            title.clone()
        } else {
            let candidate = engine
                .orders
                .pending_structure_placement
                .as_ref()
                .map(|p| Building {
                    template: p.template.clone(),
                    facing: p.facing,
                })
                .or_else(|| {
                    engine.host_pick_hover_object_at_cursor().and_then(|id| {
                        Self::owned_building(engine, id).map(|(building, _)| building)
                    })
                });
            let Some(building) = candidate else {
                engine.host_push_info_message(
                    "Point at one of your buildings or start placing it first.",
                );
                return;
            };
            let name = engine.hud_template_label(&building.template);
            self.library.pinned_layouts[index] = None;
            self.library.favorites[index] = Some(building);

            name
        };
        engine.host_push_info_message(&format!("{title} pinned · Alt + Shift + {}", index + 1));
        self.persist(engine);
    }

    fn owned_building(
        engine: &CnCGameEngine,
        id: crate::game_logic::ObjectId,
    ) -> Option<(Building, Vec3)> {
        let frame = engine.last_presentation_frame.as_ref()?;
        let obj = frame.objects.by_id(id)?;
        (obj.is_structure
            && !obj.destroyed
            && !obj.construction.sold
            && frame.is_owned_by_local(obj))
        .then(|| {
            (
                Building {
                    template: obj.template_name.clone(),
                    facing: obj.orientation,
                },
                obj.position,
            )
        })
    }

    fn queue_staged(&mut self, engine: &mut CnCGameEngine) -> bool {
        if engine.orders.pending_structure_placement.is_some() || self.staged.is_empty() {
            return false;
        }
        let mut accepted = vec![false; self.staged.len()];
        let mut sites = Vec::new();
        let mut indices = Vec::new();
        for (i, site) in self.staged.iter().enumerate() {
            if self.schedule.wait_for_unlock(engine, site) {
                accepted[i] = true;
            } else {
                indices.push(i);
                sites.push((
                    site.building.template.clone(),
                    site.building.facing,
                    site.position,
                ));
            }
        }
        let waiting = self.staged.len() - sites.len();
        if !sites.is_empty() {
            for (i, ok) in indices.into_iter().zip(engine.queue_layout_sites(&sites)) {
                if ok {
                    self.schedule
                        .add(&self.staged[i], engine.game_logic.get_current_frame());
                }
                accepted[i] = ok;
            }
        }
        if waiting > 0 && engine.modern_setting("ModernPlanReserve", 0) > 0 {
            engine.host_push_info_message(&format!("Scheduled · {waiting} with cash reserve"));
        } else if waiting == 1 {
            engine.host_push_info_message("Waiting for prerequisites");
        } else if waiting > 1 {
            engine.host_push_info_message(&format!("Waiting for prerequisites · {waiting} sites"));
        }
        self.remove_issued(&accepted);

        true
    }

    fn apply_at(
        &mut self,
        engine: &mut CnCGameEngine,
        action: Action,
        anchor: Option<Vec3>,
    ) -> bool {
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        if !available(engine)
            || self.session
                != Some((
                    engine.render.host_direct_visual_world_epoch,
                    frame.local.player_id,
                ))
        {
            return false;
        }

        if let Some(i) = self.saved_layout_index(action) {
            return self.recall_layout(engine, i, anchor);
        }
        // Ctrl+Z falls through to the selected builder only when no plan
        // edit is available. The explicit queue button always targets it.
        let action = if action == Action::Undo
            && (engine.orders.pending_structure_placement.is_some()
                || (self.staged.is_empty() && self.undo.is_empty()))
        {
            Action::UndoQueued
        } else {
            action
        };
        match action {
            Action::CancelJobs => {
                self.schedule = Default::default();
                engine.host_push_info_message("Future blueprint purchases cancelled");
            }
            Action::Share => return false,
            Action::Save => {
                if self.staged.is_empty() {
                    return false;
                }
                self.naming = Some(String::new());
            }
            Action::Library => {
                engine
                    .host_push_info_message("Stage a layout and press Ctrl + Alt + S to save it.");
                return true;
            }
            Action::Pin(index) => self.pin(engine, index),
            Action::Unpin(index) => {
                self.library.pinned_layouts[index] = None;
                self.library.favorites[index] = None;
                self.persist(engine);
            }
            Action::Recall(index) => {
                let Some(b) = &self.library.favorites[index] else {
                    engine.host_push_info_message(&format!(
                        "Point at your building and press Ctrl + Alt + {} to pin it.",
                        index + 1
                    ));
                    return true;
                };
                engine.arm_planned_build(
                    b.template.clone(),
                    b.facing,
                    engine.pointer.mouse_world_position,
                );
            }
            Action::Copy => {
                let site_for = |id| {
                    let (building, position) = Self::owned_building(engine, id)?;
                    Some(Site {
                        jobs: blueprint::copy_jobs(&engine.game_logic, id),
                        building,
                        position,
                    })
                };
                let mut sites: Vec<_> = frame
                    .selected
                    .iter()
                    .copied()
                    .filter_map(site_for)
                    .collect();
                if sites.is_empty()
                    && let Some(site) = engine.host_pick_hover_object_at_cursor().and_then(site_for)
                {
                    sites.push(site);
                }
                if sites.is_empty() {
                    engine.host_push_info_message("Select your buildings to copy their layout.");
                } else {
                    self.copy(sites);
                    engine.host_push_info_message(&format!(
                        "Copied {} · Ctrl+Alt+V",
                        self.layouts[0].len()
                    ));
                }
            }
            Action::Stage => {
                if self.layouts.is_empty() {
                    // The original shortcut cycles ready powers until a layout exists.
                    return false;
                } else if engine.orders.pending_structure_placement.is_none()
                    && !engine.host_pixel_blocked_by_opaque_window(engine.pointer.mouse_position)
                {
                    let point = engine.placement_origin(None);
                    let height = |p| engine.sample_presentation_height_under(p);
                    if self.staged.is_empty() {
                        self.current = 0;
                        self.stage(point, height);
                    } else {
                        self.remember();
                        self.transform(point, |x, z, yaw| (x, z, yaw), height);
                    }
                }
            }

            Action::Queue => return self.queue_staged(engine),
            Action::UndoQueued => {
                let [builder] = frame.selected.as_slice() else {
                    return false;
                };
                if !engine.orders.planned_orders.undo_waiting_site(*builder) {
                    return false;
                }
                engine.host_push_info_message("Removed the last queued building.");
            }
            Action::Rotate(_)
            | Action::Flip(_)
            | Action::Prioritize(_)
            | Action::Browse(_)
            | Action::Skip
            | Action::Clear
            | Action::Redo
            | Action::Undo => {
                if engine.orders.pending_structure_placement.is_some()
                    || (self.staged.is_empty() && !matches!(action, Action::Redo | Action::Undo))
                {
                    return false;
                }
                let changed = self.edit(action, |p| engine.sample_presentation_height_under(p));
                if changed && self.staged.is_empty() {
                    match action {
                        Action::Undo => engine
                            .host_push_info_message("Plan empty · Ctrl + Shift + Z to restore"),
                        Action::Skip => {
                            engine.host_push_info_message("Site skipped · Ctrl + Z to restore")
                        }
                        _ => (),
                    }
                }
                return changed;
            }
            Action::Build => {
                if engine.orders.pending_structure_placement.is_some()
                    || engine.modern_shift_order()
                {
                    return false;
                }
                let Some(site) = self.staged.first() else {
                    return false;
                };
                let b = &site.building;
                if !engine.arm_build_near(b.template.clone(), b.facing, site.position, true) {
                    return true;
                }
                if engine.confirm_structure_placement(&b.template, site.position, None) {
                    self.remove_issued(&[true]);
                } else {
                    // Keep the site even if the builder disappeared and the
                    // placement translator has already closed the preview.
                    engine.cancel_structure_placement_from_ui();
                }
            }
        }
        true
    }
}

impl CnCGameEngine {
    pub(super) fn cycle_placement_grid(&mut self) -> bool {
        let (Some(pending), Some(host)) =
            (&mut self.orders.pending_structure_placement, &mut self.application.gpui_menu)
        else {
            return false;
        };
        host.cycle_build_grid();
        pending.grid_sites = [None; 2];
        self.sync_pending_structure_placement_cursor();
        true
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn freeze_build_plan_display(&mut self) {
        if self.orders.build_plans.schedule.count() != 0 || !self.orders.build_plans.staged.is_empty()
            || !self.orders.build_plans.displayed_orders.is_empty() || self.orders.build_plans.displayed_estimate.is_some()
        {
            self.with_build_plans(|plans, engine| plans.refresh_display(engine));
        }
    }

    // Dispatch synchronously so plan edits can issue ordinary local orders.
    pub(super) fn with_build_plans<R>(
        &mut self,
        edit: impl FnOnce(&mut BuildPlans, &mut Self) -> R,
    ) -> R {
        let mut plans = std::mem::take(&mut self.orders.build_plans);
        let result = edit(&mut plans, self);
        self.orders.build_plans = plans;
        result
    }
}

/// UI callbacks carry the receiving session identity, never a borrowed engine.
struct PlanOverlay<'a> {
    plans: &'a BuildPlans,
    session: (u64, u32),
    field: super::plights::Field,
    tips: bool,
    top: f32,
}
impl GeneralsGpuiHostView {
    pub(super) fn build_plan_overlay(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_mut()?;
        if !available(engine) || self.economy.open {
            return None;
        }
        engine.with_build_plans(|plans, engine| Self::render_build_plans(engine, plans, window, cx))
    }

    fn render_build_plans(
        engine: &mut CnCGameEngine,
        plans: &mut BuildPlans,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let frame = engine.last_presentation_frame.as_ref()?;
        let epoch = engine.render.host_direct_visual_world_epoch;
        plans.observe(epoch, frame.local.player_id, frame.frame.0);
        plans.ensure_library(engine);
        if !engine.game_logic.is_simulating() {
            plans.refresh_display(engine);
        }
        let placing = engine.orders.pending_structure_placement.is_some();
        let next = plans.staged.first().filter(|_| !placing);
        let queued: Vec<Vec3> = match frame.selected.as_slice() {
            [builder] if next.is_none() => engine
                .orders
                .planned_orders
                .waiting_sites(*builder)
                .collect(),
            _ => Vec::new(),
        };
        let pinned = plans.library.favorites.iter().flatten().count()
            + plans.library.pinned_layouts.iter().flatten().count();
        let show_library = !plans.library.layouts.is_empty();
        let pending_jobs = plans.schedule.count();
        if pending_jobs == 0
            && next.is_none()
            && queued.is_empty()
            && !placing
            && !((pinned > 0 || show_library)
                && frame.selected.iter().any(|id| {
                    engine.presentation_ro(*id).is_some_and(|obj| {
                        frame.is_owned_by_local(obj)
                            && super::super::ui_commands::object_is_construct_builder(obj)
                    })
                }))
        {
            return None;
        }

        let field = super::plights::Field::of(engine, window)?;
        let [x, _, right, _] = field.area;
        let top = if engine
            .application
            .gpui_menu
            .as_ref()
            .is_some_and(|h| h.freeze)
        {
            64.
        } else {
            10.
        };
        let queue_only = !placing && !queued.is_empty() && pinned == 0 && pending_jobs == 0;
        let schedule_visible = pending_jobs > 0 && next.is_none() && !placing;

        let overlay = PlanOverlay {
            plans,
            field,
            session: (epoch, frame.local.player_id),
            tips: !engine.receiving_tooltips_disabled(),
            top,
        };
        let width = (right - x - 20.).min(if queue_only {
            212.
        } else if next.is_some() {
            510.
        } else if schedule_visible {
            (42. * plans.displayed_orders.len() as f32 + 38.).clamp(
                if !queued.is_empty() {
                    224.
                } else if pinned > 0 || show_library {
                    140.
                } else {
                    80.
                },
                416.,
            )
        } else {
            (124. * (pinned + usize::from(show_library) + usize::from(pending_jobs > 0)) as f32)
                .min(420.)
        });

        let (left, strip_top, width) = if schedule_visible || queue_only {
            Self::dock_bounds(
                engine,
                window,
                width,
                schedule_visible,
                !queued.is_empty(),
                pinned > 0 || show_library,
            )
        } else {
            ((x + right - width) * 0.5, top, width)
        };
        let mut layer = div().absolute().inset_0();
        let mut queue_row = None;
        if !queued.is_empty() {
            layer = overlay.queue_markers(layer, &queued);
            let queue = div()
                .absolute()
                .top(px(if queue_only {
                    strip_top
                } else if placing {
                    top
                } else {
                    top + 39.
                }))
                .left(px(if queue_only {
                    left
                } else {
                    (x + right) * 0.5 - 106.
                }))
                .w(px(212.))
                .h(px(32.))
                .occlude()
                .rounded_md()
                .bg(rgba(0x081827f5))
                .flex()
                .items_center()
                .px(px(4.))
                .text_size(px(12.))
                .text_color(rgba(0xe0efffff))
                .child(
                    div()
                        .pl_2()
                        .w(px(108.))
                        .child(format!("{} queued", queued.len())),
                )
                .child(
                    overlay.button(
                        cx,
                        10,
                        "Undo last".into(),
                        Action::UndoQueued,
                        "Ctrl + Z · Remove the last waiting building. Work in progress continues."
                            .into(),
                    ),
                );
            if schedule_visible {
                queue_row = Some(queue.relative().top_0().left_0());
            } else {
                layer = layer.child(queue);
            }
            if queue_only {
                return Some(layer.into_any_element());
            }
        }

        if placing {
            return Some(
                layer
                    .child(overlay.grid_toggle(engine, window, cx))
                    .into_any_element(),
            );
        }
        let strip = Self::strip(left, strip_top, width, schedule_visible, next.is_some())
            .children(queue_row);
        let strip = if let Some(site) = next {
            layer = overlay.staged_markers(engine, layer, cx);
            overlay.editor(engine, site, strip, width, cx)?
        } else {
            let strip = if schedule_visible {
                overlay.schedule(engine, strip, cx)
            } else {
                strip
            };
            if pinned > 0 || show_library {
                overlay.shortcuts(engine, strip, cx)
            } else {
                strip
            }
        };
        Some(layer.child(strip).into_any_element())
    }

    fn dispatch_plan(
        &mut self,
        session: (u64, u32),
        action: Action,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(engine) = self.engine.as_mut() else {
            return false;
        };
        if engine.render.host_direct_visual_world_epoch != session.0
            || engine
                .last_presentation_frame
                .as_ref()
                .is_none_or(|f| f.local.player_id != session.1)
        {
            return false;
        }
        engine.with_build_plans(|plans, engine| {
            if action == Action::Share {
                plans.share(engine, cx);
            } else {
                plans.apply(engine, action);
            }
        });
        cx.notify();
        true
    }

    fn dock_bounds(
        engine: &CnCGameEngine,
        window: &Window,
        width: f32,
        schedule_visible: bool,
        has_queue: bool,
        has_shortcuts: bool,
    ) -> (f32, f32, f32) {
        // Keep unpaid work next to the production bay. Short windows
        // use the space beside the dock, clear of the shortcut stack.
        let dock = engine.side_layout(window);
        let screen_h = f32::from(window.viewport_size().height);
        let screen_w = f32::from(window.viewport_size().width);
        let rows_h = if schedule_visible { 76. } else { 32. }
            + if has_queue && schedule_visible {
                36.
            } else {
                0.
            }
            + if schedule_visible && has_shortcuts {
                28.
            } else {
                0.
            };
        if let Some(side) = dock {
            let bottom = screen_h - side.detail_h;
            let wanted = if has_queue { 224. } else { side.width };
            if bottom - side.deck_end() >= rows_h + 4. && wanted <= side.width {
                (side.x, bottom - rows_h, side.width)
            } else {
                let width = wanted.min(screen_w - side.width - 12.);
                let left = if side.left {
                    side.width + 6.
                } else {
                    side.x - width - 6.
                };
                (left, bottom - rows_h, width)
            }
        } else {
            let width = width.max(220.).min(screen_w - 12.);
            (
                // Clear of the special powers in the corner.
                (screen_w - width - 96.).max(6.),
                (screen_h
                    - engine.control.control_bar.native_panel_height(screen_w)
                    - native_dock::RAIL_H
                    - rows_h
                    - 6.)
                    .max(0.),
                width,
            )
        }
    }

    fn strip(
        left: f32,
        strip_top: f32,
        width: f32,
        schedule_visible: bool,
        editing: bool,
    ) -> gpui::Div {
        div()
            .absolute()
            .top(px(strip_top))
            .left(px(left))
            .w(px(width))
            .when(!schedule_visible, |d| {
                d.h(px(if editing { 62. } else { 34. }))
            })
            .when(schedule_visible, |d| d.flex_col().py(px(4.)))
            .when(editing, |d| d.flex_col().justify_center())
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .occlude()
            .bg(rgba(0x081827ed))
            .rounded_md()
            .border_1()
            .border_color(rgba(0x416579ff))
            .text_size(px(12.))
            .text_color(rgba(0xe0efffff))
    }
}

impl PlanOverlay<'_> {
    fn button(
        &self,
        cx: &Context<GeneralsGpuiHostView>,
        id: usize,
        label: String,
        action: Action,
        help: String,
    ) -> gpui::AnyElement {
        let plans = self.plans;
        let session = self.session;
        let preview = plans.saved_layout_index(action).map(|i| &plans.library.layouts[i]);
        div()
            .id(("build-plan", id))
            .flex_1()
            .min_w_0()
            .h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .px(px(4.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .bg(rgba(if matches!(action, Action::Build | Action::Queue) {
                0x23655bff
            } else {
                0x173649ff
            }))
            .hover(|d| d.bg(rgba(0x345b72ff)))
            .when(self.tips, |b| {
                if let Some((name, sites)) = preview {
                    let card = LayoutTip {
                        name: name.clone(),
                        points: layout_points(sites),
                        help,
                    };
                    b.tooltip(move |_, cx| cx.new(|_| card.clone()).into())
                } else {
                    let hint = HudTip::new(label.clone(), help, "");
                    b.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
                }
            })
            .child(div().truncate().child(label))
            .when(matches!(action, Action::Recall(_)), |b| {
                b.on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |view, _, _, cx| {
                        if let Action::Recall(index) = action
                            && view.dispatch_plan(session, Action::Unpin(index), cx)
                        {
                            cx.stop_propagation();
                        }
                    }),
                )
            })
            .on_click(cx.listener(move |view, _, _, cx| {
                view.dispatch_plan(session, action, cx);
            }))
            .into_any_element()
    }

    fn queue_markers(&self, mut layer: gpui::Div, queued: &[Vec3]) -> gpui::Div {
        let [x, _, right, bottom] = self.field.area;
        for (i, point) in queued.iter().enumerate() {
            let Some((cx, cy)) = self.field.project(*point) else {
                continue;
            };
            if cx < x + 14. || cx > right - 14. || cy < self.top + 52. || cy > bottom - 14. {
                continue;
            }
            let next = i == 0;
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(cx - 12.))
                    .top(px(cy - 12.))
                    .size(px(24.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(if next { 0xffdf97ff } else { 0x94d8ffff }))
                    .bg(rgba(if next { 0xffca70ff } else { 0x081b2df5 }))
                    .text_color(rgba(if next { 0x142232ff } else { 0xe8f7ffff }))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child((i + 1).to_string()),
            );
        }

        layer
    }

    fn editor(
        &self,
        engine: &CnCGameEngine,
        site: &Site,
        strip: gpui::Div,
        width: f32,
        cx: &Context<GeneralsGpuiHostView>,
    ) -> Option<gpui::Div> {
        let plans = self.plans;
        if let Some(name) = &plans.naming {
            return Some(
                strip
                    .child(
                        div()
                            .w_full()
                            .px_2()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Layout name    {name}▏")),
                    )
                    .child(
                        div()
                            .w_full()
                            .px_2()
                            .child("Enter to save    ·    Esc to cancel"),
                    ),
            );
        }
        let name = engine.hud_template_label(&site.building.template);
        let row = || div().w_full().flex().items_center().gap(px(4.)).h(px(24.));
        let estimate = plans.displayed_estimate.clone()?;
        let primary = row()
            .child(
                div()
                    .w(px(width * 0.34))
                    .pl_1()
                    .truncate()
                    .child(format!("{} · {name}", plans.staged.len())),
            )
            .child(self.button(
                cx,
                4,
                "Build next".into(),
                Action::Build,
                "Send an idle builder to the highlighted site.".into(),
            ))
            .child(self.button(cx, 11, estimate.0, Action::Queue, estimate.1))
            .child(self.button(
                cx,
                7,
                "Skip".into(),
                Action::Skip,
                "Remove the highlighted site from this plan.".into(),
            ));
        let mut edits = row()
            .child(self.button(
                cx,
                12,
                "Rotate".into(),
                Action::Rotate(false),
                "R · Rotate around site 1. Shift + R turns the other way.".into(),
            ))
            .child(self.button(
                cx,
                13,
                "Flip".into(),
                Action::Flip(false),
                "F · Mirror horizontally. Shift + F mirrors vertically.".into(),
            ))
            .child(self.button(
                cx,
                5,
                "Undo".into(),
                Action::Undo,
                "Ctrl + Z · Undo an edit or trim the last planned building.".into(),
            ));
        if !plans.redo.is_empty() {
            edits = edits.child(self.button(
                cx,
                14,
                "Redo".into(),
                Action::Redo,
                "Ctrl + Shift + Z · Restore the last edit.".into(),
            ));
        }
        if plans.layouts.len() > 1 {
            edits = edits.child(self.button(cx,15, format!("{}/{} ›", plans.current + 1, plans.layouts.len()), Action::Browse(false),
                    "Ctrl + Alt + [ or ] · Switch copied layouts at this position. Replaces current edits.".into()));
        }
        edits = edits.child(self.button(
            cx,
            6,
            "Clear".into(),
            Action::Clear,
            "Discard unissued sites. Ctrl + Alt + V to paste a fresh copy.".into(),
        ));
        edits = edits.child(self.button(
            cx,
            16,
            "Save".into(),
            Action::Save,
            "Ctrl + Alt + S · Save a named layout to this profile".into(),
        ));
        if !plans.library.layouts.is_empty() {
            edits = edits.child(self.button(
                cx,
                17,
                "Library".into(),
                Action::Library,
                "Ctrl + Alt + L · Cycle saved layouts here, replacing the current preview".into(),
            ));
        }
        edits = edits.child(self.button(
            cx,
            18,
            "Share".into(),
            Action::Share,
            "Copy a blueprint code · Ctrl or Cmd + C. Paste codes with Ctrl or Cmd + V.".into(),
        ));

        Some(strip.child(primary).child(edits))
    }

    fn staged_markers(
        &self,
        engine: &CnCGameEngine,
        mut layer: gpui::Div,
        cx: &Context<GeneralsGpuiHostView>,
    ) -> gpui::Div {
        let session = self.session;
        let [x, y, right, bottom] = self.field.area;
        for (i, site) in self.plans.staged.iter().enumerate() {
            let (sin, cos) = site.building.facing.sin_cos();
            let Some(((center_x, cy), heading)) = self
                .field
                .project_with_heading(site.position, Vec3::new(cos, 0., -sin))
            else {
                continue;
            };
            if center_x < x + 12. || center_x > right - 12. || cy < y + 12. || cy > bottom - 12. {
                continue;
            }
            let accent = if i == 0 { 0xffc85cff } else { 0x7ed1feff };
            let arrow = gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    let offset =
                        |v: glam::Vec2| gpui::point(center.x + px(v.x), center.y + px(v.y));
                    let base = heading * 12.;
                    let wing = heading.perp() * 4.;
                    let mut path = gpui::PathBuilder::fill();
                    path.move_to(offset(base - wing));
                    path.line_to(offset(heading * 19.));
                    path.line_to(offset(base + wing));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgba(accent));
                    }
                },
            )
            .absolute()
            .inset_0();
            let hint = HudTip::new(
                engine.hud_template_label(&site.building.template),
                if i == 0 {
                    "Next to build · Ctrl + Alt + V moves this layout to the cursor."
                } else {
                    "Click to build this site first and use it as the pivot."
                }
                .into(),
                "",
            );
            layer = layer.child(
                div()
                    .absolute()
                    .id(("plan-site", i))
                    .left(px(center_x - 12.))
                    .top(px(cy - 12.))
                    .occlude()
                    .when(i != 0, |d| {
                        d.cursor_pointer()
                            .hover(|b| b.bg(rgba(0x345b72ff)))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.dispatch_plan(session, Action::Prioritize(i), cx);
                            }))
                    })
                    .when(self.tips, |b| {
                        b.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
                    })
                    .size(px(24.))
                    .rounded_full()
                    .bg(rgba(if i == 0 { 0xffca70ff } else { 0x0a1926e0 }))
                    .border_1()
                    .border_color(rgba(accent))
                    .child(arrow)
                    .text_color(rgba(if i == 0 { 0x142232ff } else { 0xffffffff }))
                    .text_size(px(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child((i + 1).to_string()),
            );
        }

        layer
    }

    fn grid_toggle(
        &self,
        engine: &CnCGameEngine,
        window: &Window,
        cx: &Context<GeneralsGpuiHostView>,
    ) -> gpui::AnyElement {
        let epoch = self.session.0;
        let [x, y, field_right, field_bottom] = self.field.area;
        // GPUI panels can overlay a full-window tactical viewport.
        let screen_w = f32::from(window.viewport_size().width);
        let screen_h = f32::from(window.viewport_size().height);
        let (right, bottom) = match engine.side_layout(window) {
            Some(side) if !side.left => (side.x, screen_h),
            Some(_) => (screen_w, screen_h),
            // Clear of the special powers, which hang on the right edge.
            None => (
                screen_w - 96.,
                screen_h - engine.control.control_bar.native_panel_height(screen_w) - 34.,
            ),
        };
        let scale = ((field_right - x) / 1280.)
            .min((field_bottom - y) / 800.)
            .sqrt()
            .clamp(1., 1.5);
        let mode = engine.build_grid_mode();
        let (title, help, ink) = match mode {
            2 => ("Snap to grid", "Show guides without snapping", 0x83eddaff),
            1 => ("Grid guides", "Hide the grid", 0xc1d6e7ff),
            _ => ("Free placement", "Snap to the grid", 0x97a9baff),
        };
        let icon = div()
            .flex()
            .flex_col()
            .gap(px(1.5 * scale))
            .children((0..3).map(|row| {
                div()
                    .flex()
                    .gap(px(1.5 * scale))
                    .children((0..3).map(|col| {
                        let center = row == 1 && col == 1;
                        div()
                            .size(px(5. * scale))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .size(px(if mode == 0 { 2. * scale } else { 5. * scale }))
                                    .rounded(px(scale))
                                    .when(mode == 1, |d| d.border_1().border_color(rgba(ink)))
                                    .when(mode != 1, |d| {
                                        d.bg(rgba(if center && mode == 2 {
                                            0xffffffff
                                        } else {
                                            ink
                                        }))
                                    }),
                            )
                    }))
            }));
        let tip = HudTip::new(title.into(), format!("{help}  ·  G"), "");
        let toggle = div()
            .id("placement-grid")
            .absolute()
            .left(px(right.min(field_right) - 46. * scale))
            .top(px(bottom.min(field_bottom) - 46. * scale))
            .size(px(34. * scale))
            .rounded_md()
            .border_1()
            .border_color(rgba(if mode == 2 { 0x55a99fff } else { 0x416579ff }))
            .bg(rgba(0x061622ed))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .cursor_pointer()
            .hover(|d| d.bg(rgba(0x22465cff)))
            .child(icon)
            .when(self.tips, |b| {
                b.tooltip(move |_, cx| cx.new(|_| tip.clone()).into())
            })
            .on_click(cx.listener(move |view, _, _, cx| {
                if let Some(engine) = view.engine.as_mut()
                    && engine.render.host_direct_visual_world_epoch == epoch
                    && engine.cycle_placement_grid()
                {
                    cx.notify();
                }
            }));

        toggle.into_any_element()
    }

    fn schedule(
        &self,
        engine: &mut CnCGameEngine,
        mut strip: gpui::Div,
        cx: &Context<GeneralsGpuiHostView>,
    ) -> gpui::Div {
        strip = strip.rounded_sm().bg(rgba(0x091a29fa)).child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .pl(px(3.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xbcd3e3ff))
                        .child("Planned"),
                )
                .child(div().w(px(52.)).flex_none().flex().child(self.button(
                    cx,
                    19,
                    "Clear".into(),
                    Action::CancelJobs,
                    "Cancel unpaid blueprint orders. Paid work continues.".into(),
                ))),
        );
        let mut orders = div()
            .id("planned-orders")
            .w_full()
            .h(px(37.))
            .flex_none()
            .flex()
            .gap(px(4.))
            .overflow_x_scroll();

        let mut decode = true;
        for (i, icon) in self.plans.displayed_orders.iter().enumerate() {
            let art = icon
                .art
                .as_ref()
                .and_then(|key| engine.promotion_artwork(key, &mut decode));
            let hint = HudTip::new(icon.name.clone(), icon.detail.clone(), "Planned · Unpaid");
            let mut tile = div()
                .id(("planned-order", i))
                .relative()
                .flex_none()
                .w(px(42.))
                .h(px(36.))
                .rounded_sm()
                .overflow_hidden()
                .border_1()
                .border_color(rgba(0x638198ff))
                .bg(rgba(0x182f40ff))
                .flex()
                .items_center()
                .justify_center()
                .hover(|d| d.border_color(rgba(0xffd48aff)));
            if let Some(image) = art {
                tile = tile.child(
                    gpui::img(image)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover),
                );
            } else {
                tile = tile.child(div().truncate().text_size(px(10.)).child(icon.name.clone()));
            }
            if icon.quantity > 1 {
                tile = tile.child(super::native_commands::quantity_badge(icon.quantity, false));
            }
            orders = orders.child(tile.when(self.tips, |t| {
                t.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
            }));
        }
        strip = strip.child(orders);

        strip
    }

    fn shortcuts(
        &self,
        engine: &CnCGameEngine,
        strip: gpui::Div,
        cx: &Context<GeneralsGpuiHostView>,
    ) -> gpui::Div {
        let plans = self.plans;
        let show_library = !plans.library.layouts.is_empty();
        let mut shortcuts = div().w_full().flex().gap(px(4.));
        for (i, b) in plans.library.favorites.iter().enumerate() {
            let n = i + 1;
            if let Some(name) = plans.library.pinned_layouts[i]
                .clone()
                .or_else(|| b.as_ref().map(|b| engine.hud_template_label(&b.template)))
            {
                shortcuts = shortcuts.child(self.button(cx,
                        i,
                        format!("{n}  {name}"),
                        Action::Recall(i),
                        format!("Alt + Shift + {n} to place · Ctrl + Alt + {n} to replace · Right-click to unpin"),
                    ));
            }
        }
        if show_library {
            shortcuts = shortcuts.child(self.button(
                cx,
                17,
                "Library".into(),
                Action::Library,
                "Ctrl + Alt + L · Stage saved layouts. Ctrl + Alt + 1–4 pins a saved plan.".into(),
            ));
        }

        strip.child(shortcuts)
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Library {
    favorites: [Option<Building>; 4],
    #[serde(default)]
    pinned_layouts: [Option<String>; 4],
    layouts: Vec<(String, Vec<Site>)>,
    #[serde(skip)]
    read_failed: bool,
}

impl Library {
    fn load(root: Option<&std::path::Path>) -> Self {
        let Some(root) = root else {
            return Self::default();
        };
        match std::fs::read(root.join("BuildLibrary.json")) {
            Ok(bytes) => {
                if let Ok(data) = serde_json::from_slice::<Self>(&bytes)
                    && data.layouts.iter().all(|(name, sites)| {
                        !name.is_empty()
                            && !sites.is_empty()
                            && sites
                                .iter()
                                .all(|s| s.position.is_finite() && s.building.facing.is_finite())
                    })
                {
                    return data;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            _ => {}
        }
        Self {
            read_failed: true,
            ..Default::default()
        }
    }

    fn save(&self, root: Option<&std::path::Path>) -> std::io::Result<()> {
        let root = root
            .filter(|_| !self.read_failed)
            .ok_or_else(|| std::io::Error::other("Unavailable profile"))?;
        std::fs::create_dir_all(root)?;
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.persist(root.join("BuildLibrary.json"))
            .map_err(|e| e.error)?;
        Ok(())
    }
}

fn relative_sites(sites: &[Site]) -> Vec<Site> {
    normalize_sites(sites.to_vec())
}

fn normalize_sites(mut sites: Vec<Site>) -> Vec<Site> {
    if let Some(origin) = sites.first().map(|s| s.position) {
        for site in &mut sites {
            site.position = (site.position - origin).with_y(0.);
        }
    }
    sites
}

fn profile(engine: &CnCGameEngine) -> Option<&std::path::Path> {
    engine.application.gpui_menu.as_ref()?.user_data_root.as_deref()
}

impl BuildPlans {
    fn ensure_library(&mut self, engine: &CnCGameEngine) {
        if !self.loaded {
            self.library = Library::load(profile(engine));
            self.loaded = true;
        }
    }

    fn persist(&self, engine: &mut CnCGameEngine) {
        if self.library.save(profile(engine)).is_err() {
            engine
                .host_push_info_message("Profile unavailable · Changes kept for this session only");
        }
    }

    pub(super) fn name_key(&mut self, engine: &mut CnCGameEngine, key: &gpui::Keystroke) -> bool {
        if self.naming.is_none() {
            return false;
        }
        if !available(engine) || self.staged.is_empty() {
            self.naming = None;
            return false;
        }
        let Some(name) = self.naming.as_mut() else {
            return false;
        };
        match key.key.as_str() {
            "escape" => self.naming = None,
            "backspace" => {
                name.pop();
            }
            "enter" | "return" => {
                let title = name.trim().to_string();
                if title.is_empty() {
                    return true;
                }
                if self
                    .library
                    .layouts
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&title))
                {
                    engine.host_push_info_message("Name already used · Choose another name");
                    return true;
                }
                let sites = relative_sites(&self.staged);
                self.library.layouts.insert(0, (title.clone(), sites));
                self.naming = None;
                self.saved_index = 0;
                engine.host_push_info_message(&format!("Saved {title} · Ctrl + Alt + L"));
                self.persist(engine);
            }
            _ => {
                if let Some(chars) = &key.key_char {
                    let left = 28usize.saturating_sub(name.chars().count());
                    name.extend(chars.chars().filter(|c| !c.is_control()).take(left));
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modern_build_plans_preserve_offsets_and_recalculate_terrain_height() {
        let mut plans = BuildPlans::default();
        plans.observe(3, 1, 40);
        let site = |position| Site {
            jobs: vec![],
            building: Building {
                template: "Power".into(),
                facing: 1.4,
            },
            position,
        };
        plans.copy(vec![
            site(Vec3::new(40., 0., 60.)),
            site(Vec3::new(120., 7., 50.)),
        ]);
        plans.stage(Vec3::new(140., 0., -20.), |v| v.z * 0.5);
        assert_eq!(plans.staged[1].position, Vec3::new(220., -15., -30.));
        assert_eq!(plans.staged[1].building.facing, 1.4);
        plans.staged.pop();
        assert_eq!(plans.layouts[0].len(), 2);
        plans.observe(3, 1, 10);
        assert!(plans.staged.is_empty() && plans.layouts.is_empty());
    }

    pub(super) fn layout(span: f32) -> Vec<Site> {
        [Vec3::ZERO, Vec3::new(span, 0., 5.), Vec3::new(0., 0., 40.)]
            .into_iter()
            .map(|position| Site {
                jobs: vec![],
                building: Building {
                    template: "Power".into(),
                    facing: 0.,
                },
                position,
            })
            .collect()
    }

    #[test]
    fn library_preview_and_recall_resolve_the_same_wrapped_or_stale_pin() {
        let mut plans = BuildPlans::default();
        assert_eq!(plans.saved_layout_index(Action::Library), None);
        plans.library.layouts = vec![("A".into(), layout(10.)), ("B".into(), layout(20.))];
        plans.saved_index = 3;
        plans.library.pinned_layouts[0] = Some("A".into());
        assert_eq!(plans.saved_layout_index(Action::Library), Some(1));
        assert_eq!(plans.saved_layout_index(Action::Recall(0)), Some(0));
        plans.library.layouts.remove(0);
        assert_eq!(plans.saved_layout_index(Action::Recall(0)), None);
    }

    #[test]
    fn planning_thumbnail_centers_one_site_and_keeps_the_layout_in_bounds() {
        let mut sites = layout(200.);
        assert_eq!(layout_points(&sites[..1]), vec![(90., 45.)]);
        let points = layout_points(&sites);
        assert_eq!(points[1].0 - points[0].0, 160.);
        assert_eq!(points[0].1 - points[2].1, 32.);
        for site in &mut sites {
            site.position += Vec3::new(1300., 15., 850.);
        }
        assert_eq!(layout_points(&sites), points);
    }

    #[test]
    fn modern_build_plans_transform_about_next_site_and_resample_height() {
        let mut plans = BuildPlans::default();
        plans.copy(layout(20.));
        let anchor = Vec3::new(80., 7., 100.);
        let height = |p: Vec3| p.z - p.x;
        plans.stage(anchor, height);
        let original = plans.staged.clone();
        assert!(plans.edit(Action::Rotate(false), height));
        assert_eq!(plans.staged[0].position, Vec3::new(80., 20., 100.));
        assert_eq!(plans.staged[1].position, Vec3::new(75., 45., 120.));
        assert!((plans.staged[1].building.facing.sin() + 1.).abs() < 0.0001);
        plans.edit(Action::Rotate(true), height);
        assert_eq!(plans.staged[1].position, original[1].position);
        plans.edit(Action::Flip(false), height);
        assert_eq!(plans.staged[1].position, Vec3::new(60., 45., 105.));
        assert!((plans.staged[1].building.facing.cos() + 1.).abs() < 0.0001);
        plans.edit(Action::Flip(true), height);
        assert_eq!(plans.staged[1].position, Vec3::new(60., 35., 95.));
        assert_eq!(plans.layouts[0], layout(20.));
    }

    #[test]
    fn modern_build_plans_keep_rejected_sites_and_never_restore_issued_sites() {
        let mut plans = BuildPlans::default();
        plans.copy(layout(10.));
        plans.stage(Vec3::ZERO, |_| 0.);
        let initial = plans.staged.clone();
        assert!(!plans.edit(Action::Prioritize(3), |_| 0.));
        plans.edit(Action::Prioritize(2), |_| 0.);
        assert_eq!(
            plans.staged,
            [initial[2].clone(), initial[0].clone(), initial[1].clone()]
        );
        plans.remove_issued(&[false, false, false]);
        assert!(plans.edit(Action::Undo, |_| 0.));
        assert_eq!(plans.staged, initial);
        assert!(plans.edit(Action::Redo, |_| 0.));
        plans.remove_issued(&[true, false, true]);
        assert_eq!(plans.staged, [initial[0].clone()]);
        assert!(plans.undo.is_empty() && plans.redo.is_empty());
        plans.edit(Action::Undo, |_| 0.);
        assert!(plans.staged.is_empty());
        plans.edit(Action::Redo, |_| 0.);
        assert_eq!(plans.staged, [initial[0].clone()]);
        plans.edit(Action::Undo, |_| 0.);
        plans.edit(Action::Redo, |_| 0.);
        plans.edit(Action::Skip, |_| 0.);
        assert!(plans.edit(Action::Undo, |_| 0.));
        plans.edit(Action::Flip(false), |_| 0.);
        assert!(!plans.edit(Action::Redo, |_| 0.));
    }

    #[test]
    fn modern_build_plans_clipboard_cycles_distinct_layouts_at_same_anchor() {
        let mut plans = BuildPlans::default();
        for n in 1..=10 {
            plans.copy(layout(n as f32));
        }
        plans.copy(layout(10.));
        assert_eq!(plans.layouts.len(), 8);
        let origin = Vec3::new(80., 0., -20.);
        plans.stage(origin, |_| 0.);
        plans.edit(Action::Browse(true), |_| 0.);
        assert_eq!(plans.staged[0].position, origin);
        assert_eq!(plans.staged[1].position.x, 83.);
        plans.edit(Action::Browse(false), |_| 0.);
        assert_eq!(plans.staged[1].position.x, 90.);
        for _ in 0..20 {
            plans.edit(Action::Rotate(false), |_| 0.);
        }
        assert_eq!(plans.undo.len(), 16);
        plans.observe(4, 2, 10);
        assert!(plans.staged.is_empty() && plans.layouts.is_empty() && plans.undo.is_empty());
    }

    #[test]
    fn planning_library_is_profile_local_and_preserves_corrupt_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = Some(root.path());
        let mut data = Library::default();
        data.layouts.push(("Depot".into(), layout(24.)));
        data.favorites[2] = Some(data.layouts[0].1[0].building.clone());
        data.pinned_layouts[0] = Some("Depot".into());
        data.save(dir).unwrap();
        let saved = Library::load(dir);
        assert_eq!(saved.layouts, data.layouts);
        assert_eq!(saved.favorites, data.favorites);
        assert_eq!(saved.pinned_layouts, data.pinned_layouts);
        let path = root.path().join("BuildLibrary.json");
        std::fs::write(&path, b"broken").unwrap();
        assert!(Library::load(dir).save(dir).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"broken");
    }
    #[test]
    fn modern_build_plans_do_not_steal_control_groups() {
        for n in ["1", "2", "3", "4"] {
            for (control, alt, shift) in [
                (true, false, false),
                (false, true, false),
                (false, false, true),
                (true, false, true),
            ] {
                assert_eq!(
                    shortcut(
                        n,
                        gpui::Modifiers {
                            control,
                            alt,
                            shift,
                            ..Default::default()
                        }
                    ),
                    None
                );
            }
        }
    }
}
