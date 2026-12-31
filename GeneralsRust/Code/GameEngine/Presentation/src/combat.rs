//! Immutable combat observations for scene consumers.
//! Field names retain the existing serialized client format.

use serde::Serialize;

/// A completed neutron impact and its active pressure front, in Y-up world coordinates.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NuclearBurst {
    pub id: u32,
    pub center: [f32; 3],
    pub elapsed_ticks: u32,
    pub lifetime_ticks: u32,
    pub front_radius: f32,
    pub front_strength: f32,
}

/// An active radiation or toxin zone on the simulation clock.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DamageField {
    pub id: u64,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toxin_tier: Option<&'static str>,
    pub center: [f32; 3],
    pub radius: f32,
    pub spawn_frame: u32,
    pub expires_frame: u32,
    pub damage_per_tick: f32,
    pub tick_interval_frames: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_tick_frame: Option<u32>,
}

/// A committed delivery at its actual impact point. Never an unconfirmed order.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroundBlast {
    pub id: u64,
    pub center: [f32; 3],
    pub radius: f32,
    pub spawn_frame: u32,
}
