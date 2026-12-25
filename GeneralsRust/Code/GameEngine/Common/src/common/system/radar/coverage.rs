//! Radar object list tracking, stealth detection, GPS, scans, jamming, and power state.

use super::*;

impl RadarSystem {
    /// Add object to radar (matches C++ Radar::addObject)
    pub fn add_object(&mut self, mut radar_obj: RadarObject) {
        // Check if priority is visible
        if !radar_obj.priority.is_visible() {
            return;
        }

        // Convert world position to radar position
        if let Some(radar_pos) = self.world_to_radar(&radar_obj.world_pos) {
            radar_obj.radar_pos = radar_pos;
        }

        // Choose which list to add to
        let list = if radar_obj.is_local {
            &mut self.local_object_list
        } else {
            &mut self.object_list
        };

        // C++ Radar.cpp:457-507 inserts at the *head* of the matching priority
        // section (`currPriority >= newPriority`), so newer same-priority
        // objects paint first and later list entries overwrite them.
        let insert_pos = list
            .iter()
            .position(|obj| obj.priority >= radar_obj.priority)
            .unwrap_or(list.len());

        list.insert(insert_pos, radar_obj);
        self.object_indices.valid = false;
    }

    /// Reuse object locations for a steady refresh of both ordered lists.
    /// A structural change invalidates this index until the next bulk refresh.
    pub fn prepare_live_object_refresh(&mut self) {
        if !self.object_indices.valid {
            self.object_indices
                .rebuild(&self.object_list, &self.local_object_list);
        }
    }

    /// Replace an already-listed object's data when it stays in the same list
    /// and priority section; returns false when it must be re-listed.
    #[inline]
    pub fn update_object_in_place(&mut self, radar_obj: &RadarObject) -> bool {
        // Same visibility and position conversion as `add_object`.
        if !radar_obj.priority.is_visible() {
            return false;
        }
        let index = if self.object_indices.valid {
            let indices = if radar_obj.is_local {
                &self.object_indices.local
            } else {
                &self.object_indices.regular
            };
            indices.get(&radar_obj.object_id).copied()
        } else {
            let list = if radar_obj.is_local {
                &self.local_object_list
            } else {
                &self.object_list
            };
            list.iter().position(|obj| obj.object_id == radar_obj.object_id)
        };
        let Some(index) = index else {
            return false;
        };
        let existing = if radar_obj.is_local {
            &self.local_object_list[index]
        } else {
            &self.object_list[index]
        };
        if existing.priority != radar_obj.priority {
            return false;
        }
        let radar_pos = if existing.world_pos == radar_obj.world_pos {
            existing.radar_pos
        } else {
            self.world_to_radar(&radar_obj.world_pos)
                .unwrap_or(radar_obj.radar_pos)
        };
        let mut updated = radar_obj.clone();
        updated.radar_pos = radar_pos;
        if radar_obj.is_local {
            self.local_object_list[index] = updated;
        } else {
            self.object_list[index] = updated;
        }
        true
    }

    /// Observe the position of an already registered actor.
    pub fn set_object_world_position(&mut self, object_id: u32, position: Coord3D) {
        let radar_position = self.world_to_radar(&position);
        if let Some(object) = self
            .local_object_list
            .iter_mut()
            .chain(self.object_list.iter_mut())
            .find(|object| object.object_id == object_id)
        {
            object.world_pos = position;
            if let Some(radar_position) = radar_position {
                object.radar_pos = radar_position;
            }
        }
    }

    /// Remove object from radar (matches C++ Radar::removeObject)
    pub fn remove_object(&mut self, object_id: u32) -> bool {
        if self.object_indices.valid {
            if let Some(&index) = self.object_indices.local.get(&object_id) {
                self.local_object_list.remove(index);
                self.object_indices.valid = false;
                return true;
            }
            if let Some(&index) = self.object_indices.regular.get(&object_id) {
                self.object_list.remove(index);
                self.object_indices.valid = false;
                return true;
            }
            return false;
        }

        if let Some(index) = self
            .local_object_list
            .iter()
            .position(|obj| obj.object_id == object_id)
        {
            self.local_object_list.remove(index);
            self.object_indices.valid = false;
            return true;
        }

        if let Some(index) = self
            .object_list
            .iter()
            .position(|obj| obj.object_id == object_id)
        {
            self.object_list.remove(index);
            self.object_indices.valid = false;
            return true;
        }

        false
    }

    /// Stamp C++ object shroud onto overlay blips (`getShroudedStatus`).
    pub fn apply_object_shrouds<F>(&mut self, mut lookup: F)
    where
        F: FnMut(u32) -> Option<ObjectShroudStatus>,
    {
        for obj in self
            .object_list
            .iter_mut()
            .chain(self.local_object_list.iter_mut())
        {
            if let Some(status) = lookup(obj.object_id) {
                obj.object_shroud = status;
            }
        }
    }

