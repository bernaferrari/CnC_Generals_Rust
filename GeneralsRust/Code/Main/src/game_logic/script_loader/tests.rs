// Characterization and validation coverage for the map script loader fragments.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunky_player_starts_keep_sparse_authored_slots_and_rallies() {
        use game_engine::common::common_services::{CommonServices, with_common_services};
        use game_engine::common::system::DataChunkOutput;

        let services = std::sync::Arc::new(CommonServices::new());
        with_common_services(&services, || {
            let mut output = DataChunkOutput::new();
            output.open_data_chunk("ObjectsList", 3);
            for (id, name, x, y, z) in [
                (40, "Player_4_Start", 44.0, 18.0, 2.0),
                (14, "Player_1_Rally", 13.0, 11.0, 3.0),
                (33, "Player_3_Rally", 26.0, 18.0, 1.0),
                (20, "PlayerStart2", 22.0, 9.0, 0.0),
                (10, "Player_1_Start", 11.0, 9.0, 0.0),
                (99, "Player_0_Start", 31.0, 29.0, 0.0),
            ] {
                output.open_data_chunk("Object", 3);
                for value in [x, y, z, 0.0] {
                    output.write_real(value);
                }
                output.write_int(0);
                output.write_ascii_string("Waypoint");
                let mut fields = Dict::new();
                fields.set_int(NameKeyGenerator::name_to_key("waypointID"), id);
                fields.set_ascii_string(NameKeyGenerator::name_to_key("waypointName"), name);
                output.write_dict(&fields);
                output.close_data_chunk();
            }
            output.close_data_chunk();

            let map = ChunkyMap::decode(
                PathBuf::from("sparse-starts.map"),
                output.into_ckmp_bytes(),
            )
            .unwrap();
            assert_eq!(
                parse_player_start_waypoints_from_chunky(&map).unwrap(),
                vec![
                    (
                        0,
                        Coord3D::new(11.0, 9.0, 0.0),
                        Some(Coord3D::new(13.0, 11.0, 3.0)),
                    ),
                    (3, Coord3D::new(44.0, 18.0, 2.0), None),
                ],
            );
        });
    }

    #[test]
    fn same_path_reload_does_not_reuse_another_loads_document() {
        // C++ CachedFileInputStream belongs to a load operation, not a process cache.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replacement.map");
        let encode = |name: &str| {
            let mut bytes = b"CkMp".to_vec();
            bytes.extend_from_slice(&1i32.to_le_bytes());
            bytes.push(name.len() as u8);
            bytes.extend_from_slice(name.as_bytes());
            bytes.extend_from_slice(&1u32.to_le_bytes());
            bytes
        };
        std::fs::write(&path, encode("first")).unwrap();
        let first = load_chunky_map(path.to_str().unwrap()).unwrap().expect("chunky map");
        std::fs::write(&path, encode("second")).unwrap();
        let second = load_chunky_map(path.to_str().unwrap()).unwrap().expect("chunky map");
        assert_eq!(first.toc[&1], "first");
        assert_eq!(second.toc[&1], "second");
        // Retaining the first document while loading another never mutates its bytes.
        assert_ne!(first.bytes.as_ptr(), second.bytes.as_ptr());
    }

    fn push_f32s(buf: &mut Vec<u8>, values: [f32; 9]) {
        for v in values {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    #[test]
    fn global_lighting_keeps_objects_row_for_units_and_shadows() {
        // C++ WorldHeightMap.cpp:772-804 — terrain[0] then objects[0] per TOD.
        let mut payload = Vec::new();
        payload.extend_from_slice(&4i32.to_le_bytes()); // Night
        for tod in 0..4 {
            let t = tod as f32;
            push_f32s(
                &mut payload,
                [0.1 + t, 0.2, 0.3, 0.4, 0.5, 0.6, 1.0, 2.0, 3.0],
            );
            push_f32s(
                &mut payload,
                [0.9, 0.8, 0.7, 0.15, 0.25, 0.35, 9.0, 8.0, 7.0],
            );
        }
        let mut meta = MapMetadata::default();
        parse_lighting_payload_for_settings(1, &payload, &mut meta).expect("parse lighting");
        // Night = index 3 of the four TOD rows.
        assert_eq!(meta.ambient_color, Some([3.1, 0.2, 0.3]));
        assert_eq!(meta.sun_color, Some([0.4, 0.5, 0.6]));
        assert_eq!(meta.sun_direction, Some([1.0, 2.0, 3.0]));
        assert_eq!(meta.objects_ambient_color, Some([0.9, 0.8, 0.7]));
        assert_eq!(meta.objects_sun_color, Some([0.15, 0.25, 0.35]));
        assert_eq!(meta.objects_sun_direction, Some([9.0, 8.0, 7.0]));
        let mut world = crate::game_logic::GameLogic::new();
        world.apply_map_lighting(meta.lighting.as_ref().unwrap());
        let objects = &world.lighting_rules().objects[4][0];
        assert!((objects.ambient.r - 0.9).abs() < 1e-5);
        assert!((objects.light_pos.x - 9.0).abs() < 1e-5);
    }

    #[test]
    fn detached_weather_intent_does_not_mutate_foreign_snow_manager() {
        // C++ ScriptActions.cpp:3804 TheSnowManager->setVisible
        let snow = game_client::snow::initialize_snow_manager();
        snow.lock().expect("snow lock").set_visible(true);
        let mut logic = crate::game_logic::GameLogic::new();
        logic.set_weather_visible(false);
        assert!(!logic.weather_state().visible);
        assert!(
            snow.lock().expect("snow lock").is_visible(),
            "detached intent must not change another Client's snow"
        );
        logic.set_weather_visible(true);
        assert!(snow.lock().expect("snow lock").is_visible());
    }

    #[test]
    fn retail_shell_map_terrain_chunks_decode_when_present() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../windows_game/extracted_big_files_v2/MapsZH/Maps/ShellMapMD/ShellMapMD.map",
        );
        let Ok(raw) = std::fs::read(&path) else {
            return;
        };
        let bytes = decompress_map_bytes(&raw).expect("retail shell map decompression");
        let (toc, body_offset) = parse_chunk_toc(&bytes).expect("retail shell map TOC");
        let chunky = ChunkyMap {
            source: path,
            toc,
            body_offset,
            bytes,
        };
        let heightmap = parse_heightmap_data_from_chunky(&chunky)
            .expect("retail shell map heightmap parse")
            .expect("retail shell map embeds HeightMapData");
        assert_eq!((heightmap.width, heightmap.height), (315, 315));
        assert_eq!(heightmap.border_size, 70);
        assert_eq!(heightmap.data.len(), 315 * 315);
    }

    #[test]
    fn map_ini_extracts_only_particle_system_blocks() {
        // C++ GameLogic.cpp:2404-2408 loadMapINI dispatches ParticleSystem
        // blocks; mixed Object/Weather content must not be treated as particles.
        let mixed = "\
Object SomeUnit\n\
  KindOf = STRUCTURE\n\
End\n\
\n\
ParticleSystem MapSmoke\n\
  Priority = NONE\n\
End\n\
\n\
Weather\n\
  Snow = Yes\n\
End\n";
        let extracted = extract_map_ini_particle_system_blocks(mixed);
        assert!(extracted.contains("ParticleSystem MapSmoke"));
        assert!(extracted.contains("Priority = NONE"));
        assert!(!extracted.contains("Object SomeUnit"));
        assert!(!extracted.contains("Weather"));
        let mut owned = Vec::new();
        assert_eq!(collect_map_ini_particle_systems(mixed, &mut owned), 1);
        assert_eq!(owned, vec![extracted]);
    }

    #[test]
    fn map_ini_weather_overlay_sets_snow_enabled() {
        // C++ GameLogic.cpp:2407-2408 loadMapINI CREATE_OVERRIDES Weather.
        let mixed = "\
Object SomeUnit\n\
  KindOf = STRUCTURE\n\
End\n\
\n\
ParticleSystem MapSmoke\n\
  Priority = NONE\n\
End\n\
\n\
Weather\n\
  SnowEnabled = Yes\n\
End\n";
        let extracted = extract_map_ini_weather_blocks(mixed);
        assert!(extracted.contains("Weather"));
        assert!(extracted.contains("SnowEnabled = Yes"));
        assert!(!extracted.contains("ParticleSystem"));
        assert!(!extracted.contains("Object SomeUnit"));
        assert!(overlay_map_ini_weather(mixed));
        assert!(
            game_engine::common::ini::ini_weather::is_snow_enabled(),
            "map.ini Weather SnowEnabled must reach TheWeatherSetting"
        );
    }

    #[test]
    fn map_ini_create_overrides_applies_command_set() {
        // C++ loadMapINI full table: CommandSet CREATE_OVERRIDES must apply
        // even when mixed Object/Weather content is present.
        // C++ CommandSet::parseCommandButton resolves already-loaded buttons.
        // Make that precondition explicit instead of depending on earlier tests.
        {
            let mut ui =
                game_engine::common::common_services::common_services().ini.ui_defs.write_arc();
            let control_bar = &mut ui.control_bar;
            for name in [
                "Command_ConstructAmericaPowerPlant",
                "Command_ConstructAmericaBarracks",
            ] {
                if control_bar.find_command_button_resolved(name).is_none() {
                    control_bar.new_command_button(name.to_string());
                }
            }
        }
        let mixed = "\
Object SomeUnit\n\
  KindOf = STRUCTURE\n\
End\n\
\n\
CommandSet MapIniDozerCommandSet\n\
  1 = Command_ConstructAmericaPowerPlant\n\
  2 = Command_ConstructAmericaBarracks\n\
End\n\
\n\
Upgrade MapIniRangerCapture\n\
  DisplayName = MapOverrideCapture\n\
End\n\
\n\
Weather\n\
  SnowEnabled = Yes\n\
End\n";
        let mut definitions = MapDefinitionTables::default();
        definitions.upgrades.init();
        overlay_map_definitions(mixed, &mut definitions, Default::default(), None, None).unwrap();

        // An upgrade that only the map knows gets a bit of its own.
        let upgrade = definitions.upgrades.find_upgrade("MapIniRangerCapture").unwrap();
        assert_eq!(upgrade.get_display_name().as_str(), "MapOverrideCapture");
        let mask = upgrade.get_mask().bits();
        assert_eq!(mask.count_ones(), 1);
        for other in definitions.upgrades.get_all_upgrades() {
            if other.get_name().as_str() != "MapIniRangerCapture" {
                assert_eq!(other.get_mask().bits() & mask, 0, "{} shares the bit", other.get_name());
            }
        }
        let ui_guard = game_engine::common::common_services::common_services()
            .ini
            .ui_defs
            .read_arc();
        let manager = &ui_guard.command_set;
        let set = manager
            .find_command_set_resolved("MapIniDozerCommandSet")
            .expect("map.ini CommandSet override must reach TheControlBar table");
        assert_eq!(
            set.get_button_at_position(0).map(String::as_str),
            Some("Command_ConstructAmericaPowerPlant")
        );
        assert_eq!(
            set.get_button_at_position(1).map(String::as_str),
            Some("Command_ConstructAmericaBarracks")
        );
    }

    #[test]
    fn world_weather_and_object_weather_values_match_cpp() {
        assert_eq!(parse_world_weather_value("1"), Some(1));
        assert_eq!(parse_world_weather_value("SNOWY"), Some(1));
        assert_eq!(parse_world_weather_value("0"), Some(0));
        assert_eq!(parse_object_weather_value("2"), Some(2));
        assert_eq!(parse_object_weather_value("1"), Some(1));
        assert_eq!(parse_object_weather_value("FORCE_NORMAL"), Some(1));
        assert_eq!(parse_object_weather_value("FORCE_SNOW"), Some(2));
        assert!(resolve_object_weather_snow(0, true));
        assert!(!resolve_object_weather_snow(1, true));
        assert!(resolve_object_weather_snow(2, false));
        assert!(resolve_object_weather_snow(3, true));
        assert!(!resolve_object_weather_snow(-1, false));
    }

    #[test]
    fn world_info_weather_int_parses_snowy() {
        // C++ WorldHeightMap.cpp:743-746 TheKey_weather → WEATHER_SNOWY=1.
        let mut toc = HashMap::new();
        toc.insert(1, "WorldInfo".to_string());
        toc.insert(6, "weather".to_string());
        let chunky = ChunkyMap {
            source: PathBuf::from("SyntheticSnow.map"),
            toc,
            body_offset: 0,
            bytes: chunk(1, 1, &dict_int(6, 1)),
        };
        assert_eq!(
            parse_runtime_weather_from_chunky(&chunky).expect("weather parse"),
            Some(1)
        );
        assert_eq!(
            parse_runtime_water_height_from_chunky(&chunky).expect("water parse"),
            None
        );
    }

    #[test]
    fn lone_eagle_fast_chunky_parses_in_under_five_seconds() {
        // Smoke hangs inside sync_legacy_runtime_from_fast_chunky after
        // "Fast legacy runtime sync started". Isolate CPU parse from
        // THE_TERRAIN_LOGIC / SidesList / PlayerList / TeamFactory / FileSystem
        // locks. Contended-lock fail-open is covered separately.
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../../windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
        );
        let Ok(raw) = std::fs::read(&path) else {
            eprintln!("lone_eagle_fast_chunky: map missing at {}", path.display());
            return;
        };
        let _common = game_engine::common::common_services::CommonServicesScope::new();
        let started = std::time::Instant::now();
        let bytes = decompress_map_bytes(&raw).expect("Lone Eagle decompress");
        let decompress_s = started.elapsed();
        let (toc, body_offset) = parse_chunk_toc(&bytes).expect("Lone Eagle TOC");
        let chunky = ChunkyMap {
            source: path,
            toc,
            body_offset,
            bytes,
        };
        let t = std::time::Instant::now();
        let heightmap = parse_heightmap_data_from_chunky(&chunky).expect("heightmap");
        let heightmap_s = t.elapsed();
        let t = std::time::Instant::now();
        let blend = heightmap
            .as_ref()
            .and_then(|hm| parse_blend_tile_data_from_chunky(&chunky, hm).ok().flatten());
        let blend_s = t.elapsed();
        let t = std::time::Instant::now();
        let roads = TerrainRoadCollection::new();
        let (wp, links, bridges, road_segs) =
            parse_runtime_map_objects_bundle_from_chunky(&chunky, &roads)
                .expect("objects bundle");
        let objects_s = t.elapsed();
        let t = std::time::Instant::now();
        let _ = parse_runtime_water_height_from_chunky(&chunky).expect("water");
        let water_s = t.elapsed();
        let t = std::time::Instant::now();
        let polys = parse_runtime_polygon_triggers_from_chunky(&chunky, [0.0; 2]).expect("polygons");
        let polygons_s = t.elapsed();
        let t = std::time::Instant::now();
        let sides = parse_runtime_sides_from_chunky(&chunky).expect("sides");
        let sides_s = t.elapsed();
        let t = std::time::Instant::now();
        let settings = parse_map_settings_from_chunky(&chunky).expect("settings");
        let settings_s = t.elapsed();
        let elapsed = started.elapsed();
        eprintln!(
            "lone_eagle_cpu_parse decompress={:?} heightmap={:?} blend={:?} objects_bundle={:?} (wp={} links={} bridges={} roads={}) water={:?} polygons={:?} (n={}) sides={:?} (sides={} teams={}) settings={:?} (objects={}) total={:?}",
            decompress_s,
            heightmap_s,
            blend_s,
            objects_s,
            wp.len(),
            links.len(),
            bridges.len(),
            road_segs.len(),
            water_s,
            polygons_s,
            polys.len(),
            sides_s,
            sides.side_dicts.len(),
            sides.team_dicts.len(),
            settings_s,
            settings.objects.len(),
            elapsed
        );
        assert!(
            elapsed.as_secs_f32() < 5.0,
            "Lone Eagle CPU parse took {:?}; hang is not parse",
            elapsed
        );
        assert!(heightmap.is_some(), "Lone Eagle must embed HeightMapData");
        assert!(blend.is_some(), "Lone Eagle must embed BlendTileData");
    }

    #[test]
    fn lone_eagle_live_path_reuses_one_chunky_decode() {
        // C++ TerrainLogic::loadMap (TerrainLogic.cpp:1248-1262) opens the
        // .map once via CachedFileInputStream. The live Rust load_map used
        // to inspect + load_chunky_map + parse_player_start_waypoints +
        // load_map_scripts, each RefPack-decoding Lone Eagle again.
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../../windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
        );
        if !path.is_file() {
            return;
        }
        let map_name = path.to_string_lossy();
        let chunky = load_chunky_map(map_name.as_ref())
            .expect("load Lone Eagle")
            .expect("Lone Eagle present");
        let _ = inspect_map_chunks_from_chunky(&chunky);
        let meta = parse_map_settings_from_chunky(&chunky).expect("settings from chunky");
        let bytes_pointer = chunky.bytes.as_ptr();
        let _ = parse_player_start_waypoints_from_chunky(&chunky).expect("starts from document");
        let _ = load_map_scripts_from_chunky_with_templates(&chunky, &ScriptTemplateLookup::default()).expect("scripts from document");
        assert_eq!(
            chunky.bytes.as_ptr(),
            bytes_pointer,
            "parsers borrow the same owned decode"
        );
        assert!(
            !meta.objects.is_empty() || !meta.start_waypoints.is_empty(),
            "Lone Eagle settings must carry placements or starts"
        );
    }

    fn chunk(id: u32, version: u16, payload: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as i32).to_le_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    fn ascii(value: &str, out: &mut Vec<u8>) {
        out.extend_from_slice(&(value.len() as u16).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
    }

    fn blend_tile_info(blend_ndx: i32, out: &mut Vec<u8>) {
        out.extend_from_slice(&blend_ndx.to_le_bytes());
        out.extend_from_slice(&[0u8; 6]); // horiz, vert, right/left diag, inverted, long_diagonal
        out.extend_from_slice(&(-1i32).to_le_bytes()); // custom_blend_edge_class
        out.extend_from_slice(&0i32.to_le_bytes()); // flag
    }

    #[test]
    fn blend_tile_data_parser_recovers_packed_tile_indices_and_texture_classes() {
        let mut toc = HashMap::new();
        toc.insert(1, "HeightMapData".to_string());
        toc.insert(2, "BlendTileData".to_string());

        let mut height_payload = Vec::new();
        height_payload.extend_from_slice(&2i32.to_le_bytes());
        height_payload.extend_from_slice(&2i32.to_le_bytes());
        height_payload.extend_from_slice(&0i32.to_le_bytes());
        height_payload.extend_from_slice(&1i32.to_le_bytes());
        height_payload.extend_from_slice(&2i32.to_le_bytes());
        height_payload.extend_from_slice(&2i32.to_le_bytes());
        height_payload.extend_from_slice(&4i32.to_le_bytes());
        height_payload.extend_from_slice(&[1, 2, 3, 4]);

        let mut blend_payload = Vec::new();
        blend_payload.extend_from_slice(&4i32.to_le_bytes());
        for value in [0i16, 4, 8, 12] {
            blend_payload.extend_from_slice(&value.to_le_bytes());
        }
        for value in [1i16, 2, 3, 4] {
            blend_payload.extend_from_slice(&value.to_le_bytes());
        }
        blend_payload.extend_from_slice(&[0u8; 8]);
        blend_payload.extend_from_slice(&[0u8; 8]);
        blend_payload.extend_from_slice(&[0u8; 2]);
        blend_payload.extend_from_slice(&16i32.to_le_bytes());
        blend_payload.extend_from_slice(&5i32.to_le_bytes());
        blend_payload.extend_from_slice(&1i32.to_le_bytes());
        blend_payload.extend_from_slice(&1i32.to_le_bytes());
        blend_payload.extend_from_slice(&4i32.to_le_bytes());
        blend_payload.extend_from_slice(&4i32.to_le_bytes());
        blend_payload.extend_from_slice(&2i32.to_le_bytes());
        blend_payload.extend_from_slice(&0i32.to_le_bytes());
        ascii("Grass", &mut blend_payload);
        blend_payload.extend_from_slice(&0i32.to_le_bytes()); // edge tiles
        blend_payload.extend_from_slice(&0i32.to_le_bytes()); // edge classes
        for ndx in 1..5 {
            blend_tile_info(ndx, &mut blend_payload);
        }

        let mut bytes = Vec::new();
        bytes.extend_from_slice(&chunk(1, 4, &height_payload));
        bytes.extend_from_slice(&chunk(2, 8, &blend_payload));

        let chunky = ChunkyMap {
            source: PathBuf::from("Synthetic.map"),
            toc,
            body_offset: 0,
            bytes,
        };

        let heightmap = parse_heightmap_data_from_chunky(&chunky)
            .unwrap()
            .expect("heightmap should parse");
        let blend = parse_blend_tile_data_from_chunky(&chunky, &heightmap)
            .unwrap()
            .expect("blend data should parse");

        assert_eq!(blend.tile_ndxes, vec![0, 4, 8, 12]);
        assert_eq!(blend.blend_tile_ndxes, vec![1, 2, 3, 4]);
        assert_eq!(blend.extra_blend_tile_ndxes, vec![0, 0, 0, 0]);
        assert_eq!(blend.texture_classes.len(), 1);
        assert_eq!(blend.texture_classes[0].first_tile, 4);
        assert_eq!(blend.texture_classes[0].num_tiles, 4);
        assert_eq!(blend.texture_classes[0].width, 2);
        assert_eq!(blend.texture_classes[0].name, "Grass");
    }

    #[test]
    fn extra_blend_tile_ndxes_are_stored_on_parse_and_assign() {
        let mut toc = HashMap::new();
        toc.insert(1, "HeightMapData".to_string());
        toc.insert(2, "BlendTileData".to_string());

        let mut height_payload = Vec::new();
        height_payload.extend_from_slice(&2i32.to_le_bytes());
        height_payload.extend_from_slice(&2i32.to_le_bytes());
        height_payload.extend_from_slice(&0i32.to_le_bytes());
        height_payload.extend_from_slice(&1i32.to_le_bytes());
        height_payload.extend_from_slice(&2i32.to_le_bytes());
        height_payload.extend_from_slice(&2i32.to_le_bytes());
        height_payload.extend_from_slice(&4i32.to_le_bytes());
        height_payload.extend_from_slice(&[1, 2, 3, 4]);

        let mut blend_payload = Vec::new();
        blend_payload.extend_from_slice(&4i32.to_le_bytes());
        for value in [0i16, 4, 8, 12] {
            blend_payload.extend_from_slice(&value.to_le_bytes());
        }
        for value in [1i16, 2, 3, 4] {
            blend_payload.extend_from_slice(&value.to_le_bytes());
        }
        for value in [5i16, 6, 7, 8] {
            blend_payload.extend_from_slice(&value.to_le_bytes());
        }
        for value in [1i16, -1, 2, 0] {
            blend_payload.extend_from_slice(&value.to_le_bytes());
        }
        blend_payload.extend_from_slice(&[0u8; 2]);
        blend_payload.extend_from_slice(&16i32.to_le_bytes());
        blend_payload.extend_from_slice(&9i32.to_le_bytes());
        blend_payload.extend_from_slice(&2i32.to_le_bytes());
        blend_payload.extend_from_slice(&1i32.to_le_bytes());
        blend_payload.extend_from_slice(&4i32.to_le_bytes());
        blend_payload.extend_from_slice(&4i32.to_le_bytes());
        blend_payload.extend_from_slice(&2i32.to_le_bytes());
        blend_payload.extend_from_slice(&0i32.to_le_bytes());
        ascii("Grass", &mut blend_payload);
        blend_payload.extend_from_slice(&0i32.to_le_bytes()); // edge tiles
        blend_payload.extend_from_slice(&0i32.to_le_bytes()); // edge classes
        for ndx in 1..9 {
            blend_tile_info(ndx, &mut blend_payload);
        }
        blend_payload.extend_from_slice(&4i32.to_le_bytes());
        for value in [0.0f32, 0.0, 0.03125, -0.03125, 0.0625, -0.0625, 0.0, -0.03125] {
            blend_payload.extend_from_slice(&value.to_le_bytes());
        }
        blend_payload.extend_from_slice(&[1, 0]);

        let mut bytes = Vec::new();
        bytes.extend_from_slice(&chunk(1, 4, &height_payload));
        bytes.extend_from_slice(&chunk(2, 8, &blend_payload));

        let chunky = ChunkyMap {
            source: PathBuf::from("SyntheticExtraBlend.map"),
            toc,
            body_offset: 0,
            bytes,
        };

        let heightmap = parse_heightmap_data_from_chunky(&chunky)
            .unwrap()
            .expect("heightmap should parse");
        let blend = parse_blend_tile_data_from_chunky(&chunky, &heightmap)
            .unwrap()
            .expect("blend data should parse");

        assert_eq!(blend.extra_blend_tile_ndxes, vec![5, 6, 7, 8]);
        assert_eq!(blend.cliff_info_ndxes, vec![1, 0, 0, 0]);
        assert_eq!(blend.cliff_info[0].tile_index, 4);
        assert_eq!(blend.cliff_info[0].u, [0.0, 0.03125, 0.0625, 0.0]);
        assert!(blend.cliff_info[0].flip);

        let mut frame = crate::game_logic::TerrainData::heightmap_from_logic_samples(
            None, 2, 2, 0, &[1, 2, 3, 4],
        ).unwrap();
        crate::game_logic::terrain::apply_blend_tile_data(&mut frame, &blend);
        assert_eq!(frame.cliff_info_ndxes, [1, 0, 0, 0]);
        assert_eq!(frame.cliff_info[1], blend.cliff_info[0]);
        assert_eq!(frame.extra_blend_tile_ndxes, [5, 6, 7, 8]);
        let received = frame.to_height_map();
        assert_eq!(received.cliff_info_ndxes, vec![1, 0, 0, 0]);
        assert_eq!(received.cliff_info[1].tile_index, 4);
        assert_eq!(received.cliff_info[1].u2, 0.0625);
        assert!(received.cliff_info[1].flip);
        let mut hm = received;
        hm.assign_extra_blend_tile_ndxes(blend.extra_blend_tile_ndxes.clone());
        assert_eq!(hm.extra_blend_tile_ndxes, vec![5, 6, 7, 8]);
        assert_eq!(hm.get_extra_blend_tile_index(0, 0), 5);
        assert_eq!(hm.get_extra_blend_tile_index(1, 1), 8);
    }

    fn dict_int(toc_id: u32, value: i32) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1u16.to_le_bytes());
        let key_and_type = (toc_id << 8) | 1;
        bytes.extend_from_slice(&(key_and_type as i32).to_le_bytes());
        bytes.extend_from_slice(&value.to_le_bytes());
        bytes
    }

    fn dict_real(toc_id: u32, value: f32) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1u16.to_le_bytes());
        let key_and_type = (toc_id << 8) | 2;
        bytes.extend_from_slice(&(key_and_type as i32).to_le_bytes());
        bytes.extend_from_slice(&value.to_le_bytes());
        bytes
    }

    fn icoord(x: i32, y: i32, z: i32, out: &mut Vec<u8>) {
        out.extend_from_slice(&x.to_le_bytes());
        out.extend_from_slice(&y.to_le_bytes());
        out.extend_from_slice(&z.to_le_bytes());
    }

    fn object_endpoint(x: f32, y: f32, z: f32, flags: i32, name: &str) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&x.to_le_bytes());
        payload.extend_from_slice(&y.to_le_bytes());
        payload.extend_from_slice(&z.to_le_bytes());
        payload.extend_from_slice(&0f32.to_le_bytes());
        payload.extend_from_slice(&flags.to_le_bytes());
        ascii(name, &mut payload);
        payload
    }

    #[test]
    fn live_fast_path_parses_water_polygons_and_bridge_endpoints() {
        // C++ PolygonTrigger::ParsePolygonTriggersDataChunk + WorldInfo waterHeight
        // + W3DBridgeBuffer::addBridge → TerrainLogic::addBridgeToLogic.
        // Pre-fix live MapData hard-coded water_height: None / polygon_triggers: Vec::new()
        // and never called add_bridge_to_logic.
        let mut toc = HashMap::new();
        toc.insert(1, "WorldInfo".to_string());
        toc.insert(2, "PolygonTriggers".to_string());
        toc.insert(3, "ObjectsList".to_string());
        toc.insert(4, "Object".to_string());
        toc.insert(5, "waterHeight".to_string());

        let mut polygon_payload = Vec::new();
        polygon_payload.extend_from_slice(&1i32.to_le_bytes());
        ascii("Lake", &mut polygon_payload);
        ascii("water", &mut polygon_payload);
        polygon_payload.extend_from_slice(&3i32.to_le_bytes());
        polygon_payload.push(1);
        polygon_payload.push(0);
        polygon_payload.extend_from_slice(&0i32.to_le_bytes());
        polygon_payload.extend_from_slice(&4i32.to_le_bytes());
        icoord(0, 0, 12, &mut polygon_payload);
        icoord(40, 0, 12, &mut polygon_payload);
        icoord(40, 40, 12, &mut polygon_payload);
        icoord(0, 40, 12, &mut polygon_payload);

        use game_engine::map_object::{FLAG_BRIDGE_POINT1, FLAG_BRIDGE_POINT2};
        let mut objects_payload = Vec::new();
        objects_payload.extend_from_slice(&chunk(
            4,
            3,
            &object_endpoint(0.0, 0.0, 20.0, FLAG_BRIDGE_POINT1 as i32, "TestBridge"),
        ));
        objects_payload.extend_from_slice(&chunk(
            4,
            3,
            &object_endpoint(40.0, 0.0, 20.0, FLAG_BRIDGE_POINT2 as i32, "TestBridge"),
        ));
        objects_payload.extend_from_slice(&chunk(
            4,
            3,
            &object_endpoint(10.0, 0.0, 0.0, FLAG_ROAD_POINT1, "UnlistedRoad"),
        ));
        objects_payload.extend_from_slice(&chunk(
            4,
            3,
            &object_endpoint(15.0, 0.0, 0.0, 0, "OrdinaryActor"),
        ));

        let mut bytes = Vec::new();
        bytes.extend_from_slice(&chunk(1, 1, &dict_real(5, 7.5)));
        bytes.extend_from_slice(&chunk(2, 4, &polygon_payload));
        bytes.extend_from_slice(&chunk(3, 3, &objects_payload));

        let chunky = ChunkyMap {
            source: PathBuf::from("SyntheticWaterBridge.map"),
            toc,
            body_offset: 0,
            bytes,
        };

        let water_height = parse_runtime_water_height_from_chunky(&chunky)
            .expect("WorldInfo parse should fail-soft, not error")
            .expect("waterHeight must be recovered from WorldInfo");
        assert_eq!(water_height, 7.5);

        let triggers = parse_runtime_polygon_triggers_from_chunky(&chunky, [0.0; 2])
            .expect("PolygonTriggers parse should fail-soft, not error");
        assert_eq!(triggers.len(), 1);
        assert!(triggers[0].is_water_area());
        assert_eq!(triggers[0].get_trigger_name().as_str(), "Lake");
        assert_eq!(triggers[0].get_point(0).map(|p| p.z), Some(12));

        let roads = TerrainRoadCollection::default();
        let (_, _, bridges, _) = parse_runtime_map_objects_bundle_from_chunky(&chunky, &roads)
            .expect("bridge endpoints should pair");
        assert_eq!(bridges.len(), 1);
        assert_eq!(bridges[0].template_name, "TestBridge");
        assert_eq!(bridges[0].from.z, 20.0);
        assert_eq!(bridges[0].to.z, 20.0);

        let standard = parse_object_placements_from_chunky(&chunky, &roads).unwrap();
        let (combined, _, _) = parse_objects_list_for_settings_from_chunky(&chunky, &roads).unwrap();
        for objects in [standard, combined] {
            assert_eq!(objects.len(), 4);
            assert!(objects[..3].iter().all(PlacedObject::is_terrain_endpoint));
            assert_eq!(objects[3].template, "OrdinaryActor");
            assert!(!objects[3].is_terrain_endpoint());
        }

        let missing = ChunkyMap {
            source: PathBuf::from("Empty.map"),
            toc: HashMap::new(),
            body_offset: 0,
            bytes: Vec::new(),
        };
        assert_eq!(
            parse_runtime_water_height_from_chunky(&missing).unwrap(),
            None
        );
        assert!(
            parse_runtime_polygon_triggers_from_chunky(&missing, [0.0; 2])
                .unwrap()
                .is_empty()
        );

        let mut map_data = game_engine::map_data::MapData::new();
        map_data.water_height = Some(water_height);
        map_data.polygon_triggers = triggers;
        let mut models = game_engine::map_data::BridgeModels::default();
        map_data.bridges = bridges
            .into_iter()
            .map(|span| models.deck(span, crate::fixture_content::bridge_art::MODEL, 1.0, |_| {
                Ok(crate::fixture_content::bridge_art::model([-10.0, 10.0], 0.0))
            }).expect("authored bridge model"))
            .collect();
        let mut terrain = gamelogic::terrain::TerrainLogic::default();
        let mut owner = crate::game_logic::GameLogic::new();
        for (info, template) in terrain.map_state_mut().admit_authored(map_data).unwrap() {
            let host = |p: glam::Vec3| glam::Vec3::new(p.x, p.z, p.y);
            let layer = owner.pathfinding_system.grid.reserve_bridge_layer(
                host(info.from_left),
                host(info.from_right),
                host(info.to_left),
                host(info.to_right),
            );
            terrain.prepend_bridge_on_layer(
                info,
                template,
                generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32),
            );
        }
        assert_eq!(
            terrain
                .regions().get_water_handle(10.0, 10.0)
                .map(|handle| handle.get_current_height()),
            Some(12.0)
        );
        assert_eq!(
            terrain
                .geometry().bridges.first()
                .map(|bridge| bridge.get_bridge_template_name().as_str().to_string())
                .as_deref(),
            Some("TestBridge")
        );
    }

    #[test]
    fn owned_chunky_snapshot_decode_matches_serial_bytes() {
        use std::io::Write;

        fn write_single_file_big(
            path: &std::path::Path,
            virtual_path: &str,
            data: &[u8],
        ) {
            let mut file = std::fs::File::create(path).unwrap();
            let data_offset = 0x10 + 8 + virtual_path.len() + 1;
            let archive_size = data_offset + data.len();
            file.write_all(b"BIGF").unwrap();
            file.write_all(&(archive_size as u32).to_le_bytes()).unwrap();
            file.write_all(&1u32.to_be_bytes()).unwrap();
            file.write_all(&(data_offset as u32).to_be_bytes()).unwrap();
            file.write_all(&(data_offset as u32).to_be_bytes()).unwrap();
            file.write_all(&(data.len() as u32).to_be_bytes()).unwrap();
            file.write_all(virtual_path.as_bytes()).unwrap();
            file.write_all(&[0]).unwrap();
            file.write_all(data).unwrap();
        }

        let dir = tempfile::tempdir().unwrap();
        let map_name = format!("preload_probe_{}.map", std::process::id());
        let mut chunky_bytes = b"CkMp".to_vec();
        chunky_bytes.extend_from_slice(&0i32.to_le_bytes());
        write_single_file_big(&dir.path().join("maps.big"), &map_name, &chunky_bytes);

        let mut files = crate::assets::archive::ArchiveFileSystem::new();
        files.set_local_search_roots(Vec::new());
        files.load_big_file(dir.path().join("maps.big")).unwrap();
        let serial = load_owned_chunky_map(&mut files, &map_name)
            .unwrap()
            .expect("serial chunky decode");
        let snapshot = files.concurrent_read_snapshot();
        let preloaded = load_owned_chunky_map_from_snapshot(&snapshot, &map_name)
            .unwrap()
            .expect("snapshot chunky decode");

        assert_eq!(preloaded.source, serial.source);
        assert_eq!(preloaded.toc, serial.toc);
        assert_eq!(preloaded.body_offset, serial.body_offset);
        assert_eq!(preloaded.bytes, serial.bytes);
    }

    include!("owned_template_tests.rs");
    include!("map_name_key_tests.rs");
    include!("retail_script_key_tests.rs");
    include!("authored_definition_tests.rs");
}

#[cfg(test)]
mod locate_map_file_workspace_tests {

    #[test]
    fn find_map_file_resolves_shellmapmd_from_generals_ini_name() {
        let found = crate::game_logic::find_map_file(r"Maps\ShellMapMD\ShellMapMD.map")
            .or_else(|| crate::game_logic::find_map_file("ShellMapMD"));
        if found.is_none() {
            return;
        }
        let path = found.unwrap();
        assert!(
            path.is_file(),
            "resolved ShellMapMD must be a real file: {}",
            path.display()
        );
        assert!(
            path.to_string_lossy()
                .to_ascii_lowercase()
                .contains("shellmapmd"),
            "unexpected resolve {}",
            path.display()
        );
    }
}
