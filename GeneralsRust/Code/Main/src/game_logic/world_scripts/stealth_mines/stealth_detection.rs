//! Stealth and detector updates.

use super::*;
use game_engine::common::fast_hash::FxHashMap;

/// C++ asks PartitionManager for nearby candidates. Index only this tick's
/// due detector footprints and preserve their order inside each bucket.
struct DetectorScanIndex {
    detectors: usize,
    buckets: Option<FxHashMap<(i32, i32), Vec<usize>>>,
}

impl DetectorScanIndex {
    fn new(detectors: impl ExactSizeIterator<Item = (Vec3, f32)>, targets: usize) -> Self {
        let count = detectors.len();
        // A short scan is cheaper than building and probing the buckets.
        let buckets = if count >= 32 && count.saturating_mul(targets) >= 65_536 {
            Self::build(detectors)
        } else {
            None
        };
        Self {
            detectors: count,
            buckets,
        }
    }

    fn cell(coordinate: f64) -> Option<i32> {
        const SIZE: f64 = 256.0;
        let cell = (coordinate / SIZE).floor();
        (f64::from(i32::MIN)..=f64::from(i32::MAX))
            .contains(&cell)
            .then_some(cell as i32)
    }

    fn build(
        detectors: impl ExactSizeIterator<Item = (Vec3, f32)>,
    ) -> Option<FxHashMap<(i32, i32), Vec<usize>>> {
        let count = detectors.len();
        let mut footprints = Vec::with_capacity(count);
        let (mut left, mut bottom) = (i32::MAX, i32::MAX);
        let (mut right, mut top) = (i32::MIN, i32::MIN);
        let mut total_cells = 0u128;
        for (position, range) in detectors {
            // Round outwards so the existing f32 distance test owns the edge.
            let radius = f64::from(range) * (1.0 + 4.0 * f64::from(f32::EPSILON)) + 1.0;
            let (x, z) = (f64::from(position.x), f64::from(position.z));
            let (min_x, max_x) = (Self::cell(x - radius)?, Self::cell(x + radius)?);
            let (min_z, max_z) = (Self::cell(z - radius)?, Self::cell(z + radius)?);
            let columns = i64::from(max_x) - i64::from(min_x) + 1;
            let rows = i64::from(max_z) - i64::from(min_z) + 1;
            if !(1..=64).contains(&columns) || !(1..=64 / columns).contains(&rows) {
                return None;
            }
            left = left.min(min_x);
            right = right.max(max_x);
            bottom = bottom.min(min_z);
            top = top.max(max_z);
            total_cells += (columns * rows) as u128;
            footprints.push((min_x, max_x, min_z, max_z));
        }
        // When the footprints cover much of the same area, retain the
        // contiguous scan instead of duplicating most detectors into buckets.
        let area = (i64::from(right) - i64::from(left) + 1) as u128
            * (i64::from(top) - i64::from(bottom) + 1) as u128;
        if total_cells * 4 > area.saturating_mul(count as u128) {
            return None;
        }
        let mut buckets = FxHashMap::<_, Vec<_>>::default();
        for (index, (min_x, max_x, min_z, max_z)) in footprints.into_iter().enumerate() {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    buckets.entry((x, z)).or_default().push(index);
                }
            }
        }
        Some(buckets)
    }

    fn for_each_candidate(&self, position: Vec3, mut visit: impl FnMut(usize)) {
        let bucket = self.buckets.as_ref().and_then(|buckets| {
            let x = Self::cell(f64::from(position.x))?;
            let z = Self::cell(f64::from(position.z))?;
            Some(buckets.get(&(x, z)).map_or(&[][..], Vec::as_slice))
        });
        if let Some(indices) = bucket {
            for &index in indices {
                visit(index);
            }
        } else {
            for index in 0..self.detectors {
                visit(index);
            }
        }
    }
}

#[cfg(test)]
mod detector_scan_index_tests {
    use super::{DetectorScanIndex, Object, Vec3};

    #[test]
    fn spatial_candidates_keep_exact_radius_results_and_scan_order() {
        let mut detectors: Vec<_> = (0..64)
            .map(|i| (Vec3::new(128.0 + i as f32 * 512.0, 200.0, 0.0), 128.0))
            .collect();
        detectors[1] = (Vec3::new(256.0, -50.0, 128.0), 128.0);
        detectors[3] = (Vec3::new(-128.0, 0.0, -128.0), 400.0);
        detectors[6] = (Vec3::new(1024.0, 0.0, 0.0), 256.0);
        let index = DetectorScanIndex::new(detectors.iter().copied(), 1024);
        assert!(index.buckets.is_some());
        for point in [
            Vec3::ZERO,
            Vec3::new(256.0, 500.0, 0.0),
            Vec3::new(-256.0, 1.0, -256.0),
            Vec3::new(768.0, 0.0, 0.0),
            Vec3::new(-5000.0, 0.0, 4000.0),
        ] {
            let accepts = |i: &usize| {
                let (position, range) = detectors[*i];
                Object::stealth_detector_distance_2d(position, point) <= range
            };
            let mut candidates = Vec::new();
            index.for_each_candidate(point, |i| candidates.push(i));
            assert!(candidates.into_iter().filter(accepts).eq(
                (0..detectors.len()).filter(accepts)
            ));
        }

        detectors[1].1 = f32::INFINITY;
        let fallback = DetectorScanIndex::new(detectors.iter().copied(), 1024);
        let mut candidates = Vec::new();
        fallback.for_each_candidate(Vec3::ZERO, |i| candidates.push(i));
        assert!(candidates.into_iter().eq(0..detectors.len()));

        detectors.fill((Vec3::ZERO, 128.0));
        assert!(DetectorScanIndex::new(detectors.iter().copied(), 1024).buckets.is_none());
    }
}