    /// Get all radar objects
    pub fn get_all_objects(&self) -> impl Iterator<Item = &RadarObject> {
        self.local_object_list.iter().chain(self.object_list.iter())
    }

    /// Calculate distance between two world positions (2D)
    /// Helper for range calculations
    fn distance_2d_squared(pos1: &Coord3D, pos2: &Coord3D) -> f32 {
        let dx = pos1.x - pos2.x;
        let dy = pos1.y - pos2.y;
        dx * dx + dy * dy
    }

    /// Update stealth detection for all objects
    /// Checks which stealth units are revealed by stealth-detection radars
    pub fn update_stealth_detection(&mut self) {
        // First pass: collect all stealth detection radars and their positions
        let mut detection_radars: Vec<(Coord3D, f32)> = Vec::new();

        for obj in self.get_all_objects() {
            if obj.can_detect_stealth && obj.radar_range > 0.0 {
                detection_radars.push((obj.world_pos, obj.radar_range));
            }
        }

        // Second pass: check all stealth units against detection radars
        for list in [&mut self.local_object_list, &mut self.object_list] {
            for obj in list.iter_mut() {
                if obj.is_stealth {
                    // Check if within range of any stealth detection radar
                    let mut revealed = false;

                    for (radar_pos, radar_range) in &detection_radars {
                        let dist_sq = Self::distance_2d_squared(&obj.world_pos, radar_pos);
                        let range_sq = radar_range * radar_range;

                        if dist_sq <= range_sq {
                            revealed = true;

                            // Create stealth discovered event if newly revealed
                            if !obj.stealth_revealed {
                                // Event will be created by caller with proper context
                                // Store that we want to create event
                            }
                            break;
                        }
                    }

                    obj.stealth_revealed = revealed;
                }
            }
        }
    }

    /// Get visible radar objects (filtering out hidden ones)
    /// Returns only objects that should be displayed on radar
    pub fn get_visible_objects(&self) -> Vec<&RadarObject> {
        self.get_all_objects()
            .filter(|obj| !obj.is_temporarily_hidden_for_player(self.local_player_active))
            .collect()
    }

    // ===== GPS Satellite Special Power =====

    /// Check if GPS satellite is currently active
    pub fn is_gps_active(&self) -> bool {
        self.current_frame < self.gps_active_until_frame
    }

    /// Deactivate GPS satellite (called when duration expires)
    pub fn deactivate_gps_satellite(&mut self) {
        self.gps_active_until_frame = 0;
        // Shroud will be restored based on actual radar coverage
        self.update_shroud_from_radar();
    }

    // ===== Radar Scan Special Power =====

    /// Activate radar scan at a location (reveals area temporarily)
    /// Typically activated via special power (reveals fog of war in radius)
    /// Standard radius: ~300 units, duration: ~10 seconds (300 frames)
    pub fn activate_radar_scan(
        &mut self,
        location: Coord3D,
        radius: f32,
        duration_frames: u32,
        player_id: u32,
    ) {
        let scan = RadarScan::new(
            location,
            radius,
            duration_frames,
            player_id,
            self.current_frame,
        );
        self.radar_scans.push(scan);

        // Immediately reveal the area
        self.set_shroud_circle(&location, radius, CellShroudStatus::Clear);
    }

    /// Update active radar scans (remove expired ones)
    pub(super) fn update_radar_scans(&mut self) {
        self.radar_scans
            .retain(|scan| !scan.is_expired(self.current_frame));
    }

    // ===== Radar Jamming =====

    /// Check if a position is jammed by enemy jammers
    /// Position is jammed if it's in range of an enemy jamming source
    pub fn is_position_jammed(&self, position: &Coord3D, friendly_player_id: u32) -> bool {
        self.jamming_sources.iter().any(|jammer| {
            jammer.player_id != friendly_player_id && jammer.is_position_jammed(position)
        })
    }

    /// Update jamming status for all radar objects
    /// Called each frame to update which objects are jammed
    pub fn update_jamming_status(&mut self) {
        // Collect jamming positions first to avoid borrow issues
        let jamming_checks: Vec<(Coord3D, u32)> = self
            .object_list
            .iter()
            .chain(self.local_object_list.iter())
            .map(|obj| (obj.world_pos, obj.object_id))
            .collect();

        let jamming_results: Vec<bool> = jamming_checks
            .iter()
            .map(|(pos, id)| self.is_position_jammed(pos, *id))
            .collect();

        // Update regular objects
        let mut result_idx = 0;
        for obj in &mut self.object_list {
            obj.is_jammed = jamming_results[result_idx];
            result_idx += 1;
        }

        // Update local objects
        for obj in &mut self.local_object_list {
            obj.is_jammed = jamming_results[result_idx];
            result_idx += 1;
        }
    }

    // ===== Power State Management =====

}
