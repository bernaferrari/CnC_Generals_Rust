//! Shared constants and flag helpers for `W3DModelDrawModuleData` and `ModelConditionInfo`.

use super::condition_info::ModelConditionInfo;
pub use generals_game_domain::primitives::WEAPONSLOT_COUNT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseCondStateType {
    Normal,
    Default,
    Transition,
    Alias,
}

pub const INI_READ_FLAG_ANIMS_COPIED_FROM_DEFAULT: u32 = 1 << 0;
pub const INI_READ_FLAG_GOT_NONIDLE_ANIMS: u32 = 1 << 1;
pub const INI_READ_FLAG_GOT_IDLE_ANIMS: u32 = 1 << 2;

pub const AC_BITS_NAMES: &[&str] = &[
    "RANDOMSTART",
    "START_FRAME_FIRST",
    "START_FRAME_LAST",
    "ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT",
    "PRISTINE_BONE_POS_IN_FINAL_FRAME",
    "MAINTAIN_FRAME_ACROSS_STATES",
    "RESTART_ANIM_WHEN_COMPLETE",
    "MAINTAIN_FRAME_ACROSS_STATES2",
    "MAINTAIN_FRAME_ACROSS_STATES3",
    "MAINTAIN_FRAME_ACROSS_STATES4",
];

pub const ACBIT_RANDOMSTART: u32 = 0;
pub const ACBIT_START_FRAME_FIRST: u32 = 1;
pub const ACBIT_START_FRAME_LAST: u32 = 2;
pub const ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT: u32 = 3;
pub const ACBIT_PRISTINE_BONE_POS_IN_FINAL_FRAME: u32 = 4;
pub const ACBIT_MAINTAIN_FRAME_ACROSS_STATES: u32 = 5;
pub const ACBIT_RESTART_ANIM_WHEN_COMPLETE: u32 = 6;
pub const ACBIT_MAINTAIN_FRAME_ACROSS_STATES2: u32 = 7;
pub const ACBIT_MAINTAIN_FRAME_ACROSS_STATES3: u32 = 8;
pub const ACBIT_MAINTAIN_FRAME_ACROSS_STATES4: u32 = 9;
pub const ALL_MAINTAIN_FRAME_FLAGS: u32 = (1u32 << ACBIT_MAINTAIN_FRAME_ACROSS_STATES)
    | (1u32 << ACBIT_MAINTAIN_FRAME_ACROSS_STATES2)
    | (1u32 << ACBIT_MAINTAIN_FRAME_ACROSS_STATES3)
    | (1u32 << ACBIT_MAINTAIN_FRAME_ACROSS_STATES4);

pub const MAX_TURRETS: usize = 2;
/// Sentinel frame: pose the last clip frame (`PRISTINE_BONE_POS_IN_FINAL_FRAME`).
pub const PRISTINE_BONE_LAST_FRAME: i32 = -1;
pub const MODEL_CONDITION_PRISTINE_BONES_VALID: u8 = 0x01;
pub const MODEL_CONDITION_TURRETS_VALID: u8 = 0x02;
pub const MODEL_CONDITION_HAS_PROJECTILE_BONES: u8 = 0x04;
pub const MODEL_CONDITION_BARRELS_VALID: u8 = 0x08;
pub const MODEL_CONDITION_PUBLIC_BONES_VALID: u8 = 0x10;

pub fn test_flag_bit(flags: u32, bit: u32) -> bool {
    (flags & (1u32 << bit)) != 0
}

pub fn model_condition_valid_stuff(state: &ModelConditionInfo) -> u8 {
    let mut valid = state.valid_stuff;
    if !state.pristine_bones.is_empty() {
        valid |= MODEL_CONDITION_PRISTINE_BONES_VALID;
    }
    if !state.turrets.is_empty() {
        valid |= MODEL_CONDITION_TURRETS_VALID;
    }
    if state
        .weapon_projectile_launch_bone
        .iter()
        .any(|name| !name.is_empty())
    {
        valid |= MODEL_CONDITION_HAS_PROJECTILE_BONES;
    }
    if state
        .weapon_barrels
        .iter()
        .any(|barrels| !barrels.is_empty())
    {
        valid |= MODEL_CONDITION_BARRELS_VALID;
    }
    if !state.public_bones.is_empty() {
        valid |= MODEL_CONDITION_PUBLIC_BONES_VALID;
    }
    valid
}
