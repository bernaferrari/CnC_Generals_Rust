//! Persistent state shared by strike planning and the world save codec.
//! Preserve the field order here for existing binary archives.

use super::*;
use serde::{Deserialize, Serialize};

/// Snapshot of [`HostSpecialPowerStrikeRegistry`] for save/load.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecialPowerStrikeRegistrySnapshot {
    /// Next allocator id after restore.
    pub next_id: u32,
    /// All strike records (queued / completed / cancelled), sorted by id on capture.
    pub strikes: Vec<HostSpecialPowerStrike>,
    /// Next residual radiation field id (NuclearMissile).
    pub next_radiation_id: u32,
    /// Active residual radiation fields (NuclearMissile impact residual).
    pub radiation_fields: Vec<HostRadiationField>,
    /// Counts include expired fields.
    pub radiation_fields_spawned_total: u32,
    pub radiation_objects_spawned: u32,
    /// Damage counts survive pruning.
    pub radiation_damage_applications_total: u32,
    /// Next residual toxin field id (AnthraxBomb).
    pub next_toxin_id: u32,
    /// Active residual toxin fields (AnthraxBomb impact residual).
    pub toxin_fields: Vec<HostToxinField>,
    /// Toxin field count including expired fields.
    pub toxin_fields_spawned_total: u32,
    pub toxin_objects_spawned: u32,
    /// Damage from all toxin fields.
    pub toxin_damage_applications_total: u32,
    /// Next residual Spectre orbit field id (SpectreGunship).
    pub next_orbit_id: u32,
    /// Active residual Spectre orbit fields (SpectreGunship residual).
    pub orbit_fields: Vec<HostSpectreOrbitField>,
    /// Spectre orbit count including expired fields.
    pub orbit_fields_spawned_total: u32,
    /// Damage from all Spectre orbits.
    pub orbit_damage_applications_total: u32,
    /// Next residual Particle Uplink beam field id (ParticleCannon).
    pub next_beam_id: u32,
    /// Active residual Particle Uplink continuous beam fields.
    pub beam_fields: Vec<HostParticleBeamField>,
    /// Beam count including expired fields.
    pub beam_fields_spawned_total: u32,
    pub beam_objects_spawned: u32,
    /// Damage from all beams.
    pub beam_damage_applications_total: u32,
    /// Next residual Particle Uplink remnant field id (DamagePulseRemnant).
    pub next_remnant_id: u32,
    /// Active residual Particle Uplink DamagePulseRemnant trail fields.
    pub remnant_fields: Vec<HostParticleRemnantField>,
    /// Remnant count including expired fields.
    pub remnant_fields_spawned_total: u32,
    /// ParticleUplinkCannonTrailRemnant objects spawned.
    pub remnant_objects_spawned: u32,
    /// Damage from all remnants.
    pub remnant_damage_applications_total: u32,
}

impl SpecialPowerStrikeRegistrySnapshot {
    /// Reject duplicate identities and non-finite Particle Cannon control values.
    pub fn validate_particle_settings(&self) -> Result<(), String> {
        use std::collections::HashSet;

        fn finite(settings: &ParticleUplinkSettings) -> bool {
            settings.manual_drive.manual_driving_speed.is_finite()
                && settings.manual_drive.manual_fast_driving_speed.is_finite()
                && settings.swath.swath_of_death_distance.is_finite()
                && settings.swath.swath_of_death_amplitude.is_finite()
        }

        let mut strikes = HashSet::with_capacity(self.strikes.len());
        for strike in &self.strikes {
            if !strikes.insert(strike.id)
                || (strike.kind == HostSuperweaponKind::ParticleCannon
                    && !finite(&strike.uplink_settings))
            {
                return Err("invalid strike identity or Particle Cannon settings".into());
            }
        }
        let mut beams = HashSet::with_capacity(self.beam_fields.len());
        for beam in &self.beam_fields {
            if !beams.insert(beam.id) || !finite(&beam.uplink_settings) {
                return Err("invalid beam identity or Particle Cannon settings".into());
            }
        }
        Ok(())
    }
}

