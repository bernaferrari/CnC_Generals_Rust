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

struct StealthBefore {
    id: ObjectId,
    stealthed: bool,
    detected: bool,
}

/// Capture one awake-roster order before any StealthUpdate changes visibility.
#[derive(Default)]
struct StealthFrame {
    before: Vec<StealthBefore>,
    modules: Vec<ObjectId>,
    mines: Vec<ObjectId>,
    detectors: Vec<ObjectId>,
    refresh_look: bool,
}

impl StealthFrame {
    fn capture(world: &GameLogic) -> Self {
        use crate::game_logic::host_radar_stealth_vision::is_mine_stealth_kind;
        let mut work = Self::default();
        for (&id, obj) in world.objects.awake() {
            if !obj.is_alive() {
                continue;
            }
            let module = obj.stealth_update_data().is_some();
            let mine = is_mine_stealth_kind(
                obj.is_kind_of(KindOf::Mine),
                obj.is_kind_of(KindOf::DemoTrap),
                obj.effects.mine_data.is_some(),
            );
            if module {
                work.modules.push(id);
            }
            if mine {
                work.mines.push(id);
            }
            if module || mine || obj.status.stealthed || obj.status.detected || obj.status.disguised
            {
                work.before.push(StealthBefore {
                    id,
                    stealthed: obj.status.stealthed,
                    detected: obj.status.detected,
                });
                work.refresh_look = true;
            } else if !work.refresh_look {
                work.refresh_look = obj.sensors.disguise.shown_template.is_some()
                    || obj.sensors.disguise.pending_template.is_some()
                    || obj.display.appearance.camo_stealth_look != 0
                    || obj.drawable_is_effectively_hidden()
                    || obj.status.masked;
            }
            if DetectorScan::due(obj, world.timing.frame) {
                work.detectors.push(id);
            }
        }
        work
    }
}

struct DetectorOwner {
    team: Team,
    player: Option<u32>,
}

impl DetectorOwner {
    fn of(obj: &Object) -> Self {
        Self {
            team: obj.team,
            player: obj.owner_player_id,
        }
    }

    // PartitionFilterRelationship allows enemies and neutrals. Team alone
    // cannot distinguish same-faction opponents or cross-faction allies.
    fn can_reveal(&self, world: &GameLogic, target: &Object) -> bool {
        match (self.player, target.owner_player_id) {
            (Some(a), Some(b)) => {
                world.player_relationship(a, b)
                    != game_engine::common::game_common::Relationship::Allies
            }
            _ => self.team != target.team,
        }
    }
}

struct DetectorScan {
    id: ObjectId,
    owner: DetectorOwner,
    position: Vec3,
    range: f32,
    off_map: bool,
    rate: u32,
    required: u128,
    forbidden: u128,
    found: bool,
}

impl DetectorScan {
    fn due(obj: &Object, frame: u32) -> bool {
        obj.sensors.detector.enabled
            && !obj.status.under_construction
            && !obj.status.destroyed
            && !obj.status.sold
            && obj.sensors.detector.scan_due(frame)
    }

    fn can_scan_from(world: &GameLogic, obj: &Object) -> bool {
        if !obj.is_contained() {
            return true;
        }
        let garrison = obj
            .transit
            .contained_by
            .and_then(|id| world.objects.get(&id))
            .is_some_and(|c| {
                c.thing().template.transport.garrison_contain_max.is_some()
                    || (c.is_kind_of(KindOf::Structure) && c.work.building_data.is_some())
            });
        obj.authored_stealth_detector().is_some_and(|data| {
            generals_sim::stealth_detector::detector_can_scan_while_contained(
                true,
                garrison,
                data.can_detect_while_garrisoned,
                data.can_detect_while_transported,
            )
        })
    }

    /// StealthDetectorUpdate.cpp:139–166. A blocked passenger still sleeps
    /// for DetectionRate, but cannot generate a ping or reveal a target.
    fn wake(world: &mut GameLogic, id: ObjectId, frame: u32) -> Option<Self> {
        let obj = world.objects.get(&id)?;
        if !Self::due(obj, frame) || !obj.is_alive() || !obj.stealth_or_detector_update_processes()
        {
            return None;
        }
        let range = obj.effective_detection_range();
        if range <= 0.0 {
            return None;
        }
        let detector = &obj.sensors.detector;
        let scan = Self::can_scan_from(world, obj).then(|| Self {
            id,
            owner: DetectorOwner::of(obj),
            position: obj.get_position(),
            range,
            off_map: obj.status.off_map,
            rate: detector.rate_frames,
            required: detector.required_kinds,
            forbidden: detector.forbidden_kinds,
            found: false,
        });
        if world
            .objects
            .get_mut(&id)?
            .sensors
            .detector
            .complete_scan(frame)
        {
            #[cfg(test)]
            {
                let count = &mut world.observations.combat.stealth_detector_rate_scans;
                *count = count.saturating_add(1);
            }
        }
        scan
    }
}

