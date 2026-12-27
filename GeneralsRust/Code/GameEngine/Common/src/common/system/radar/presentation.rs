//! Immutable completed radar input for rendering and input translation.
//! The event ring, timers, and soundPlayed admission remain on the session owner.
use super::*;

#[derive(Debug, Clone)]
pub struct RadarPresentation {
    identity: Arc<()>,
    event_keys: Vec<(usize, Arc<()>, bool, bool)>,
    map_extent: Region3D,
    x_sample: f32,
    y_sample: f32,
    terrain_average_z: f32,
    terrain_samples: Arc<Vec<RadarTerrainSample>>,
    local_object_list: Vec<RadarObject>,
    current_frame: u32,
    terrain_generation: u64,
    shroud_revision: u64,
    radar_forced: bool,
    radar_hidden: bool,
    local_has_radar: bool,
    last_event: Option<Coord3D>,
    events: Vec<RadarEvent>,
    terrain: Arc<Vec<u8>>,
    overlay: Vec<u8>,
    shroud: Vec<u8>,
}

impl RadarSystem {
    /// An immutable UI input belongs to this current map/session incarnation.
    pub fn owns_presentation(&self, presentation: &RadarPresentation) -> bool {
        Arc::ptr_eq(&self.owner_identity, presentation.identity())
    }

    pub fn presentation(&self) -> RadarPresentation {
        RadarPresentation {
            identity: self.owner_identity.clone(),
            event_keys: self
                .events
                .iter()
                .enumerate()
                .filter(|(_, event)| event.active && event.event_type != RadarEventType::Fake)
                .map(|(index, event)| {
                    (
                        index,
                        self.event_identities[index].clone(),
                        event.sound_played,
                        event.event_type == RadarEventType::BeaconPulse,
                    )
                })
                .collect(),
            map_extent: self.map_extent,
            x_sample: self.x_sample,
            y_sample: self.y_sample,
            terrain_average_z: self.terrain_average_z,
            current_frame: self.current_frame,
            terrain_generation: self.terrain_generation,
            shroud_revision: self.shroud_revision,
            radar_forced: self.is_radar_forced(),
            radar_hidden: self.radar_hidden,
            local_has_radar: self.local_has_radar,
            terrain_samples: self.terrain_samples.clone(),
            local_object_list: self.local_object_list.clone(),
            last_event: self.get_last_event_loc(),
            events: self.drawable_events().into_iter().cloned().collect(),
            terrain: Arc::clone(&self.terrain_texture),
            overlay: self.build_object_overlay_texture_rgba(),
            shroud: self.build_shroud_texture_rgba(),
        }
    }
}
impl RadarSystem {
    pub fn acknowledge_presented_events(
        &mut self,
        identity: &Arc<()>,
        events: &[(usize, Arc<()>)],
    ) {
        if !Arc::ptr_eq(identity, &self.owner_identity) {
            return;
        }
        for (index, identity) in events {
            if let Some(event) = self.events.get_mut(*index) {
                if event.active && Arc::ptr_eq(identity, &self.event_identities[*index]) {
                    event.sound_played = true;
                }
            }
        }
    }
}
impl RadarPresentation {
    pub fn identity(&self) -> &Arc<()> {
        &self.identity
    }
    pub fn event_keys(&self) -> &[(usize, Arc<()>, bool, bool)] {
        &self.event_keys
    }

    pub fn is_radar_shown(&self) -> bool {
        self.radar_forced || (!self.radar_hidden && self.local_has_radar)
    }
    pub fn is_radar_forced(&self) -> bool {
        self.radar_forced
    }
    pub fn is_radar_hidden(&self) -> bool {
        self.radar_hidden
    }
    pub fn local_has_radar(&self) -> bool {
        self.local_has_radar
    }
    pub fn get_last_event_loc(&self) -> Option<Coord3D> {
        self.last_event
    }
    pub fn draw_events(&self) -> &[RadarEvent] {
        &self.events
    }
    pub fn get_terrain_texture(&self) -> &[u8] {
        &self.terrain
    }
    pub fn build_object_overlay_texture_rgba(&self) -> &[u8] {
        &self.overlay
    }
    pub fn build_shroud_texture_rgba(&self) -> &[u8] {
        &self.shroud
    }
    pub fn current_frame(&self) -> u32 {
        self.current_frame
    }
    pub fn map_extent(&self) -> Region3D {
        self.map_extent
    }
    pub fn terrain_average_z(&self) -> f32 {
        self.terrain_average_z
    }
    pub fn terrain_generation(&self) -> u64 {
        self.terrain_generation
    }
    pub fn shroud_revision(&self) -> u64 {
        self.shroud_revision
    }

