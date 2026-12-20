//! Shared `W3D*DrawModuleData` definitions and `ModelConditionInfo` data model.

mod condition_info;
mod constants;
mod model_draw;
mod model_variants;
mod parse;
mod standalone;

pub use super::module::DrawModuleData;
pub use condition_info::{
    AnimMode, HideShowSubObjInfo, ModelConditionInfo, ParticleSysBoneInfo, PristineBoneInfo,
    TurretInfo, W3DAnimationInfo, WeaponBarrelInfo,
};
pub use constants::{
    AC_BITS_NAMES, ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT,
    ACBIT_MAINTAIN_FRAME_ACROSS_STATES, ACBIT_MAINTAIN_FRAME_ACROSS_STATES2,
    ACBIT_MAINTAIN_FRAME_ACROSS_STATES3, ACBIT_MAINTAIN_FRAME_ACROSS_STATES4,
    ACBIT_PRISTINE_BONE_POS_IN_FINAL_FRAME, ACBIT_RANDOMSTART, ACBIT_RESTART_ANIM_WHEN_COMPLETE,
    ACBIT_START_FRAME_FIRST, ACBIT_START_FRAME_LAST, ALL_MAINTAIN_FRAME_FLAGS,
    INI_READ_FLAG_ANIMS_COPIED_FROM_DEFAULT, INI_READ_FLAG_GOT_IDLE_ANIMS,
    INI_READ_FLAG_GOT_NONIDLE_ANIMS, MAX_TURRETS, MODEL_CONDITION_BARRELS_VALID,
    MODEL_CONDITION_HAS_PROJECTILE_BONES, MODEL_CONDITION_PRISTINE_BONES_VALID,
    MODEL_CONDITION_PUBLIC_BONES_VALID, MODEL_CONDITION_TURRETS_VALID, PRISTINE_BONE_LAST_FRAME,
    ParseCondStateType, WEAPONSLOT_COUNT, model_condition_valid_stuff, test_flag_bit,
};
pub use model_draw::W3DModelDrawModuleData;
pub use model_variants::{
    W3DDependencyModelDrawModuleData, W3DOverlordAircraftDrawModuleData,
    W3DOverlordTankDrawModuleData, W3DOverlordTruckDrawModuleData, W3DPoliceCarDrawModuleData,
    W3DScienceModelDrawModuleData, W3DSupplyDrawModuleData, W3DTankDrawModuleData,
    W3DTankTruckDrawModuleData, W3DTruckDrawModuleData,
};
pub use parse::model_draw_line_tokens;
pub use standalone::{
    W3DDebrisDrawModuleData, W3DDefaultDrawModuleData, W3DLaserDrawModuleData,
    W3DProjectileStreamDrawModuleData, W3DPropDrawModuleData, W3DRopeDrawModuleData,
    W3DTracerDrawModuleData, W3DTreeDrawModuleData,
};