/// Both direct and garrison scans filter a spatial candidate. For garrisons
/// these facts belong to the building, while allegiance belongs to each rider.
struct DetectionSite {
    position: Vec3,
    off_map: bool,
    kinds: u128,
}

impl DetectionSite {
    fn of(obj: &Object) -> Self {
        Self {
            position: obj.get_position(),
            off_map: obj.status.off_map,
            kinds: obj.kind_of_cpp_mask(),
        }
    }
}

struct DetectorSweep {
    scans: Vec<DetectorScan>,
    index: DetectorScanIndex,
}

impl DetectorSweep {
    fn for_each_in_range(
        &mut self,
        site: &DetectionSite,
        mut visit: impl FnMut(&mut DetectorScan),
    ) {
        self.index.for_each_candidate(site.position, |index| {
            let scan = &mut self.scans[index];
            if scan.off_map == site.off_map
                && Object::stealth_detector_distance_2d(scan.position, site.position) <= scan.range
                && generals_sim::stealth_detector::detector_accepts_kindof(
                    site.kinds,
                    scan.required,
                    scan.forbidden,
                )
            {
                visit(scan);
            }
        });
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
        use crate::game_logic::host_radar_stealth_vision::MINE_STEALTH_OPACITY;
        let frame = self.timing.frame;
        let work = StealthFrame::capture(self);
        self.update_stealth_update_modules_for_ids(&work.modules, frame)?;
        for id in work.mines {
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            if !obj.status.stealthed {
                obj.apply_mine_innate_stealth();
            } else {
                obj.apply_mine_no_attack_from_ai();
                let opacity = &mut obj.display.appearance.camo_friendly_opacity;
                if (*opacity - MINE_STEALTH_OPACITY).abs() > 1e-4 {
                    *opacity = MINE_STEALTH_OPACITY;
                }
            }
        }
        // setStealthLook must precede the detector's second material pass.
        if work.refresh_look {
            self.apply_local_stealth_look_and_heat_vision(effects);
        }
        let scans: Vec<_> = work
            .detectors
            .into_iter()
            .filter_map(|id| DetectorScan::wake(self, id, frame))
            .collect();
        if !scans.is_empty() {
            // StealthDetectorUpdate.cpp:175–190. Test cloak AFTER updates.
            // Direct targets require a StealthUpdate unless disguised.
            let targets: Vec<_> = work
                .before
                .iter()
                .filter_map(|before| {
                    let obj = self.objects.get(&before.id)?;
                    (obj.is_alive()
                        && ((obj.status.stealthed && obj.stealth_update_data().is_some())
                            || obj.status.disguised))
                        .then_some(before.id)
                })
                .collect();
            let index = DetectorScanIndex::new(
                scans.iter().map(|scan| (scan.position, scan.range)),
                targets.len(),
            );
            let mut sweep = DetectorSweep { scans, index };
            self.detect_direct_targets(&mut sweep, targets, effects);
            self.detect_garrison_riders(&mut sweep);
            self.play_detector_ir_scan_fx(&sweep.scans, effects);
        }
        if !work.before.is_empty() {
            self.play_stealth_transition_sounds(&work.before);
        }
        Ok(())
    }

