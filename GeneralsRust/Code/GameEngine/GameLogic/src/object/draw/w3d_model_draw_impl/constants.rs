use game_engine::common::thing::draw_module_data::{
    AC_BITS_NAMES, ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT,
    ACBIT_MAINTAIN_FRAME_ACROSS_STATES, ACBIT_MAINTAIN_FRAME_ACROSS_STATES2,
    ACBIT_MAINTAIN_FRAME_ACROSS_STATES3, ACBIT_MAINTAIN_FRAME_ACROSS_STATES4,
    ACBIT_PRISTINE_BONE_POS_IN_FINAL_FRAME, ACBIT_RANDOMSTART, ACBIT_RESTART_ANIM_WHEN_COMPLETE,
    ACBIT_START_FRAME_FIRST, ACBIT_START_FRAME_LAST, ALL_MAINTAIN_FRAME_FLAGS,
    INI_READ_FLAG_ANIMS_COPIED_FROM_DEFAULT, INI_READ_FLAG_GOT_IDLE_ANIMS,
    INI_READ_FLAG_GOT_NONIDLE_ANIMS, MAX_TURRETS, MODEL_CONDITION_BARRELS_VALID,
    MODEL_CONDITION_HAS_PROJECTILE_BONES, MODEL_CONDITION_PRISTINE_BONES_VALID,
    MODEL_CONDITION_PUBLIC_BONES_VALID, MODEL_CONDITION_TURRETS_VALID, PRISTINE_BONE_LAST_FRAME,
    ParseCondStateType, model_condition_valid_stuff, test_flag_bit,
};

const NAMEKEY_INVALID: NameKeyType = game_engine::common::name_key_generator::NAMEKEY_INVALID;
const WEAPONSLOT_COUNT: usize = game_engine::common::thing::draw_module_data::WEAPONSLOT_COUNT;
const NO_NEXT_DURATION: u32 = u32::MAX;
const DEFAULT_ANIMATION_FRAMES: i32 = 30;
const MSEC_PER_LOGICFRAME_REAL: Real = 1000.0 / LOGICFRAMES_PER_SECOND as Real;
pub(crate) const DRAWABLE_STATUS_NO_STATE_PARTICLES: u32 = 0x00000008;

fn is_any_maintain_frame_flag_set(flags: u32) -> bool {
    (flags & ALL_MAINTAIN_FRAME_FLAGS) != 0
}

fn is_common_maintain_frame_flag_set(a: u32, b: u32) -> bool {
    (a & ALL_MAINTAIN_FRAME_FLAGS & b & ALL_MAINTAIN_FRAME_FLAGS) != 0
}

fn anim_mode_to_i32(mode: AnimMode) -> i32 {
    match mode {
        AnimMode::Manual => 0,
        AnimMode::Loop => 1,
        AnimMode::Once => 2,
        AnimMode::LoopPingPong => 3,
        AnimMode::LoopBackwards => 4,
        AnimMode::OnceBackwards => 5,
    }
}
