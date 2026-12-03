//! World-owned GPS Scrambler activations and their save continuation.

use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// One active residual GPS Scrambler activation bookkeeping entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpsScrambler {
    pub id: u32,
    pub player_id: u32,
    pub location: Vec3,
    pub radius: f32,
    pub activate_frame: u32,
    pub caster_id: Option<ObjectId>,
    /// Ally units that received STEALTHED residual this activation.
    pub grants: u32,
    /// GrantStealthBehavior grow pulse index residual (0..GROW_UPDATES).
    pub grow_index: u32,
    /// Grow pulse still expanding.
    pub growing: bool,
    /// OCL GPSScrambler_InvisibleMarker object residual.
    pub marker_id: Option<ObjectId>,
}

/// Host residual registry for GPS Scrambler special power activations.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpsScramblerRegistry {
    next_id: u32,
    /// Recent activations (bookkeeping).
    activations: Vec<GpsScrambler>,
    /// Total activations (honesty).
    pub activation_count: u32,
    /// Total stealth grants applied.
    pub grant_count: u32,
    /// Honesty: grow pulses applied.
    pub grow_pulses: u32,
    /// Honesty: invisible markers spawned.
    pub markers_spawned: u32,
}

impl GpsScramblerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn activation_count(&self) -> u32 {
        self.activation_count
    }

    pub fn grant_count(&self) -> u32 {
        self.grant_count
    }

    pub fn record_grow_pulse(&mut self) {
        self.grow_pulses = self.grow_pulses.saturating_add(1);
    }

    pub fn record_marker_spawn(&mut self) {
        self.markers_spawned = self.markers_spawned.saturating_add(1);
    }

    /// Active grow missions still expanding.
    pub fn growing_missions_mut(&mut self) -> impl Iterator<Item = &mut GpsScrambler> {
        self.activations.iter_mut().filter(|a| a.growing)
    }

    pub fn activations(&self) -> &[GpsScrambler] {
        &self.activations
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Record a successful residual GPS Scrambler activation.
    pub fn record_activation(&mut self, entry: GpsScrambler) {
        self.activation_count = self.activation_count.saturating_add(1);
        self.grant_count = self.grant_count.saturating_add(entry.grants);
        self.activations.push(entry);
        // Keep bookkeeping bounded (residual, not full history Xfer).
        if self.activations.len() > 32 {
            let drain = self.activations.len() - 32;
            self.activations.drain(0..drain);
        }
    }

    pub fn snapshot(&self) -> GpsScramblerRecordSnapshot {
        GpsScramblerRecordSnapshot {
            next_id: self.next_id,
            activations: self
                .activations
                .iter()
                .map(|activation| GpsScramblerSnapshot {
                    id: activation.id,
                    player_id: activation.player_id,
                    location_bits: activation.location.to_array().map(f32::to_bits),
                    radius_bits: activation.radius.to_bits(),
                    activate_frame: activation.activate_frame,
                    caster_id: activation.caster_id,
                    grants: activation.grants,
                    grow_index: activation.grow_index,
                    growing: activation.growing,
                    marker_id: activation.marker_id,
                })
                .collect(),
            activation_count: self.activation_count,
            grant_count: self.grant_count,
            grow_pulses: self.grow_pulses,
            markers_spawned: self.markers_spawned,
        }
    }

    pub fn from_snapshot(snapshot: &GpsScramblerRecordSnapshot) -> Self {
        Self {
            next_id: snapshot.next_id,
            activations: snapshot
                .activations
                .iter()
                .map(|activation| GpsScrambler {
                    id: activation.id,
                    player_id: activation.player_id,
                    location: activation.location(),
                    radius: activation.radius(),
                    activate_frame: activation.activate_frame,
                    caster_id: activation.caster_id,
                    grants: activation.grants,
                    grow_index: activation.grow_index,
                    growing: activation.growing,
                    marker_id: activation.marker_id,
                })
                .collect(),
            activation_count: snapshot.activation_count,
            grant_count: snapshot.grant_count,
            grow_pulses: snapshot.grow_pulses,
            markers_spawned: snapshot.markers_spawned,
        }
    }
}

/// Schema-77 typed GPS Scrambler registry state. Positional bincode framing is
/// not typed state; location and radius values retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpsScramblerRecordSnapshot {
    pub next_id: u32,
    pub activations: Vec<GpsScramblerSnapshot>,
    pub activation_count: u32,
    pub grant_count: u32,
    pub grow_pulses: u32,
    pub markers_spawned: u32,
}

/// One typed GPS Scrambler grow-radius activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpsScramblerSnapshot {
    pub id: u32,
    pub player_id: u32,
    pub location_bits: [u32; 3],
    pub radius_bits: u32,
    pub activate_frame: u32,
    pub caster_id: Option<ObjectId>,
    pub grants: u32,
    pub grow_index: u32,
    pub growing: bool,
    pub marker_id: Option<ObjectId>,
}

impl GpsScramblerSnapshot {
    pub fn location(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.location_bits[0]),
            f32::from_bits(self.location_bits[1]),
            f32::from_bits(self.location_bits[2]),
        )
    }

    pub fn radius(&self) -> f32 {
        f32::from_bits(self.radius_bits)
    }
}