impl GameLogic {
    /// C++ StealthUpdate + StealthDetectorUpdate for one logic frame.
    ///
    /// - Runs every awake authored StealthUpdate module, including detection expiry
    /// - Mines keep their innate cloak; detectors mark nearby enemy stealth as detected
    pub fn update_stealth_and_detection(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_stealth_and_detection_with_effects(&mut Default::default())
    }

    pub(crate) fn update_stealth_and_detection_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_radar_stealth_vision::{
            MINE_STEALTH_OPACITY, is_mine_stealth_kind,
        };
        let frame = self.timing.frame;
        // Single read pass to snapshot stealth-capable actors, detect whether any
        // authored StealthUpdate or mine exists, collect detectors due to scan
        // on this frame, and check whether local stealth look needs updating.
        let mut stealth_snap: Vec<(ObjectId, bool, bool)> = Vec::new();
        let mut stealth_module_ids: Vec<ObjectId> = Vec::new();
        let mut mine_ids: Vec<ObjectId> = Vec::new();
        let mut due_detector_ids: Vec<ObjectId> = Vec::new();
        let mut has_local_stealth_look = false;
        for (&id, o) in self.objects.awake() {
            if !o.is_alive() {
                continue;
            }
            let has_stealth_mod = o.stealth_update_data().is_some();
            let is_mine = is_mine_stealth_kind(
                o.is_kind_of(KindOf::Mine),
                o.is_kind_of(KindOf::DemoTrap),
                o.effects.mine_data.is_some(),
            );
            if has_stealth_mod {
                stealth_module_ids.push(id);
            }
            if is_mine {
                mine_ids.push(id);
            }
            if o.status.stealthed
                || o.status.detected
                || o.status.disguised
                || has_stealth_mod
                || is_mine
            {
                stealth_snap.push((id, o.status.stealthed, o.status.detected));
                has_local_stealth_look = true;
            } else if !has_local_stealth_look
                && (o.sensors.disguise.shown_template.is_some()
                    || o.sensors.disguise.pending_template.is_some()
                    || o.display.appearance.camo_stealth_look != 0
                    || o.drawable_is_effectively_hidden()
                    || o.status.masked)
            {
                has_local_stealth_look = true;
            }
            if o.sensors.detector.enabled
                && !o.status.under_construction
                && !o.status.destroyed
                && !o.status.sold
                && o.sensors.detector.scan_due(frame)
            {
                due_detector_ids.push(id);
            }
        }

        // C++ StealthUpdate::update for every authored module.
        if !stealth_module_ids.is_empty() {
            self.update_stealth_update_modules_for_ids(&stealth_module_ids, frame)?;
        }

        // Mines / demo traps / charges: InnateStealth + 0 opacity
        // (C++ StealthUpdate.cpp mine setEffectiveOpacity(0,0)).
        for mid in mine_ids {
            let Some(obj) = self.objects.get_mut(&mid) else {
                continue;
            };
            if !obj.status.stealthed {
                obj.apply_mine_innate_stealth();
            } else {
                obj.apply_mine_no_attack_from_ai();
                if (obj.display.appearance.camo_friendly_opacity - MINE_STEALTH_OPACITY).abs() > 1e-4 {
                    obj.display.appearance.camo_friendly_opacity = MINE_STEALTH_OPACITY;
                }
            }
        }
        // The batched StealthUpdate work precedes detector scans. Its
        // setStealthLook material command must also precede the detector's
        // setSecondMaterialPassOpacity(1), just as in those native updates.
        if has_local_stealth_look {
            self.apply_local_stealth_look_and_heat_vision(effects);
        }

        if due_detector_ids.is_empty() {
            if !stealth_snap.is_empty() {
                self.play_stealth_transition_sounds(&stealth_snap);
            }
            return Ok(());
        }

        // Collect active detectors (alive, not under construction) that are due
        // for a StealthDetectorUpdate DetectionRate scan.
        use generals_sim::stealth_detector::{detector_can_scan_while_contained, detection_hold_frames};
        #[derive(Clone, Copy)]
        struct DetFlags {
            extra_required: u128,
            extra_forbidden: u128,
        }
        let mut detectors: Vec<(ObjectId, Team, Option<u32>, Vec3, f32, DetFlags, u32, bool)> =
            Vec::with_capacity(due_detector_ids.len());
        let mut scanned_detector_ids: Vec<ObjectId> = Vec::with_capacity(due_detector_ids.len());
        for &id in &due_detector_ids {
            let Some(o) = self.objects.get(&id) else {
                continue;
            };
            if !(o.sensors.detector.enabled
                && o.is_alive()
                && !o.status.under_construction
                && !o.status.destroyed
                && !o.status.sold)
            {
                continue;
            }
            if !o.stealth_or_detector_update_processes() {
                continue;
            }
            let range = o.effective_detection_range();
            if range <= 0.0 {
                continue;
            }
            if !o.sensors.detector.scan_due(frame) {
                continue;
            }
            // C++ StealthDetectorUpdate.cpp:139-166 — contained detectors
            // sleep unless CanDetectWhileGarrisoned / CanDetectWhileTransported.
            if o.is_contained() {
                let garrisonable = o
                    .transit.contained_by
                    .and_then(|cid| self.objects.get(&cid))
                    .map(|c| {
                        c.thing().template.transport.garrison_contain_max.is_some()
                            || (c.is_kind_of(KindOf::Structure) && c.work.building_data.is_some())
                    })
                    .unwrap_or(false);
                // C++ StealthDetectorUpdate.cpp:147-160 reads the authored
                // module data on every scan. Legacy residual detectors keep
                // constructor defaults (both false); authored modules may opt in.
                let (can_garrison, can_contained) = o
                    .authored_stealth_detector()
                    .map(|d| (d.can_detect_while_garrisoned, d.can_detect_while_transported))
                    .unwrap_or_default();
                if !detector_can_scan_while_contained(
                    true,
                    garrisonable,
                    can_garrison,
                    can_contained,
                ) {
                    scanned_detector_ids.push(id);
                    continue;
                }
            }
            let flags = DetFlags {
                extra_required: o.sensors.detector.required_kinds,
                extra_forbidden: o.sensors.detector.forbidden_kinds,
            };
            detectors.push((
                id,
                o.team,
                o.owner_player_id,
                o.get_position(),
                range,
                flags,
                o.sensors.detector.rate_frames,
                o.status.off_map,
            ));
            scanned_detector_ids.push(id);
        }

