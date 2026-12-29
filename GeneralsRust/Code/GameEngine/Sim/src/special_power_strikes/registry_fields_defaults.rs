// Component defaults used when constructing the owning type.

impl Default for BeamWidth {
    fn default() -> Self {
        Self {
            peak_width_scalar: 0.0,
            last_width_scalar: 0.0,
            trough_width_scalar: 1.0,
            decay_samples: 0,
            peak_outer_beam_draw_width: 0.0,
            last_outer_beam_draw_width: 0.0,
            peak_retail_laser_radius: 0.0,
            last_retail_laser_radius: 0.0,
            peak_retail_damage_radius: 0.0,
            last_retail_damage_radius: 0.0,
        }
    }
}

impl Default for BeamOptics {
    fn default() -> Self {
        Self {
            // Orbital laser W3DLaserDraw params + Intense connector OuterBeamWidth.
            orbital_laser_draw_params_armed: 1,
            connector_outer_beam_width_armed: 1,
            // Multi-beam NumBeams + TilingScalar residual armed at STATUS_FIRING.
            num_beams_armed: PARTICLE_ORBITAL_LASER_NUM_BEAMS,
            tiling_scalar_armed: 1,
            last_scroll_uv: 0.0,
            peak_abs_scroll_uv: 0.0,
            scroll_uv_samples: 0,
            orbital_kindof_immobile_armed: 1,
            orbital_segments_armed: PARTICLE_ORBITAL_LASER_SEGMENTS,
            orbital_arc_height_armed: 1,
            // Connector KindOf IMMOBILE + Segments/MaxIntensity/Fade/Tile residual.
            connector_kindof_immobile_armed: 1,
            connector_segments_armed: PARTICLE_CONNECTOR_SEGMENTS,
            connector_max_intensity_fade_armed: 1,
            connector_tile_no_armed: 1,
        }
    }
}

impl Default for BeamEdges {
    fn default() -> Self {
        Self {
            // Soft-edge color residual armed (Inner/Outer color constants).
            soft_edge_samples: 0,
            peak_soft_edge_outer_width: 0.0,
            last_soft_edge_outer_width: 0.0,
            last_soft_edge_outer_alpha: 0.0,
            last_soft_edge_tile_factor: 0.0,
            soft_edge_color_armed: 1,
            soft_edge_premul_samples: 0,
            last_soft_edge_premul_outer_r: 0.0,
            connector_soft_edge_premul_samples: 0,
            last_connector_soft_edge_premul_outer_r: 0.0,
        }
    }
}

impl Default for BeamSight {
    fn default() -> Self {
        Self {
            // OrbitalLaser VisionRange / ShroudClearing residual (design params).
            orbital_vision_shroud_armed: 1,
            last_orbital_vision_range: PARTICLE_ORBITAL_LASER_VISION_RANGE,
            last_orbital_shroud_clearing_range: PARTICLE_ORBITAL_LASER_SHROUD_CLEARING_RANGE,
        }
    }
}

impl Default for BeamCues {
    fn default() -> Self {
        Self {
            // STATUS_FIRING sound residual: GroundAnnihilation + FiringToPack loops.
            // Fail-closed: not full Miles 3D positional loop / stop on POSTFIRE.
            ground_annihilation_audio_applications: 1,
            firing_to_pack_audio_applications: 1,
            // Full sound residual pack names + LaunchFX interval + GroundHitFX.
            sound_residual_pack_armed: 1,
            // ScorchMarkScalar + TotalScorchMarks residual pack armed at spawn.
            scorch_scalar_pack_armed: 1,
            // OuterNodes Light/Medium/Intense + LaserBase + connector name pack.
            outer_node_flare_pack_armed: 1,
            // SlowDeath / InstantDeath residual pack design params armed.
            death_pack_armed: 1,
        }
    }
}
