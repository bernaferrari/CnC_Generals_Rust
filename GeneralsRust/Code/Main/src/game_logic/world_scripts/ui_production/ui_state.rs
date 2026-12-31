//! Match-owned observations and queues for script, radar, and minimap consumers.
use super::*;

impl GameLogic {
    /// Preserve selection order and the stored identities even while reset hides
    /// ordinary ObjectID lookups.
    pub(crate) fn selected_objects_for_display<'a>(
        &'a self,
        ids: &'a [ObjectId],
    ) -> impl Iterator<Item = (ObjectId, &'a Object)> + 'a {
        ids.iter()
            .filter_map(|&id| self.objects.get(&id).map(|object| (id, object)))
    }

    /// Sample shroud once for the receiving player's entire roster walk.
    pub(crate) fn minimap_visibility_for_player(
        &self,
        player_id: u32,
    ) -> impl Fn(ObjectId, &Object) -> bool + '_ {
        let shroud = self.shroud_visibility_snapshot_for_player(player_id);
        move |id, object| {
            self.is_object_visible_on_minimap_for_player(id, object, player_id, shroud.as_ref())
        }
    }

    pub(crate) fn take_recent_beacons(&mut self) -> Vec<glam::Vec3> {
        std::mem::take(&mut self.mission.beacons.recent_beacons)
    }

    /// Deliver in insertion order while retaining the last event for camera focus.
    /// The standalone consumer breaks timestamp ties by Ally > Attack > Generic.
    pub(crate) fn drain_standalone_radar(&mut self, mut deliver: impl FnMut(&RadarEntry)) {
        let mut latest_by_kind: [Option<RadarEntry>; 3] = [None, None, None];
        for entry in self.take_radar_notifications() {
            deliver(&entry);
            let slot = &mut latest_by_kind[entry.kind as usize];
            if slot.as_ref().is_none_or(|e| entry.timestamp >= e.timestamp) {
                *slot = Some(entry);
            }
        }
        if let Some(entry) = latest_by_kind.into_iter().flatten().max_by(|a, b| {
            a.timestamp
                .partial_cmp(&b.timestamp)
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
            self.mission.alerts.last_radar_event = Some(entry);
        }
    }

    /// Active script broadcast texts (presentation freeze).
    pub fn script_broadcast_texts(&self) -> Vec<String> {
        self.scenario
            .scripting
            .script_broadcasts
            .iter()
            .map(|msg| msg.text.clone())
            .collect()
    }

    /// Pending script messages this frame (presentation freeze; non-draining).
    pub fn peek_new_script_messages(&self) -> &[String] {
        &self.scenario.scripting.new_script_messages
    }

    /// The same pending prefix keeps its identity across queries and publication.
    pub(crate) fn script_message_end(&self) -> u64 {
        let scripts = &self.scenario.scripting;
        scripts.published_script_messages + scripts.new_script_messages.len() as u64
    }

    /// Transfer one-shot notifications to the published frame. Timed broadcasts
    /// remain on the script owner until their own expiry.
    pub(crate) fn take_new_script_messages(&mut self) -> Vec<String> {
        self.scenario.scripting.published_script_messages = self.script_message_end();
        std::mem::take(&mut self.scenario.scripting.new_script_messages)
    }

    pub fn cinematic_letterbox(&self) -> bool {
        self.mission.cinematics.cinematic_letterbox
    }

    #[cfg(test)]
    pub(crate) fn set_cinematic_letterbox(&mut self, enabled: bool) {
        self.mission.cinematics.cinematic_letterbox = enabled;
    }

    pub fn cinematic_text(&self) -> Option<&str> {
        self.mission
            .cinematics
            .cinematic_text
            .as_ref()
            .map(|(t, _)| t.as_str())
    }

    /// C++ FONT_NAME leftover for `doDisplayCinematicText`.
    pub fn cinematic_font(&self) -> Option<&str> {
        self.mission.cinematics.cinematic_font.as_deref()
    }

    pub fn military_caption_text(&self) -> Option<&str> {
        self.mission
            .cinematics
            .military_caption
            .as_ref()
            .map(|(t, _)| t.as_str())
    }

    /// Remaining military caption lifetime in milliseconds (0 if expired/absent).
    pub fn military_caption_remaining_ms(&self) -> Option<i32> {
        self.mission
            .cinematics
            .military_caption
            .as_ref()
            .map(|(_, expiry)| {
                let rem = (*expiry - self.get_total_play_time()).max(0.0);
                (rem * 1000.0).round() as i32
            })
    }

    /// Remaining cinematic text lifetime in milliseconds.
    pub fn cinematic_text_remaining_ms(&self) -> Option<i32> {
        self.mission
            .cinematics
            .cinematic_text
            .as_ref()
            .map(|(_, expiry)| {
                let rem = (*expiry - self.get_total_play_time()).max(0.0);
                (rem * 1000.0).round() as i32
            })
    }

    pub fn radar_script_enabled(&self) -> bool {
        self.mission.cinematics.radar_enabled
    }

    pub fn radar_forced(&self) -> bool {
        self.mission.cinematics.radar_forced
    }

    /// Push a script/UI message (broadcast + new-message feed).
    pub fn push_script_ui_message<S: Into<String>>(&mut self, message: S) {
        let msg = message.into();
        if msg.is_empty() {
            return;
        }
        self.scenario
            .scripting
            .script_broadcasts
            .push(ScriptBroadcast {
                text: msg.clone(),
                expires_at: self.get_total_play_time() + 10.0,
            });
        self.scenario.scripting.new_script_messages.push(msg);
    }

    #[cfg(test)]
    pub fn set_cinematic_text(&mut self, text: Option<String>) {
        if text.is_none() {
            self.mission.cinematics.cinematic_font = None;
        }
        self.mission.cinematics.cinematic_text =
            text.map(|t| (t, self.get_total_play_time() + 10.0));
    }

    #[cfg(test)]
    pub fn set_military_caption(&mut self, text: Option<String>) {
        self.mission.cinematics.military_caption =
            text.map(|t| (t, self.get_total_play_time() + 10.0));
    }

    pub fn set_radar_forced(&mut self, forced: bool) {
        self.mission.cinematics.radar_forced = forced;
    }

    /// Publication already copied the visible placements. Live markers remain
    /// owned by their objects, independently of these one-shot highlights.
    pub(crate) fn acknowledge_beacon_placements(&mut self) {
        self.mission.beacons.recent_beacons.clear();
    }

    #[cfg(test)]
    /// Object IDs currently following a path (pathfinding step residual).
    ///
    /// Prefer this over iterating every object key each frame.
    pub fn object_ids_with_active_path(&self) -> Vec<ObjectId> {
        self.objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && !o.movement.path.is_empty()
                    && o.movement.path_cursor.current().is_some()
            })
            .map(|(&id, _)| id)
            .collect()
    }

    /// Peek beacon placements queued this frame (HUD bloom residual).
    pub fn recent_beacons(&self) -> &[glam::Vec3] {
        &self.mission.beacons.recent_beacons
    }
}