        // Advance DetectionRate residual sleep for every detector that scanned
        // this tick (C++ returns UPDATE_SLEEP(m_updateRate) after each wake).
        for det_id in &scanned_detector_ids {
            if self.objects.get_mut(det_id)
                .is_some_and(|obj| obj.sensors.detector.complete_scan(frame))
            {
                #[cfg(test)] {
                self.observations.combat.stealth_detector_rate_scans =
                    self.observations.combat.stealth_detector_rate_scans.saturating_add(1);
                }
            }
        }

        if detectors.is_empty() {
            if !stealth_snap.is_empty() {
                self.play_stealth_transition_sounds(&stealth_snap);
            }
            return Ok(());
        }

        // Collect stealthed targets from the pre-filtered stealth-capable
        // snapshot instead of re-scanning the full object roster. C++
        // StealthDetectorUpdate.cpp:175-190 requires `them->getStealth()` before
        // a STEALTHED object can count as a found direct target. (DISGUISED is
        // the existing disguise residual boundary and remains untouched here.)
        let stealthed_ids: Vec<ObjectId> = stealth_snap
            .iter()
            .filter_map(|&(id, _, _)| {
                let o = self.objects.get(&id)?;
                (o.is_alive()
                    && ((o.status.stealthed && o.stealth_update_data().is_some())
                        || o.status.disguised))
                    .then_some(id)
            })
            .collect();
        let mut spotted_detectors: game_engine::common::fast_hash::FxHashSet<ObjectId> =
            game_engine::common::fast_hash::FxHashSet::default();
        let scan_index = DetectorScanIndex::new(
            detectors.iter().map(|d| (d.3, d.4)),
            stealthed_ids.len(),
        );

        for sid in stealthed_ids {
            let Some((s_team, s_owner, s_pos, already_detected, s_kind, s_off_map)) =
                self.objects.get(&sid).map(|o| {
                    (
                        o.team,
                        o.owner_player_id,
                        o.get_position(),
                        o.status.detected,
                        o.kind_of_cpp_mask(),
                        o.status.off_map,
                    )
                })
            else {
                continue;
            };

            // C++ markAsDetected(updateRate + 1); take max hold among detecting scanners.
            let mut best_expires: u32 = 0;
            let mut spotting_detectors: Vec<ObjectId> = Vec::new();
            scan_index.for_each_candidate(s_pos, |index| {
                let (id, det_team, det_owner, det_pos, range, flags, rate, det_off_map) = &detectors[index];
                // StealthDetectorUpdate.cpp:179–180 FROM_CENTER_2D.
                // Reject distant pairs before checking team relations.
                let within_distance =
                    Object::stealth_detector_distance_2d(*det_pos, s_pos) <= *range;
                if !within_distance {
                    return;
                }
                // C++ PartitionFilterSameMapStatus compares the detector's and
                // candidate's owned OFF_MAP bits; it is not a containment test.
                if *det_off_map != s_off_map {
                    return;
                }
                // C++ PartitionFilterRelationship ALLOW_ENEMIES|ALLOW_NEUTRAL.
                let rel_ok = match (*det_owner, s_owner) {
                    (Some(a), Some(b)) => {
                        use game_engine::common::game_common::Relationship;
                        matches!(
                            self.player_relationship(a, b),
                            Relationship::Enemies | Relationship::Neutral
                        )
                    }
                    _ => *det_team != s_team,
                };
                // C++ PartitionFilterAcceptByKindOf ExtraRequired/ForbiddenKindOf.
                let kind_ok = generals_sim::stealth_detector::detector_accepts_kindof(
                    s_kind,
                    flags.extra_required,
                    flags.extra_forbidden,
                );
                if rel_ok && kind_ok {
                    spotting_detectors.push(*id);
                    let hold = detection_hold_frames(*rate);
                    best_expires = best_expires.max(frame.saturating_add(hold));
                }
            });

            if !spotting_detectors.is_empty() {
                for id in &spotting_detectors {
                    spotted_detectors.insert(*id);
                }
                // Residual bookkeeping: count reveals by drone detector kinds
                // (declared counters were never incremented anywhere).
                for det_id in &spotting_detectors {
                    match self.objects.get(det_id).map(|d| d.identity.template_name.as_str()) {
                        Some(name)
                            if crate::game_logic::host_sentry_drone::is_sentry_drone_template(name) =>
                        {
                            #[cfg(test)] {
                            self.observations.combat.sentry_drone_detects =
                                self.observations.combat.sentry_drone_detects.saturating_add(1);
                            }
                        }
                        Some(name)
                            if crate::game_logic::host_slave_drones::is_scout_drone_template(name) =>
                        {
                            #[cfg(test)] {
                            self.observations.combat.scout_drone_detects =
                                self.observations.combat.scout_drone_detects.saturating_add(1);
                            }
                        }
                        _ => {}
                    }
                }
                self.mark_stealth_detected(sid, best_expires.wrapping_sub(frame));
                if let Some(obj) = self.objects.get_mut(&sid) {
                    obj.apply_detected_heat_vision_second_pass();
                }
                // `mark_stealth_detected` performs the idle-enemy wake walk.
                if !already_detected {
                    // C++ StealthDetectorUpdate.cpp:199-260 radar/audio/message.
                    // Hero Enemy*/Own* EVA is inside doFeedback (tryEvent 10s).
                    self.fire_stealth_discover_feedback(sid, &spotting_detectors);
                }
                // C++ creates one independent grid system per direct target
                // on every scan, even if the target was already detected.
                #[cfg(feature = "game_client")]
                for &det_id in &spotting_detectors {
                    self.spawn_detector_ir_grid_at(s_pos, det_id, effects);
                }
            }
        }

        // C++ PartitionFilterStealthedOrStealthGarrisoned + occupant
        // markAsDetected(updateRate+2) (StealthDetectorUpdate.cpp:105-117, :311-333).
        {
            use crate::game_logic::host_radar_stealth_vision::spotter_mark_detected_garrison_rider_frames;
            let buildings: Vec<ObjectId> = self
                .objects
                .registered()
                .filter(|(_, o)| {
                    o.is_alive() && o.is_garrison_contain() && !o.contained_unit_ids().is_empty()
                })
                .map(|(id, _)| *id)
                .collect();
            for bid in buildings {
                let Some((b_pos, occupants, b_kind, b_off_map)) = self
                    .objects
                    .get(&bid)
                    .map(|b| {
                        (
                            b.get_position(),
                            b.contained_unit_ids(),
                            b.kind_of_cpp_mask(),
                            b.status.off_map,
                        )
                    })
                else {
                    continue;
                };
                // C++ PartitionFilterStealthedOrStealthGarrisoned admits the
                // container through OpenContain::m_stealthUnitsContained, which
                // counts KINDOF_STEALTH_GARRISON riders rather than the riders'
                // current STEALTHED bits (OpenContain.cpp:342-350). The scan
                // then tests every contained rider with a StealthUpdate module
                // (StealthDetectorUpdate.cpp:311-333), again without checking
                // the rider's current STEALTHED bit.
                let has_stealth_garrison_rider = occupants.iter().any(|id| {
                    self.objects
                        .get(id)
                        .is_some_and(|o| o.is_kind_of(KindOf::StealthGarrison))
                });
                if !has_stealth_garrison_rider {
                    continue;
                }
                let stealth_riders: Vec<ObjectId> = occupants
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.objects
                            .get(id)
                            .is_some_and(|o| o.is_alive() && o.stealth_update_data().is_some())
                    })
                    .collect();
                if stealth_riders.is_empty() {
                    continue;
                }
                scan_index.for_each_candidate(b_pos, |index| {
                    let (_id, det_team, det_owner, det_pos, range, flags, rate, det_off_map) = &detectors[index];
                    if Object::stealth_detector_distance_2d(*det_pos, b_pos) > *range {
                        return;
                    }
                    // The same-map filter admits or rejects the container candidate
                    // (`them`) before C++ inspects any contained rider.
                    if *det_off_map != b_off_map {
                        return;
                    }
                    // C++ applies PartitionFilterAcceptByKindOf to the container `them`.
                    if !generals_sim::stealth_detector::detector_accepts_kindof(
                        b_kind,
                        flags.extra_required,
                        flags.extra_forbidden,
                    ) {
                        return;
                    }

                    // C++ sets foundSomeone as soon as any rider owns
                    // StealthUpdate, before the rider-specific relationship gate.
                    spotted_detectors.insert(*_id);
                    let hold = spotter_mark_detected_garrison_rider_frames(*rate);
                    for rid in &stealth_riders {
                        let Some((r_team, r_owner)) =
                            self.objects.get(rid).map(|o| (o.team, o.owner_player_id))
                        else {
                            continue;
                        };
                        let rel_ok = match (*det_owner, r_owner) {
                            (Some(a), Some(b)) => {
                                use game_engine::common::game_common::Relationship;
                                matches!(
                                    self.player_relationship(a, b),
                                    Relationship::Enemies | Relationship::Neutral
                                )
                            }
                            _ => *det_team != r_team,
                        };
                        if !rel_ok {
                            continue;
                        }
                        self.mark_stealth_detected(*rid, hold);
                    }
                });
            }
        }
        let scanned: Vec<ObjectId> = detectors.iter().map(|d| d.0).collect();
        self.play_detector_ir_scan_fx(&scanned, &spotted_detectors, effects);
        self.play_stealth_transition_sounds(&stealth_snap);
        Ok(())
    }

    /// C++ StealthUpdate.cpp:725-780 SoundStealthOn / SoundStealthOff.
    pub(super) fn play_stealth_transition_sounds(&mut self, before: &[(ObjectId, bool, bool)]) {
        use crate::game_logic::object::{SOUND_STEALTH_OFF, SOUND_STEALTH_ON};
        let local = self.local_player_id();
        let mut events: Vec<(ObjectId, Vec3, &'static str)> = Vec::new();
        for &(id, was_stealthed, was_detected) in before {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            let pos = obj.get_position();
            let local_ok =
                crate::game_logic::source_is_locally_controlled(obj.owner_player_id, local);
            if obj.status.stealthed != was_stealthed {
                // Cloak and destalth both play StealthOn in retail.
                events.push((id, pos, SOUND_STEALTH_ON));
            }
            if obj.status.detected && !was_detected {
                events.push((id, pos, SOUND_STEALTH_OFF));
            } else if !obj.status.detected && was_detected && local_ok {
                events.push((id, pos, SOUND_STEALTH_ON));
            }
        }
        for (id, pos, name) in events {
            self.queue_audio_event(
                AudioEventRequest::new(name)
                    .with_object(id)
                    .with_position(pos)
                    .with_priority(140),
            );
        }
    }

    /// C++ StealthDetectorUpdate.cpp:338–394 sends the authored ping,
    /// beacon and audio to the receiving presentation after each scan.
    fn play_detector_ir_scan_fx(
        &mut self,
        detector_ids: &[ObjectId],
        spotted: &game_engine::common::fast_hash::FxHashSet<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        #[cfg(not(feature = "game_client"))]
        let _ = effects;
        for &id in detector_ids {
            if !self.detector_ir_fx_visible_to_local(id) {
                continue;
            }
            let Some(object) = self.objects.get(&id) else {
                continue;
            };
            let Some(authored) = object.authored_stealth_detector() else {
                continue;
            };
            let found = spotted.contains(&id);
            let sound = if found {
                &authored.loud_ping_sound
            } else {
                &authored.ping_sound
            };
            let audio = sound.as_deref().map(|name| {
                AudioEventRequest::new(name)
                    .with_object(id)
                    .with_position(object.get_position())
                    .with_priority(150)
            });
            #[cfg(feature = "game_client")]
            {
                let ping = if found {
                    authored.ir_bright_particle_sys.as_deref()
                } else {
                    authored.ir_particle_sys.as_deref()
                };
                let beacon = authored.ir_beacon_particle_sys.as_deref();
                if ping.is_some() || beacon.is_some() {
                    let bone = &authored.ir_particle_sys_bone;
                    // Pristine matrices and the original fallback are already Z-up.
                    let position = if bone.is_empty() || effects.pristine_bones.is_none() {
                        None
                    } else {
                        self.query_pristine_local_bone_transforms(
                            object,
                            effects.pristine_bones,
                            bone,
                            0,
                            1,
                            0,
                            0,
                        )
                        .ok()
                        .and_then(|poses| poses.first().map(|pose| pose.w_axis.truncate()))
                    }
                    .unwrap_or(Vec3::new(-1.66, 5.5, 15.0));
                    let binding = effects.view.as_deref().and_then(|view| {
                        view.current_drawable_binding(&self.live_draw_playback_identity(object))
                    });
                    for name in [ping, beacon].into_iter().flatten() {
                        spawn_detector_particle(effects, name, position, Some(id), binding);
                    }
                }
            }
            drop(authored);
            if let Some(audio) = audio {
                self.queue_audio_event(audio);
            }
        }
    }

    /// C++ StealthDetectorUpdate.cpp:341-343: shroud-clear and not stealthed-to-local.
    pub(super) fn detector_ir_fx_visible_to_local(&self, det_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&det_id) else {
            return false;
        };
        if obj.status.stealthed && !self.is_object_locally_controlled(det_id) {
            return false;
        }
        // C++ Object::getShroudedStatus (Object.cpp:1778-1788): ALWAYS_VISIBLE
        // or no PartitionData (garrisoned) → CLEAR.
        if obj.get_template().vision.always_visible || obj.transit.contained_by.is_some() {
            return true;
        }
        let Some(local) = self.local_player_id() else {
            return true;
        };
        let status = self
            .services.world_services
            .shroud()
            .lock()
            .ok()
            .and_then(|mgr| mgr.get_host_object_shroud_status(local, det_id.0));
        match status {
            Some(shroud) => {
                (shroud as u8) <= (generals_sim::object::ObjectShroudStatus::PartialClear as u8)
            }
            // C++ Object.cpp:1786-1788: no PartitionData → CLEAR.
            None => true,
        }
    }

    /// C++ StealthDetectorUpdate.cpp:292–308 releases the grid at a world
    /// position and leaves its lifetime to the authored particle template.
    #[cfg(feature = "game_client")]
    fn spawn_detector_ir_grid_at(
        &self,
        pos: Vec3,
        detector_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(detector) = self.objects.get(&detector_id) else {
            return;
        };
        let Some(authored) = detector.authored_stealth_detector() else {
            return;
        };
        let Some(name) = authored.ir_grid_particle_sys.as_deref() else {
            return;
        };
        let grid_zup = Vec3::new(
            pos.x - ((pos.x as i32) % 12) as f32,
            pos.z - ((pos.z as i32) % 12) as f32,
            detector.get_position().y + 17.0,
        );
        spawn_detector_particle(effects, name, grid_zup, None, None);
    }

    /// C++ StealthUpdate.cpp:748-751 `hintDetectableWhileUnstealthed` and
    /// :807-811 local-player `setStealthLook`.
    pub(super) fn apply_local_stealth_look_and_heat_vision(
        &mut self,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_upgrades::calc_stealthed_status_for_player;
        let local = self.local_player_id();
        let local_inactive = local
            .and_then(|id| self.roster.players.get(&id))
            .map(|p| !p.is_alive)
            .unwrap_or(true);
        let mut ids: Vec<ObjectId> = Vec::new();
        for (&id, o) in self.objects.awake() {
            if !o.is_alive() {
                continue;
            }
            // Fast-skip ordinary unstealthed, undisguised, non-stealth, visible
            // objects: hint=false, look=None(0), look_changed=false, deselection=no-op.
            if !o.status.stealthed
                && !o.status.disguised
                && o.sensors.disguise.shown_template.is_none()
                && o.sensors.disguise.pending_template.is_none()
                && o.display.appearance.camo_stealth_look == 0
                && !o.drawable_is_effectively_hidden()
                && !o.status.masked
                && o.stealth_update_data().is_none()
            {
                continue;
            }
            ids.push(id);
        }
        for id in ids {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            let friendly = local_inactive
                || self.is_object_locally_controlled(id)
                || match (obj.owner_player_id, local) {
                    (Some(a), Some(b)) => {
                        self.player_relationship(a, b) == game_engine::common::game_common::Relationship::Allies
                    }
                    _ => false,
                };
            let local_owner = self.is_object_locally_controlled(id);
            let module = obj.stealth_update_data().copied();
            let hint = module.is_some_and(|data| {
                use generals_sim::object::ObjectStatusMaskType as Mask;
                let configured = Mask::from_bits_retain(data.hint_detectable_status);
                !obj.status.stealthed
                    && obj.stealth_update_runs()
                    && local_owner
                    && ((configured.contains(Mask::IS_FIRING_WEAPON) && obj.status.weapon.firing)
                        || (configured.contains(Mask::IS_USING_ABILITY) && obj.status.using_ability))
            });
            let can_disguise = module.is_some_and(|data| data.disguises_as_team);
            // C++ isDisguised() is `m_disguiseAsTemplate != NULL` (set on
            // disguiseAsObject, before halfpoint). Host keeps the template in
            // pending until halfpoint, then `status.disguised`.
            let is_disguised = obj.status.disguised
                || obj.sensors.disguise.shown_template.is_some()
                || obj.sensors.disguise.pending_template.is_some();
            let look = calc_stealthed_status_for_player(
                obj.status.stealthed,
                obj.status.detected,
                friendly,
                can_disguise,
                is_disguised,
            );
            if let Some(obj) = self.objects.get_mut(&id) {
                if hint {
                    // StealthUpdate.cpp:748 precedes changed setStealthLook:810.
                    obj.queue_second_material_pass(1.0);
                }
                let look_u8 = look.as_u8();
                let look_changed = obj.display.appearance.camo_stealth_look != look_u8;
                if look_changed {
                    obj.queue_changed_stealth_material(look_u8, is_disguised);
                    obj.display.appearance.camo_stealth_look = look_u8;
                    obj.update_drawable_hidden_status();
                    // Drawable::setStealthLook dispatches effective hide without a pose change.
                    #[cfg(feature = "game_client")]
                    if obj.drawable_is_effectively_hidden() {
                        _effects.cap_owned_drawable_tracks(
                            obj,
                            self.services.world_services.terrain().as_ref(),
                            || {
                                Self::live_draw_playback_identity_in_world(
                                    &self.view.live_draw_playback_world,
                                    self.view.visual_world_epoch,
                                    obj,
                                )
                            },
                        );
                    }
                }
            }
            self.admit_object_drawable_deselection(id);
        }
        self.drain_hidden_drawable_selection();
        self.drain_masked_object_selection();
    }

    /// C++ StealthDetectorUpdate.cpp:199-260 first-detect radar/audio/UI.
    pub(crate) fn fire_stealth_discover_feedback(
        &mut self,
        target_id: ObjectId,
        detector_ids: &[ObjectId],
    ) {
        use crate::game_logic::host_radar_stealth_vision::{
            SPOTTER_AUDIO_STEALTH_DISCOVERED, SPOTTER_AUDIO_STEALTH_NEUTRALIZED,
            SPOTTER_MESSAGE_STEALTH_DISCOVERED, SPOTTER_MESSAGE_STEALTH_NEUTRALIZED,
        };
        use game_engine::common::system::radar::{Coord3D, RadarEventType};

        let Some(target) = self.objects.get(&target_id) else {
            return;
        };
        let t_team = target.team;
        let t_owner = target.owner_player_id;
        let pos = target.get_position();
        let is_mine = target.is_kind_of(KindOf::Mine)
            || target.is_kind_of(KindOf::DemoTrap)
            || target.effects.mine_data.is_some()
            || target.effects.payload.booby_trap_special;
        let loc = Coord3D {
            x: pos.x,
            y: pos.z,
            z: pos.y,
        };

        // C++ StealthDetectorUpdate.cpp:202-203 / :244-245:
        // local player == detector/victim controller, relationship != ALLIES.
        let local_detector = detector_ids.iter().any(|id| {
            if !self.is_object_locally_controlled(*id) {
                return false;
            }
            let Some(d) = self.objects.get(id) else {
                return false;
            };
            match (d.owner_player_id, t_owner) {
                (Some(a), Some(b)) => {
                    self.player_relationship(a, b) != game_engine::common::game_common::Relationship::Allies
                }
                _ => d.team != t_team,
            }
        });
        let local_victim = self.is_object_locally_controlled(target_id);
        let enemy_detector = detector_ids.iter().any(|id| {
            let Some(d) = self.objects.get(id) else {
                return false;
            };
            match (d.owner_player_id, t_owner) {
                (Some(a), Some(b)) => {
                    self.player_relationship(a, b) != game_engine::common::game_common::Relationship::Allies
                }
                _ => d.team != t_team,
            }
        });

        if local_detector {
            let do_feedback = self
                .radar_mut()
                .try_event(RadarEventType::StealthDiscovered, &loc);
            if do_feedback {
                let msg = crate::localization::manager_in(&self.services.main_services)
                    .read()
                    .translate(SPOTTER_MESSAGE_STEALTH_DISCOVERED)
                    .unwrap_or_else(|| "Stealth discovered".to_owned());
                self.queue_radar_message_at(msg, pos, radar_notifications::RadarKind::Generic);
                self.queue_audio_event(
                    AudioEventRequest::new(SPOTTER_AUDIO_STEALTH_DISCOVERED)
                        .with_object(target_id)
                        .with_position(pos)
                        .with_priority(160),
                );
                // C++ :233-237 EnemyDetectionEvaEvent inside doFeedback.
                self.try_eva_hero_detected_kind(target_id, false);
            }
        }

        if local_victim && enemy_detector {
            let do_feedback = {
                let radar = self.radar_mut();
                if is_mine {
                    radar.try_event(RadarEventType::StealthNeutralized, &loc)
                } else {
                    radar.create_event(
                        &loc,
                        RadarEventType::StealthNeutralized,
                        crate::game_logic::host_radar_stealth_vision::RADAR_EVENT_DEFAULT_SECONDS_TO_LIVE,
                    );
                    true
                }
            };
            if do_feedback {
                let msg = crate::localization::manager_in(&self.services.main_services)
                    .read()
                    .translate(SPOTTER_MESSAGE_STEALTH_NEUTRALIZED)
                    .unwrap_or_else(|| "Stealth neutralized".to_owned());
                self.queue_radar_message_at(msg, pos, radar_notifications::RadarKind::Attack);
                self.queue_audio_event(
                    AudioEventRequest::new(SPOTTER_AUDIO_STEALTH_NEUTRALIZED)
                        .with_object(target_id)
                        .with_position(pos)
                        .with_priority(160),
                );
                // C++ :269-274 OwnDetectionEvaEvent inside doFeedback.
                self.try_eva_hero_detected_kind(target_id, true);
            }
        }
    }
}

