//! Sample an owned building without changing camera, spending money, or
//! replacing a pending order. Placement is the same action as its command card.
// Repair planning uses the same worker routing costs in every build.
#[cfg(gpui_menu_native)]
use super::CnCGameEngine;
#[cfg(gpui_menu_native)]
use crate::game_logic::GameMode;
use crate::game_logic::pathfinding::PathfindingSystem;
use glam::Vec3;

#[cfg(gpui_menu_native)]
impl CnCGameEngine {
    pub(super) fn offer_context_tip(&mut self) {
        if self.transition.current_state != super::GameState::InGame
            || self.modern_setting("ModernTips", 0) == 0
            || self.presentation_or_boot_in_replay_game()
            || self.game_logic.cinematic_letterbox()
            || self.pause.game_paused
            || self.live_multiplayer.is_some()
            || !self.lookat_input_enabled()
        {
            return;
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let Some(id) = self.selection.selected_objects.first() else {
            return;
        };
        let Some(unit) = frame
            .objects
            .iter()
            .find(|o| o.id == *id && frame.is_owned_by_local(o))
        else {
            return;
        };
        // Check the once-per-session flag before formatting physical keys.
        // These come from the active settings, never an unaccepted draft.
        const PLACEMENT: u8 = 1;
        const GROUP: u8 = 2;
        const TRAIN: u8 = 4;
        const COPY: u8 = 8;
        const ROUTE: u8 = 16;
        let bit = if self.orders.pending_structure_placement.is_some() {
            PLACEMENT
        } else if self.selection.selected_objects.len() > 1 {
            GROUP
        } else if unit.is_structure && unit.production.can_produce {
            TRAIN
        } else if super::ui_commands::object_is_construct_builder(unit) {
            COPY
        } else if unit.is_mobile {
            ROUTE
        } else {
            return;
        };
        let Some(host) = self
            .application.gpui_menu
            .as_mut()
            .filter(|h| h.hud_enabled && h.tips_seen & bit == 0)
        else {
            return;
        };
        host.tips_seen |= bit;
        let text = match bit {
            PLACEMENT => {
                let rotate = host.active_build_shortcuts().rotate;
                format!(
                    "Drag to rotate or tap {rotate} for a quarter turn. Hold Shift to keep placing."
                )
            }
            GROUP
                if self.pointer.use_alternate_mouse
                    && self
                        .selection.selected_objects
                        .iter()
                        .filter(|&&id| {
                            super::modern_orders::FormationDrag::eligible(&self.game_logic, id)
                                .is_some()
                        })
                        .nth(1)
                        .is_some() =>
            {
                "Alt + right drag on open ground to form ranks. Release to move.".into()
            }
            GROUP => "Ctrl + 1 saves this group. Double-tap 1 to find it again.".into(),
            TRAIN => {
                "Shift-click a unit to train five. Hover over your cash to see all queues.".into()
            }
            COPY => {
                let copy = host.active_build_shortcuts().copy_chord();
                format!(
                    "Hover over your building and press {copy} to place another with an idle builder."
                )
            }
            _ => "Hold Shift while giving orders to queue a route.".into(),
        };
        self.host_push_info_message(&text);
    }

    pub(super) fn pick_construction(&mut self) -> bool {
        if !self.modern_camera_enabled()
            || self.live_multiplayer.is_some()
            || !matches!(
                self.game_logic.game_mode(),
                GameMode::Skirmish | GameMode::SinglePlayer
            )
            || self.presentation_or_boot_in_replay_game()
        {
            return false;
        }
        if self.orders.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
            return true;
        }
        if self.orders.pending_map_command.is_some()
            || self
                .control.game_client
                .in_game_ui_subsystem()
                .is_some_and(|ui| ui.is_in_attack_move_to_mode())
        {
            return false;
        }
        let Some(id) = self.host_pick_hover_object_at_cursor() else {
            return false;
        };
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let Some(building) = frame.objects.iter().find(|o| {
            o.id == id
                && o.is_structure
                && !o.destroyed
                && !o.construction.sold
                && frame.is_owned_by_local(o)
        }) else {
            return false;
        };
        let template = building.template_name.clone();
        let facing = building.orientation;
        self.arm_planned_build(template, facing, self.pointer.mouse_world_position);
        true
    }

