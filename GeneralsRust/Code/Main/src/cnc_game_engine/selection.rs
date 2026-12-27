#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

/// The cycle ID can differ from the selection in retail mode, where a
/// contained idle worker selects and focuses its transport.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SelectionCycleTarget {
    cycle_id: ObjectId,
    selection_id: ObjectId,
    focus_position: glam::Vec3,
}

/// C++ `ALLOW_SHRUBBERY_TARGET` / `ALLOW_MINE_TARGET` (`Command.h`).
const CMD_ALLOW_SHRUBBERY_TARGET: u32 = 0x0000_0010;
const CMD_ALLOW_MINE_TARGET: u32 = 0x0000_0800;

/// Live-host analog of leftover `ContextPickProfile` mine/shrubbery/force-attack bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct HostContextPickProfile {
    include_mines: bool,
    include_shrubbery: bool,
    include_force_attackable: bool,
}

/// C++ `getPickTypesForContext` / `getPickTypesForCurrentSelection`
/// (`SelectionInfo.cpp:227-295`). Always `PICK_TYPE_SELECTABLE`; force-attack
/// adds `PICK_TYPE_FORCEATTACKABLE`. An armed GUI command owns the extra
/// mine/shrubbery bits; otherwise force-attack + a `DAMAGE_FLAME` weapon adds
/// shrubbery. Disarm no longer auto-picks mines.
pub(super) fn host_context_pick_profile(
    force_attack_mode: bool,
    armed_gui_command_options: Option<u32>,
    selection_has_flame: bool,
) -> HostContextPickProfile {
    let mut profile = HostContextPickProfile::default();
    if force_attack_mode {
        profile.include_force_attackable = true;
    }
    if let Some(options) = armed_gui_command_options {
        if options & CMD_ALLOW_MINE_TARGET != 0 {
            profile.include_mines = true;
        }
        if options & CMD_ALLOW_SHRUBBERY_TARGET != 0 {
            profile.include_shrubbery = true;
        }
    } else if force_attack_mode && selection_has_flame {
        profile.include_shrubbery = true;
    }
    profile
}

fn presentation_is_mine_pick(o: &crate::presentation_frame::RenderableObject) -> bool {
    use crate::game_logic::KindOf;
    o.has_mine
        || crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::Mine)
        || crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::DemoTrap)
}

fn presentation_is_shrubbery_pick(o: &crate::presentation_frame::RenderableObject) -> bool {
    crate::presentation_frame::PresentationFrame::object_has_kind(
        o,
        crate::game_logic::KindOf::Shrubbery,
    )
}

fn presentation_is_force_attackable_pick(o: &crate::presentation_frame::RenderableObject) -> bool {
    use crate::game_logic::KindOf;
    o.is_force_attackable
        || crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::ForceAttackable)
}

fn profile_widens_presentation(
    o: &crate::presentation_frame::RenderableObject,
    profile: HostContextPickProfile,
) -> bool {
    (profile.include_mines && presentation_is_mine_pick(o))
        || (profile.include_shrubbery && presentation_is_shrubbery_pick(o))
        || (profile.include_force_attackable && presentation_is_force_attackable_pick(o))
}

fn profile_has_widened_bits(profile: HostContextPickProfile) -> bool {
    profile.include_mines || profile.include_shrubbery || profile.include_force_attackable
}

/// Nearest mine/shrubbery/force-attackable under the cursor when the pick profile widens.
#[cfg(test)]
pub(super) fn pick_widened_context_target(
    frame: &crate::presentation_frame::PresentationFrame,
    position: glam::Vec3,
    player_team: Option<crate::game_logic::Team>,
    base_selection_radius: f32,
    profile: HostContextPickProfile,
) -> Option<ObjectId> {
    if !profile_has_widened_bits(profile) {
        return None;
    }

    let mut best: Option<(ObjectId, f32)> = None;
    for o in &frame.objects {
        if o.destroyed {
            continue;
        }
        if frame.box_pick_hides_non_local(o) {
            continue;
        }
        if !profile_widens_presentation(o, profile) {
            continue;
        }

        let distance = o.position.distance(position);
        let radius = base_selection_radius.max(o.selection_radius);
        if distance > radius {
            continue;
        }
        if best.is_none_or(|(_, best_d)| distance < best_d) {
            best = Some((o.id, distance));
        }
    }
    best.map(|(id, _)| id)
}

fn pick_widened_context_target_along_ray(
    frame: &crate::presentation_frame::PresentationFrame,
    profile: HostContextPickProfile,
    hit: impl Fn(&crate::presentation_frame::RenderableObject) -> Option<f32>,
) -> Option<ObjectId> {
    if !profile_has_widened_bits(profile) {
        return None;
    }
    let mut best: Option<(ObjectId, f32)> = None;
    for o in &frame.objects {
        if o.destroyed {
            continue;
        }
        if frame.box_pick_hides_non_local(o) {
            continue;
        }
        if !profile_widens_presentation(o, profile) {
            continue;
        }

        let Some(t) = hit(o) else {
            continue;
        };
        if best.is_none_or(|(_, best_t)| t < best_t) {
            best = Some((o.id, t));
        }
    }
    best.map(|(id, _)| id)
}

fn closer_presentation_pick_along_ray(
    frame: &crate::presentation_frame::PresentationFrame,
    hit: impl Fn(&crate::presentation_frame::RenderableObject) -> Option<f32>,
    standard: Option<ObjectId>,
    extra: Option<ObjectId>,
) -> Option<ObjectId> {
    let hit_t = |id: ObjectId| frame.objects.by_id(id).and_then(&hit);
    match (standard, extra) {
        (Some(s), Some(e)) if s != e => {
            let st = hit_t(s).unwrap_or(f32::MAX);
            let et = hit_t(e).unwrap_or(f32::MAX);
            if et < st { Some(e) } else { Some(s) }
        }
        (s, e) => s.or(e),
    }
}

fn project_world_to_screen(
    view_projection: glam::Mat4,
    position: glam::Vec3,
    viewport_width: f32,
    viewport_height: f32,
) -> Option<glam::Vec2> {
    let clip = view_projection * position.extend(1.0);
    if !clip.is_finite() || clip.w <= f32::EPSILON {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !ndc.is_finite() || !(0.0..=1.0).contains(&ndc.z) {
        return None;
    }
    let screen = glam::Vec2::new(
        (ndc.x + 1.0) * 0.5 * viewport_width,
        (1.0 - ndc.y) * 0.5 * viewport_height,
    );
    screen.is_finite().then_some(screen)
}

#[cfg(feature = "game_client")]
fn opaque_see_thru_chain(
    mut window: Option<std::rc::Rc<std::cell::RefCell<game_client::gui::GameWindow>>>,
) -> Vec<bool> {
    let mut chain = Vec::new();
    while let Some(current) = window {
        let guard = current.borrow();
        chain.push(
            guard
                .get_status()
                .contains(game_client::gui::WindowStatus::SEE_THRU),
        );
        window = guard.get_parent();
    }
    chain
}

/// Mirror `InGameUI::selectNextIdleWorker`: only exactly one currently
/// selected idle worker advances; any empty, multi, or unrelated selection
/// starts from the first worker.
fn select_next_idle_worker_target(
    targets: &[SelectionCycleTarget],
    selected: &[ObjectId],
) -> Option<SelectionCycleTarget> {
    let first = *targets.first()?;
    if selected.len() != 1 {
        return Some(first);
    }

    let selected_worker = selected[0];
    let Some(index) = targets
        .iter()
        .position(|target| target.cycle_id == selected_worker)
    else {
        return Some(first);
    };
    Some(targets[(index + 1) % targets.len()])
}

/// Start at the candidate nearest the current view. After the first jump the
/// camera has moved, so continue in stable ID order to reach every candidate
/// exactly once, even when several of them occupy the same screen position.
fn modern_cycle_target(
    targets: &[SelectionCycleTarget],
    selected: &[ObjectId],
    center: glam::Vec3,
    backwards: bool,
) -> Option<SelectionCycleTarget> {
    if let [id] = selected
        && let Some(i) = targets.iter().position(|t| t.cycle_id == *id)
    {
        let step = if backwards { targets.len() - 1 } else { 1 };
        return Some(targets[(i + step) % targets.len()]);
    }
    let distance = |t: &SelectionCycleTarget| {
        let delta = t.focus_position - center;
        delta.x * delta.x + delta.z * delta.z
    };
    targets.iter().copied().min_by(|a, b| {
        distance(a)
            .total_cmp(&distance(b))
            .then(a.cycle_id.0.cmp(&b.cycle_id.0))
    })
}

/// A local effect, projectile or hidden passenger must never pull the
/// overview camera away from the force the player can actually select.
pub(super) fn modern_local_focus_target(
    frame: &crate::presentation_frame::PresentationFrame,
    object: &crate::presentation_frame::RenderableObject,
) -> bool {
    frame.is_owned_by_local(object)
        && !object.destroyed
        && !object.drawable_hidden
        && object.position.is_finite()
        && crate::unit_control::UnitControlSystem::presentation_is_selectable(object)
}

/// Shift edits the controllable roster. Looking at another player must never
/// put their units in an order. A missed add leaves the existing group alone.
/// Keep the lead unit and append newcomers in the order the player picked them.
pub(super) fn extend_local_selection(
    frame: &crate::presentation_frame::PresentationFrame,
    current: Vec<ObjectId>,
    additions: Vec<ObjectId>,
) -> Option<Vec<ObjectId>> {
    use crate::presentation_frame::PresentationFrame;

    let selectable = |id: &ObjectId| {
        frame.objects.by_id(*id).is_some_and(|o| modern_local_focus_target(frame, o))
    };
    let mobile = |id: &ObjectId| {
        frame.objects.by_id(*id).is_some_and(PresentationFrame::presentation_is_mass_selectable)
    };
    let mut incoming = additions.into_iter().filter(selectable).peekable();
    incoming.peek()?;
    let mut seen = std::collections::HashSet::new();
    let mut result: Vec<_> = current
        .iter()
        .copied()
        .filter(selectable)
        .chain(incoming)
        .filter(|id| seen.insert(*id))
        .collect();
    // A stray corner of a factory must not change the command palette for
    // an army. Multiple factories can still be grouped for rally orders.
    if result.iter().any(mobile) {
        // Keep deliberately selected construction sites with their builders
        // so Resume Construction can name both the source and target.
        let has_builder = result.iter().any(|id| {
            frame.objects.by_id(*id).is_some_and(super::ui_commands::object_is_construct_builder)
        });
        result.retain(|id| {
            mobile(id) || (has_builder && frame.objects.by_id(*id).is_some_and(|o| o.under_construction))
        });
    }
    (result != current).then_some(result)
}

/// Only a selection gesture can look past a structure. Context orders,
/// placement, hover and command targeting retain their original ray hits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScreenPick {
    Standard,
    ModernSelection,
    Context,
    Hover,
}

