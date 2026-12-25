//! Residual `AmericaCrateParachute` bone attach presentation and fall physics.

use generals_game_domain::math::PortableMath as _;
use super::*;

/// Host residual spawn height for cargo crate (plane PreferredHeight + DropOffset Y).
pub fn cargo_crate_drop_height(drop_offset_y: f32) -> f32 {
    CARGO_PLANE_PREFERRED_HEIGHT + drop_offset_y
}

/// AmericaCrateParachute host residual pristine bone offsets (no W3D extract).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostCrateParachuteBoneOffsets {
    pub para_cog: (f32, f32, f32),
    pub para_attch: (f32, f32, f32),
    pub crate_man: (f32, f32, f32),
}

pub fn crate_parachute_host_bone_offsets() -> HostCrateParachuteBoneOffsets {
    HostCrateParachuteBoneOffsets {
        para_cog: (0.0, CRATE_PARA_GEOMETRY_HEIGHT * 0.7, 0.0),
        para_attch: (0.0, CRATE_PARA_GEOMETRY_HEIGHT * 0.2, 0.0),
        crate_man: (0.0, CRATE_RIDER_GEOMETRY_HEIGHT, 0.0),
    }
}

pub fn crate_parachute_offsets_from_bones(
    bones: HostCrateParachuteBoneOffsets,
) -> ((f32, f32, f32), (f32, f32, f32), (f32, f32, f32)) {
    let para_sway = bones.para_cog;
    let crate_attach = (
        bones.para_attch.0 - bones.crate_man.0,
        bones.para_attch.1 - bones.crate_man.1,
        bones.para_attch.2 - bones.crate_man.2,
    );
    let crate_sway = (
        para_sway.0 - crate_attach.0,
        para_sway.1 - crate_attach.1,
        para_sway.2 - crate_attach.2,
    );
    (crate_attach, crate_sway, para_sway)
}

pub fn crate_parachute_crate_logic_position(
    para_pos: (f32, f32, f32),
    crate_attach: (f32, f32, f32),
) -> (f32, f32, f32) {
    (
        para_pos.0 + crate_attach.0,
        para_pos.1 + crate_attach.1,
        para_pos.2 + crate_attach.2,
    )
}

pub fn crate_parachute_presentation_position(
    para_pos: (f32, f32, f32),
    crate_attach: (f32, f32, f32),
    crate_sway: (f32, f32, f32),
    pitch: f32,
    roll: f32,
    chute_open: bool,
) -> (f32, f32, f32) {
    let logic = crate_parachute_crate_logic_position(para_pos, crate_attach);
    if !chute_open {
        return logic;
    }
    let px = crate_attach.0 - crate_sway.0;
    let py = crate_attach.1 - crate_sway.1;
    let pz = crate_attach.2 - crate_sway.2;
    let (sr, cr) = roll.p_sin_cos();
    let y1 = py * cr - pz * sr;
    let z1 = py * sr + pz * cr;
    let x1 = px;
    let (sp, cp) = pitch.p_sin_cos();
    let x2 = x1 * cp + y1 * sp;
    let y2 = -x1 * sp + y1 * cp;
    let z2 = z1;
    let out = (x2 + crate_sway.0, y2 + crate_sway.1, z2 + crate_sway.2);
    let delta = (
        out.0 - crate_attach.0,
        out.1 - crate_attach.1,
        out.2 - crate_attach.2,
    );
    (logic.0 + delta.0, logic.1 + delta.1, logic.2 + delta.2)
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostCrateParachuteAttach {
    pub bones: HostCrateParachuteBoneOffsets,
    pub crate_attach: (f32, f32, f32),
    pub crate_sway: (f32, f32, f32),
    pub para_sway: (f32, f32, f32),
    pub para_logic_pos: (f32, f32, f32),
    pub crate_logic_pos: (f32, f32, f32),
    pub crate_presentation_pos: (f32, f32, f32),
    pub chute_open: bool,
    pub pitch: f32,
    pub roll: f32,
}

pub fn crate_parachute_attach_presentation(
    para_pos: (f32, f32, f32),
    pitch: f32,
    roll: f32,
    chute_open: bool,
) -> HostCrateParachuteAttach {
    let bones = crate_parachute_host_bone_offsets();
    let (crate_attach, crate_sway, para_sway) = crate_parachute_offsets_from_bones(bones);
    let crate_logic = crate_parachute_crate_logic_position(para_pos, crate_attach);
    let crate_pres = crate_parachute_presentation_position(
        para_pos,
        crate_attach,
        crate_sway,
        pitch,
        roll,
        chute_open,
    );
    HostCrateParachuteAttach {
        bones,
        crate_attach,
        crate_sway,
        para_sway,
        para_logic_pos: para_pos,
        crate_logic_pos: crate_logic,
        crate_presentation_pos: crate_pres,
        chute_open,
        pitch,
        roll,
    }
}

/// Whether AmericaCrateParachute residual should open after freefall OpenDist.
pub fn should_open_crate_parachute(start_height: f32, current_height: f32) -> bool {
    (start_height - current_height) >= CRATE_PARACHUTE_OPEN_DIST
}

/// C++ ParachuteContain low-altitude open fudge residual for crate OpenDist.
pub fn fudge_crate_parachute_start_height(start_height: f32, ground_height: f32) -> f32 {
    let min_span = CRATE_PARACHUTE_LOW_ALTITUDE_OPEN_MULT * CRATE_PARACHUTE_OPEN_DIST;
    if start_height - ground_height < min_span {
        ground_height + min_span
    } else {
        start_height
    }
}

/// Advance AmericaCrateParachute residual sink (freefall vs open-chute rates).
///
/// Returns (new_height, landed). Host Y-up ground residual is typically 0.
pub fn tick_crate_parachute_height(
    current_height: f32,
    ground_height: f32,
    chute_open: bool,
) -> (f32, bool) {
    if current_height <= ground_height + 0.01 {
        return (ground_height, true);
    }
    let rate = if chute_open {
        CRATE_PARACHUTE_SINK_PER_FRAME
    } else {
        CRATE_PARACHUTE_FREEFALL_PER_FRAME
    };
    let next = (current_height - rate).max(ground_height);
    let landed = next <= ground_height + 0.01;
    (if landed { ground_height } else { next }, landed)
}

/// Whether residual crate is still above terrain (unit MoneyCrateCollide blocked).
pub fn crate_is_above_terrain(height_y: f32, ground_height: f32) -> bool {
    height_y > ground_height + 0.5
}