impl Default for SpecialPowerStrikeRegistrySnapshot {
    fn default() -> Self {
        Self {
            next_id: 1,
            strikes: Vec::new(),
            next_radiation_id: 1,
            radiation_fields: Vec::new(),
            radiation_fields_spawned_total: 0,
            radiation_objects_spawned: 0,
            radiation_damage_applications_total: 0,
            next_toxin_id: 1,
            toxin_fields: Vec::new(),
            toxin_fields_spawned_total: 0,
            toxin_objects_spawned: 0,
            toxin_damage_applications_total: 0,
            next_orbit_id: 1,
            orbit_fields: Vec::new(),
            orbit_fields_spawned_total: 0,
            orbit_damage_applications_total: 0,
            next_beam_id: 1,
            beam_fields: Vec::new(),
            beam_fields_spawned_total: 0,
            beam_objects_spawned: 0,
            beam_damage_applications_total: 0,
            next_remnant_id: 1,
            remnant_fields: Vec::new(),
            remnant_fields_spawned_total: 0,
            remnant_objects_spawned: 0,
            remnant_damage_applications_total: 0,
        }
    }
}

impl HostSpecialPowerStrikeRegistry {
    /// Capture in deterministic strike order, excluding transient event queues.
    pub fn snapshot_with_residuals(&self) -> SpecialPowerStrikeRegistrySnapshot {
        SpecialPowerStrikeRegistrySnapshot {
            next_id: self.next_id(),
            strikes: self.strikes_snapshot(),
            next_radiation_id: self.next_radiation_id(),
            radiation_fields: self.radiation_fields().to_vec(),
            radiation_fields_spawned_total: self.radiation_fields_spawned_total(),
            radiation_objects_spawned: self.radiation_objects_spawned(),
            radiation_damage_applications_total: self.radiation_damage_applications_total(),
            next_toxin_id: self.next_toxin_id(),
            toxin_fields: self.toxin_fields().to_vec(),
            toxin_fields_spawned_total: self.toxin_fields_spawned_total(),
            toxin_objects_spawned: self.toxin_objects_spawned(),
            toxin_damage_applications_total: self.toxin_damage_applications_total(),
            next_orbit_id: self.next_orbit_id(),
            orbit_fields: self.orbit_fields().to_vec(),
            orbit_fields_spawned_total: self.orbit_fields_spawned_total(),
            orbit_damage_applications_total: self.orbit_damage_applications_total(),
            next_beam_id: self.next_beam_id(),
            beam_fields: self.beam_fields().to_vec(),
            beam_fields_spawned_total: self.beam_fields_spawned_total(),
            beam_objects_spawned: self.beam_objects_spawned(),
            beam_damage_applications_total: self.beam_damage_applications_total(),
            next_remnant_id: self.next_remnant_id(),
            remnant_fields: self.remnant_fields().to_vec(),
            remnant_fields_spawned_total: self.remnant_fields_spawned_total(),
            remnant_objects_spawned: self.remnant_objects_spawned(),
            remnant_damage_applications_total: self.remnant_damage_applications_total(),
        }
    }