fn prefer_mobile_over_structure(
    frame: &crate::presentation_frame::PresentationFrame,
    picked: ObjectId,
    hit: impl Fn(&crate::presentation_frame::RenderableObject) -> Option<f32>,
    blocked: impl Fn(ObjectId) -> bool,
) -> ObjectId {
    if frame.objects.matching(picked, |o| o.is_structure).is_none() {
        return picked;
    }
    frame
        .objects
        .iter()
        .filter(|o| o.is_mobile && !o.is_structure && modern_local_focus_target(frame, o))
        .filter_map(|o| {
            let t = hit(o)?;
            (t.is_finite() && t >= 0.0 && !blocked(o.id)).then_some((t, o.id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)))
        .map_or(picked, |(_, id)| id)
}

/// Modern shortcuts operate on controllable objects, even in a mirror match.
/// Only the selected category participates, so inspecting a building cannot
/// prevent a switch to builders or units.
fn modern_cycle_candidates(
    frame: &crate::presentation_frame::PresentationFrame,
    matches: impl Fn(&crate::presentation_frame::RenderableObject) -> bool,
) -> Vec<SelectionCycleTarget> {
    let mut targets: Vec<_> = frame
        .objects
        .iter()
        .filter(|o| modern_local_focus_target(frame, o) && matches(o))
        .map(|o| SelectionCycleTarget {
            cycle_id: o.id,
            selection_id: o.id,
            focus_position: o.position,
        })
        .collect();
    targets.sort_unstable_by_key(|target| target.cycle_id.0);
    targets.dedup_by_key(|target| target.cycle_id);
    targets
}

/// Combat shortcuts use the actual weapons and roles in the displayed frame.
/// An empty troop carrier becomes a combat unit when its riders can fire.
fn modern_combat_unit(unit: &crate::presentation_frame::RenderableObject) -> bool {
    use crate::presentation_frame::PresentationFrame;

    unit.is_mobile
        && (unit.has_weapon || unit.has_secondary_weapon || unit.armed)
        && !unit.under_construction
        && !unit.disabled_unmanned
        && unit.position.is_finite()
        && !PresentationFrame::is_select_all_disqualified(unit)
        && !PresentationFrame::object_has_kind(unit, KindOf::Worker)
        && !PresentationFrame::object_has_kind(unit, KindOf::Projectile)
}

/// An assigned guard or a unit waiting for its path can be standing still.
/// Both idle shortcuts must leave those orders alone.
fn modern_idle_combat_unit(unit: &crate::presentation_frame::RenderableObject) -> bool {
    modern_combat_unit(unit)
        && unit.ai_state_ordinal == AIState::Idle.to_ordinal()
        && !unit.disabled
        && !unit.parachuting
        && !unit.moving
        && !unit.attacking
        && unit.move_destination.is_none()
        && unit.attack_target.is_none()
        && unit.guard_target.is_none()
        && unit.guard_position.is_none()
}

/// Both the Modern badge and the cycle command use this predicate. Retail
/// worker cycling also admits harvesters and hackers, which cannot build.
pub(super) fn modern_idle_builder(
    frame: &crate::presentation_frame::PresentationFrame,
    worker: &crate::presentation_frame::RenderableObject,
) -> bool {
    worker.is_mobile
        && worker.contained_by.is_none()
        && !worker.drawable_hidden
        && worker.position.is_finite()
        && !worker.destroyed
        && !worker.sold
        && !worker.disabled
        && !worker.idle_worker_removed
        && !worker.is_dozer_task_pending
        && !worker.under_construction
        && worker.move_destination.is_none()
        && worker.attack_target.is_none()
        && worker.ai_state_ordinal == 0
        && frame.is_owned_by_local(worker)
        && crate::unit_control::UnitControlSystem::presentation_is_selectable(worker)
        && super::ui_commands::object_is_construct_builder(worker)
}

/// Build the stable local idle-worker list from frozen host data without
/// reading legacy GameLogic globals.  C++ selects a containing object when an
/// idle worker is contained, so validate and retain that selectable container
/// as the target while preserving the worker id for cycle order.
fn idle_worker_selection_targets_from_presentation(
    frame: &crate::presentation_frame::PresentationFrame,
    builders_only: bool,
) -> Vec<SelectionCycleTarget> {
    use crate::presentation_frame::PresentationFrame;
    use crate::unit_control::UnitControlSystem;

    let mut targets: Vec<_> = frame
        .objects
        .iter()
        .filter_map(|worker| {
            if builders_only {
                return modern_idle_builder(frame, worker).then_some(SelectionCycleTarget {
                    cycle_id: worker.id,
                    selection_id: worker.id,
                    focus_position: worker.position,
                });
            }
            let idle_worker = frame.is_owned_by_local(worker)
                && !worker.destroyed
                && !worker.sold
                && PresentationFrame::presentation_is_worker_like(worker)
                && worker.move_destination.is_none()
                && worker.attack_target.is_none()
                && !worker.under_construction
                && worker.ai_state_ordinal == 0;
            idle_worker.then_some(())?;

            let target = match worker.contained_by {
                Some(container_id) => frame.objects.by_id(container_id)?,
                None => worker,
            };
            (frame.is_owned_by_local(target) && UnitControlSystem::presentation_is_selectable(target))
                .then_some(())?;

            Some(SelectionCycleTarget {
                cycle_id: worker.id,
                selection_id: target.id,
                focus_position: target.position,
            })
        })
        .collect();
    // The host presentation has no live `ObjectList` ownership.  Preserve a
    // stable deterministic order for C++ first/next/wrap semantics.
    targets.sort_by_key(|target| target.cycle_id.0);
    targets
}

/// Preserve the lead unit. Older squad records can include duplicate members
/// as well as units that have since changed hands or boarded a transport.
pub(super) fn modern_group_members(
    frame: &crate::presentation_frame::PresentationFrame,
    ids: &[ObjectId],
) -> Vec<ObjectId> {
    let mut seen = game_engine::common::fast_hash::FxHashSet::default();
    ids.iter()
        .copied()
        .filter(|&id| {
            seen.insert(id)
                && frame.objects.by_id(id).is_some_and(|o| modern_local_focus_target(frame, o))
        })
        .collect()
}

/// A squad can outlive its members or be reassigned between logic ticks.
/// Traverse the digit slots once, skipping any with no selectable units.
fn next_control_group(
    world: &GameLogic,
    frame: &crate::presentation_frame::PresentationFrame,
    player_id: u32,
    current: Option<u8>,
    backwards: bool,
    modern: bool,
) -> Option<(u8, Vec<ObjectId>)> {
    const COUNT: u8 = crate::game_logic::Player::HOTKEY_SQUAD_COUNT as u8;
    let mut slot = current
        .filter(|&n| n < COUNT)
        .unwrap_or(if backwards { 0 } else { COUNT - 1 });
    let step = if backwards { COUNT - 1 } else { 1 };
    for _ in 0..COUNT {
        slot = (slot + step) % COUNT;
        let stored = world.pending_hotkey_squad(player_id, slot)?;
        if stored.is_empty() {
            continue;
        }
        let selection = if modern {
            modern_group_members(frame, &stored)
        } else {
            frame.filter_live_squad_ids(&stored, true)
        };
        if !selection.is_empty() {
            return Some((slot, selection));
        }
    }
    None
}

impl CnCGameEngine {
    pub(super) fn host_selection_has_flame_weapon(&self) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let selected = self.ui_selected_ids(self.current_player_id);
        selected.iter().any(|&id| {
            frame.objects.matching(id, |object| object.has_flame_weapon).is_some()
        })
    }

    /// C++ `W3DView::pickDrawable` + point `iterateDrawablesInRegion`.
    pub(super) fn host_pick_object_at_cursor(&self, command_context: bool) -> Option<ObjectId> {
        self.host_pick_object_at_screen(self.mouse_position, command_context)
    }

    pub(super) fn host_pick_object_at_screen(
        &self,
        screen: (f32, f32),
        command_context: bool,
    ) -> Option<ObjectId> {
        let mode = if command_context {
            ScreenPick::Context
        } else {
            ScreenPick::Standard
        };
        self.host_pick_object_at_screen_ex(screen, mode)
    }

    pub(super) fn host_pick_selection_at_screen(&self, screen: (f32, f32)) -> Option<ObjectId> {
        let mode = if self.modern_camera_enabled() && self.use_alternate_mouse {
            ScreenPick::ModernSelection
        } else {
            ScreenPick::Standard
        };
        self.host_pick_object_at_screen_ex(screen, mode)
    }

    /// C++ `SelectionXlat.cpp:429` mouseover hardcodes `getPickTypesForContext(true)`.
    pub(super) fn host_pick_hover_object_at_cursor(&self) -> Option<ObjectId> {
        #[cfg(gpui_menu_native)]
        if self.native_bar_visible() && !self.mouse_cursor_seen {
            return None;
        }
        self.host_pick_object_at_screen_ex(self.mouse_position, ScreenPick::Hover)
    }

    fn host_pick_object_at_screen_ex(
        &self,
        screen: (f32, f32),
        mode: ScreenPick,
    ) -> Option<ObjectId> {
        let command_context = matches!(mode, ScreenPick::Context | ScreenPick::Hover);
        if self.host_pixel_blocked_by_opaque_window(screen) {
            return None;
        }
        let has_selected_units = !self.ui_selected_ids(self.current_player_id).is_empty();
        let frozen = self.last_presentation_frame.as_ref()?;
        let frame = match self.render_pipeline.presentation_frame() {
            Some(pipeline) if pipeline.frame.0 > frozen.frame.0 => pipeline,
            _ => frozen,
        };
        // Lead the snapshot poses to the live logic frame so a click lands
        // where the unit is, not where the stamp left it (velocity ×
        // elapsed frames; see pick_ray::extrapolated_pick_position).
        let now_logic_frame = u32::try_from(self.game_logic.get_current_frame())
            .unwrap_or(u32::MAX)
            .max(frame.frame.0);
        let (view_w, view_h) = self.tactical_viewport_size();
        let (ray_start, ray_end) = super::mouse::unproject_mouse_ray(
            self.displayed_view_matrix(),
            self.game_logic.session_view.camera.projection_matrix,
            self.tactical_pointer(screen),
            view_w,
            view_h,
        )?;
        let player_team = Some(frame.local_team());
        let prioritize_enemy_targets = command_context && has_selected_units;

        let force_attack_mode = self.meta_force_attack_held
            || self.keys_pressed.contains(&winit::keyboard::Key::Named(
                winit::keyboard::NamedKey::Control,
            ));
        let mut profile = host_context_pick_profile(
            force_attack_mode,
            self.host_armed_gui_command_options(),
            self.host_selection_has_flame_weapon(),
        );
        if mode == ScreenPick::Hover {
            profile.include_force_attackable = true;
        }
        let ray_dir = ray_end - ray_start;
        let hit = |object: &crate::presentation_frame::RenderableObject| {
            if let Some(sprite_hit) = self
                .render_pipeline
                .sprite_stack_pick_hit(object.id, ray_start, ray_dir)
            {
                return sprite_hit;
            }
            let t = crate::pick_ray::object_hit_along_ray(
                object,
                frame.frame.0,
                now_logic_frame,
                ray_start,
                ray_dir,
            )?;
            if object.pick_box_half_extents.is_some() {
                return self
                    .render_pipeline
                    .building_pick(object.id, ray_start, ray_end, t);
            }
            Some(t)
        };
        let standard = crate::pick_ray::pick_with_hits(
            frame,
            ray_start,
            ray_dir,
            player_team,
            prioritize_enemy_targets,
            hit,
        );
        let extra = pick_widened_context_target_along_ray(frame, profile, hit);
        let picked = closer_presentation_pick_along_ray(frame, hit, standard, extra)?;
        let picked = if mode == ScreenPick::ModernSelection && !profile_has_widened_bits(profile) {
            prefer_mobile_over_structure(frame, picked, hit, |id| {
                self.host_object_id_blocked_by_opaque_hud(id)
            })
        } else {
            picked
        };
        Some(picked)
            .filter(|&id| !self.host_object_id_blocked_by_opaque_hud(id))
            .map(|id| self.remap_ignored_in_gui_pick(frame, id))
    }

    fn remap_ignored_in_gui_pick(
        &self,
        frame: &crate::presentation_frame::PresentationFrame,
        id: ObjectId,
    ) -> ObjectId {
        // C++ InGameUI.cpp:2265-2278 — IGNORED_IN_GUI remaps to slaver/nexus.
        frame.objects.by_id(id)
            .filter(|o| crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::IgnoredInGui))
            .and_then(|o| o.producer_id)
            .unwrap_or(id)
    }

    pub(super) fn host_pixel_blocked_by_opaque_window(&self, screen: (f32, f32)) -> bool {
        #[cfg(gpui_menu_native)]
        if self.native_bar_visible() && !self.inside_tactical_view(screen) {
            return true;
        }
        self.host_window_chain_blocks_pick(screen)
    }

    fn host_window_chain_blocks_pick(&self, screen: (f32, f32)) -> bool {
        #[cfg(feature = "game_client")]
        {
            let x = screen.0 as i32;
            let y = screen.1 as i32;
            self.game_client
                .window_manager_owner()
                .with_manager_ref(|manager| {
                    crate::pick_ray::opaque_window_chain_blocks_pick(&opaque_see_thru_chain(
                        manager.get_window_under_cursor(x, y, false),
                    ))
                })
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
        }
    }

    pub(super) fn host_object_id_blocked_by_opaque_hud(&self, id: ObjectId) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let Some(object) = frame.objects.by_id(id) else {
            return false;
        };
        let (view_w, view_h) = self.tactical_viewport_size();
        let view_projection = self.game_logic.session_view.camera.projection_matrix
            * self.displayed_view_matrix();
        let Some(screen) =
            project_world_to_screen(view_projection, object.position, view_w, view_h)
        else {
            return false;
        };
        // Native HUD strips are outside the render viewport. The actual
        // pointer has already passed that check, so keep a visible vehicle
        // pickable when its center has just moved beyond the view edge.
        let origin = self.tactical_viewport_origin();
        self.host_window_chain_blocks_pick((screen.x + origin.0, screen.y + origin.1))
    }

    /// Retail `ControlBar.wnd:ButtonIdleWorker` and
    /// `IdleWorker.wnd:ButtonSelectNextIdleWorker` action.  This deliberately
    /// differs from the broader hotkey worker cycle: C++ considers idle
    /// workers only and always centers the tactical view on the selected
    /// worker (or its container).
    pub(super) fn host_select_next_idle_worker_from_control_bar(&mut self) {
        self.host_cycle_idle_worker(false);
    }

    pub(super) fn host_cycle_idle_worker(&mut self, backwards: bool) {
        let modern = self.modern_production_enabled();
        let (local_player_id, targets) = {
            let Some(frame) = self.last_presentation_frame.as_ref() else {
                return;
            };
            (
                frame.local_player_id,
                idle_worker_selection_targets_from_presentation(frame, modern),
            )
        };
        let target = if modern {
            modern_cycle_target(
                &targets,
                &self.selected_objects,
                self.game_logic.session_view.target,
                backwards,
            )
        } else {
            select_next_idle_worker_target(&targets, &self.selected_objects)
        };
        let Some(target) = target else {
            if modern {
                self.host_push_info_message("No idle builders.");
            }
            return;
        };

        self.host_set_selection(local_player_id, vec![target.selection_id]);
        self.play_sound_effect(SoundType::Select);
        if modern {
            self.modern_focus_group(target.focus_position);
        } else {
            self.host_center_camera_and_request_focus(target.focus_position);
        }
    }

    fn modern_cycle_selection(
        &mut self,
        delta: i32,
        matches: impl Fn(&crate::presentation_frame::RenderableObject) -> bool,
        empty: &str,
    ) {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let targets = modern_cycle_candidates(frame, matches);
        let Some(target) = modern_cycle_target(
            &targets,
            &self.selected_objects,
            self.game_logic.session_view.target,
            delta < 0,
        ) else {
            self.host_push_info_message(empty);
            return;
        };
        self.host_set_selection(frame.local_player_id, vec![target.selection_id]);
        self.modern_focus_group(target.focus_position);
        self.play_sound_effect(SoundType::Select);
    }

    /// Retail SELECT_NEXT/PREV_UNIT.
    pub(super) fn cycle_friendly_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(delta, |o| o.is_mobile, "No mobile units.");
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let all: Vec<ObjectId> = frame
            .objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && frame.is_owned_by_local(o)
                    && o.is_mobile
                    && o.contained_by.is_none()
                    && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
            })
            .map(|o| o.id)
            .collect();
        if all.is_empty() {
            return;
        }

        let next = if let Some(current) = self.selected_objects.first().copied() {
            // C++ CommandXlat.cpp:2396 — non-local inspect selection is a no-op.
            let Some(idx) = all.iter().position(|id| *id == current) else {
                return;
            };
            let n = all.len() as i32;
            let i = (idx as i32 + delta).rem_euclid(n) as usize;
            all[i]
        } else if delta >= 0 {
            all[0]
        } else {
            all[all.len() - 1]
        };

        let look = frame.objects.by_id(next).map(|o| o.position);
        self.host_set_selection(self.current_player_id, vec![next]);
        if let Some(pos) = look {
            self.host_player_look_at(pos);
        }
        self.play_sound_effect(SoundType::Select);
    }

    /// Retail SELECT_NEXT/PREV_WORKER — KINDOF_DOZER only, lookAt the chosen dozer.
    pub(super) fn cycle_friendly_worker_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| o.is_mobile && super::ui_commands::object_is_construct_builder(o),
                "No builders.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let workers: Vec<(ObjectId, glam::Vec3)> = frame
            .objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && frame.is_owned_by_local(o)
                    && o.contained_by.is_none()
                    && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
                    && crate::presentation_frame::PresentationFrame::object_has_kind(
                        o,
                        crate::game_logic::KindOf::Dozer,
                    )
                    && (delta >= 0 || o.is_mobile)
            })
            .map(|o| (o.id, o.position))
            .collect();
        if workers.is_empty() {
            return;
        }

        // Ascending ObjectId = oldest first. C++ NEXT from nothing picks oldest;
        // NEXT from current walks toward newer (+1).
        let next = if let Some(current) = self.selected_objects.first().copied() {
            let Some(idx) = workers.iter().position(|(id, _)| *id == current) else {
                return;
            };
            let n = workers.len() as i32;
            let i = (idx as i32 + delta).rem_euclid(n) as usize;
            workers[i]
        } else if delta >= 0 {
            workers[0]
        } else {
            workers[workers.len() - 1]
        };

        self.host_set_selection(self.current_player_id, vec![next.0]);
        self.host_player_look_at(next.1);
        self.play_sound_effect(SoundType::Select);
    }

    /// Resume unfinished construction with selected dozers (Alt+E).
    /// Via `host_resume_selected_construction`.
    pub(super) fn resume_selected_construction(&mut self) {
        // Thin wrapper — residual via host helper.
        self.host_resume_selected_construction()
    }

    /// Resume unfinished construction with selected dozers (Alt+E).
    pub(super) fn host_resume_selected_construction(&mut self) {
        // Host residual helper.
        let player_id = self.current_player_id;
        // selection/team via presentation-first helpers.
        let selected = self.ui_selected_ids(player_id);
        let team = self.local_team_for_ui();
        let unfinished: Vec<_> = selected
            .iter()
            .copied()
            .filter(|&id| {
                if let Some(frame) = self.last_presentation_frame.as_ref() {
                    frame.objects.iter().any(|o| {
                        o.id == id
                            && frame.is_owned_by_local(o)
                            && !o.destroyed
                            && o.under_construction
                            && !o.sold
                    })
                } else {
                    // Presentation required (no live dual-read).
                    false
                }
            })
            .collect();
        let dozers: Vec<_> = selected
            .iter()
            .copied()
            .filter(|&id| {
                if let Some(frame) = self.last_presentation_frame.as_ref() {
                    frame.objects.iter().any(|o| {
                        o.id == id
                            && frame.is_owned_by_local(o)
                            && !o.destroyed
                            && crate::presentation_frame::PresentationFrame::presentation_is_worker_like(
                                o,
                            )
                    })
                } else {
                    // Presentation required (no live dual-read).
                    false
                }
            })
            .collect();
        // If only unfinished selected, pick all team dozers idle residual.
        let mut builders = dozers;
        if builders.is_empty() {
            builders = if let Some(frame) = self.last_presentation_frame.as_ref() {
                frame.alive_selectable_friendly_idle_worker_ids(team)
            } else {
                // Presentation required (no live get_objects dual-read).
                Vec::new()
            };
        }
        let target = unfinished.first().copied().or_else(|| {
            // Fall back to cycled unfinished if selection is dozers only.
            if let Some(frame) = self.last_presentation_frame.as_ref() {
                frame
                    .alive_selectable_friendly_unfinished_ids(team)
                    .into_iter()
                    .next()
            } else {
                // Presentation required (no live get_objects dual-read).
                None
            }
        });
        let Some(target_id) = target else {
            return;
        };
        if builders.is_empty() {
            return;
        }
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::ResumeConstruction { target_id },
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: builders,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
        // C++ resume construction has no invented HUD toast.
    }

    /// Keep cycling stable as damage, production and readiness change.
    fn cycle_selection_by_id(&mut self, mut ids: Vec<ObjectId>, delta: i32) {
        ids.sort_unstable_by_key(|id| id.0);
        if ids.is_empty() {
            return;
        }

        let next = if let Some(current) = self.selected_objects.first().copied() {
            ids.iter()
                .position(|id| *id == current)
                .map(|idx| {
                    let n = ids.len() as i32;
                    let i = (idx as i32 + delta).rem_euclid(n) as usize;
                    ids[i]
                })
                .unwrap_or(ids[0])
        } else if delta >= 0 {
            ids[0]
        } else {
            ids[ids.len() - 1]
        };

        let cam_pos = self.last_presentation_frame.as_ref()
            .and_then(|frame| frame.objects.matching(next, |o| !o.destroyed))
            .map(|o| o.position);
        self.host_set_selection(self.current_player_id, vec![next]);
        self.play_sound_effect(SoundType::Select);
        if let Some(pos) = cam_pos {
            self.host_player_look_at(pos);
        }
    }

    pub(super) fn cycle_damaged_structure_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| {
                    o.is_structure
                        && !o.under_construction
                        && o.health_max > 0.
                        && o.health_current + 1e-3 < o.health_max
                },
                "No damaged structures.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_damaged_structure_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// C++ `ControlBar::togglePurchaseScience` / leftover `on_generals_button`.
    /// Alt+G and empty-name PurchaseScience open the promotion screen only;
    /// purchase is the clicked science (`GameLogicDispatch` attemptToPurchaseScience).
    pub(super) fn try_purchase_next_generals_science(&mut self) {
        #[cfg(feature = "game_client")]
        {
            game_client::helpers::TheControlBar::toggle_purchase_science(
                self.game_client
                    .in_game_ui_subsystem_mut()
                    .expect("receiving native UI"),
            );
        }
    }

    /// Cycle idle friendly combat units (Ctrl+Alt+, / .).
    pub(super) fn cycle_idle_military_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(delta, modern_idle_combat_unit, "No idle combat units.");
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_idle_military_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// Select all friendly units currently repairing (Ctrl+Alt+R).
    pub(super) fn select_all_repairing_units(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_repairing_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    pub(super) fn select_all_idle_military(&mut self) {
        if self.modern_production_enabled() {
            return self.select_modern_combat(modern_idle_combat_unit, "No idle combat units.");
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();

        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_idle_military_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
    }

    /// Select all friendly harvesters / supply collectors (Ctrl+Shift+I).
    pub(super) fn select_all_harvesters(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();

        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_harvester_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Select idle friendly harvesters (Ctrl+Alt+I).
    pub(super) fn select_idle_harvesters(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_idle_harvester_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Cycle construction panel tab (`[` / `]`).
    pub(super) fn cycle_construction_tab(&mut self, delta: i32) {
        use crate::ui::ConstructionTab;
        if !self.game_hud_mut().construction_panel.is_visible() {
            return;
        }
        let tabs = [
            ConstructionTab::Buildings,
            ConstructionTab::Infantry,
            ConstructionTab::Vehicles,
            ConstructionTab::Aircraft,
        ];
        let cur = self.game_hud_mut().construction_panel.current_tab();
        let idx = tabs.iter().position(|t| *t == cur).unwrap_or(0) as i32;
        let n = tabs.len() as i32;
        let next = (((idx + delta) % n) + n) % n;
        let tab = tabs[next as usize];
        self.game_hud_mut().construction_panel.force_tab(tab);
    }

    /// Select friendly units near camera (on-screen residual, Ctrl+Alt+A).

    /// Select all friendly structures (Ctrl+Alt+S).
    pub(super) fn select_all_friendly_structures(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let mut ids: Vec<crate::game_logic::ObjectId> = Vec::new();
        for o in &frame.objects {
            if frame.is_owned_by_local(o)
                && o.is_structure
                && !o.destroyed
                && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
            {
                ids.push(o.id);
            }
        }
        ids.sort_by_key(|id| id.0);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Adjust guard radius on selected guarding units (Alt+[ / ]).

    /// Clear movement path / waypoints on selection (Alt+Z).
    pub(super) fn clear_selected_path_waypoints(&mut self) {
        // Selection via presentation-first ui_selected_ids; mutation via GameLogic API.
        let selected = self.ui_selected_ids(self.current_player_id);
        if selected.is_empty() {
            if self.sticky_waypoint_mode {
                self.sticky_waypoint_mode = false;
            }
            return;
        }
        let mut any = false;
        self.planned_orders.clear_for(&selected);
        for id in selected {
            if self.host_clear_unit_movement_path(id) {
                any = true;
            }
        }
        if self.sticky_waypoint_mode {
            self.sticky_waypoint_mode = false;
            any = true;
        }
        if any {
            self.play_sound_effect(SoundType::Command);
        }
    }

    /// Cycle damaged friendly mobile units (Ctrl+Alt+Up/Down).
    pub(super) fn cycle_damaged_unit_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| {
                    o.is_mobile
                        && !o.is_structure
                        && o.health_max > 0.
                        && o.health_current + 1e-3 < o.health_max
                },
                "No damaged units.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_damaged_unit_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    pub(super) fn adjust_selected_guard_radius(&mut self, delta: f32) {
        // Selection via presentation-first ui_selected_ids; mutation via GameLogic API.
        let selected = self.ui_selected_ids(self.current_player_id);
        if selected.is_empty() {
            return;
        }
        for id in selected {
            let _ = self.host_adjust_unit_guard_radius(id, delta);
        }
    }

    /// Select all friendly combat units (exclude workers/dozers/supply).

    /// Select all friendly units currently moving (Ctrl+Alt+M).

    /// Select all friendly units currently attacking (Ctrl+Alt+T).
    pub(super) fn select_all_friendly_attacking(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_attacking_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Issue Stop to all friendly mobile units (Ctrl+Alt+S is structures).
    /// Ctrl+Shift+Period residual: stop everything friendly.

    /// Runtime-host residual: ensure at least one local mobile is selected.
    pub(super) fn ensure_host_mobile_selection(&mut self) {
        if !self.selected_objects.is_empty() {
            return;
        }
        // Auto-pick first friendly mobile is opt-in only (default fail-closed).
        // Retail commands require a real selection. Vertical-slice smoke already
        // issues select_local_unit / box_select before movement commands.
        // Opt in: GENERALS_RUNTIME_HOST_AUTO_SELECT_MOBILE=1.
        let allow_auto_select = std::env::var_os("GENERALS_RUNTIME_HOST_AUTO_SELECT_MOBILE")
            .is_some_and(|v| {
                let s = v.to_string_lossy();
                !(s.is_empty()
                    || s == "0"
                    || s.eq_ignore_ascii_case("false")
                    || s.eq_ignore_ascii_case("no"))
            });
        if !allow_auto_select {
            return;
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let id = frame
            .alive_selectable_friendly_mobile_ids(team)
            .into_iter()
            .next();
        if let Some(id) = id {
            self.host_set_selection(self.current_player_id, vec![id]);
        }
    }

    /// Via `host_stop_all_friendly_units`.
    pub(super) fn stop_all_friendly_units(&mut self) {
        // Thin wrapper — residual via host helper.
        self.host_stop_all_friendly_units()
    }

    pub(super) fn host_stop_all_friendly_units(&mut self) {
        // Host residual helper.
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_friendly_stoppable_ids(team);
        if ids.is_empty() {
            return;
        }
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::Stop,
            player_id: self.current_player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: ids.clone(),
            modifier_keys: crate::command_system::ModifierKeys {
                ctrl: true,
                shift: true,
                alt: false,
            },
        });
    }

    pub(super) fn select_all_friendly_moving(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_moving_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }
    /// Select friendly transports currently carrying units (Ctrl+Alt+J).
    pub(super) fn select_all_occupied_transports(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let mut ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_occupied_transport_ids(team);
        ids.dedup();
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Select structures that currently hold garrisoned units residual (Ctrl+Alt+U).
    pub(super) fn select_all_garrisoned_structures(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let mut ids: Vec<crate::game_logic::ObjectId> = Vec::new();
        {
            for o in frame.garrisoned_structures() {
                if frame.is_owned_by_local(o) && !o.destroyed {
                    ids.push(o.id);
                }
            }
        };
        ids.sort_by_key(|id| id.0);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Select all friendly veteran+ units (Ctrl+Alt+E).

    /// Ctrl+Shift+Tab advances through control groups. Alt reverses direction.
    pub(super) fn cycle_control_group_selection(&mut self, backwards: bool) {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let Some((group_num, selection)) = next_control_group(
            &self.game_logic,
            frame,
            self.current_player_id,
            self.last_control_group_select.map(|(slot, _)| slot),
            backwards,
            self.modern_camera_enabled(),
        ) else {
            return;
        };
        self.host_set_selection(self.current_player_id, selection);
        self.last_control_group_select = Some((group_num, self.game_logic.get_frame()));
        self.play_sound_effect(SoundType::Select);
    }

    /// Select all friendly effectively stealthed units (Ctrl+Alt+K).
    pub(super) fn select_all_friendly_stealthed(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_stealthed_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    pub(super) fn select_all_friendly_veterans(&mut self) {
        use crate::game_logic::VeterancyLevel;
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_veteran_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Select aircraft currently docked/parked (Ctrl+Alt+W).
    pub(super) fn select_all_docked_aircraft(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_docked_aircraft_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Cycle friendly producers with a non-empty queue (Ctrl+Alt+P).
    pub(super) fn cycle_busy_producer_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| o.is_structure && !o.production_queue.is_empty(),
                "No buildings with queued production.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_busy_producer_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// Select all friendly units currently patrolling (Ctrl+Alt+Y).
    pub(super) fn select_all_friendly_patrolling(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_patrolling_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Select all friendly units currently gathering (Ctrl+Alt+H).
    pub(super) fn select_all_friendly_gathering(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_gathering_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    /// Cycle structures with ready special power (Ctrl+Alt+V).
    pub(super) fn cycle_ready_special_power_structure(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| o.is_structure && o.special_power_ready && !o.disabled && !o.under_construction,
                "No structures with a ready special power.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_ready_special_power_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// Select all friendly units currently guarding (Ctrl+Alt+G).
    pub(super) fn select_all_friendly_guarding(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_guarding_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    pub(super) fn toggle_health_bars_hotkey(&mut self) {
        self.show_health_bars = !self.show_health_bars;
    }

    fn select_modern_combat(
        &mut self,
        matches: fn(&crate::presentation_frame::RenderableObject) -> bool,
        empty: &str,
    ) {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let ids = frame.alive_selectable_friendly_filtered_ids(frame.local_team(), matches);
        if ids.is_empty() {
            self.host_push_info_message(empty);
            return;
        }
        self.host_set_selection(frame.local_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    pub(super) fn select_all_friendly_combat(&mut self) {
        if self.modern_production_enabled() {
            return self.select_modern_combat(modern_combat_unit, "No combat units.");
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_combat_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    pub(super) fn select_all_friendly_on_screen(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let selection = frame.filter_ids_on_screen(
            &frame.alive_selectable_friendly_ids(team),
            self.displayed_view_matrix(),
            self.game_logic.session_view.camera.projection_matrix,
            glam::Vec2::from(self.tactical_viewport_size()),
        );
        if selection.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, selection);
        self.play_sound_effect(SoundType::Select);
    }

    /// Select friendly dozers/workers currently constructing (Ctrl+Alt+B).
    pub(super) fn select_all_constructing_workers(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids: Vec<crate::game_logic::ObjectId> =
            frame.alive_selectable_friendly_constructing_worker_ids(team);
        if ids.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    pub(super) fn toggle_camera_follow_selection(&mut self) {
        // Presentation freeze owns follow-active residual when installed
        // (`camera_follow_position`; no live `camera_follow_object_id` dual-read).
        // Command authority still writes `set_camera_follow_object` for host follow state.
        // Follow-active via presentation_or_boot helper.
        let follow_active = self.presentation_or_boot_camera_follow_active();
        if follow_active {
            self.host_set_camera_follow_object(None);
            return;
        }
        let id = self.ui_selection_seed_id();
        let Some(id) = id else {
            return;
        };
        self.host_set_camera_follow_object(Some(id));
    }

    /// Retail SELECT_ALL (KEY_Q).
    /// C++ `InGameUI::selectAllUnitsByType`: screen pass then map fallback
    /// (`InGameUI.cpp:4877`). CommandXlat excludes DOZER/HARVESTER/IGNORES_SELECT_ALL
    /// and 1.03-incompatible current selection.
    pub(super) fn select_all_friendly_units(&mut self) {
        self.select_all_units_by_type(false);
    }

    fn select_all_units_by_type(&mut self, aircraft_only: bool) {
        let (incompatible, current, candidates, on_screen) = {
            let Some(frame) = self.last_presentation_frame.as_ref() else {
                return;
            };
            let current = self.ui_selected_ids(self.current_player_id);
            let incompatible = current.iter().any(|id| {
                frame.objects.by_id(*id).is_none_or(|o| {
                    !modern_local_focus_target(frame, o)
                        || crate::presentation_frame::PresentationFrame::is_select_all_disqualified(o)
                        || (aircraft_only
                            && !crate::presentation_frame::PresentationFrame::object_has_kind(
                                o,
                                crate::game_logic::KindOf::Aircraft,
                            ))
                })
            });
            let candidates = frame.alive_select_all_unit_ids(frame.local_team(), aircraft_only);
            let (vw, vh) = self.tactical_viewport_size();
            let viewport = glam::Vec2::new(vw, vh);
            let on_screen = frame.filter_ids_on_screen(
                &candidates,
                self.displayed_view_matrix(),
                self.game_logic.session_view.camera.projection_matrix,
                viewport,
            );
            (incompatible, current, candidates, on_screen)
        };
        // C++ CommandXlat 1.03: deselect incompatible current, then add.
        let mut kept = if incompatible {
            self.host_set_selection(self.current_player_id, Vec::new());
            Vec::new()
        } else {
            current
        };
        // C++ kindOfUnitSelection skips already-selected; AcrossScreen then AcrossMap.
        let already: std::collections::HashSet<_> = kept.iter().copied().collect();
        let on_screen_new: Vec<_> = on_screen
            .into_iter()
            .filter(|id| !already.contains(id))
            .collect();
        let first_selected_is_structure = kept
            .first()
            .and_then(|id| self.game_logic.get_object(*id))
            .is_some_and(|obj| obj.is_kind_of(KindOf::Structure));
        let (added, msg) = if !on_screen_new.is_empty() {
            (on_screen_new, Some("GUI:SelectedAcrossScreen"))
        } else {
            let map_new: Vec<_> = candidates
                .into_iter()
                .filter(|id| !already.contains(id))
                .collect();
            if !map_new.is_empty() {
                (map_new, Some("GUI:SelectedAcrossMap"))
            } else if first_selected_is_structure {
                // C++ InGameUI.cpp:4821-4843: when nothing new is selected,
                // suppress GUI:SelectedAcrossMap only if the first selected
                // object is a structure; otherwise still show SelectedAcrossMap.
                (Vec::new(), None)
            } else {
                (Vec::new(), Some("GUI:SelectedAcrossMap"))
            }
        };
        kept.extend(added);
        self.host_set_selection(self.current_player_id, kept);
        if !self.selected_objects.is_empty() {
            self.play_sound_effect(SoundType::Select);
        }
        if let Some(msg) = msg {
            self.host_push_localized_info_message(msg);
        }
    }

    /// Retail SELECT_ALL_AIRCRAFT (KEY_W).
    pub(super) fn select_all_friendly_aircraft(&mut self) {
        self.select_all_units_by_type(true);
    }
    /// Retail SELECT_HERO (Ctrl+H).
    /// C++ `CommandXlat.cpp:822-834` `iNeedAHero` + `:2801-2834` `MSG_META_SELECT_HERO`.
    pub(super) fn select_hero_units_hotkey(&mut self) {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        // Presentation-owned hero identity (no live GameLogic dual-scan).
        let Some((target_id, look)) = select_hero_from_frame(frame) else {
            return;
        };
        self.host_set_selection(self.current_player_id, vec![target_id]);
        self.play_sound_effect(SoundType::Select);
        let _ = self.host_center_camera_and_request_focus(look);
    }

    /// Retail SELECT_MATCHING_UNITS (KEY_E) residual — type-select from current selection.
    /// C++ `InGameUI::selectUnitsMatchingCurrentSelection` (`InGameUI.cpp:4900`):
    /// screen pass first, then map; union every locally-controlled selected
    /// template; add (`MSG_CREATE_SELECTED_GROUP_NO_SOUND`, createNewGroup=false).
    pub(super) fn select_matching_units_hotkey(&mut self) {
        let current = self.ui_selected_ids(self.current_player_id);
        let plan = {
            let Some(frame) = self.last_presentation_frame.as_ref() else {
                return;
            };
            let (vw, vh) = self.tactical_viewport_size();
            matching_units_for_frame(
                frame,
                &current,
                self.displayed_view_matrix(),
                self.game_logic.session_view.camera.projection_matrix,
                glam::Vec2::new(vw, vh),
            )
        };
        if !plan.added.is_empty() {
            let mut selection = current;
            selection.extend(plan.added);
            self.host_set_selection(self.current_player_id, selection);
        }
        if let Some(msg) = plan.message {
            self.host_push_localized_info_message(msg);
        }
    }
}

pub(super) fn selection_starts_with_structure(
    frame: &crate::presentation_frame::PresentationFrame,
    selected: &[ObjectId],
) -> bool {
    selected.first().and_then(|&id| frame.objects.by_id(id)).is_some_and(|obj| {
        obj.is_structure
            || crate::presentation_frame::PresentationFrame::object_has_kind(obj, KindOf::Structure)
            || obj.object_type == crate::presentation_frame::PresentationObjectType::Building
    })
}

/// Each distinct, eligible template needs one map query, even when hundreds
/// of its units are selected. Car bombs can also match across templates.
fn matching_units_for_frame(
    frame: &crate::presentation_frame::PresentationFrame,
    current: &[ObjectId],
    view: Mat4,
    projection: Mat4,
    viewport: Vec2,
) -> MatchingUnitsHotkeyPlan {
    use crate::presentation_frame::PresentationFrame;

    let mut queried = HashSet::new();
    let mut seen: HashSet<_> = current.iter().copied().collect();
    let mut map_new = Vec::new();
    let mut had_local_template = false;
    for &id in current {
        let Some(unit) = frame.objects.by_id(id).filter(|unit| frame.is_owned_by_local(unit)) else {
            continue;
        };
        had_local_template = true;
        if !PresentationFrame::presentation_is_mass_selectable(unit)
            || !queried.insert((unit.template_name.as_str(), unit.is_carbomb))
        {
            continue;
        }
        // The sets are membership tests only. Keep the original selected
        // template order, then the published order within each template.
        for candidate in frame.similar_unit_ids(id, frame.local_team()) {
            if seen.insert(candidate) {
                map_new.push(candidate);
            }
        }
    }
    let screen_new = frame.filter_ids_on_screen(&map_new, view, projection, viewport);
    matching_units_hotkey_plan(
        had_local_template,
        &screen_new,
        &map_new,
        selection_starts_with_structure(frame, current),
    )
}

/// C++ `selectMatchingAcrossScreen` then `selectMatchingAcrossMap` HUD + add set.
struct MatchingUnitsHotkeyPlan {
    added: Vec<ObjectId>,
    message: Option<&'static str>,
}

fn matching_units_hotkey_plan(
    had_local_template: bool,
    screen_new: &[ObjectId],
    map_new: &[ObjectId],
    first_selected_is_structure: bool,
) -> MatchingUnitsHotkeyPlan {
    if !had_local_template {
        return MatchingUnitsHotkeyPlan {
            added: Vec::new(),
            message: Some("GUI:NothingSelected"),
        };
    }
    if !screen_new.is_empty() {
        return MatchingUnitsHotkeyPlan {
            added: screen_new.to_vec(),
            message: Some("GUI:SelectedAcrossScreen"),
        };
    }
    let message = if !map_new.is_empty() || !first_selected_is_structure {
        Some("GUI:SelectedAcrossMap")
    } else {
        None
    };
    MatchingUnitsHotkeyPlan {
        added: map_new.to_vec(),
        message,
    }
}

/// C++ `iNeedAHero` first `KINDOF_HERO`, then `getContainedBy()` + lookAt.
fn select_hero_from_frame(
    frame: &crate::presentation_frame::PresentationFrame,
) -> Option<(ObjectId, glam::Vec3)> {
    let hero = frame.objects.iter().find(|object| {
        frame.is_owned_by_local(object)
            && !object.destroyed
            && crate::presentation_frame::PresentationFrame::object_has_kind(
                object,
                crate::game_logic::KindOf::Hero,
            )
    })?;
    let target_id = hero.contained_by.unwrap_or(hero.id);
    let look = frame.objects.by_id(target_id)
        .map(|object| object.position)
        .unwrap_or(hero.position);
    Some((target_id, look))
}

#[cfg(test)]
mod idle_worker_selection_tests {
    use super::*;

    #[test]
    fn control_group_cycle_skips_unselectable_slots_and_sees_pending_assignments() {
        use crate::command_system::{CommandType, GameCommand};
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;

        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world.add_player(Player::new(1, Team::USA, "Other", false));
        let mut unit = ThingTemplate::new("Scout");
        unit.set_health(100.).add_kind_of(KindOf::Selectable);
        world.templates.insert(unit.name.clone(), unit);
        let [first, masked, enemy, last] = [0, 0, 1, 0].map(|owner| {
            world.create_object_for_player("Scout", owner, Vec3::ZERO).unwrap()
        });
        world.host_object_mut(masked).unwrap().status.masked = true;
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let cycle = |world: &GameLogic, current, backwards| {
            next_control_group(world, &frame, 0, current, backwards, true)
        };
        world.process_player_create_team(0, 1, &[masked]);
        world.process_player_create_team(0, 2, &[enemy]);
        assert_eq!(cycle(&world, None, false), None);
        world.process_player_create_team(0, 0, &[first]);
        world.process_player_create_team(0, 9, &[last]);
        assert_eq!(cycle(&world, None, false), Some((0, vec![first])));
        assert_eq!(cycle(&world, None, true), Some((9, vec![last])));
        assert_eq!(cycle(&world, Some(0), false), Some((9, vec![last])));
        assert_eq!(cycle(&world, Some(9), true), Some((0, vec![first])));
        assert_eq!(cycle(&world, Some(9), false), Some((0, vec![first])));

        world.command_queue.push_back(GameCommand {
            command_type: CommandType::CreateTeamSlot { slot: 4, units: vec![last] },
            player_id: 0,
            command_id: 0,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: Vec::new(),
            modifier_keys: Default::default(),
        });
        assert_eq!(cycle(&world, Some(0), true), Some((4, vec![last])));
        assert_eq!(world.player_hotkey_squad_ids(0, 9), vec![last]);
    }

    fn target(worker: u32, selected: u32, x: f32) -> SelectionCycleTarget {
        SelectionCycleTarget {
            cycle_id: ObjectId(worker),
            selection_id: ObjectId(selected),
            focus_position: glam::Vec3::new(x, 0.0, x + 10.0),
        }
    }

    #[test]
    fn shift_selection_keeps_the_lead_and_never_mixes_inspection_with_orders() {
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.add_player(Player::new(1, Team::USA, "Other", false));
        for (name, kind) in [("Tank", KindOf::Vehicle), ("Factory", KindOf::Structure)] {
            let mut template = ThingTemplate::new(name);
            template.set_health(100.).add_kind_of(kind).add_kind_of(KindOf::Selectable);
            logic.templates.insert(name.into(), template);
        }
        let mut spawn = |name, owner| logic.create_object_for_player(name, owner, glam::Vec3::ZERO).unwrap();
        let (a, b, enemy) = (spawn("Tank", 0), spawn("Tank", 0), spawn("Tank", 1));
        let (factory, other) = (spawn("Factory", 0), spawn("Factory", 0));
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let add = |current, hits| extend_local_selection(&frame, current, hits);
        assert_eq!(add(vec![a], vec![enemy]), None);
        assert_eq!(add(vec![enemy], vec![a]), Some(vec![a]));
        assert_eq!(add(vec![a], vec![a, enemy]), None);
        assert_eq!(add(vec![b], vec![a, b, a]), Some(vec![b, a]));
        assert_eq!(add(vec![a], vec![factory]), None);
        assert_eq!(add(vec![factory], vec![a, b]), Some(vec![a, b]));
        assert_eq!(add(vec![factory], vec![other]), Some(vec![factory, other]));
    }

    #[test]
    fn modern_selection_prefers_nearest_visible_local_unit_only_on_a_structure_hit() {
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("Dozer");
        template.add_kind_of(KindOf::Selectable);
        template.add_kind_of(KindOf::Vehicle);
        template.set_health(80.);
        logic.templates.insert("Dozer".into(), template);
        let id = logic
            .create_object("Dozer", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let mut unit = frame.objects.iter().find(|o| o.id == id).unwrap().clone();
        unit.is_mobile = true;
        unit.selectable = true;
        unit.owner_player_id = Some(0);
        frame.objects = (1..=6)
            .map(|n| {
                let mut o = unit.clone();
                o.id = ObjectId(n);
                o
            })
            .collect();
        frame.objects[0].is_structure = true;
        frame.objects[1].owner_player_id = Some(1);
        frame.objects[2].drawable_hidden = true;
        frame.objects.reverse();
        let ray = |o: &crate::presentation_frame::RenderableObject| Some(o.id.0 as f32);
        let pick = |base, blocked| {
            prefer_mobile_over_structure(&frame, ObjectId(base), ray, |id| id == ObjectId(blocked))
        };
        assert_eq!(pick(1, 0), ObjectId(4));
        assert_eq!(pick(1, 4), ObjectId(5));
        assert_eq!(pick(6, 0), ObjectId(6));
        assert_eq!(
            prefer_mobile_over_structure(&frame, ObjectId(1), |_| None, |_| false),
            ObjectId(1)
        );
    }

    #[test]
    fn modern_combat_shortcuts_agree_on_roles_and_leave_busy_units_out_of_idle_selection() {
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;

        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("SupplyEscort");
        template.set_health(100.).add_kind_of(KindOf::Vehicle).add_kind_of(KindOf::Selectable);
        world.templates.insert(template.name.clone(), template);
        let id = world.create_object_for_player("SupplyEscort", 0, Vec3::ZERO).unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let mut soldier = frame.objects.by_id(id).unwrap().clone();
        soldier.is_mobile = true;
        soldier.has_weapon = true;
        soldier.id = ObjectId(10);
        let mut rows: Vec<_> = (0..10).map(|i| {
            let mut unit = soldier.clone();
            unit.id = ObjectId(10 + i);
            unit
        }).collect();
        rows[1].guard_position = Some(Vec3::Z);
        rows[2].move_destination = Some(Vec3::X);
        rows[3].disabled = true;
        rows[4].has_weapon = false;
        rows[5].has_weapon = false;
        rows[5].armed = true;
        std::sync::Arc::make_mut(&mut rows[6].kind_of).push(KindOf::Worker);
        std::sync::Arc::make_mut(&mut rows[7].kind_of).push(KindOf::Harvester);
        rows[8].owner_player_id = Some(1);
        rows[9].contained_by = Some(ObjectId(14));
        rows.push(soldier);
        rows.reverse();
        frame.objects = rows.into();

        let combat = frame.alive_selectable_friendly_filtered_ids(frame.local_team(), modern_combat_unit);
        assert_eq!(combat, [10, 11, 12, 13, 15].map(ObjectId));
        let idle = frame.alive_selectable_friendly_filtered_ids(frame.local_team(), modern_idle_combat_unit);
        assert_eq!(idle, [ObjectId(10), ObjectId(15)]);
        let cycle = modern_cycle_candidates(&frame, modern_idle_combat_unit);
        assert_eq!(cycle.iter().map(|t| t.selection_id).collect::<Vec<_>>(), idle);
        assert_eq!(
            modern_cycle_target(&cycle, &[ObjectId(10)], Vec3::ZERO, false).unwrap().selection_id,
            ObjectId(15)
        );
    }

    #[test]
    fn modern_production_idle_cycle_skips_other_owners_busy_dozer_and_supply_vehicle() {
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("Dozer");
        template.add_kind_of(KindOf::Selectable);
        template.add_kind_of(KindOf::Vehicle);
        template.set_health(80.);
        logic.templates.insert("Dozer".into(), template);
        let id = logic
            .create_object("Dozer", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let worker = frame.objects.iter_mut().find(|o| o.id == id).unwrap();
        worker.owner_player_id = Some(0);
        worker.is_mobile = true;
        worker.ai_state_ordinal = 0;
        worker.selectable = true;
        let mut keeper = worker.clone();
        let mut other = keeper.clone();
        other.owner_player_id = Some(1);
        other.id = ObjectId(22);
        let mut busy = keeper.clone();
        busy.is_dozer_task_pending = true;
        busy.id = ObjectId(23);
        let mut supply = keeper.clone();
        supply.template_name = "SupplyTruck".into();
        supply.id = ObjectId(24);
        keeper.selected = false;
        let mut passenger = keeper.clone();
        passenger.contained_by = Some(ObjectId(25));
        passenger.id = ObjectId(26);
        let mut hidden = keeper.clone();
        hidden.drawable_hidden = true;
        hidden.id = ObjectId(27);
        let mut effect = keeper.clone();
        effect.selectable = false;
        effect.id = ObjectId(28);
        frame.objects = vec![keeper, other, busy, supply, passenger, hidden, effect].into();
        // A busy builder still belongs in the explicit builder cycle. A
        // hidden one, a passenger and a same-faction rival never do.
        frame.objects.reverse();
        let builders = modern_cycle_candidates(&frame, |o| {
            o.is_mobile && super::super::ui_commands::object_is_construct_builder(o)
        });
        assert_eq!(
            builders.iter().map(|o| o.cycle_id).collect::<Vec<_>>(),
            [id, ObjectId(23)]
        );
        let cycle = idle_worker_selection_targets_from_presentation(&frame, true);
        assert_eq!(cycle.len(), 1);
        assert_eq!(cycle[0].cycle_id, id);
    }

    #[test]
    fn modern_cycle_starts_near_camera_and_cycles_both_ways_without_skipping() {
        let targets = [target(3, 3, 0.), target(4, 4, 50.), target(7, 7, 50.)];
        let center = glam::Vec3::new(51., 900., 60.);
        let choose = |selected, back| modern_cycle_target(&targets, selected, center, back);
        assert_eq!(choose(&[], false), Some(targets[1]));
        assert_eq!(choose(&[ObjectId(3), ObjectId(7)], false), Some(targets[1]));
        assert_eq!(choose(&[ObjectId(99)], true), Some(targets[1]));
        assert_eq!(choose(&[ObjectId(4)], false), Some(targets[2]));
        assert_eq!(choose(&[ObjectId(7)], false), Some(targets[0]));
        assert_eq!(choose(&[ObjectId(3)], true), Some(targets[2]));
        assert_eq!(choose(&[ObjectId(7)], true), Some(targets[1]));
        assert_eq!(modern_cycle_target(&[], &[], center, true), None);
    }

    #[test]
    fn control_bar_idle_worker_choice_matches_cpp_first_next_wrap_and_container_target() {
        // The second target models an idle worker inside selectable container 90.
        let targets = [target(10, 10, 10.0), target(20, 90, 20.0)];

        // C++ starts at the first idle worker for zero, multiple, or unrelated selection.
        for selected in [vec![], vec![ObjectId(77)], vec![ObjectId(10), ObjectId(20)]] {
            assert_eq!(
                select_next_idle_worker_target(&targets, &selected),
                Some(targets[0])
            );
        }
        // One selected idle worker advances and wraps through the idle-list order.
        assert_eq!(
            select_next_idle_worker_target(&targets, &[ObjectId(10)]),
            Some(targets[1])
        );
        assert_eq!(
            select_next_idle_worker_target(&targets, &[ObjectId(20)]),
            Some(targets[0])
        );
        // A contained worker's cycle identity remains the worker, while the
        // host selection/camera payload targets its containing object like C++.
        assert_eq!(targets[1].cycle_id, ObjectId(20));
        assert_eq!(targets[1].selection_id, ObjectId(90));
        assert_eq!(targets[1].focus_position, glam::Vec3::new(20.0, 0.0, 30.0));
        assert!(select_next_idle_worker_target(&[], &[]).is_none());
    }

    #[test]
    fn key_e_adds_equivalent_squads_once_in_selection_order() {
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;

        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world.add_player(Player::new(1, Team::USA, "Other", false));
        for name in ["Scout", "Ranger", "Van"] {
            let mut unit = ThingTemplate::new(name);
            unit.set_health(100.).add_kind_of(KindOf::Selectable).add_kind_of(KindOf::Infantry);
            world.templates.insert(unit.name.clone(), unit);
        }
        let mut spawn = |name, owner| {
            world.create_object_for_player(name, owner, Vec3::X * 40.).unwrap()
        };
        let scout = spawn("Scout", 0);
        let other_scout = spawn("Scout", 0);
        let enemy = spawn("Ranger", 1);
        let van = spawn("Van", 0);
        let [hidden, first, second, bomb, other] = std::array::from_fn(|_| spawn("Ranger", 0));
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        for o in &mut frame.objects {
            o.masked = o.id == hidden;
            o.is_carbomb = o.id == bomb || o.id == van;
        }
        let current = [hidden, first, second, bomb, scout, first];
        let matches = |frame: &PresentationFrame| {
            matching_units_for_frame(frame, &current, Mat4::IDENTITY, Mat4::IDENTITY, Vec2::splat(100.))
        };
        let plan = matches(&frame);
        assert_eq!(plan.added, vec![other, van, other_scout]);
        assert!(!plan.added.contains(&enemy));
        assert_eq!(plan.message, Some("GUI:SelectedAcrossMap"));

        frame.objects.iter_mut().find(|o| o.id == van).unwrap().position = Vec3::ZERO;
        let visible = matches(&frame);
        assert_eq!(visible.added, vec![van]);
        assert_eq!(visible.message, Some("GUI:SelectedAcrossScreen"));
    }

    #[test]
    fn key_e_matching_plan_is_screen_then_map_add() {
        // C++ InGameUI.cpp:4900-4916 selectUnitsMatchingCurrentSelection.
        let screen = [ObjectId(2)];
        let map = [ObjectId(2), ObjectId(3)];
        let plan = matching_units_hotkey_plan(true, &screen, &map, false);
        assert_eq!(plan.added, vec![ObjectId(2)]);
        assert_eq!(plan.message, Some("GUI:SelectedAcrossScreen"));
        let plan = matching_units_hotkey_plan(true, &[], &map, false);
        assert_eq!(plan.added, vec![ObjectId(2), ObjectId(3)]);
        assert_eq!(plan.message, Some("GUI:SelectedAcrossMap"));
        let plan = matching_units_hotkey_plan(false, &[], &[], false);
        assert!(plan.added.is_empty());
        assert_eq!(plan.message, Some("GUI:NothingSelected"));
    }

    #[test]
    fn context_pick_profile_matches_cpp_selection_info() {
        // C++ SelectionInfo.cpp:227-295.
        assert_eq!(
            host_context_pick_profile(true, None, false),
            HostContextPickProfile {
                include_mines: false,
                include_shrubbery: false,
                include_force_attackable: true,
            }
        );
        assert_eq!(
            host_context_pick_profile(true, None, true),
            HostContextPickProfile {
                include_mines: false,
                include_shrubbery: true,
                include_force_attackable: true,
            }
        );
        assert_eq!(
            host_context_pick_profile(false, None, true),
            HostContextPickProfile::default()
        );
        assert_eq!(
            host_context_pick_profile(true, Some(CMD_ALLOW_MINE_TARGET), true),
            HostContextPickProfile {
                include_mines: true,
                include_shrubbery: false,
                include_force_attackable: true,
            }
        );
        assert_eq!(
            host_context_pick_profile(true, Some(CMD_ALLOW_SHRUBBERY_TARGET), false),
            HostContextPickProfile {
                include_mines: false,
                include_shrubbery: true,
                include_force_attackable: true,
            }
        );
        // Armed GUI command with no extra bits must not fall through to flame.
        assert_eq!(
            host_context_pick_profile(true, Some(0), true),
            HostContextPickProfile {
                include_mines: false,
                include_shrubbery: false,
                include_force_attackable: true,
            }
        );
    }

    #[test]
    fn flame_weapon_selection_freezes_the_receiving_definition() {
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        use generals_sim::{
            damage::DamageType,
            weapon::{WeaponCatalog, WeaponDefinition},
        };

        fn world(damage_type: DamageType) -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            let mut definition = WeaponDefinition::new("TestFlameSelectionRule".into());
            definition.damage_type = damage_type;
            definition.attack_range = 100.0;
            definition.primary_damage = 2.0;
            world.weapon_definitions = Some(
                WeaponCatalog::from_named_definitions([(definition.name.clone(), definition)])
                    .unwrap(),
            );
            let mut template = ThingTemplate::new("TestFlameSelectionUnit");
            template.add_kind_of(KindOf::Vehicle);
            template.set_secondary_weapon_name("TestFlameSelectionRule");
            world.templates.insert(template.name.clone(), template);
            let id = world
                .create_object("TestFlameSelectionUnit", Team::USA, glam::Vec3::ZERO)
                .unwrap();
            (world, id)
        }

        let (mut first, first_id) = world(DamageType::Flame);
        let (mut peer, peer_id) = world(DamageType::Laser);
        assert_eq!(first_id, peer_id);
        let first_frame = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
        let peer_frame = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
        let first_actor = first_frame
            .objects
            .iter()
            .find(|actor| actor.id == first_id)
            .unwrap();
        let peer_actor = peer_frame
            .objects
            .iter()
            .find(|actor| actor.id == peer_id)
            .unwrap();
        assert!(first_actor.has_flame_weapon);
        assert!(!peer_actor.has_flame_weapon);
    }

    #[test]
    fn force_attack_pick_hits_forceattackable_only_fence() {
        // C++ KindOf.h: FORCEATTACKABLE is pickable via force-attack even if
        // not Selectable. Civ fences / cargo planes use this bit.
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        let mut logic = GameLogic::new();
        let mut fence = ThingTemplate::new("CivWoodenFence");
        fence.set_health(50.0);
        fence.add_kind_of(KindOf::ForceAttackable);
        logic.templates.insert("CivWoodenFence".into(), fence);
        let id = logic
            .create_object("CivWoodenFence", Team::USA, glam::Vec3::ZERO)
            .expect("fence");

        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let stamped = frame.objects.iter().find(|o| o.id == id).expect("stamped");
        assert!(
            stamped.is_force_attackable,
            "presentation must freeze KINDOF_FORCEATTACKABLE"
        );
        assert!(!crate::unit_control::UnitControlSystem::presentation_is_selectable(stamped));
        assert!(!crate::unit_control::UnitControlSystem::presentation_is_attackable(stamped));
        let armed = host_context_pick_profile(true, None, false);
        assert_eq!(
            pick_widened_context_target(&frame, glam::Vec3::ZERO, Some(Team::USA), 20.0, armed),
            Some(id)
        );
        assert_eq!(
            pick_widened_context_target(
                &frame,
                glam::Vec3::ZERO,
                Some(Team::USA),
                20.0,
                HostContextPickProfile::default()
            ),
            None
        );
        let camera = glam::Vec3::new(0.0, 80.0, 80.0);
        assert_eq!(
            pick_widened_context_target_along_ray(&frame, armed, |o| {
                crate::pick_ray::object_hit_along_ray(
                    o,
                    frame.frame.0,
                    frame.frame.0,
                    camera,
                    -camera,
                )
            },),
            Some(id)
        );
    }
}