    fn detect_direct_targets(
        &mut self,
        sweep: &mut DetectorSweep,
        targets: Vec<ObjectId>,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use generals_sim::stealth_detector::detection_hold_frames;
        let frame = self.timing.frame;
        let mut spotters = Vec::new();
        for id in targets {
            let Some(target) = self.objects.get(&id) else {
                continue;
            };
            let site = DetectionSite::of(target);
            let already_detected = target.status.detected;
            spotters.clear();
            let mut expires = frame;
            sweep.for_each_in_range(&site, |scan| {
                if scan.owner.can_reveal(self, target) {
                    scan.found = true;
                    spotters.push(scan.id);
                    expires = expires.max(frame.saturating_add(detection_hold_frames(scan.rate)));
                }
            });
            if spotters.is_empty() {
                continue;
            }
            #[cfg(test)]
            self.count_drone_detections(&spotters);
            // Only one wake walk, using the longest hold of all spotters.
            self.mark_stealth_detected(id, expires - frame);
            if let Some(target) = self.objects.get_mut(&id) {
                target.apply_detected_heat_vision_second_pass();
            }
            if !already_detected {
                self.fire_stealth_discover_feedback(id, &spotters);
            }
            // One grid per direct contact per scan, even on a refresh.
            #[cfg(feature = "game_client")]
            for &detector in &spotters {
                self.spawn_detector_ir_grid_at(site.position, detector, _effects);
            }
        }
    }

    #[cfg(test)]
    fn count_drone_detections(&mut self, spotters: &[ObjectId]) {
        use crate::game_logic::{
            host_sentry_drone::is_sentry_drone_template, host_slave_drones::is_scout_drone_template,
        };
        let stats = &mut self.observations.combat;
        for id in spotters {
            let Some(obj) = self.objects.get(id) else {
                continue;
            };
            let name = obj.identity.template_name.as_str();
            let count = if is_sentry_drone_template(name) {
                &mut stats.sentry_drone_detects
            } else if is_scout_drone_template(name) {
                &mut stats.scout_drone_detects
            } else {
                continue;
            };
            *count = count.saturating_add(1);
        }
    }

    fn detect_garrison_riders(&mut self, sweep: &mut DetectorSweep) {
        use crate::game_logic::host_radar_stealth_vision::spotter_mark_detected_garrison_rider_frames;
        let buildings: Vec<_> = self
            .objects
            .registered()
            .filter(|(_, obj)| {
                obj.is_alive() && obj.is_garrison_contain() && !obj.contained_unit_ids().is_empty()
            })
            .map(|(id, _)| *id)
            .collect();
        let mut riders = Vec::new();
        for id in buildings {
            let Some(building) = self.objects.get(&id) else {
                continue;
            };
            // OpenContain.cpp:342–350 admits a building by STEALTH_GARRISON.
            // Then inspect every rider with a module, even if uncloaked.
            let mut stealth_garrison = false;
            riders.clear();
            for &rider_id in building.contained_unit_ids() {
                let Some(rider) = self.objects.get(&rider_id) else {
                    continue;
                };
                stealth_garrison |= rider.is_kind_of(KindOf::StealthGarrison);
                if rider.is_alive() && rider.stealth_update_data().is_some() {
                    riders.push(rider_id);
                }
            }
            if !stealth_garrison || riders.is_empty() {
                continue;
            }
            let site = DetectionSite::of(building);
            sweep.for_each_in_range(&site, |scan| {
                // StealthDetectorUpdate.cpp:311–333 sets foundSomeone before
                // checking rider allegiance and refreshes each detector separately.
                scan.found = true;
                let hold = spotter_mark_detected_garrison_rider_frames(scan.rate);
                for &id in &riders {
                    if self
                        .objects
                        .get(&id)
                        .is_some_and(|rider| scan.owner.can_reveal(self, rider))
                    {
                        self.mark_stealth_detected(id, hold);
                    }
                }
            });
        }
    }

    /// C++ StealthUpdate.cpp:725-780 SoundStealthOn / SoundStealthOff.
    fn play_stealth_transition_sounds(&mut self, before: &[StealthBefore]) {
        use crate::game_logic::object::{SOUND_STEALTH_OFF, SOUND_STEALTH_ON};
        let local = self.local_player_id();
        for prior in before {
            let id = prior.id;
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            let pos = obj.get_position();
            // Retail plays StealthOn on both cloak transitions. Detection
            // changes can add a second sound in the same frame.
            let cloak = (obj.status.stealthed != prior.stealthed).then_some(SOUND_STEALTH_ON);
            let detection = match (prior.detected, obj.status.detected) {
                (false, true) => Some(SOUND_STEALTH_OFF),
                (true, false)
                    if crate::game_logic::source_is_locally_controlled(
                        obj.owner_player_id,
                        local,
                    ) =>
                {
                    Some(SOUND_STEALTH_ON)
                }
                _ => None,
            };
            for name in [cloak, detection].into_iter().flatten() {
                self.queue_audio_event(
                    AudioEventRequest::new(name)
                        .with_object(id)
                        .with_position(pos)
                        .with_priority(140),
                );
            }
        }
    }

