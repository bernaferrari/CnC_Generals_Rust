//! Local placement assistance. The authoritative placement translator still
//! checks each requested order. No cached tile can authorize construction.
use super::CnCGameEngine;
use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
use glam::Vec3;

const SIDE: usize = 15;
const MID: i32 = 7;
const MAX_SITES: usize = 12;

#[derive(Default, Debug, Clone)]
pub(super) struct Neighborhood {
    origin: Option<(Vec3, f32)>,
    tiles: [u32; 16],
    cursor: usize,
}

impl Neighborhood {
    fn recenter(&mut self, center: Vec3, facing: f32) {
        let old = self.origin.replace((center, facing));
        let Some((previous, yaw)) = old else { return };
        let delta = center - previous;
        if delta.x == 0. && delta.z == 0. && facing == yaw {
            return;
        }
        let cached = std::mem::take(&mut self.tiles);
        let du = ((delta.x + delta.z) / CnCGameEngine::BUILD_GRID_STEP).round() as i32;
        let dv = ((delta.x - delta.z) / CnCGameEngine::BUILD_GRID_STEP).round() as i32;
        if facing != yaw || du.abs() >= SIDE as i32 || dv.abs() >= SIDE as i32 {
            return;
        }
        for (v, row) in self.tiles[..SIDE].iter_mut().enumerate() {
            let source = v as i32 + dv;
            if (0..SIDE as i32).contains(&source) {
                let bits = cached[source as usize];
                *row = if du >= 0 {
                    bits >> (2 * du)
                } else {
                    bits << (-2 * du)
                } & 0x3fff_ffff;
            }
        }
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(super) struct BuildRow {
    pub step: Vec3,
    pub count: usize,
    pub mask: u32,
}

impl BuildRow {
    fn valid_sites(self) -> impl Iterator<Item = usize> {
        (0..self.count).filter(move |i| self.mask & (1 << i) != 0)
    }
}

fn row_geometry(
    delta: Vec3,
    half: (f32, f32),
    facing: f32,
    exit: (f32, f32),
    snap: bool,
) -> BuildRow {
    let mut heading = Vec3::new(delta.x, 0., delta.z);
    if snap {
        let sign = if heading.x * heading.z < 0. { -1. } else { 1. };
        let axis = Vec3::new(1., 0., sign).normalize();
        heading = axis * heading.dot(axis);
    }
    // Two parallel boxes separate as soon as their projections separate
    // on either local axis. Include the authored bib and forward exit lane.
    let unit = heading.normalize_or_zero();
    let (sin, cos) = facing.sin_cos();
    let forward = (unit.x * cos - unit.z * sin).abs();
    let side = (unit.x * sin + unit.z * cos).abs();
    let (door, bib) = exit;
    let depth = 2. * half.0 + bib + door.max(bib);
    let width = 2. * (half.1 + bib);
    // The engine counts touching edges as a collision (xy_rect_rect_collide).
    let mut spacing = (depth / forward.max(1e-6)).min(width / side.max(1e-6)) + 0.01;
    if snap {
        let pitch = CnCGameEngine::BUILD_GRID_STEP * std::f32::consts::FRAC_1_SQRT_2;
        spacing = (spacing / pitch).ceil() * pitch;
    }
    let count = (heading.length() / spacing + 0.25)
        .floor()
        .clamp(0., (MAX_SITES - 1) as f32) as usize
        + 1;
    let mut step = heading.normalize_or_zero() * spacing;
    if snap {
        step = CnCGameEngine::nearest_grid_point(step);
    }
    BuildRow {
        count,
        step,
        mask: 0,
    }
}

impl CnCGameEngine {
    pub(super) fn row_gesture_available(&self) -> bool {
        #[cfg(gpui_menu_native)]
        if self.control.control_bar.native_hud()
            && self.modern_production_enabled()
            && let Some(p) = &self.orders.pending_structure_placement
            && let Some(builder) = p.source
        {
            return self.ui_object_is_dozer(builder)
                && !self.is_wall_structure_template(&p.template)
                && self
                    .game_logic
                    .pending_special_power_construction_for_template(builder, &p.template)
                    .is_none();
        }
        false
    }

    pub(super) fn preview_build_row(&mut self, origin: Vec3, first_legal: bool) -> BuildRow {
        let Some(p) = self
            .orders.pending_structure_placement
            .as_ref()
            .filter(|p| p.row_drag && p.anchor.is_some())
        else {
            return BuildRow::default();
        };
        let (name, source, facing) = (p.template.clone(), p.source, p.facing);
        let (major, minor, _) = self.game_logic.structure_place_footprint(&name);
        let mut row = row_geometry(
            self.pointer.mouse_world_position - origin,
            (major, minor),
            facing,
            self.game_logic.factory_exit_widths(&name),
            self.build_grid_mode() == 2,
        );
        row.mask = u32::from(first_legal);
        let team = self.local_team_for_ui();
        for i in 1..row.count {
            let mut point = origin + row.step * i as f32;
            point.y = self.sample_presentation_height_under(point);
            if self.host_legal_build_code_at_for_preview(team, point, &name, source, facing)
                == LBC_OK
            {
                row.mask |= 1 << i;
            }
        }
        row
    }

    pub(super) fn release_build_row(&mut self, template: &str, origin: Vec3) {
        // Check every center, including the press. Preserve the original
        // indices so skipped sites leave holes instead of shifting the row.
        let Some(p) = self.orders.pending_structure_placement.as_ref() else {
            return;
        };
        let (source, facing) = (p.source, p.facing);
        let first = self.host_legal_build_code_at_for_preview(
            self.local_team_for_ui(),
            origin,
            template,
            source,
            facing,
        ) == LBC_OK;
        let row = self.preview_build_row(origin, first);
        if row.count > 1 && !self.modern_shift_order() {
            self.clear_structure_placement_anchor();
            return;
        }
        if row.count <= 1 || row.mask == 0 {
            self.confirm_structure_placement(template, origin, None);
            return;
        }
        for i in row.valid_sites() {
            let mut point = origin + row.step * i as f32;
            point.y = self.sample_presentation_height_under(point);
            if !self.confirm_structure_placement(template, point, None) {
                break;
            }
        }
    }

    /// Return one receipt per site. The view retains failed placements so the
    /// player can move or retry them without repeating accepted commands.
    #[cfg(gpui_menu_native)]
    pub(super) fn queue_layout_sites(&mut self, sites: &[(String, f32, Vec3)]) -> Vec<bool> {
        let mut accepted = vec![false; sites.len()];
        if !self.modern_production_enabled()
            || self.orders.pending_structure_placement.is_some()
            || self.presentation_or_boot_in_replay_game()
            || !self.lookat_input_enabled()
        {
            return accepted;
        }
        for (i, (name, facing, point)) in sites.iter().enumerate() {
            if self.orders.planned_orders.site_waiting_at(*point)
                || !self.arm_build_near(name.clone(), *facing, *point, true)
            {
                continue;
            }
            accepted[i] = self.confirm_build_order(name, *point, None, true);
            if self.orders.pending_structure_placement.is_some() {
                self.cancel_structure_placement_from_ui();
            }
        }
        let count = accepted.iter().filter(|&&ok| ok).count();
        let remaining = sites.len() - count;
        let summary = if remaining == 0 {
            format!("Buildings queued · {count}")
        } else {
            format!("{count} queued · {remaining} still in plan")
        };
        self.host_push_info_message(&summary);
        accepted
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn survey_build_grid(&mut self, center: Vec3) -> [u32; 16] {
        let Some(p) = self.orders.pending_structure_placement.as_mut() else {
            return [0; 16];
        };
        let (name, source, facing) = (p.template.clone(), p.source, p.facing);
        let mut survey = std::mem::take(&mut p.neighborhood);
        survey.recenter(center, facing);
        let team = self.local_team_for_ui();
        let player = self.local_player_id_for_ui();
        let half = Self::BUILD_GRID_STEP * 0.5;
        let start = crate::platform::MonotonicInstant::now();
        // Prime newly visible sites before revisiting old results. Sweep with
        // a coprime stride to avoid a visible horizontal loading edge.
        let mut checks = 0;
        'budget: for refresh in [false, true] {
            for _ in 0..SIDE * SIDE {
                survey.cursor = (survey.cursor + 47) % (SIDE * SIDE);
                let (u, v) = (survey.cursor % SIDE, survey.cursor / SIDE);
                let shift = 2 * u;
                if !refresh && (survey.tiles[v] >> shift) & 3 != 0 {
                    continue;
                }
                let (x, y) = (u as i32 - MID, v as i32 - MID);
                // Include the corners of the wider preview. The per-frame
                // time and query limits below still bound the work.
                let mut loc = center + Vec3::new((x + y) as f32 * half, 0., (x - y) as f32 * half);
                loc.y = self.sample_presentation_height_under(loc);
                let value = if !self.game_logic.is_build_location_shroud_clear(player, loc) {
                    3
                } else if self
                    .host_legal_build_code_at_for_preview(team, loc, &name, source, facing)
                    == LBC_OK
                {
                    1
                } else {
                    2
                };
                survey.tiles[v] = (survey.tiles[v] & !(3 << shift)) | (value << shift);
                checks += 1;
                if checks >= 24 || start.elapsed().as_micros() >= 900 {
                    break 'budget;
                }
            }
        }
        let tiles = survey.tiles;
        if let Some(p) = &mut self.orders.pending_structure_placement {
            p.neighborhood = survey;
        }
        tiles
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modern_row_spacing_stays_on_grid_and_clears_footprints() {
        let shape = (42., 20.);
        for sign in [-1., 1.] {
            let yaw = -sign * std::f32::consts::FRAC_PI_4;
            let drag = Vec3::new(270., 60., 240. * sign);
            let row = row_geometry(drag, shape, yaw, (0., 0.), true);
            assert_eq!(row.count, 5);
            assert!(row.step.length() > 84.);
            assert_eq!(row.step, Vec3::new(60., 0., 60. * sign));
            let cross = row_geometry(drag, shape, -yaw, (30., 0.), true);
            assert_eq!(cross.step, Vec3::new(30., 0., 30. * sign));
        }
        assert_eq!(row_geometry(Vec3::ZERO, shape, 0., (0., 0.), true).count, 1);
        let long = row_geometry(Vec3::X * 5000., shape, 0., (0., 0.), false);
        assert_eq!(long.count, MAX_SITES);
        assert!((long.step.x - 84.01).abs() < 0.001);
    }
    #[test]
    fn modern_row_skips_blocked_start_and_middle_without_repacking() {
        let row = BuildRow {
            step: Vec3::X * 60.,
            count: 6,
            mask: 0b110010,
        };
        assert_eq!(
            row.valid_sites()
                .map(|i| i as f32 * row.step.x)
                .collect::<Vec<_>>(),
            [60., 240., 300.]
        );
    }
    #[test]
    fn modern_grid_reuses_world_cells_only_with_the_same_facing() {
        let mut n = Neighborhood::default();
        n.recenter(Vec3::ZERO, 0.);
        n.tiles[7] = 2 << 14;
        n.recenter(Vec3::new(10., 0., 10.), 0.);
        assert_eq!(n.tiles[7], 2 << 12);
        n.recenter(Vec3::ZERO, 0.);
        assert_eq!(n.tiles[7], 2 << 14);
        n.recenter(Vec3::ZERO, 1.);
        assert_eq!(n.tiles, [0; 16]);
    }
}