    /// Restore strike and field allocators without re-emitting frame-local effects.
    pub fn restore_from_snapshot_with_residuals(
        &mut self,
        saved: &SpecialPowerStrikeRegistrySnapshot,
    ) {
        self.restore_from_snapshot(saved.next_id, saved.strikes.iter().cloned());

        (self.next_radiation_id, self.radiation_fields_spawned_total) = restore_fields(
            &mut self.radiation_fields,
            &saved.radiation_fields,
            |field| field.id,
            saved.next_radiation_id,
            saved.radiation_fields_spawned_total,
        );
        self.radiation_objects_spawned = saved.radiation_objects_spawned;
        self.radiation_damage_applications_total = saved.radiation_damage_applications_total;

        (self.next_toxin_id, self.toxin_fields_spawned_total) = restore_fields(
            &mut self.toxin_fields,
            &saved.toxin_fields,
            |field| field.id,
            saved.next_toxin_id,
            saved.toxin_fields_spawned_total,
        );
        self.toxin_objects_spawned = saved.toxin_objects_spawned;
        self.toxin_damage_applications_total = saved.toxin_damage_applications_total;

        (self.next_orbit_id, self.orbit_fields_spawned_total) = restore_fields(
            &mut self.orbit_fields,
            &saved.orbit_fields,
            |field| field.id,
            saved.next_orbit_id,
            saved.orbit_fields_spawned_total,
        );
        self.orbit_damage_applications_total = saved.orbit_damage_applications_total;

        (self.next_beam_id, self.beam_fields_spawned_total) = restore_fields(
            &mut self.beam_fields,
            &saved.beam_fields,
            |field| field.id,
            saved.next_beam_id,
            saved.beam_fields_spawned_total,
        );
        self.beam_objects_spawned = saved.beam_objects_spawned;
        self.beam_damage_applications_total = saved.beam_damage_applications_total;

        (self.next_remnant_id, self.remnant_fields_spawned_total) = restore_fields(
            &mut self.remnant_fields,
            &saved.remnant_fields,
            |field| field.id,
            saved.next_remnant_id,
            saved.remnant_fields_spawned_total,
        );
        self.remnant_objects_spawned = saved.remnant_objects_spawned;
        self.remnant_damage_applications_total = saved.remnant_damage_applications_total;
    }
}