    pub(super) fn arm_planned_build(
        &mut self,
        template: String,
        facing: f32,
        position: glam::Vec3,
    ) -> bool {
        self.arm_build_near(template, facing, position, false)
    }

    pub(super) fn arm_build_near(
        &mut self,
        template: String,
        facing: f32,
        position: glam::Vec3,
        scheduled: bool,
    ) -> bool {
        if !self.modern_camera_enabled()
            || self.live_multiplayer.is_some()
            || !position.is_finite()
            || !facing.is_finite()
        {
            return false;
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        if self
            .game_logic
            .human_control_bar_buildable_hidden(&template)
        {
            self.host_push_info_message("This structure is unavailable in this mission.");
            return false;
        }
        let (min, max) = self.presentation_world_bounds();
        let Some(builder) = choose_builder(
            &self.game_logic,
            frame,
            &self.orders.planned_orders,
            &template,
            position,
            max - min,
            scheduled,
        ) else {
            self.host_push_info_message(if scheduled {
                "No nearby idle builder can reach this site · Kept in plan"
            } else {
                "No idle builder can construct this building."
            });
            return false;
        };
        let player = frame.local.player_id;
        let can_make = self.game_logic.can_make_unit_for_place(builder, &template);
        if self.report_placement_can_make_failure(can_make) {
            return false;
        }
        self.host_set_selection(player, vec![builder]);
        self.begin_structure_placement_from_ui_for_source(&template, builder);
        self.apply_structure_placement_angle(facing);
        self.sync_pending_structure_placement_cursor();
        self.orders.pending_structure_placement.is_some()
    }
}

#[cfg(gpui_menu_native)]
pub(super) fn choose_builder(
    world: &crate::game_logic::GameLogic,
    frame: &crate::presentation_frame::PresentationFrame,
    orders: &super::modern_orders::PlannedOrders,
    template: &str,
    position: Vec3,
    span: Vec3,
    scheduled: bool,
) -> Option<crate::game_logic::ObjectId> {
    let pending = super::selection::pending_worker_jobs(Some(world), orders, frame.local.player_id);
    let mut best = None;
    for worker in frame
        .objects
        .iter()
        .filter(|o| super::selection::modern_idle_builder(frame, o))
    {
        let id = worker.id;
        let jobs = pending.get(&id).copied().unwrap_or(0);
        if (scheduled && local_job_cost(worker.position, position, span, jobs).is_none())
            || (!scheduled && jobs != 0)
        {
            continue;
        }
        let Some(unit) = world.host_object(id) else {
            continue;
        };
        if !super::selection::available_builder(world, worker)
            || world.receiving_build_authorized(unit, template, "DOZER_CONSTRUCT") != Some(true)
        {
            continue;
        }
        let score = if scheduled {
            let Some(cost) = local_route_cost(
                &world.pathfinding_system,
                worker.position,
                position,
                span,
                jobs,
                unit.motion.locomotor.locomotor_surfaces,
                unit.effective_max_speed(),
            ) else {
                continue;
            };
            cost
        } else {
            // Sampling an existing building has no placement destination yet.
            worker.position.distance_squared(position)
        };
        let key = (score, id.0);
        if best.as_ref().is_none_or(|(current, _)| key < *current) {
            best = Some((key, id));
        }
    }
    best.map(|(_, id)| id)
}

// Always measure from the actual worker, never from the last planned site.
// A chain of nearby sites must not relay a dozer across the entire map.
pub(super) fn local_job_cost(
    worker: glam::Vec3,
    site: glam::Vec3,
    span: glam::Vec3,
    jobs: usize,
) -> Option<f32> {
    let radius = local_radius(span);
    let distance = (worker - site).with_y(0.).length();
    (distance <= radius).then_some(distance + jobs as f32 * 90.)
}

fn local_radius(span: Vec3) -> f32 {
    (span.x.min(span.z) * 0.18).min(300.)
}

// The C++ UI terrain-zone test decides connectivity (AIPathfind.cpp:8055).
// Use its bounded checkPathCost only as an estimate, never as placement authority.
// Neither query requests a path or mutates the simulation's search queue.
pub(super) fn local_route_cost(
    paths: &PathfindingSystem,
    worker: Vec3,
    site: Vec3,
    span: Vec3,
    jobs: usize,
    surfaces: u32,
    speed: f32,
) -> Option<f32> {
    local_job_cost(worker, site, span, jobs)?;
    let grid = &paths.grid;
    let mask = if surfaces == 0 {
        generals_sim::pathfinding::SURFACE_GROUND
    } else {
        surfaces
    };
    if !grid.quick_path_exists_for_ui(worker, site, mask) {
        return None;
    }
    let distance = (worker - site).with_y(0.).length();
    let cell = grid.grid_size();
    // Repairs target occupied building centers. End the estimate at the near
    // edge of the building rather than searching for a path inside its mesh.
    let mut end = site;
    let toward = (worker - site).with_y(0.).normalize_or_zero();
    let mut inset = 0.;
    while inset < distance && !grid.cell_passable_for(grid.world_to_grid(end), mask, false) {
        inset = (inset + cell).min(distance);
        end = site + toward * inset;
    }
    let route = if paths.line_passable_for_surfaces(worker, end, mask) {
        distance
    } else {
        let cost = grid.check_path_cost(mask, false, worker, end);
        if cost >= 0x7fff_0000u32 as f32 {
            // An exhausted 500-cell search is inconclusive. Prefer a known
            // local route but keep the original placement gate for this one.
            distance + local_radius(span)
        } else {
            let length = distance.max(inset + cost * cell / 10.);
            if length > local_radius(span) + cell {
                return None;
            }
            length
        }
    };
    // Keep the original 90-world-unit workload bias at normal dozer speed.
    Some(route / speed.max(1.) + jobs as f32 * 3.)
}

#[test]
fn planning_builder_prefers_clear_approach_and_accounts_for_damage() {
    use crate::game_logic::pathfinding::GridPos;
    use generals_sim::pathfinding::PathfindCellType;
    let mut paths = PathfindingSystem::new(400., 400.);
    let site = Vec3::new(155., 0., 155.);
    let span = Vec3::splat(2000.);
    let cost = |p: &PathfindingSystem, from, speed| {
        local_route_cost(p, from, site, span, 0, 0, speed).unwrap()
    };
    let close = Vec3::new(95., 0., 155.);
    let far = Vec3::new(155., 0., 235.);
    assert!(cost(&paths, close, 30.) < cost(&paths, far, 30.));
    assert!(cost(&paths, close, 15.) > cost(&paths, far, 30.));
    for y in 10..=20 {
        paths
            .grid
            .set_cell_type(GridPos::new(12, y), PathfindCellType::Impassable);
    }
    assert!(cost(&paths, close, 30.) > cost(&paths, far, 30.));
    assert_eq!(paths.pending_path_count(), 0);
    paths
        .grid
        .set_cell_type(GridPos::new(15, 15), PathfindCellType::Cliff);
    assert!(local_route_cost(&paths, close, site, span, 0, 0, 30.).is_none());
}

#[test]
fn planning_builder_route_uses_the_workers_surface_mask() {
    use crate::game_logic::pathfinding::GridPos;
    use generals_sim::pathfinding::{PathfindCellType, SURFACE_GROUND, SURFACE_WATER};
    let mut paths = PathfindingSystem::new(400., 400.);
    let worker = Vec3::new(95., 0., 155.);
    let site = Vec3::new(155., 0., 155.);
    let river = paths.grid.world_to_grid(Vec3::new(125., 0., 155.)).x;
    for y in 0..paths.grid.height() {
        paths.grid.set_cell_type(GridPos::new(river, y), PathfindCellType::Water);
    }
    paths.grid.rebuild_path_zones();
    let cost = |mask| local_route_cost(&paths, worker, site, Vec3::splat(2000.), 0, mask, 30.);
    assert!(cost(0).is_none());
    assert!(cost(SURFACE_GROUND | SURFACE_WATER).is_some());
}

#[test]
fn planning_locality_beats_an_empty_remote_queue() {
    use glam::Vec3;
    let cost = |d, j| local_job_cost(Vec3::X * d, Vec3::ZERO, Vec3::splat(2400.), j);
    assert!(cost(1400., 0).is_none());
    assert!(cost(40., 1).unwrap() > cost(65., 0).unwrap());
    assert!(cost(40., 1).unwrap() < cost(265., 0).unwrap());
    assert!(local_job_cost(Vec3::X * 200., Vec3::ZERO, Vec3::splat(800.), 0).is_none());
}
