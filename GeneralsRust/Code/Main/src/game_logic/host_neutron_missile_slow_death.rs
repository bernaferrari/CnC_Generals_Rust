//! Host NeutronMissileSlowDeathUpdate / NeutronMissileSlowDeathBehavior residual.
//!
//! C++ file: `NeutronMissileSlowDeathUpdate.cpp` (class NeutronMissileSlowDeathBehavior).
//!
//! Ownership: the serde-able blast schedule data, planner, and constants moved
//! to `generals_sim::special_power_strikes` (stage 1 migration). They are
//! re-exported here unchanged so existing Main paths keep resolving; the
//! object-world delivery of blasts stays in Main's combat orchestration.

pub use generals_sim::special_power_strikes::{
    HostNeutronMissileSlowDeathData, NeutronBlastInfo, NeutronDamageHit,
    blast_damage_at_distance, ms_to_frames, ms_to_frames_real, neutron_blast_can_topple,
    plan_neutron_frame, retail_neutron_blasts, MC_BIT_BACKCRUSHED, MC_BIT_BURNED,
    MC_BIT_FRONTCRUSHED, NEUTRON_DESTRUCTION_DELAY_MS, NEUTRON_FX_LIST, NEUTRON_LOGIC_FPS,
    NEUTRON_RADIATION_OCL, NEUTRON_RADIATION_OCL_DELAY_MS, NEUTRON_SCORCH_MARK_SIZE,
};