/// Retain saved order, including expired field gaps. Older archives can
/// carry stale cursors or totals, but neither may regress below a live id.
fn restore_fields<T: Clone>(
    fields: &mut Vec<T>,
    saved: &[T],
    id: impl Fn(&T) -> u32,
    next_id: u32,
    spawned: u32,
) -> (u32, u32) {
    let mut highest = 0;
    fields.extend(saved.iter().map(|field| {
        highest = highest.max(id(field));
        field.clone()
    }));
    (next_id.max(highest.saturating_add(1)), spawned.max(highest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_game_domain::{ObjectId, Team};
    use generals_save::{codec, named};
    use glam::Vec3;

    #[test]
    fn strike_delivery_round_trips_through_flat_archives() {
        use HostSuperweaponKind as Kind;
        use StrikeDelivery as Delivery;
        for (kind, delivery) in [
            (Kind::DaisyCutter, Delivery::Registry),
            (Kind::CarpetBomb, Delivery::Carpet),
            (Kind::A10Strike, Delivery::A10),
            (Kind::NuclearMissile, Delivery::Neutron),
            (Kind::ScudStorm, Delivery::Scud),
            (Kind::AnthraxBomb, Delivery::Anthrax),
            (Kind::ArtilleryBarrage, Delivery::Artillery(Vec::new())),
            (Kind::ArtilleryBarrage, Delivery::Artillery(vec![ObjectId(8)])),
        ] {
            let mut queue = HostSpecialPowerStrikeRegistry::new();
            let id = queue.queue(kind, ObjectId(7), Team::USA, Vec3::X, 90);
            let strike = queue.get_mut(id).unwrap();
            strike.delivery = delivery;
            assert_eq!(strike.scud.is_some(), kind == Kind::ScudStorm);
            let bytes = named::encode(strike).unwrap();
            let restored: HostSpecialPowerStrike = named::decode_exact(&bytes).unwrap();
            assert_eq!(restored, *strike);
            assert_eq!(restored.scud.is_some(), kind == Kind::ScudStorm);
            let json = serde_json::to_value(strike).unwrap();
            assert!(json.get("delivery").is_none());
            assert_eq!(json["live_a10_delivery"], kind == Kind::A10Strike);
        }
    }

    #[test]
    fn a_conflicting_legacy_flight_cannot_claim_an_unrelated_payload() {
        let mut queue = HostSpecialPowerStrikeRegistry::new();
        let id = queue.queue(HostSuperweaponKind::CarpetBomb, ObjectId(7), Team::USA, Vec3::X, 90);
        let mut json = serde_json::to_value(queue.get(id).unwrap()).unwrap();
        json["live_a10_delivery"] = true.into();
        json["live_carpet_delivery"] = true.into();
        let strike: HostSpecialPowerStrike = serde_json::from_value(json).unwrap();
        assert_eq!(strike.delivery, StrikeDelivery::Carpet);
    }

    #[test]
    fn restore_continues_damage_fields_without_replaying_spawn_events() {
        let mut source = HostSpecialPowerStrikeRegistry::new();
        source.spawn_radiation_field(ObjectId(7), Team::China, Vec3::X, 90, 4);
        source.spawn_toxin_field(ObjectId(8), Team::GLA, Vec3::Z, 91, 5);
        source.radiation_damage_applications_total = 17;
        source.toxin_damage_applications_total = 18;
        source.orbit_damage_applications_total = 19;
        source.beam_damage_applications_total = 20;
        source.remnant_damage_applications_total = 21;
        let bytes = named::encode(&source.snapshot_with_residuals()).unwrap();
        let saved = named::decode_exact(&bytes).unwrap();

        let mut receiver = HostSpecialPowerStrikeRegistry::new();
        receiver.spawn_radiation_field(ObjectId(7), Team::USA, Vec3::Y, 9, 6);
        receiver.completed_this_frame.push(99);
        receiver.restore_from_snapshot_with_residuals(&saved);
        assert!(receiver.radiation_spawned_this_frame.is_empty());
        assert!(receiver.toxin_spawned_this_frame.is_empty());
        assert!(receiver.completed_this_frame.is_empty());
        assert_eq!(receiver.radiation_fields()[0].position, Vec3::X);
        assert_eq!(receiver.toxin_fields()[0].next_tick_frame, 91);
        assert_eq!(
            named::encode(&receiver.snapshot_with_residuals()).unwrap(),
            bytes
        );
        assert_eq!(source.radiation_spawned_this_frame, [1]);
    }

    #[test]
    fn legacy_binary_field_order_survives_restore() {
        // Existing bincode layout with no remaining live fields. Each allocator
        // and lifetime counter has a distinct one-byte value.
        let bytes: &[u8] = &[
            11, 0, // strikes
            21, 0, 20, 19, 18, // radiation
            31, 0, 30, 29, 28, // toxin
            41, 0, 40, 39, // orbit (no object count)
            51, 0, 50, 49, 48, // beam
            61, 0, 60, 59, 58, // remnant
        ];
        let saved = codec::decode_exact(bytes).unwrap();
        let mut receiver = HostSpecialPowerStrikeRegistry::new();
        receiver.restore_from_snapshot_with_residuals(&saved);
        assert_eq!(receiver.next_id(), 11);
        assert_eq!(receiver.radiation_objects_spawned(), 19);
        assert_eq!(receiver.toxin_fields_spawned_total(), 30);
        assert_eq!(receiver.orbit_damage_applications_total(), 39);
        assert_eq!(receiver.next_beam_id(), 51);
        assert_eq!(receiver.remnant_damage_applications_total(), 58);
        assert_eq!(
            codec::encode(&receiver.snapshot_with_residuals()).unwrap(),
            bytes
        );
    }

    #[test]
    fn restore_repairs_stale_field_ids_without_reordering_or_reusing_them() {
        let mut source = HostSpecialPowerStrikeRegistry::new();
        source.spawn_radiation_field(ObjectId(9), Team::China, Vec3::X, 4, 0);
        source.spawn_radiation_field(ObjectId(9), Team::China, Vec3::Z, 5, 0);
        let mut saved = source.snapshot_with_residuals();
        saved.radiation_fields[0].id = 12;
        saved.next_radiation_id = 1;
        saved.next_toxin_id = 51;

        let mut receiver = HostSpecialPowerStrikeRegistry::new();
        receiver.restore_from_snapshot_with_residuals(&saved);
        assert_eq!(receiver.radiation_fields()[0].id, 12);
        assert_eq!(receiver.radiation_fields()[1].id, 2);
        assert_eq!(receiver.radiation_fields_spawned_total(), 12);
        assert_eq!(
            receiver.spawn_radiation_field(ObjectId(9), Team::China, Vec3::Y, 7, 0),
            13
        );
        assert_eq!(
            receiver.spawn_toxin_field(ObjectId(9), Team::GLA, Vec3::Y, 7, 0),
            51
        );
    }
}