/// Submit directly to the receiving manager, which owns emission, lifetime
/// and the existing particle archive. No host feedback row shadows this system.
#[cfg(feature = "game_client")]
fn spawn_detector_particle(
    effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    name: &str,
    position_zup: Vec3,
    object: Option<ObjectId>,
    binding: Option<game_client::core::PresentationDirectDrawableBindingKey>,
) {
    let Some(manager) = effects.particle_systems_mut() else {
        return;
    };
    if manager.admit_effective_definitions().is_err() {
        return;
    }
    let Some(template) = manager.find_template(name) else {
        return;
    };
    let Ok(id) = manager.create_particle_system(&template, true) else {
        return;
    };
    if let Some(system) = manager.find_particle_system_mut(id) {
        if let Some(binding) = binding {
            system.attach_to_drawable(binding.drawable_id);
        } else if let Some(object) = object {
            system.attach_to_object(object.0);
        }
        system.set_position(position_zup);
    }
}

#[cfg(all(test, feature = "game_client"))]
mod authored_scan_feedback_tests {
    use super::*;
    use crate::game_logic::ScriptPresentationEffects;
    use game_client::effects::{ParticleSystemManager, ParticleSystemTemplate};
    use std::sync::Arc;

    fn receiving(effects: &str) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([(
                "detector-fx.ini".into(),
                format!(
                    "Object ScanDetector
KindOf = VEHICLE
Draw = W3DModelDraw ScanDraw
  DefaultConditionState
    Model = ScanFixture
  End
End
Body = ActiveBody Body
MaxHealth = 100
InitialHealth = 100
End
Behavior = StealthDetectorUpdate ScanTag
DetectionRange = 80
DetectionRate = 500
{effects}End
End
Object ScanTarget
KindOf = INFANTRY
Body = ActiveBody Body
MaxHealth = 100
InitialHealth = 100
End
Behavior = StealthUpdate Cloak
GrantedBySpecialPower = Yes
End
End
Object ScanTransport
KindOf = VEHICLE
Body = ActiveBody Body
MaxHealth = 100
InitialHealth = 100
End
Behavior = TransportContain Cargo
Slots = 2
End
End"
                ),
            )])
            .unwrap();
        let detector = world
            .create_object("ScanDetector", Team::USA, Vec3::new(0.0, 5.0, 0.0))
            .unwrap();
        let target = world
            .create_object("ScanTarget", Team::GLA, Vec3::new(-25.4, 0.0, 13.8))
            .unwrap();
        (world, detector, target)
    }

    fn scan(
        world: &mut GameLogic,
        id: ObjectId,
        frame: u32,
        particles: &mut ParticleSystemManager,
        bones: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) {
        world.timing.frame = frame;
        world.host_object_mut(id).unwrap().sensors.detector.next_scan_frame = frame;
        world.queued_audio_events.clear();
        world
            .update_stealth_and_detection_with_effects(&mut ScriptPresentationEffects {
                headless_particles: Some(particles),
                pristine_bones: bones,
                ..Default::default()
            })
            .unwrap();
    }

    #[test]
    fn authored_detector_scan_audio_and_particles_are_owned_by_the_receiver() {
        let (mut first, id, target) = receiving(
            "PingSound = QuietFixture\nLoudPingSound = LoudFixture\n\
             IRParticleSysName = QuietPulse\nIRBrightParticleSysName = BrightPulse\n\
             IRBeaconParticleSysName = Beacon\nIRGridParticleSysName = Grid\nIRParticleSysBone = ScanBone\n",
        );
        let (mut peer, other_id, _) = receiving("PingSound = PeerFixture\n");
        assert_eq!(id, other_id);
        let mut first_fx = ParticleSystemManager::new();
        let mut peer_fx = ParticleSystemManager::new();
        for name in ["QuietPulse", "BrightPulse", "Beacon", "Grid"] {
            let mut template = ParticleSystemTemplate::new(name.into());
            if name == "Grid" {
                template.info_mut().system_lifetime = 3;
            }
            first_fx.register_template(Arc::new(template));
        }

        scan(&mut first, id, 1, &mut first_fx, None);
        assert!(
            first
                .queued_audio_events
                .iter()
                .any(|event| event.event_type == "QuietFixture")
        );
        assert_eq!(first_fx.active_system_count(), 2);
        let pulse = first_fx.find_particle_system(1).unwrap();
        assert_eq!(pulse.template().name(), "QuietPulse");
        assert_eq!(pulse.position(), Vec3::new(-1.66, 5.5, 15.0));
        assert_eq!(pulse.attached_object_id(), id.0);
        assert_eq!(
            first_fx.find_particle_system(2).unwrap().template().name(),
            "Beacon"
        );

        scan(&mut peer, other_id, 1, &mut peer_fx, None);
        assert!(
            peer.queued_audio_events
                .iter()
                .any(|event| event.event_type == "PeerFixture")
        );
        assert_eq!(peer_fx.active_system_count(), 0);

        first
            .host_object_mut(target)
            .unwrap()
            .apply_grant_stealth(2);
        scan(&mut first, id, 2, &mut first_fx, Some(&ScanBones));
        assert!(
            first
                .queued_audio_events
                .iter()
                .any(|event| event.event_type == "LoudFixture")
        );
        let grid = first_fx.find_particle_system(3).unwrap();
        assert_eq!(grid.template().name(), "Grid");
        assert!(
            grid.position()
                .abs_diff_eq(Vec3::new(-24.4, 12.8, 22.0), 1e-5)
        );
        assert!(!grid.is_system_forever());
        let bright = first_fx.find_particle_system(4).unwrap();
        assert_eq!(bright.template().name(), "BrightPulse");
        assert_eq!(bright.position(), Vec3::new(7.0, 11.0, 13.0));

        scan(&mut first, id, 3, &mut first_fx, None);
        assert_eq!(
            first_fx.find_particle_system(3).unwrap().template().name(),
            "Grid"
        );
        assert_eq!(
            first_fx.find_particle_system(6).unwrap().template().name(),
            "Grid"
        );
        assert_eq!(peer_fx.active_system_count(), 0);

        // The receiving ParticleSystemManager retires them after the authored
        // system lifetime and particle drain, without a scan or an Object.
        let _common = game_engine::common::common_services::CommonServicesScope::new();
        for frame in 4..=45 {
            first_fx.update(0, frame);
        }
        assert!(first_fx.find_particle_system(3).is_none());
        assert!(first_fx.find_particle_system(6).is_none());
    }

    struct ScanBones;
    impl crate::assets::pristine_bones::PristineBoneAssets for ScanBones {
        fn pristine_bones_for_draws(
            &self,
            source: &crate::assets::pristine_bones::PristineBoneSource<'_>,
            prefix: &str,
            start: i32,
            limit: usize,
        ) -> Result<Vec<glam::Mat4>, String> {
            assert_eq!((prefix, start, limit), ("ScanBone", 0, 1));
            let draws = source
                .drawings
                .native_render_draws(source.condition_bits)
                .unwrap();
            assert!(draws[0].model_key.eq_ignore_ascii_case("ScanFixture"));
            Ok(vec![glam::Mat4::from_translation(Vec3::new(
                7.0, 11.0, 13.0,
            ))])
        }
    }

    #[test]
    fn hidden_or_contained_detector_skips_authored_scan_feedback() {
        let (mut world, detector, _) =
            receiving("PingSound = FixtureQuiet\nIRParticleSysName = FixturePulse\n");
        let container = world
            .create_object("ScanTransport", Team::USA, Vec3::ZERO)
            .unwrap();
        let mut particles = ParticleSystemManager::new();
        particles.register_template(Arc::new(ParticleSystemTemplate::new("FixturePulse".into())));

        world.host_object_mut(detector).unwrap().transit.contained_by = Some(container);
        scan(&mut world, detector, 1, &mut particles, None);
        assert!(world.queued_audio_events.is_empty());
        assert_eq!(particles.active_system_count(), 0);
        assert_eq!(
            world
                .host_object(detector)
                .unwrap()
                .sensors.detector
                .next_scan_frame,
            16
        );

        let object = world.host_object_mut(detector).unwrap();
        object.transit.contained_by = None;
        object.set_status_stealthed(true);
        scan(&mut world, detector, 2, &mut particles, None);
        assert!(
            !world
                .queued_audio_events
                .iter()
                .any(|event| event.event_type == "FixtureQuiet")
        );
        assert_eq!(particles.active_system_count(), 0);
    }
}