    /// C++ StealthDetectorUpdate.cpp:338–394 sends the authored ping,
    /// beacon and audio to the receiving presentation after each scan.
    fn play_detector_ir_scan_fx(
        &mut self,
        scans: &[DetectorScan],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        #[cfg(not(feature = "game_client"))]
        let _ = effects;
        for scan in scans {
            let id = scan.id;
            if !self.detector_ir_fx_visible_to_local(id) {
                continue;
            }
            let Some(object) = self.objects.get(&id) else {
                continue;
            };
            let Some(authored) = object.authored_stealth_detector() else {
                continue;
            };
            let found = scan.found;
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
        let local_victim = self.is_object_locally_controlled(target_id);
        let mut local_detector = false;
        let mut enemy_detector = false;
        for &id in detector_ids {
            let Some(detector) = self.objects.get(&id) else {
                continue;
            };
            if DetectorOwner::of(detector).can_reveal(self, target) {
                enemy_detector = true;
                if self.is_object_locally_controlled(id) {
                    local_detector = true;
                    break;
                }
            }
        }

        let events = [
            local_detector.then_some(RadarEventType::StealthDiscovered),
            (local_victim && enemy_detector).then_some(RadarEventType::StealthNeutralized),
        ];
        for event in events.into_iter().flatten() {
            let own = event == RadarEventType::StealthNeutralized;
            // C++ :233–237, :269–274. Only non-mine victim notifications
            // bypass radar suppression. EVA, audio and text share its gate.
            if own && !is_mine {
                self.radar_mut().create_event(&loc, event, crate::game_logic::host_radar_stealth_vision::RADAR_EVENT_DEFAULT_SECONDS_TO_LIVE);
            } else if !self.radar_mut().try_event(event, &loc) {
                continue;
            }
            let (key, fallback, kind, audio) = if own {
                (
                    SPOTTER_MESSAGE_STEALTH_NEUTRALIZED,
                    "Stealth neutralized",
                    radar_notifications::RadarKind::Attack,
                    SPOTTER_AUDIO_STEALTH_NEUTRALIZED,
                )
            } else {
                (
                    SPOTTER_MESSAGE_STEALTH_DISCOVERED,
                    "Stealth discovered",
                    radar_notifications::RadarKind::Generic,
                    SPOTTER_AUDIO_STEALTH_DISCOVERED,
                )
            };
            let message = crate::localization::manager_in(&self.services.main_services)
                .read()
                .translate(key)
                .unwrap_or_else(|| fallback.to_owned());
            self.queue_radar_message_at(message, pos, kind);
            self.queue_audio_event(
                AudioEventRequest::new(audio)
                    .with_object(target_id)
                    .with_position(pos)
                    .with_priority(160),
            );
            self.try_eva_hero_detected_kind(target_id, own);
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
    fn overlapping_detectors_keep_independent_scan_results_and_deadlines() {
        use game_engine::common::system::kind_of::KindOfMask;
        let (mut world, first, target) =
            receiving("PingSound = QuietFixture\nLoudPingSound = LoudFixture\n");
        let other = world
            .create_object("ScanDetector", Team::USA, Vec3::ZERO)
            .unwrap();
        let detector = &mut world.host_object_mut(other).unwrap().sensors.detector;
        detector.required_kinds = KindOfMask::VEHICLE.bits();
        detector.rate_frames = 40;
        detector.next_scan_frame = 2;
        world
            .host_object_mut(target)
            .unwrap()
            .apply_grant_stealth(2);
        scan(
            &mut world,
            first,
            2,
            &mut ParticleSystemManager::new(),
            None,
        );

        let pinged = |id, name: &str| {
            world
                .queued_audio_events
                .iter()
                .any(|event| event.object_id == Some(id) && event.event_type == name)
        };
        assert!(pinged(first, "LoudFixture"));
        assert!(pinged(other, "QuietFixture"));
        // Only the 15-frame scan accepted this infantry target.
        let target = &world.objects[&target].sensors.stealth_update;
        assert_eq!(target.detection_expires_frame, 18);
        assert_eq!(world.objects[&first].sensors.detector.next_scan_frame, 17);
        assert_eq!(world.objects[&other].sensors.detector.next_scan_frame, 42);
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
