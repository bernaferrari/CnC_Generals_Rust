// Keep the archived field names and order independent of runtime ownership.
crate::flat_snapshot! {
    HostParticleBeamField, "HostParticleBeamField", {
        id: u32 => id,
        source_object: ObjectId => source_object,
        source_team: Team => source_team,
        object_id: Option<ObjectId> => object_id,
        #[serde(default)]
        connector_object_ids: Vec<ObjectId> => connector_object_ids,
        position: Vec3 => position,
        #[serde(default)]
        source_position: Vec3 => source_position,
        #[serde(default)]
        source_axis_set: bool => source_axis_set,
        spawn_frame: u32 => spawn_frame,
        expires_frame: u32 => expires_frame,
        next_tick_frame: u32 => pulse.next_tick_frame,
        pulses_made: u32 => pulse.pulses_made,
        total_damage_applied: f32 => pulse.total_damage_applied,
        damage_applications: u32 => pulse.damage_applications,
        objects_destroyed: u32 => pulse.objects_destroyed,
        parent_strike_id: u32 => parent_strike_id,
        uplink_settings: ParticleUplinkSettings => uplink_settings,
        #[serde(default)]
        last_swath_position: Vec3 => pulse.last_swath_position,
        #[serde(default)]
        max_swath_offset: f32 => pulse.max_swath_offset,
        #[serde(default)]
        swath_applications: u32 => pulse.swath_applications,
        #[serde(default)]
        next_scorch_frame: u32 => scorch.next_scorch_frame,
        #[serde(default)]
        scorch_marks_made: u32 => scorch.scorch_marks_made,
        #[serde(default)]
        reveal_applications: u32 => pulse.reveal_applications,
        #[serde(default)]
        ground_hit_fx_applications: u32 => pulse.ground_hit_fx_applications,
        #[serde(default)]
        peak_width_scalar: f32 => width.peak_width_scalar,
        #[serde(default)]
        last_damage_radius: f32 => pulse.last_damage_radius,
        #[serde(default)]
        last_width_scalar: f32 => width.last_width_scalar,
        #[serde(default = "default_trough_width_scalar")]
        trough_width_scalar: f32 => width.trough_width_scalar,
        #[serde(default)]
        decay_samples: u32 => width.decay_samples,
        #[serde(default)]
        last_scorch_position: Vec3 => scorch.last_scorch_position,
        #[serde(default)]
        last_scorch_radius: f32 => scorch.last_scorch_radius,
        #[serde(default)]
        manual_target_mode: bool => drive.manual_target_mode,
        #[serde(default)]
        override_destination: Vec3 => drive.override_destination,
        #[serde(default)]
        current_target_position: Vec3 => drive.current_target_position,
        #[serde(default)]
        last_driving_click_frame: u32 => drive.last_driving_click_frame,
        #[serde(default)]
        second_last_driving_click_frame: u32 => drive.second_last_driving_click_frame,
        #[serde(default)]
        last_drive_update_frame: u32 => drive.last_drive_update_frame,
        #[serde(default)]
        manual_drive_distance_total: f32 => drive.manual_drive_distance_total,
        #[serde(default)]
        manual_drive_applications: u32 => drive.manual_drive_applications,
        #[serde(default)]
        fast_drive_applications: u32 => drive.fast_drive_applications,
        #[serde(default)]
        scripted_waypoint_mode: bool => drive.scripted_waypoint_mode,
        #[serde(default)]
        next_dest_waypoint_id: u32 => drive.next_dest_waypoint_id,
        #[serde(default)]
        outer_node_systems_created: u32 => emitters.outer_node_systems_created,
        #[serde(default)]
        connector_lasers_created: u32 => emitters.connector_lasers_created,
        #[serde(default)]
        laser_base_flare_created: u32 => emitters.laser_base_flare_created,
        #[serde(default)]
        ground_to_orbit_laser_created: u32 => emitters.ground_to_orbit_laser_created,
        #[serde(default)]
        status: ParticleUplinkStatus => cycle.status,
        #[serde(default)]
        outer_intensity: ParticleIntensity => cycle.outer_intensity,
        #[serde(default)]
        connector_intensity: ParticleIntensity => cycle.connector_intensity,
        #[serde(default)]
        laser_base_intensity: ParticleIntensity => cycle.laser_base_intensity,
        #[serde(default)]
        beam_launch_fx_applications: u32 => cycle.beam_launch_fx_applications,
        #[serde(default)]
        next_launch_fx_frame: u32 => cycle.next_launch_fx_frame,
        #[serde(default)]
        postfire_applications: u32 => cycle.postfire_applications,
        #[serde(default)]
        packing_applications: u32 => cycle.packing_applications,
        #[serde(default)]
        intensity_transitions: u32 => cycle.intensity_transitions,
        #[serde(default)]
        connector_flare_created: u32 => emitters.connector_flare_created,
        #[serde(default)]
        peak_outer_beam_draw_width: f32 => width.peak_outer_beam_draw_width,
        #[serde(default)]
        last_outer_beam_draw_width: f32 => width.last_outer_beam_draw_width,
        #[serde(default)]
        peak_retail_laser_radius: f32 => width.peak_retail_laser_radius,
        #[serde(default)]
        last_retail_laser_radius: f32 => width.last_retail_laser_radius,
        #[serde(default)]
        peak_retail_damage_radius: f32 => width.peak_retail_damage_radius,
        #[serde(default)]
        last_retail_damage_radius: f32 => width.last_retail_damage_radius,
        #[serde(default)]
        orbital_laser_draw_params_armed: u32 => optics.orbital_laser_draw_params_armed,
        #[serde(default)]
        connector_outer_beam_width_armed: u32 => optics.connector_outer_beam_width_armed,
        #[serde(default)]
        num_beams_armed: u32 => optics.num_beams_armed,
        #[serde(default)]
        tiling_scalar_armed: u32 => optics.tiling_scalar_armed,
        #[serde(default)]
        last_scroll_uv: f32 => optics.last_scroll_uv,
        #[serde(default)]
        peak_abs_scroll_uv: f32 => optics.peak_abs_scroll_uv,
        #[serde(default)]
        scroll_uv_samples: u32 => optics.scroll_uv_samples,
        #[serde(default)]
        soft_edge_samples: u32 => edges.soft_edge_samples,
        #[serde(default)]
        peak_soft_edge_outer_width: f32 => edges.peak_soft_edge_outer_width,
        #[serde(default)]
        last_soft_edge_outer_width: f32 => edges.last_soft_edge_outer_width,
        #[serde(default)]
        last_soft_edge_outer_alpha: f32 => edges.last_soft_edge_outer_alpha,
        #[serde(default)]
        last_soft_edge_tile_factor: f32 => edges.last_soft_edge_tile_factor,
        #[serde(default)]
        soft_edge_color_armed: u32 => edges.soft_edge_color_armed,
        #[serde(default)]
        soft_edge_premul_samples: u32 => edges.soft_edge_premul_samples,
        #[serde(default)]
        last_soft_edge_premul_outer_r: f32 => edges.last_soft_edge_premul_outer_r,
        #[serde(default)]
        connector_soft_edge_premul_samples: u32 => edges.connector_soft_edge_premul_samples,
        #[serde(default)]
        last_connector_soft_edge_premul_outer_r: f32 => edges.last_connector_soft_edge_premul_outer_r,
        #[serde(default)]
        orbital_kindof_immobile_armed: u32 => optics.orbital_kindof_immobile_armed,
        #[serde(default)]
        orbital_segments_armed: u32 => optics.orbital_segments_armed,
        #[serde(default)]
        orbital_arc_height_armed: u32 => optics.orbital_arc_height_armed,
        #[serde(default)]
        connector_kindof_immobile_armed: u32 => optics.connector_kindof_immobile_armed,
        #[serde(default)]
        connector_segments_armed: u32 => optics.connector_segments_armed,
        #[serde(default)]
        connector_max_intensity_fade_armed: u32 => optics.connector_max_intensity_fade_armed,
        #[serde(default)]
        connector_tile_no_armed: u32 => optics.connector_tile_no_armed,
        #[serde(default)]
        outer_node_bone_layout_applications: u32 => emitters.outer_node_bone_layout_applications,
        #[serde(default)]
        last_outer_node_bone_position: Vec3 => emitters.last_outer_node_bone_position,
        #[serde(default)]
        connector_bone_layout_applications: u32 => emitters.connector_bone_layout_applications,
        #[serde(default)]
        connector_soft_edge_armed: u32 => connectors.connector_soft_edge_armed,
        #[serde(default)]
        peak_connector_soft_edge_outer_width: f32 => connectors.peak_connector_soft_edge_outer_width,
        #[serde(default)]
        connector_laser_segments_created: u32 => connectors.connector_laser_segments_created,
        #[serde(default)]
        last_connector_segment_start: Vec3 => connectors.last_connector_segment_start,
        #[serde(default)]
        last_connector_segment_end: Vec3 => connectors.last_connector_segment_end,
        #[serde(default)]
        medium_connector_soft_edge_armed: u32 => connectors.medium_connector_soft_edge_armed,
        #[serde(default)]
        peak_medium_connector_soft_edge_outer_width: f32 => connectors.peak_medium_connector_soft_edge_outer_width,
        #[serde(default)]
        orbital_vision_shroud_armed: u32 => sight.orbital_vision_shroud_armed,
        #[serde(default)]
        last_orbital_vision_range: f32 => sight.last_orbital_vision_range,
        #[serde(default)]
        last_orbital_shroud_clearing_range: f32 => sight.last_orbital_shroud_clearing_range,
        #[serde(default)]
        laser_update_init_applications: u32 => laser.init_applications,
        #[serde(default)]
        laser_update_dirty: bool => laser.dirty,
        #[serde(default)]
        laser_update_growth_frames: u32 => laser.growth_frames,
        #[serde(default)]
        laser_update_current_width_scalar: f32 => laser.current_width_scalar,
        #[serde(default)]
        laser_update_widening: bool => laser.widening,
        #[serde(default)]
        laser_update_decaying: bool => laser.decaying,
        #[serde(default)]
        last_laser_update_start: Vec3 => laser.last_laser_update_start,
        #[serde(default)]
        last_laser_update_end: Vec3 => laser.last_laser_update_end,
        #[serde(default)]
        last_laser_update_drawable_mid: Vec3 => laser.last_laser_update_drawable_mid,
        #[serde(default)]
        last_laser_update_radius: f32 => laser.last_laser_update_radius,
        #[serde(default)]
        ground_annihilation_audio_applications: u32 => cues.ground_annihilation_audio_applications,
        #[serde(default)]
        firing_to_pack_audio_applications: u32 => cues.firing_to_pack_audio_applications,
        #[serde(default)]
        sound_residual_pack_armed: u32 => cues.sound_residual_pack_armed,
        #[serde(default)]
        scorch_scalar_pack_armed: u32 => cues.scorch_scalar_pack_armed,
        #[serde(default)]
        outer_node_flare_pack_armed: u32 => cues.outer_node_flare_pack_armed,
        #[serde(default)]
        death_pack_armed: u32 => cues.death_pack_armed,
        #[serde(default)]
        start_decay_frame: u32 => cycle.start_decay_frame,
    }
    |saved| Self {
        id: saved.id,
        source_object: saved.source_object,
        source_team: saved.source_team,
        object_id: saved.object_id,
        connector_object_ids: saved.connector_object_ids,
        position: saved.position,
        source_position: saved.source_position,
        source_axis_set: saved.source_axis_set,
        spawn_frame: saved.spawn_frame,
        expires_frame: saved.expires_frame,
        pulse: BeamPulses {
            next_tick_frame: saved.next_tick_frame,
            pulses_made: saved.pulses_made,
            total_damage_applied: saved.total_damage_applied,
            damage_applications: saved.damage_applications,
            objects_destroyed: saved.objects_destroyed,
            last_swath_position: saved.last_swath_position,
            max_swath_offset: saved.max_swath_offset,
            swath_applications: saved.swath_applications,
            reveal_applications: saved.reveal_applications,
            ground_hit_fx_applications: saved.ground_hit_fx_applications,
            last_damage_radius: saved.last_damage_radius,
        },
        parent_strike_id: saved.parent_strike_id,
        uplink_settings: saved.uplink_settings,
        scorch: BeamScorch {
            next_scorch_frame: saved.next_scorch_frame,
            scorch_marks_made: saved.scorch_marks_made,
            last_scorch_position: saved.last_scorch_position,
            last_scorch_radius: saved.last_scorch_radius,
        },
        width: BeamWidth {
            peak_width_scalar: saved.peak_width_scalar,
            last_width_scalar: saved.last_width_scalar,
            trough_width_scalar: saved.trough_width_scalar,
            decay_samples: saved.decay_samples,
            peak_outer_beam_draw_width: saved.peak_outer_beam_draw_width,
            last_outer_beam_draw_width: saved.last_outer_beam_draw_width,
            peak_retail_laser_radius: saved.peak_retail_laser_radius,
            last_retail_laser_radius: saved.last_retail_laser_radius,
            peak_retail_damage_radius: saved.peak_retail_damage_radius,
            last_retail_damage_radius: saved.last_retail_damage_radius,
        },
        drive: BeamSteering {
            manual_target_mode: saved.manual_target_mode,
            override_destination: saved.override_destination,
            current_target_position: saved.current_target_position,
            last_driving_click_frame: saved.last_driving_click_frame,
            second_last_driving_click_frame: saved.second_last_driving_click_frame,
            last_drive_update_frame: saved.last_drive_update_frame,
            manual_drive_distance_total: saved.manual_drive_distance_total,
            manual_drive_applications: saved.manual_drive_applications,
            fast_drive_applications: saved.fast_drive_applications,
            scripted_waypoint_mode: saved.scripted_waypoint_mode,
            next_dest_waypoint_id: saved.next_dest_waypoint_id,
        },
        emitters: BeamEmitters {
            outer_node_systems_created: saved.outer_node_systems_created,
            connector_lasers_created: saved.connector_lasers_created,
            laser_base_flare_created: saved.laser_base_flare_created,
            ground_to_orbit_laser_created: saved.ground_to_orbit_laser_created,
            connector_flare_created: saved.connector_flare_created,
            outer_node_bone_layout_applications: saved.outer_node_bone_layout_applications,
            last_outer_node_bone_position: saved.last_outer_node_bone_position,
            connector_bone_layout_applications: saved.connector_bone_layout_applications,
        },
        cycle: BeamCycle {
            status: saved.status,
            outer_intensity: saved.outer_intensity,
            connector_intensity: saved.connector_intensity,
            laser_base_intensity: saved.laser_base_intensity,
            beam_launch_fx_applications: saved.beam_launch_fx_applications,
            next_launch_fx_frame: saved.next_launch_fx_frame,
            postfire_applications: saved.postfire_applications,
            packing_applications: saved.packing_applications,
            intensity_transitions: saved.intensity_transitions,
            start_decay_frame: saved.start_decay_frame,
        },
        optics: BeamOptics {
            orbital_laser_draw_params_armed: saved.orbital_laser_draw_params_armed,
            connector_outer_beam_width_armed: saved.connector_outer_beam_width_armed,
            num_beams_armed: saved.num_beams_armed,
            tiling_scalar_armed: saved.tiling_scalar_armed,
            last_scroll_uv: saved.last_scroll_uv,
            peak_abs_scroll_uv: saved.peak_abs_scroll_uv,
            scroll_uv_samples: saved.scroll_uv_samples,
            orbital_kindof_immobile_armed: saved.orbital_kindof_immobile_armed,
            orbital_segments_armed: saved.orbital_segments_armed,
            orbital_arc_height_armed: saved.orbital_arc_height_armed,
            connector_kindof_immobile_armed: saved.connector_kindof_immobile_armed,
            connector_segments_armed: saved.connector_segments_armed,
            connector_max_intensity_fade_armed: saved.connector_max_intensity_fade_armed,
            connector_tile_no_armed: saved.connector_tile_no_armed,
        },
        edges: BeamEdges {
            soft_edge_samples: saved.soft_edge_samples,
            peak_soft_edge_outer_width: saved.peak_soft_edge_outer_width,
            last_soft_edge_outer_width: saved.last_soft_edge_outer_width,
            last_soft_edge_outer_alpha: saved.last_soft_edge_outer_alpha,
            last_soft_edge_tile_factor: saved.last_soft_edge_tile_factor,
            soft_edge_color_armed: saved.soft_edge_color_armed,
            soft_edge_premul_samples: saved.soft_edge_premul_samples,
            last_soft_edge_premul_outer_r: saved.last_soft_edge_premul_outer_r,
            connector_soft_edge_premul_samples: saved.connector_soft_edge_premul_samples,
            last_connector_soft_edge_premul_outer_r: saved.last_connector_soft_edge_premul_outer_r,
        },
        connectors: BeamConnectors {
            connector_soft_edge_armed: saved.connector_soft_edge_armed,
            peak_connector_soft_edge_outer_width: saved.peak_connector_soft_edge_outer_width,
            connector_laser_segments_created: saved.connector_laser_segments_created,
            last_connector_segment_start: saved.last_connector_segment_start,
            last_connector_segment_end: saved.last_connector_segment_end,
            medium_connector_soft_edge_armed: saved.medium_connector_soft_edge_armed,
            peak_medium_connector_soft_edge_outer_width: saved
                .peak_medium_connector_soft_edge_outer_width,
        },
        sight: BeamSight {
            orbital_vision_shroud_armed: saved.orbital_vision_shroud_armed,
            last_orbital_vision_range: saved.last_orbital_vision_range,
            last_orbital_shroud_clearing_range: saved.last_orbital_shroud_clearing_range,
        },
        laser: BeamGrowth {
            init_applications: saved.laser_update_init_applications,
            dirty: saved.laser_update_dirty,
            growth_frames: saved.laser_update_growth_frames,
            current_width_scalar: saved.laser_update_current_width_scalar,
            widening: saved.laser_update_widening,
            decaying: saved.laser_update_decaying,
            last_laser_update_start: saved.last_laser_update_start,
            last_laser_update_end: saved.last_laser_update_end,
            last_laser_update_drawable_mid: saved.last_laser_update_drawable_mid,
            last_laser_update_radius: saved.last_laser_update_radius,
        },
        cues: BeamCues {
            ground_annihilation_audio_applications: saved.ground_annihilation_audio_applications,
            firing_to_pack_audio_applications: saved.firing_to_pack_audio_applications,
            sound_residual_pack_armed: saved.sound_residual_pack_armed,
            scorch_scalar_pack_armed: saved.scorch_scalar_pack_armed,
            outer_node_flare_pack_armed: saved.outer_node_flare_pack_armed,
            death_pack_armed: saved.death_pack_armed,
        },
    }
}