    pub fn projection(&self) -> RadarProjection<'_> {
        RadarProjection {
            map_extent: self.map_extent,
            x_sample: self.x_sample,
            y_sample: self.y_sample,
            terrain_average_z: self.terrain_average_z,
            terrain_samples: &self.terrain_samples,
            local_object_list: &self.local_object_list,
        }
    }

    pub fn build_hero_reticle_object_ids(&self) -> Vec<u32> {
        self.projection().build_hero_reticle_object_ids()
    }

    pub fn build_hero_reticle_rects_for_objects(
        &self,
        object_ids: &[u32],
        pixel_x: i32,
        pixel_y: i32,
        width: i32,
        height: i32,
        icon_width: i32,
        icon_height: i32,
    ) -> Vec<RadarHeroReticleRect> {
        self.projection().build_hero_reticle_rects_for_objects(
            object_ids, pixel_x, pixel_y, width, height, icon_width, icon_height,
        )
    }

    pub fn build_view_box_lines(
        &self,
        origin_world: Coord3D,
        corner_world: [Coord3D; 4],
        pixel_x: i32,
        pixel_y: i32,
        width: i32,
        height: i32,
        clip_x: i32,
        clip_y: i32,
        clip_width: i32,
        clip_height: i32,
    ) -> Vec<RadarViewBoxLine> {
        self.projection().build_view_box_lines(
            origin_world, corner_world, pixel_x, pixel_y, width, height,
            clip_x, clip_y, clip_width, clip_height,
        )
    }

    pub fn radar_to_world(&self, radar: &ICoord2D) -> Option<Coord3D> {
        self.projection().radar_to_world(radar)
    }

    pub fn world_to_radar(&self, world: &Coord3D) -> Option<ICoord2D> {
        self.projection().world_to_radar(world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radar_presentation_is_frozen_and_foreign_acknowledgments_are_ignored() {
        let mut a = RadarSystem::new();
        let mut b = RadarSystem::new();
        let first = Coord3D::new(0.25, 0.5, 0.0);
        a.create_event(&first, RadarEventType::Information, 1.0);
        b.create_event(&first, RadarEventType::Information, 1.0);
        let frozen = a.presentation();
        let key = frozen.event_keys()[0].clone();
        b.acknowledge_presented_events(frozen.identity(), &[(key.0, key.1.clone())]);
        assert!(!b.events[0].sound_played);
        a.hide(true);
        assert!(!frozen.is_radar_hidden());
        a.acknowledge_presented_events(frozen.identity(), &[(key.0, key.1)]);
        assert!(a.events[0].sound_played);
        assert!(!frozen.draw_events()[0].sound_played);
    }

    #[test]
    fn radar_presentation_stale_ack_does_not_mark_same_frame_reused_slot() {
        let mut radar = RadarSystem::new();
        let position = Coord3D::new(0.5, 0.5, 0.0);
        radar.create_event(&position, RadarEventType::Information, 1.0);
        let old = radar.presentation();
        for _ in 0..MAX_RADAR_EVENTS {
            radar.create_event(&position, RadarEventType::Information, 1.0);
        }
        let key = old.event_keys()[0].clone();
        radar.acknowledge_presented_events(old.identity(), &[(key.0, key.1)]);
        assert!(!radar.events[0].sound_played);
    }

    #[test]
    fn radar_presentation_geometry_and_layers_match_owner() {
        let radar = RadarSystem::new();
        let frozen = radar.presentation();
        let cell = ICoord2D::new(20, 40);
        let world = radar.radar_to_world(&cell).unwrap();
        let actual = frozen.radar_to_world(&cell).unwrap();
        assert_eq!((world.x, world.y, world.z), (actual.x, actual.y, actual.z));
        assert_eq!(radar.world_to_radar(&world), frozen.world_to_radar(&world));
        assert_eq!(radar.get_terrain_texture(), frozen.get_terrain_texture());
        assert_eq!(
            radar.build_object_overlay_texture_rgba(),
            frozen.build_object_overlay_texture_rgba()
        );
        assert_eq!(
            radar.build_shroud_texture_rgba(),
            frozen.build_shroud_texture_rgba()
        );
    }

    #[test]
    fn radar_presentations_share_terrain_until_the_owner_replaces_it() {
        let mut radar = RadarSystem::new();
        let lo = Coord3D::new(0.0, 0.0, 0.0);
        let hi = Coord3D::new(128.0, 128.0, 128.0);
        let sample_count = (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT) as usize;
        let position = ICoord2D::new(20, 40);

        radar.new_map_owned(lo, hi, &vec![(0.0, 36.0, false); sample_count]);
        let before = radar.presentation();
        let repeated = radar.presentation();
        assert!(Arc::ptr_eq(&before.terrain, &repeated.terrain));
        assert!(Arc::ptr_eq(&before.terrain_samples, &repeated.terrain_samples));
        assert_eq!(before.radar_to_world(&position).unwrap().z, 36.0);
        let first_pixel: [u8; 4] = before.get_terrain_texture()[..4].try_into().unwrap();
        assert_eq!(first_pixel[3], 255);

        radar.clear_terrain_texture_rgba();
        assert_eq!(&radar.presentation().get_terrain_texture()[..4], &[0; 4]);
        radar.new_map_owned(lo, hi, &vec![(0.0, 82.0, false); sample_count]);
        let after = radar.presentation();
        assert_eq!(after.radar_to_world(&position).unwrap().z, 82.0);
        assert_eq!(before.radar_to_world(&position).unwrap().z, 36.0);
        assert_eq!(before.get_terrain_texture()[..4], first_pixel);
    }
}
