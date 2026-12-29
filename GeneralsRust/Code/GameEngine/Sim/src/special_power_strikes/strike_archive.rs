// Keep the archived field names and order independent of runtime ownership.
crate::flat_snapshot! {
    HostSpecialPowerStrike, "HostSpecialPowerStrike", {
        id: u32 => id,
        kind: HostSuperweaponKind => kind,
        uplink_settings: ParticleUplinkSettings => uplink_settings,
        source_object: ObjectId => source_object,
        source_team: Team => source_team,
        target_position: Vec3 => target_position,
        activate_frame: u32 => activate_frame,
        impact_frame: u32 => impact_frame,
        phase: HostStrikePhase => phase,
        total_damage_applied: f32 => result.total_damage_applied,
        objects_hit: u32 => result.objects_hit,
        objects_destroyed: u32 => result.objects_destroyed,
        #[serde(default)]
        artillery_tier: ArtilleryBarrageScienceTier => artillery_tier,
        #[serde(default)]
        spectre_tier: SpectreGunshipScienceTier => spectre_tier,
        #[serde(default)]
        scud_anthrax_tier: ScudStormAnthraxTier => scud_anthrax_tier,
        #[serde(default)]
        a10_tier: A10StrikeScienceTier => a10_tier,
        #[serde(default)]
        a10_formation_size_applications: u32 => a10_formation_size_applications,
        #[serde(default)]
        multi_strike_applied: u32 => result.multi_strike_applied,
        #[serde(default)]
        committed_deliveries: Vec<u32> => result.committed_deliveries,
        #[serde(default)]
        particle_ready_frame: u32 => particle.ready_frame,
        #[serde(default)]
        particle_status: ParticleUplinkStatus => particle.status,
        #[serde(default)]
        particle_status_peak: ParticleUplinkStatus => particle.status_peak,
        #[serde(default)]
        particle_intensity_transitions: u32 => particle.intensity_transitions,
        #[serde(default)]
        particle_charging_applications: u32 => particle.charging_applications,
        #[serde(default)]
        particle_preparing_applications: u32 => particle.preparing_applications,
        #[serde(default)]
        particle_almost_ready_applications: u32 => particle.almost_ready_applications,
        #[serde(default)]
        particle_ready_applications: u32 => particle.ready_applications,
        #[serde(default)]
        particle_model_unpacking_sets: u32 => particle.model_unpacking_sets,
        #[serde(default)]
        particle_model_deployed_sets: u32 => particle.model_deployed_sets,
        #[serde(default)]
        particle_model_packing_sets: u32 => particle.model_packing_sets,
        #[serde(default)]
        particle_powerup_audio_applications: u32 => particle.powerup_audio_applications,
        #[serde(default)]
        particle_unpack_audio_applications: u32 => particle.unpack_audio_applications,
        #[serde(default)]
        scud_pre_attack_active: bool => scud().pre_attack_active,
        #[serde(default)]
        scud_pre_attack_frames: u32 => scud().pre_attack_frames,
        #[serde(default)]
        scud_chem_fx_bones: u32 => scud().chem_fx_bones,
        #[serde(default)]
        scud_fire_fx_applications: u32 => scud().fire_fx_applications,
        #[serde(default)]
        scud_detonation_fx_applications: u32 => scud().detonation_fx_applications,
        #[serde(default)]
        scud_launch_bone_applications: u32 => scud().launch_bone_applications,
        #[serde(default)]
        scud_missile_loft_applications: u32 => scud().missile_loft_applications,
        #[serde(default)]
        scud_ignition_fx_applications: u32 => scud().ignition_fx_applications,
        #[serde(default)]
        scud_launch_sound_applications: u32 => scud().launch_sound_applications,
        #[serde(default)]
        scud_exhaust_applications: u32 => scud().exhaust_applications,
        #[serde(default)]
        scud_height_die_applications: u32 => scud().height_die_applications,
        #[serde(default)]
        scud_special_power_completion_applications: u32 => scud().special_power_completion_applications,
        #[serde(default)]
        ocl_points: Vec<Vec3> => targets.points,
        #[serde(default)]
        ocl_shell_frames: Vec<u32> => targets.shell_frames,
        #[serde(default)]
        ocl_once_at_queue_armed: u32 => targets.once_at_queue_armed,
        #[serde(default)]
        scud_spawn_height_applications: u32 => scud().spawn_height_applications,
        #[serde(default)]
        scud_preferred_height_spring_applications: u32 => scud().preferred_height_spring_applications,
        #[serde(default)]
        scud_loft_phase_peak: ScudMissileLoftPhase => scud().loft_phase_peak,
        #[serde(default)]
        scud_last_spring_height: f32 => scud().last_spring_height,
        #[serde(default)]
        scud_ballistic_flight_applications: u32 => scud().ballistic_flight_applications,
        #[serde(default)]
        scud_only_moving_down_applications: u32 => scud().only_moving_down_applications,
        #[serde(default)]
        scud_snap_to_ground_applications: u32 => scud().snap_to_ground_applications,
        #[serde(default)]
        scud_model_draw_applications: u32 => scud().model_draw_applications,
        #[serde(default)]
        scud_last_flight_distance: f32 => scud().last_flight_distance,
        #[serde(default)]
        scud_peak_flight_distance: f32 => scud().peak_flight_distance,
        #[serde(default)]
        scud_last_flight_height: f32 => scud().last_flight_height,
        #[serde(default)]
        scud_thrust_wobble_applications: u32 => scud().thrust_wobble_applications,
        #[serde(default)]
        scud_last_thrust_wobble: f32 => scud().last_thrust_wobble,
        #[serde(default)]
        scud_peak_abs_thrust_wobble: f32 => scud().peak_abs_thrust_wobble,
        #[serde(default)]
        scud_geometry_applications: u32 => scud().geometry_applications,
        #[serde(default)]
        scud_object_params_applications: u32 => scud().object_params_applications,
        #[serde(default)]
        scud_missile_ai_applications: u32 => scud().missile_ai_applications,
        #[serde(default)]
        scud_fire_weapon_when_dead_applications: u32 => scud().fire_weapon_when_dead_applications,
        #[serde(default)]
        scud_body_draw_params_applications: u32 => scud().body_draw_params_applications,
        #[serde(default)]
        scud_locomotor_appearance_applications: u32 => scud().locomotor_appearance_applications,
        #[serde(default)]
        scud_destroy_die_locomotor_name_applications: u32 => scud().destroy_die_locomotor_name_applications,
        #[serde(default)]
        scud_death_fire_ocl_applications: u32 => scud().death_fire_ocl_applications,
        #[serde(default)]
        scud_locomotor_speed_table_applications: u32 => scud().locomotor_speed_table_applications,
        #[serde(default)]
        scud_death_damage_table_applications: u32 => scud().death_damage_table_applications,
        #[serde(default)]
        scud_weapon_launch_applications: u32 => scud().weapon_launch_applications,
        #[serde(default)]
        scud_weapon_special_applications: u32 => scud().weapon_special_applications,
        #[serde(default)]
        scud_missile_ai_defaults_applications: u32 => scud().missile_ai_defaults_applications,
        #[serde(default)]
        carpet_tier: CarpetBombFactionTier => carpet_tier,
        #[serde(default)]
        carpet_residual_pack_armed: u32 => carpet.residual_pack_armed,
        #[serde(default)]
        carpet_preferred_height_applications: u32 => carpet.preferred_height_applications,
        #[serde(default)]
        carpet_drop_delay_applications: u32 => carpet.drop_delay_applications,
        #[serde(default)]
        carpet_drop_variance_applications: u32 => carpet.drop_variance_applications,
        #[serde(default)]
        carpet_bomb_count_applications: u32 => carpet.bomb_count_applications,
        #[serde(default)]
        carpet_fire_fx_applications: u32 => carpet.fire_fx_applications,
        #[serde(default)]
        carpet_delivery_distance_applications: u32 => carpet.delivery_distance_applications,
        #[serde(default)]
        artillery_residual_pack_armed: u32 => artillery.residual_pack_armed,
        #[serde(default)]
        artillery_cannon_transport_applications: u32 => artillery.cannon_transport_applications,
        #[serde(default)]
        artillery_formation_size_applications: u32 => artillery.formation_size_applications,
        #[serde(default)]
        artillery_delay_delivery_applications: u32 => artillery.delay_delivery_applications,
        #[serde(default)]
        artillery_weapon_error_radius_applications: u32 => artillery.weapon_error_radius_applications,
        #[serde(default)]
        artillery_preferred_height_applications: u32 => artillery.preferred_height_applications,
        #[serde(default)]
        artillery_fire_fx_applications: u32 => artillery.fire_fx_applications,
        #[serde(default)]
        cruise_residual_pack_armed: u32 => cruise.residual_pack_armed,
        #[serde(default)]
        cruise_loft_applications: u32 => cruise.loft_applications,
        #[serde(default)]
        cruise_height_die_applications: u32 => cruise.height_die_applications,
        #[serde(default)]
        cruise_projectile_applications: u32 => cruise.projectile_applications,
        #[serde(default)]
        cruise_moab_weapon_applications: u32 => cruise.moab_weapon_applications,
        #[serde(default)]
        cruise_moab_flame_applications: u32 => cruise.moab_flame_applications,
        #[serde(default)]
        cruise_moab_fire_fx_applications: u32 => cruise.moab_fire_fx_applications,
        #[serde(default)]
        nuke_radiation_residual_pack_applications: u32 => result.nuke_radiation_residual_pack_applications,
        #[serde(default)]
        anthrax_toxin_residual_pack_applications: u32 => result.anthrax_toxin_residual_pack_applications,
        #[serde(default)]
        live_neutron_delivery: bool => delivery.is_neutron(),
        #[serde(default)]
        live_scud_delivery: bool => delivery.is_scud(),
        artillery_projectiles: Option<Vec<ObjectId>> => delivery.archived_projectiles(),
        #[serde(default)]
        live_carpet_delivery: bool => delivery.is_carpet(),
        #[serde(default)]
        live_a10_delivery: bool => delivery.is_a10(),
        #[serde(default)]
        live_anthrax_delivery: bool => delivery.is_anthrax(),
        #[serde(default)]
        manual_beam_hold: bool => steering.manual_beam_hold,
        #[serde(default)]
        scripted_waypoint_mode: bool => steering.scripted_waypoint_mode,
        #[serde(default)]
        next_dest_waypoint_id: u32 => steering.next_dest_waypoint_id,
        #[serde(default)]
        waypoint_override: Vec3 => steering.waypoint_override,
    }
    |saved| Self {
        id: saved.id,
        kind: saved.kind,
        uplink_settings: saved.uplink_settings,
        source_object: saved.source_object,
        source_team: saved.source_team,
        target_position: saved.target_position,
        activate_frame: saved.activate_frame,
        impact_frame: saved.impact_frame,
        phase: saved.phase,
        result: StrikeResult {
            nuke_radiation_residual_pack_applications: saved
                .nuke_radiation_residual_pack_applications,
            anthrax_toxin_residual_pack_applications: saved
                .anthrax_toxin_residual_pack_applications,
            total_damage_applied: saved.total_damage_applied,
            objects_hit: saved.objects_hit,
            objects_destroyed: saved.objects_destroyed,
            multi_strike_applied: saved.multi_strike_applied,
            committed_deliveries: saved.committed_deliveries,
        },
        artillery_tier: saved.artillery_tier,
        spectre_tier: saved.spectre_tier,
        scud_anthrax_tier: saved.scud_anthrax_tier,
        a10_tier: saved.a10_tier,
        a10_formation_size_applications: saved.a10_formation_size_applications,
        particle: ParticleCharge {
            ready_frame: saved.particle_ready_frame,
            status: saved.particle_status,
            status_peak: saved.particle_status_peak,
            intensity_transitions: saved.particle_intensity_transitions,
            charging_applications: saved.particle_charging_applications,
            preparing_applications: saved.particle_preparing_applications,
            almost_ready_applications: saved.particle_almost_ready_applications,
            ready_applications: saved.particle_ready_applications,
            model_unpacking_sets: saved.particle_model_unpacking_sets,
            model_deployed_sets: saved.particle_model_deployed_sets,
            model_packing_sets: saved.particle_model_packing_sets,
            powerup_audio_applications: saved.particle_powerup_audio_applications,
            unpack_audio_applications: saved.particle_unpack_audio_applications,
        },
        scud: ScudSalvo {
            pre_attack_active: saved.scud_pre_attack_active,
            pre_attack_frames: saved.scud_pre_attack_frames,
            chem_fx_bones: saved.scud_chem_fx_bones,
            fire_fx_applications: saved.scud_fire_fx_applications,
            detonation_fx_applications: saved.scud_detonation_fx_applications,
            launch_bone_applications: saved.scud_launch_bone_applications,
            missile_loft_applications: saved.scud_missile_loft_applications,
            ignition_fx_applications: saved.scud_ignition_fx_applications,
            launch_sound_applications: saved.scud_launch_sound_applications,
            exhaust_applications: saved.scud_exhaust_applications,
            height_die_applications: saved.scud_height_die_applications,
            special_power_completion_applications: saved.scud_special_power_completion_applications,
            spawn_height_applications: saved.scud_spawn_height_applications,
            preferred_height_spring_applications: saved.scud_preferred_height_spring_applications,
            loft_phase_peak: saved.scud_loft_phase_peak,
            last_spring_height: saved.scud_last_spring_height,
            ballistic_flight_applications: saved.scud_ballistic_flight_applications,
            only_moving_down_applications: saved.scud_only_moving_down_applications,
            snap_to_ground_applications: saved.scud_snap_to_ground_applications,
            model_draw_applications: saved.scud_model_draw_applications,
            last_flight_distance: saved.scud_last_flight_distance,
            peak_flight_distance: saved.scud_peak_flight_distance,
            last_flight_height: saved.scud_last_flight_height,
            thrust_wobble_applications: saved.scud_thrust_wobble_applications,
            last_thrust_wobble: saved.scud_last_thrust_wobble,
            peak_abs_thrust_wobble: saved.scud_peak_abs_thrust_wobble,
            geometry_applications: saved.scud_geometry_applications,
            object_params_applications: saved.scud_object_params_applications,
            missile_ai_applications: saved.scud_missile_ai_applications,
            fire_weapon_when_dead_applications: saved.scud_fire_weapon_when_dead_applications,
            body_draw_params_applications: saved.scud_body_draw_params_applications,
            locomotor_appearance_applications: saved.scud_locomotor_appearance_applications,
            destroy_die_locomotor_name_applications: saved
                .scud_destroy_die_locomotor_name_applications,
            death_fire_ocl_applications: saved.scud_death_fire_ocl_applications,
            locomotor_speed_table_applications: saved.scud_locomotor_speed_table_applications,
            death_damage_table_applications: saved.scud_death_damage_table_applications,
            weapon_launch_applications: saved.scud_weapon_launch_applications,
            weapon_special_applications: saved.scud_weapon_special_applications,
            missile_ai_defaults_applications: saved.scud_missile_ai_defaults_applications,
        }
        .into_optional(),
        targets: StrikePattern {
            points: saved.ocl_points,
            shell_frames: saved.ocl_shell_frames,
            once_at_queue_armed: saved.ocl_once_at_queue_armed,
        },
        carpet_tier: saved.carpet_tier,
        carpet: CarpetBombRun {
            residual_pack_armed: saved.carpet_residual_pack_armed,
            preferred_height_applications: saved.carpet_preferred_height_applications,
            drop_delay_applications: saved.carpet_drop_delay_applications,
            drop_variance_applications: saved.carpet_drop_variance_applications,
            bomb_count_applications: saved.carpet_bomb_count_applications,
            fire_fx_applications: saved.carpet_fire_fx_applications,
            delivery_distance_applications: saved.carpet_delivery_distance_applications,
        },
        artillery: ArtillerySalvo {
            residual_pack_armed: saved.artillery_residual_pack_armed,
            cannon_transport_applications: saved.artillery_cannon_transport_applications,
            formation_size_applications: saved.artillery_formation_size_applications,
            delay_delivery_applications: saved.artillery_delay_delivery_applications,
            weapon_error_radius_applications: saved.artillery_weapon_error_radius_applications,
            preferred_height_applications: saved.artillery_preferred_height_applications,
            fire_fx_applications: saved.artillery_fire_fx_applications,
        },
        cruise: CruiseFlight {
            residual_pack_armed: saved.cruise_residual_pack_armed,
            loft_applications: saved.cruise_loft_applications,
            height_die_applications: saved.cruise_height_die_applications,
            projectile_applications: saved.cruise_projectile_applications,
            moab_weapon_applications: saved.cruise_moab_weapon_applications,
            moab_flame_applications: saved.cruise_moab_flame_applications,
            moab_fire_fx_applications: saved.cruise_moab_fire_fx_applications,
        },
        delivery: match saved.kind {
            HostSuperweaponKind::NuclearMissile if saved.live_neutron_delivery => {
                StrikeDelivery::Neutron
            }
            HostSuperweaponKind::ScudStorm if saved.live_scud_delivery => StrikeDelivery::Scud,
            HostSuperweaponKind::CarpetBomb if saved.live_carpet_delivery => StrikeDelivery::Carpet,
            HostSuperweaponKind::A10Strike if saved.live_a10_delivery => StrikeDelivery::A10,
            HostSuperweaponKind::AnthraxBomb if saved.live_anthrax_delivery => {
                StrikeDelivery::Anthrax
            }
            HostSuperweaponKind::ArtilleryBarrage => saved
                .artillery_projectiles
                .map(StrikeDelivery::Artillery)
                .unwrap_or_default(),
            _ => StrikeDelivery::Registry,
        },
        steering: StrikeSteering {
            manual_beam_hold: saved.manual_beam_hold,
            scripted_waypoint_mode: saved.scripted_waypoint_mode,
            next_dest_waypoint_id: saved.next_dest_waypoint_id,
            waypoint_override: saved.waypoint_override,
        },
    }
}
