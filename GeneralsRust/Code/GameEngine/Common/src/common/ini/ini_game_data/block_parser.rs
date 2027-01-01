//! GameData INI block dispatch, lighting token matching, and primitive value parsers.

use super::*;

pub(super) fn parse_game_data_block(ini: &mut INI, data: &mut GlobalData) -> INIResult<()> {
    loop {
        ini.read_line()?;

        if ini.is_eof() {
            return Err(INIError::EndOfFile);
        }

        // C++ INI::initFromINI uses getSeps(), which includes '='.
        // Own tokens before borrowing arguments; the next line may reuse INI's buffer.
        let mut tokens = Vec::new();
        while let Some(token) = ini.get_next_token_or_null() {
            tokens.push(token);
        }
        if tokens.is_empty() {
            continue;
        }

        let key = tokens[0].as_str();
        if key.eq_ignore_ascii_case("End") {
            break;
        }

        let args: Vec<&str> = tokens[1..].iter().map(String::as_str).collect();

        if let Some((target, time_index, light_index, field)) = parse_lighting_token(key) {
            let color = parse_rgb_color(&args)?;
            match (target, field) {
                (LightingTarget::Terrain, LightingField::Ambient) => {
                    data.lighting.terrain_lighting[time_index][light_index].ambient = color;
                }
                (LightingTarget::Terrain, LightingField::Diffuse) => {
                    data.lighting.terrain_lighting[time_index][light_index].diffuse = color;
                }
                (LightingTarget::Objects, LightingField::Ambient) => {
                    data.lighting.terrain_objects_lighting[time_index][light_index].ambient = color;
                }
                (LightingTarget::Objects, LightingField::Diffuse) => {
                    data.lighting.terrain_objects_lighting[time_index][light_index].diffuse = color;
                }
                _ => {}
            }
            continue;
        }

        if let Some((target, time_index, light_index)) = parse_lighting_pos_token(key) {
            let pos = parse_coord3d(&args)?;
            match target {
                LightingTarget::Terrain => {
                    data.lighting.terrain_lighting[time_index][light_index].light_pos = pos;
                }
                LightingTarget::Objects => {
                    data.lighting.terrain_objects_lighting[time_index][light_index].light_pos = pos;
                }
            }
            continue;
        }

        if let Some(time_index) = parse_infantry_light_token(key) {
            data.lighting.infantry_light_scale[time_index] = parse_real(&args)?;
            continue;
        }

        if let Some(index) = parse_indexed_suffix(key, "VertexWaterAvailableMaps") {
            data.water.vertex_water_available_maps[index] = parse_string(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterHeightClampLow") {
            data.water.vertex_water_height_clamp_low[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterHeightClampHi") {
            data.water.vertex_water_height_clamp_hi[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterAngle") {
            data.water.vertex_water_angle[index] = parse_angle(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterXPosition") {
            data.water.vertex_water_x_position[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterYPosition") {
            data.water.vertex_water_y_position[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterZPosition") {
            data.water.vertex_water_z_position[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterXGridCells") {
            data.water.vertex_water_x_grid_cells[index] = parse_int(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterYGridCells") {
            data.water.vertex_water_y_grid_cells[index] = parse_int(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterGridSize") {
            data.water.vertex_water_grid_size[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterAttenuationA") {
            data.water.vertex_water_attenuation_a[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterAttenuationB") {
            data.water.vertex_water_attenuation_b[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterAttenuationC") {
            data.water.vertex_water_attenuation_c[index] = parse_real(&args)?;
            continue;
        }
        if let Some(index) = parse_indexed_suffix(key, "VertexWaterAttenuationRange") {
            data.water.vertex_water_attenuation_range[index] = parse_real(&args)?;
            continue;
        }

        match key.to_ascii_uppercase().as_str() {
            "WINDOWED" => data.display.windowed = parse_bool(&args)?,
            "XRESOLUTION" => data.x_resolution = parse_int(&args)?,
            "YRESOLUTION" => data.display.y_resolution = parse_int(&args)?,
            "MAPNAME" => data.files.map_name = parse_string(&args)?,
            "MOVEHINTNAME" => data.markers.move_hint_name = parse_string(&args)?,
            "USETREES" => data.use_trees = parse_bool(&args)?,
            "USEFPSLIMIT" => data.use_fps_limit = parse_bool(&args)?,
            "DUMPASSETUSAGE" => data.diagnostics.dump_asset_usage = parse_bool(&args)?,
            "FRAMESPERSECONDLIMIT" => data.frames_per_second_limit = parse_int(&args)?,
            "CHIPSETTYPE" => data.display.chipset_type = parse_int(&args)?,
            "MAXSHELLSCREENS" => data.display.max_shell_screens = parse_int(&args)?,
            "USECLOUDMAP" => data.use_cloud_map = parse_bool(&args)?,
            "USELIGHTMAP" => data.use_light_map = parse_bool(&args)?,
            "BILINEARTERRAINTEX" => data.terrain.bilinear_terrain_tex = parse_bool(&args)?,
            "TRILINEARTERRAINTEX" => data.terrain.trilinear_terrain_tex = parse_bool(&args)?,
            "MULTIPASSTERRAIN" => data.terrain.multipass_terrain = parse_bool(&args)?,
            "ADJUSTCLIFFTEXTURES" => data.terrain.adjust_cliff_textures = parse_bool(&args)?,
            "STRETCHTERRAIN" => data.terrain.stretch_terrain = parse_bool(&args)?,
            "USEHALFHEIGHTMAP" => data.terrain.use_half_height_map = parse_bool(&args)?,
            "USE3WAYTERRAINBLENDS" => data.terrain.use_3way_terrain_blends = parse_int(&args)?,
            "DRAWENTIRETERRAIN" => data.terrain.draw_entire_terrain = parse_bool(&args)?,
            "TERRAINLOD" => data.terrain.terrain_lod = parse_terrain_lod(&args)?,
            "TERRAINLODTARGETTIMEMS" => data.terrain.terrain_lod_target_time_ms = parse_int(&args)?,
            "RIGHTMOUSEALWAYSSCROLLS" => data.controls.right_mouse_always_scrolls = parse_bool(&args)?,
            "USEWATERPLANE" => data.water.use_water_plane = parse_bool(&args)?,
            "USECLOUDPLANE" => data.sky.use_cloud_plane = parse_bool(&args)?,
            "USESHADOWVOLUMES" => data.use_shadow_volumes = parse_bool(&args)?,
            "USESHADOWDECALS" => data.use_shadow_decals = parse_bool(&args)?,
            "TEXTUREREDUCTIONFACTOR" => data.texture_reduction_factor = parse_int(&args)?,
            "USEBEHINDBUILDINGMARKER" => data.enable_behind_building_markers = parse_bool(&args)?,
            "WATERPOSITIONX" => data.water.water_position_x = parse_real(&args)?,
            "WATERPOSITIONY" => data.water.water_position_y = parse_real(&args)?,
            "WATERPOSITIONZ" => data.water.water_position_z = parse_real(&args)?,
            "WATEREXTENTX" => data.water.water_extent_x = parse_real(&args)?,
            "WATEREXTENTY" => data.water.water_extent_y = parse_real(&args)?,
            "WATERTYPE" => data.water.water_type = parse_int(&args)?,
            "FEATHERWATER" => data.water.feather_water = parse_int(&args)?,
            "SHOWSOFTWATEREDGE" => data.show_soft_water_edge = parse_bool(&args)?,
            "DOWNWINDANGLE" => data.sky.downwind_angle = parse_real(&args)?,
            "SKYBOXPOSITIONZ" => data.sky.sky_box_position_z = parse_real(&args)?,
            "SKYBOXSCALE" => data.sky.sky_box_scale = parse_real(&args)?,
            "DRAWSKYBOX" => data.sky.draw_sky_box = parse_bool_as_f32(&args)?,
            "CAMERAPITCH" => data.camera.camera_pitch = parse_real(&args)?,
            "CAMERAYAW" => data.camera.camera_yaw = parse_real(&args)?,
            "CAMERAHEIGHT" => data.camera.camera_height = parse_real(&args)?,
            "MAXCAMERAHEIGHT" => data.camera.max_camera_height = parse_real(&args)?,
            "MINCAMERAHEIGHT" => data.camera.min_camera_height = parse_real(&args)?,
            "TERRAINHEIGHTATEDGEOFMAP" => data.terrain.terrain_height_at_edge_of_map = parse_real(&args)?,
            "UNITDAMAGEDTHRESHOLD" => data.physics.unit_damaged_thresh = parse_real(&args)?,
            "UNITREALLYDAMAGEDTHRESHOLD" => data.physics.unit_really_damaged_thresh = parse_real(&args)?,
            "GROUNDSTIFFNESS" => data.physics.ground_stiffness = parse_real(&args)?,
            "STRUCTURESTIFFNESS" => data.physics.structure_stiffness = parse_real(&args)?,
            "GRAVITY" => data.gravity = parse_acceleration(&args)?,
            "STEALTHFRIENDLYOPACITY" => data.markers.stealth_friendly_opacity = parse_percent(&args)?,
            "DEFAULTOCCLUSIONDELAY" => data.markers.default_occlusion_delay = parse_duration_u32(&args)?,
            "PARTITIONCELLSIZE" => data.physics.partition_cell_size = parse_real(&args)?,
            "AMMOPIPSCALEFACTOR" => data.markers.ammo_pip_scale_factor = parse_real(&args)?,
            "CONTAINERPIPSCALEFACTOR" => data.markers.container_pip_scale_factor = parse_real(&args)?,
            "AMMOPIPWORLDOFFSET" => data.markers.ammo_pip_world_offset = parse_coord3d(&args)?,
            "CONTAINERPIPWORLDOFFSET" => {
                data.markers.container_pip_world_offset = parse_coord3d(&args)?;
            }
            "AMMOPIPSCREENOFFSET" => data.markers.ammo_pip_screen_offset = parse_coord2d(&args)?,
            "CONTAINERPIPSCREENOFFSET" => {
                data.markers.container_pip_screen_offset = parse_coord2d(&args)?;
            }
            "HISTORICDAMAGELIMIT" => data.physics.historic_damage_limit = parse_duration_u32(&args)?,
            "MAXTERRAINTRACKS" => data.tracks.max_terrain_tracks = parse_int(&args)?,
            "TIMEOFDAY" => data.lighting.time_of_day = parse_time_of_day(&args)?,
            "WEATHER" => data.lighting.weather = parse_weather(&args)?,
            "MAKETRACKMARKS" => data.tracks.make_track_marks = parse_bool(&args)?,
            "HIDEGARRISONFLAGS" => data.markers.hide_garrison_flags = parse_bool(&args)?,
            "FORCEMODELSTOFOLLOWTIMEOFDAY" => {
                data.lighting.force_models_to_follow_time_of_day = parse_bool(&args)?;
            }
            "FORCEMODELSTOFOLLOWWEATHER" => {
                data.lighting.force_models_to_follow_weather = parse_bool(&args)?;
            }
            "NUMBERGLOBALLIGHTS" => data.lighting.num_global_lights = parse_int(&args)?,
            "MAXTRANSLUCENTOBJECTS" => {
                data.display.max_visible_translucent_objects = parse_int(&args)?;
            }
            "OCCLUDEDCOLORLUMINANCESCALE" => data.display.occluded_luminance_scale = parse_real(&args)?,
            "MAXROADSEGMENTS" => data.terrain.max_road_segments = parse_int(&args)?,
            "MAXROADVERTEX" => data.terrain.max_road_vertex = parse_int(&args)?,
            "MAXROADINDEX" => data.terrain.max_road_index = parse_int(&args)?,
            "MAXROADTYPES" => data.terrain.max_road_types = parse_int(&args)?,
            "VALUEPERSUPPLYBOX" => data.economy.base_value_per_supply_box = parse_int(&args)?,
            "AUDIOON" => data.media.audio_on = parse_bool(&args)?,
            "MUSICON" => data.media.music_on = parse_bool(&args)?,
            "SOUNDSON" => data.media.sounds_on = parse_bool(&args)?,
            "SOUNDS3DON" => data.audio.sounds_3d_on = parse_bool(&args)?,
            "SPEECHON" => data.media.speech_on = parse_bool(&args)?,
            "VIDEOON" => data.media.video_on = parse_bool(&args)?,
            "DISABLECAMERAMOVEMENTS" => data.media.disable_camera_movement = parse_bool(&args)?,
            "DEBUGAI" => data.diagnostics.debug_ai.set_flag(1, parse_bool(&args)?),
            "DEBUGAIOBSTACLES" => data.diagnostics.debug_ai_obstacles = parse_bool(&args)?,
            "SHOWCLIENTPHYSICS" => data.show_client_physics = parse_bool(&args)?,
            "SHOWTERRAINNORMALS" => data.diagnostics.show_terrain_normals = parse_bool(&args)?,
            "SHOWOBJECTHEALTH" => data.diagnostics.show_object_health = parse_bool(&args)?,
            "PARTICLESCALE" => data.particles.particle_scale = parse_real(&args)?,
            "AUTOFIREPARTICLESMALLPREFIX" => {
                data.particles.auto_fire_particle_small_prefix = parse_string(&args)?;
            }
            "AUTOFIREPARTICLESMALLSYSTEM" => {
                data.particles.auto_fire_particle_small_system = parse_string(&args)?;
            }
            "AUTOFIREPARTICLESMALLMAX" => data.particles.auto_fire_particle_small_max = parse_int(&args)?,
            "AUTOFIREPARTICLEMEDIUMPREFIX" => {
                data.particles.auto_fire_particle_medium_prefix = parse_string(&args)?;
            }
            "AUTOFIREPARTICLEMEDIUMSYSTEM" => {
                data.particles.auto_fire_particle_medium_system = parse_string(&args)?;
            }
            "AUTOFIREPARTICLEMEDIUMMAX" => data.particles.auto_fire_particle_medium_max = parse_int(&args)?,
            "AUTOFIREPARTICLELARGEPREFIX" => {
                data.particles.auto_fire_particle_large_prefix = parse_string(&args)?;
            }
            "AUTOFIREPARTICLELARGESYSTEM" => {
                data.particles.auto_fire_particle_large_system = parse_string(&args)?;
            }
            "AUTOFIREPARTICLELARGEMAX" => data.particles.auto_fire_particle_large_max = parse_int(&args)?,
            "AUTOSMOKEPARTICLESMALLPREFIX" => {
                data.particles.auto_smoke_particle_small_prefix = parse_string(&args)?;
            }
            "AUTOSMOKEPARTICLESMALLSYSTEM" => {
                data.particles.auto_smoke_particle_small_system = parse_string(&args)?;
            }
            "AUTOSMOKEPARTICLESMALLMAX" => data.particles.auto_smoke_particle_small_max = parse_int(&args)?,
            "AUTOSMOKEPARTICLEMEDIUMPREFIX" => {
                data.particles.auto_smoke_particle_medium_prefix = parse_string(&args)?;
            }
            "AUTOSMOKEPARTICLEMEDIUMSYSTEM" => {
                data.particles.auto_smoke_particle_medium_system = parse_string(&args)?;
            }
            "AUTOSMOKEPARTICLEMEDIUMMAX" => data.particles.auto_smoke_particle_medium_max = parse_int(&args)?,
            "AUTOSMOKEPARTICLELARGEPREFIX" => {
                data.particles.auto_smoke_particle_large_prefix = parse_string(&args)?;
            }
            "AUTOSMOKEPARTICLELARGESYSTEM" => {
                data.particles.auto_smoke_particle_large_system = parse_string(&args)?;
            }
            "AUTOSMOKEPARTICLELARGEMAX" => data.particles.auto_smoke_particle_large_max = parse_int(&args)?,
            "AUTOAFLAMEPARTICLEPREFIX" => data.particles.auto_aflame_particle_prefix = parse_string(&args)?,
            "AUTOAFLAMEPARTICLESYSTEM" => {
                data.particles.auto_aflame_particle_system = parse_string(&args)?;
            }
            "AUTOAFLAMEPARTICLEMAX" => data.particles.auto_aflame_particle_max = parse_int(&args)?,
            "BUILDSPEED" => data.economy.build_speed = parse_real(&args)?,
            "MINDISTFROMEDGEOFMAPFORBUILD" => {
                data.economy.min_dist_from_edge_of_map_for_build = parse_real(&args)?;
            }
            "SUPPLYBUILDBORDER" => data.economy.supply_build_border = parse_real(&args)?,
            "ALLOWEDHEIGHTVARIATIONFORBUILDING" => {
                data.economy.allowed_height_variation_for_building = parse_real(&args)?;
            }
            "MINLOWENERGYPRODUCTIONSPEED" => {
                data.economy.min_low_energy_production_speed = parse_real(&args)?
            }
            "MAXLOWENERGYPRODUCTIONSPEED" => {
                data.economy.max_low_energy_production_speed = parse_real(&args)?
            }
            "LOWENERGYPENALTYMODIFIER" => data.economy.low_energy_penalty_modifier = parse_real(&args)?,
            "MULTIPLEFACTORY" => data.economy.multiple_factory = parse_real(&args)?,
            "REFUNDPERCENT" => data.economy.refund_percent = parse_percent(&args)?,
            "COMMANDCENTERHEALRANGE" => data.economy.command_center_heal_range = parse_real(&args)?,
            "COMMANDCENTERHEALAMOUNT" => data.economy.command_center_heal_amount = parse_real(&args)?,
            "STANDARDMINEFIELDDENSITY" => data.balance.standard_minefield_density = parse_real(&args)?,
            "STANDARDMINEFIELDDISTANCE" => data.balance.standard_minefield_distance = parse_real(&args)?,
            "MAXLINEBUILDOBJECTS" => data.economy.max_line_build_objects = parse_int(&args)?,
            "MAXTUNNELCAPACITY" => data.economy.max_tunnel_capacity = parse_int(&args)?,
            "MAXPARTICLECOUNT" => data.max_particle_count = parse_int(&args)?,
            "MAXFIELDPARTICLECOUNT" => data.particles.max_field_particle_count = parse_int(&args)?,
            "HORIZONTALSCROLLSPEEDFACTOR" => {
                data.camera.horizontal_scroll_speed_factor = parse_real(&args)?
            }
            "VERTICALSCROLLSPEEDFACTOR" => data.camera.vertical_scroll_speed_factor = parse_real(&args)?,
            "SCROLLAMOUNTCUTOFF" => data.camera.scroll_amount_cutoff = parse_real(&args)?,
            "CAMERAADJUSTSPEED" => data.camera.camera_adjust_speed = parse_real(&args)?,
            "ENFORCEMAXCAMERAHEIGHT" => data.camera.enforce_max_camera_height = parse_bool(&args)?,
            "KEYBOARDSCROLLSPEEDFACTOR" => data.camera.keyboard_scroll_factor = parse_real(&args)?,
            "KEYBOARDDEFAULTSCROLLSPEEDFACTOR" => {
                data.camera.keyboard_default_scroll_factor = parse_real(&args)?;
            }
            "MOVEMENTPENALTYDAMAGESTATE" => {
                data.balance.movement_penalty_damage_state = parse_body_damage_type(&args)?;
            }
            // C++ GlobalData.cpp writes HealthBonus_Veteran → m_healthBonus[LEVEL_VETERAN]
            // (LEVEL_REGULAR=0, LEVEL_VETERAN=1, LEVEL_ELITE=2, LEVEL_HEROIC=3).
            // Regular is not INI-set and stays 100%.
            "HEALTHBONUS_VETERAN" => data.balance.health_bonus[1] = parse_percent(&args)?,
            "HEALTHBONUS_ELITE" => data.balance.health_bonus[2] = parse_percent(&args)?,
            "HEALTHBONUS_HEROIC" => data.balance.health_bonus[3] = parse_percent(&args)?,
            "HUMANSOLOPLAYERHEALTHBONUS_EASY" => {
                data.balance.solo_player_health_bonus_for_difficulty[0][0] = parse_percent(&args)?;
            }
            "HUMANSOLOPLAYERHEALTHBONUS_NORMAL" => {
                data.balance.solo_player_health_bonus_for_difficulty[0][1] = parse_percent(&args)?;
            }
            "HUMANSOLOPLAYERHEALTHBONUS_HARD" => {
                data.balance.solo_player_health_bonus_for_difficulty[0][2] = parse_percent(&args)?;
            }
            "AISOLOPLAYERHEALTHBONUS_EASY" => {
                data.balance.solo_player_health_bonus_for_difficulty[1][0] = parse_percent(&args)?;
            }
            "AISOLOPLAYERHEALTHBONUS_NORMAL" => {
                data.balance.solo_player_health_bonus_for_difficulty[1][1] = parse_percent(&args)?;
            }
            "AISOLOPLAYERHEALTHBONUS_HARD" => {
                data.balance.solo_player_health_bonus_for_difficulty[1][2] = parse_percent(&args)?;
            }
            "DEFAULTSTRUCTURERUBBLEHEIGHT" => {
                data.economy.default_structure_rubble_height = parse_real(&args)?;
            }
            "FIXEDSEED" => data.diagnostics.fixed_seed = parse_int(&args)?,
            "SHELLMAPNAME" => data.media.shell_map_name = parse_string(&args)?,
            "SHELLMAPON" => data.media.shell_map_on = parse_bool(&args)?,
            "PLAYINTRO" => data.media.play_intro = parse_bool(&args)?,
            "FIREWALLBEHAVIOR" => data.connections.firewall_behavior = parse_u32(&args)?,
            "FIREWALLPORTOVERRIDE" => data.connections.firewall_port_override = parse_u32(&args)?,
            "FIREWALLPORTALLOCATIONDELTA" => {
                data.connections.firewall_port_allocation_delta = parse_i16(&args)?;
            }
            "GROUPSELECTMINSELECTSIZE" => data.controls.group_select_min_select_size = parse_int(&args)?,
            "GROUPSELECTVOLUMEBASE" => data.controls.group_select_volume_base = parse_real(&args)?,
            "GROUPSELECTVOLUMEINCREMENT" => data.controls.group_select_volume_increment = parse_real(&args)?,
            "MAXUNITSELECTSOUNDS" => data.controls.max_unit_select_sounds = parse_int(&args)?,
            "SELECTIONFLASHSATURATIONFACTOR" => {
                data.controls.selection_flash_saturation_factor = parse_real(&args)?;
            }
            "SELECTIONFLASHHOUSECOLOR" => data.controls.selection_flash_house_color = parse_bool(&args)?,
            "CAMERAAUDIBLERADIUS" => data.camera.camera_audible_radius = parse_real(&args)?,
            "GROUPMOVECLICKTOGATHERAREAFACTOR" => {
                data.controls.group_move_click_to_gather_factor = parse_real(&args)?;
            }
            "SHAKESUBTLEINTENSITY" => data.shake.shake_subtle_intensity = parse_real(&args)?,
            "SHAKENORMALINTENSITY" => data.shake.shake_normal_intensity = parse_real(&args)?,
            "SHAKESTRONGINTENSITY" => data.shake.shake_strong_intensity = parse_real(&args)?,
            "SHAKESEVEREINTENSITY" => data.shake.shake_severe_intensity = parse_real(&args)?,
            "SHAKECINEEXTREMEINTENSITY" => data.shake.shake_cine_extreme_intensity = parse_real(&args)?,
            "SHAKECINEINSANEINTENSITY" => data.shake.shake_cine_insane_intensity = parse_real(&args)?,
            "MAXSHAKEINTENSITY" => data.shake.max_shake_intensity = parse_real(&args)?,
            "MAXSHAKERANGE" => data.shake.max_shake_range = parse_real(&args)?,
            "SELLPERCENTAGE" => data.economy.sell_percentage = parse_percent(&args)?,
            "BASEREGENHEALTHPERCENTPERSECOND" => {
                data.economy.base_regen_health_percent_per_second = parse_percent(&args)?;
            }
            "BASEREGENDELAY" => data.economy.base_regen_delay = parse_duration_u32(&args)?,
            "PRISONBOUNTYMULTIPLIER" => data.balance.prison_bounty_multiplier = parse_real(&args)?,
            "PRISONBOUNTYTEXTCOLOR" => {
                (data.balance.prison_bounty_text_color, data.balance.prison_bounty_text_alpha) =
                    parse_color_int(&args)?;
            }
            "SPECIALPOWERVIEWOBJECT" => {
                data.balance.special_power_view_object_name = parse_string(&args)?;
            }
            "STANDARDPUBLICBONE" => data.balance.standard_public_bones.push(parse_string(&args)?),
            "SHOWMETRICS" => data.diagnostics.show_metrics = parse_bool(&args)?,
            "DEFAULTSTARTINGCASH" => data.balance.default_starting_cash = parse_u32(&args)?,
            "SHROUDCOLOR" => data.hud.shroud_color = parse_rgb_color(&args)?,
            "CLEARALPHA" => data.hud.clear_alpha = parse_u8(&args)?,
            "FOGALPHA" => data.hud.fog_alpha = parse_u8(&args)?,
            "SHROUDALPHA" => data.hud.shroud_alpha = parse_u8(&args)?,
            "HOTKEYTEXTCOLOR" => {
                (data.hot_key_text_color, data.hot_key_text_alpha) = parse_color_int(&args)?;
            }
            "POWERBARBASE" => data.hud.power_bar_base = parse_int(&args)?,
            "POWERBARINTERVALS" => data.hud.power_bar_intervals = parse_real(&args)?,
            "POWERBARYELLOWRANGE" => data.hud.power_bar_yellow_range = parse_int(&args)?,
            "UNLOOKPERSISTDURATION" => data.balance.unlook_persist_duration = parse_duration_u32(&args)?,
            "NETWORKFPSHISTORYLENGTH" => data.connections.network_fps_history_length = parse_u32(&args)?,
            "NETWORKLATENCYHISTORYLENGTH" => {
                data.connections.network_latency_history_length = parse_u32(&args)?
            }
            "NETWORKRUNAHEADMETRICSTIME" => {
                data.connections.network_run_ahead_metrics_time = parse_u32(&args)?;
            }
            "NETWORKCUSHIONHISTORYLENGTH" => {
                data.connections.network_cushion_history_length = parse_u32(&args)?;
            }
            "NETWORKRUNAHEADSLACK" => data.connections.network_run_ahead_slack = parse_u32(&args)?,
            "NETWORKKEEPALIVEDELAY" => data.connections.network_keep_alive_delay = parse_u32(&args)?,
            "NETWORKDISCONNECTTIME" => data.connections.network_disconnect_time = parse_u32(&args)?,
            "NETWORKPLAYERTIMEOUTTIME" => data.connections.network_player_timeout_time = parse_u32(&args)?,
            "NETWORKDISCONNECTSCREENNOTIFYTIME" => {
                data.connections.network_disconnect_screen_notify_time = parse_u32(&args)?;
            }
            "KEYBOARDCAMERAROTATESPEED" => data.camera.keyboard_camera_rotate_speed = parse_real(&args)?,
            "PLAYSTATS" => data.developer.play_stats = parse_int(&args)?,
            "WEAPONBONUS" => data.balance.weapon_bonus_entries.push(parse_weapon_bonus(&args)?),
            "LEVELGAINANIMATIONNAME" => data.markers.level_gain_animation_name = parse_string(&args)?,
            "LEVELGAINANIMATIONTIME" => {
                data.markers.level_gain_animation_display_time_in_seconds = parse_real(&args)?;
            }
            "LEVELGAINANIMATIONZRISE" => {
                data.markers.level_gain_animation_z_rise_per_second = parse_real(&args)?;
            }
            "GETHEALEDANIMATIONNAME" => data.markers.get_healed_animation_name = parse_string(&args)?,
            "GETHEALEDANIMATIONTIME" => {
                data.markers.get_healed_animation_display_time_in_seconds = parse_real(&args)?;
            }
            "GETHEALEDANIMATIONZRISE" => {
                data.markers.get_healed_animation_z_rise_per_second = parse_real(&args)?;
            }
            _ => {
                #[cfg(any(debug_assertions, feature = "internal"))]
                if debug_fields::parse_field(key, &args, data)? {
                    continue;
                }
                log::error!("GameData has no field named {key}");
                return Err(INIError::UnknownToken);
            }
        }
    }
    let _ = data.set_time_of_day(data.lighting.time_of_day);
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum LightingTarget {
    Terrain,
    Objects,
}

#[derive(Debug, Clone, Copy)]
enum LightingField {
    Ambient,
    Diffuse,
    LightPos,
}

fn parse_lighting_token(key: &str) -> Option<(LightingTarget, usize, usize, LightingField)> {
    let (target, rest) = if let Some(remainder) = key.strip_prefix("TerrainLighting") {
        (LightingTarget::Terrain, remainder)
    } else if let Some(remainder) = key.strip_prefix("TerrainObjectsLighting") {
        (LightingTarget::Objects, remainder)
    } else {
        return None;
    };

    let (rest, light_index) = parse_light_index(rest)?;
    let (time_index, field) = parse_time_field(rest)?;
    if matches!(field, LightingField::LightPos) {
        return None;
    }

    Some((target, time_index, light_index, field))
}

fn parse_lighting_pos_token(key: &str) -> Option<(LightingTarget, usize, usize)> {
    let (target, rest) = if let Some(remainder) = key.strip_prefix("TerrainLighting") {
        (LightingTarget::Terrain, remainder)
    } else if let Some(remainder) = key.strip_prefix("TerrainObjectsLighting") {
        (LightingTarget::Objects, remainder)
    } else {
        return None;
    };

    let (rest, light_index) = parse_light_index(rest)?;
    let (time_index, field) = parse_time_field(rest)?;
    if !matches!(field, LightingField::LightPos) {
        return None;
    }

    Some((target, time_index, light_index))
}

fn parse_infantry_light_token(key: &str) -> Option<usize> {
    key.strip_prefix("InfantryLight")
        .and_then(|rest| rest.strip_suffix("Scale"))
        .and_then(time_index_from_name)
}

fn parse_light_index(rest: &str) -> Option<(&str, usize)> {
    if let Some(stripped) = rest.strip_suffix('2') {
        return Some((stripped, 1));
    }
    if let Some(stripped) = rest.strip_suffix('3') {
        return Some((stripped, 2));
    }
    Some((rest, 0))
}

fn parse_time_field(rest: &str) -> Option<(usize, LightingField)> {
    let (time_name, field_name) = if let Some(remainder) = rest.strip_prefix("Morning") {
        ("MORNING", remainder)
    } else if let Some(remainder) = rest.strip_prefix("Afternoon") {
        ("AFTERNOON", remainder)
    } else if let Some(remainder) = rest.strip_prefix("Evening") {
        ("EVENING", remainder)
    } else if let Some(remainder) = rest.strip_prefix("Night") {
        ("NIGHT", remainder)
    } else {
        return None;
    };

    let time_index = time_index_from_name(time_name)?;
    let field = match field_name {
        "Ambient" => LightingField::Ambient,
        "Diffuse" => LightingField::Diffuse,
        "LightPos" => LightingField::LightPos,
        _ => return None,
    };

    Some((time_index, field))
}

fn time_index_from_name(name: &str) -> Option<usize> {
    match name.to_ascii_uppercase().as_str() {
        "MORNING" => Some(1),
        "AFTERNOON" => Some(2),
        "EVENING" => Some(3),
        "NIGHT" => Some(4),
        _ => None,
    }
}

fn parse_indexed_suffix(key: &str, prefix: &str) -> Option<usize> {
    let suffix = key.strip_prefix(prefix)?;
    let index = suffix.parse::<usize>().ok()?;
    if index == 0 || index > MAX_WATER_GRID_SETTINGS {
        return None;
    }
    Some(index - 1)
}

pub(super) fn parse_bool(args: &[&str]) -> INIResult<bool> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_bool(value)
}

fn parse_bool_as_f32(args: &[&str]) -> INIResult<f32> {
    Ok(if parse_bool(args)? { 1.0 } else { 0.0 })
}

pub(super) fn parse_int(args: &[&str]) -> INIResult<i32> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_int(value)
}

pub(super) fn parse_u32(args: &[&str]) -> INIResult<u32> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_unsigned_int(value)
}

fn parse_u8(args: &[&str]) -> INIResult<u8> {
    let value = parse_u32(args)?;
    u8::try_from(value).map_err(|_| INIError::InvalidData)
}

fn parse_i16(args: &[&str]) -> INIResult<i16> {
    let value = parse_int(args)?;
    i16::try_from(value).map_err(|_| INIError::InvalidData)
}

pub(super) fn parse_real(args: &[&str]) -> INIResult<f32> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_real(value)
}

fn parse_string(args: &[&str]) -> INIResult<String> {
    let joined = args.join(" ");
    INI::parse_ascii_string(&joined)
}

fn parse_percent(args: &[&str]) -> INIResult<f32> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_percent_to_real(value)
}

fn parse_angle(args: &[&str]) -> INIResult<f32> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_angle_real(value)
}

fn parse_acceleration(args: &[&str]) -> INIResult<f32> {
    let value = parse_real(args)?;
    Ok(INI::convert_acceleration_secs_to_frames(value))
}

fn parse_duration_u32(args: &[&str]) -> INIResult<u32> {
    let value = parse_u32(args)? as f32;
    Ok(INI::convert_duration_msecs_to_frames(value).ceil() as u32)
}

pub(super) fn parse_rgb_color(args: &[&str]) -> INIResult<RGBColor> {
    let (r, g, b) = INI::parse_rgb_color(args)?;
    Ok(RGBColor::new(r, g, b))
}

pub(super) fn parse_color_int(args: &[&str]) -> INIResult<(RGBColor, u8)> {
    let mut tokens = args.iter().copied();
    let mut colors = [0_u8, 0, 0, 255];
    for (index, expected) in ["R", "G", "B", "A"].into_iter().enumerate() {
        let Some(token) = tokens.next() else {
            if index == 3 {
                break;
            }
            return Err(INIError::InvalidData);
        };
        let (key, value) = match token.split_once(':') {
            Some((key, "")) => (key, tokens.next().ok_or(INIError::InvalidData)?),
            Some(pair) => pair,
            None => (token, tokens.next().ok_or(INIError::InvalidData)?),
        };
        if !key.eq_ignore_ascii_case(expected) {
            return Err(INIError::InvalidData);
        }
        colors[index] = value.parse().map_err(|_| INIError::InvalidData)?;
    }
    Ok((
        RGBColor::new(
            f32::from(colors[0]) / 255.0,
            f32::from(colors[1]) / 255.0,
            f32::from(colors[2]) / 255.0,
        ),
        colors[3],
    ))
}

fn parse_coord3d(args: &[&str]) -> INIResult<Coord3D> {
    let (x, y, z) = INI::parse_coord_3d(args)?;
    Ok(Coord3D::new(x, y, z))
}

fn parse_coord2d(args: &[&str]) -> INIResult<Coord2D> {
    let (x, y) = INI::parse_coord_2d(args)?;
    Ok(Coord2D::new(x, y))
}

fn parse_time_of_day(args: &[&str]) -> INIResult<TimeOfDay> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    match value.to_ascii_uppercase().as_str() {
        "NONE" | "INVALID" => Ok(TimeOfDay::Invalid),
        "MORNING" => Ok(TimeOfDay::Morning),
        "AFTERNOON" => Ok(TimeOfDay::Afternoon),
        "EVENING" => Ok(TimeOfDay::Evening),
        "NIGHT" => Ok(TimeOfDay::Night),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_weather(args: &[&str]) -> INIResult<Weather> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    match value.to_ascii_uppercase().as_str() {
        "NORMAL" => Ok(Weather::Normal),
        "SNOWY" => Ok(Weather::Snowy),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_body_damage_type(args: &[&str]) -> INIResult<BodyDamageType> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    match value.to_ascii_uppercase().as_str() {
        "PRISTINE" => Ok(BodyDamageType::Pristine),
        "DAMAGED" => Ok(BodyDamageType::Damaged),
        "REALLYDAMAGED" => Ok(BodyDamageType::ReallyDamaged),
        "RUBBLE" => Ok(BodyDamageType::Rubble),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_terrain_lod(args: &[&str]) -> INIResult<i32> {
    let value = args.first().ok_or(INIError::InvalidData)?;
    let lod = match value.to_ascii_uppercase().as_str() {
        "DISABLE" => 0,
        "LOW" => 1,
        "MEDIUM" => 2,
        "HIGH" => 3,
        _ => INI::parse_int(value)?,
    };
    Ok(lod)
}

fn parse_weapon_bonus(args: &[&str]) -> INIResult<WeaponBonusEntry> {
    if args.len() < 3 {
        return Err(INIError::InvalidData);
    }
    let condition = args[0].to_string();
    let field = args[1].to_string();
    let value_token = args[2];
    let value = if value_token.contains('%') {
        INI::parse_percent_to_real(value_token)?
    } else {
        INI::parse_real(value_token)?
    };

    Ok(WeaponBonusEntry {
        condition,
        field,
        value,
    })
}
