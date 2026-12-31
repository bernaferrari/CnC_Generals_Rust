//! Export map data from a frozen native frame. No running session is required.
use crate::assets::{BridgeAssets, f32_slice_b64, i16_slice_b64};
use crate::wire::{
    WireBlendTileInfo, WireBridgeSegment, WireFog, WireGlobalLight, WireHeightmap, WireLighting,
    WireRoadSegment, WireScorch, WireTerrainTextureClass, WireWaterArea, WireWaterRules, WireWorld,
    WireWorldProp,
};
use generals_main::presentation_frame::{PresentationFrame, PresentationPrimaryGlobalLight};
use std::collections::HashMap;

fn convert_global_light(light: &PresentationPrimaryGlobalLight) -> WireGlobalLight {
    WireGlobalLight {
        ambient: light.ambient,
        diffuse: light.diffuse,
        direction: light.render_light_pos(),
        active: light.object_light_active,
    }
}

pub fn build_wire_world(
    pf: &PresentationFrame,
    map_path: &str,
    world_revision: u64,
    props: Vec<WireWorldProp>,
    assets: &BridgeAssets,
) -> WireWorld {
    let env = &pf.world_env;

    let heightmap = env.runtime_heightmap.as_ref().map(|hm| WireHeightmap {
        width: hm.width,
        height: hm.height,
        scale: hm.scale.max(1.0),
        border_size: hm.border_size,
        min_height: hm.min_height,
        max_height: hm.max_height,
        height_range: hm.height_range,
        draw_origin_x: hm.draw_origin_x,
        draw_origin_y: hm.draw_origin_y,
        draw_width: hm.draw_width,
        draw_height: hm.draw_height,
        heights_b64: f32_slice_b64(&hm.heights),
        tile_ndxes_b64: i16_slice_b64(&hm.tile_ndxes),
        blend_tile_ndxes_b64: i16_slice_b64(&hm.blend_tile_ndxes),
        extra_blend_tile_ndxes_b64: i16_slice_b64(&hm.extra_blend_tile_ndxes),
        blended_tiles: hm
            .blended_tiles
            .iter()
            .map(|b| WireBlendTileInfo {
                blend_ndx: b.blend_ndx,
                horiz: b.horiz,
                vert: b.vert,
                right_diagonal: b.right_diagonal,
                left_diagonal: b.left_diagonal,
                inverted: b.inverted,
                long_diagonal: b.long_diagonal,
                custom_blend_edge_class: b.custom_blend_edge_class,
            })
            .collect(),
        extra_blended_tiles: hm
            .extra_blended_tiles
            .iter()
            .map(|b| WireBlendTileInfo {
                blend_ndx: b.blend_ndx,
                horiz: b.horiz,
                vert: b.vert,
                right_diagonal: b.right_diagonal,
                left_diagonal: b.left_diagonal,
                inverted: b.inverted,
                long_diagonal: b.long_diagonal,
                custom_blend_edge_class: b.custom_blend_edge_class,
            })
            .collect(),
        cliff_info_ndxes_b64: i16_slice_b64(&hm.cliff_info_ndxes),
        adjust_cliff_textures: hm.adjust_cliff_textures,
    });

    let texture_classes: Vec<WireTerrainTextureClass> = env
        .terrain_texture_classes
        .iter()
        .map(|tc| WireTerrainTextureClass {
            first_tile: tc.first_tile,
            num_tiles: tc.num_tiles,
            width: tc.width,
            name: tc.name.clone(),
            resolved_texture: assets.resolve_terrain_texture_name(&tc.name),
        })
        .collect();

    let mut road_textures = HashMap::new();
    for entry in &env.terrain_roads.roads {
        road_textures.insert(entry.name.to_ascii_lowercase(), entry.texture.clone());
    }

    let road_segments = env
        .road_segments
        .iter()
        .map(|r| {
            let texture_name = road_textures
                .get(&r.template_name.to_ascii_lowercase())
                .cloned();
            // Convert C++ Z-up `[x, y, z]` to Three.js Y-up `[x, z, y]`.
            let from = [r.from[0], r.from[2], r.from[1]];
            let to = [r.to[0], r.to[2], r.to[1]];
            WireRoadSegment {
                template_name: r.template_name.clone(),
                texture_name,
                from,
                to,
                width: r.width,
                width_in_texture: r.width_in_texture,
                road_type_id: r.road_type_id,
                start_is_angled: r.start_is_angled,
                start_is_join: r.start_is_join,
                end_is_angled: r.end_is_angled,
                end_is_join: r.end_is_join,
                curve_radius: r.curve_radius,
            }
        })
        .collect();

    let bridge_segments = env
        .bridge_segments
        .iter()
        .map(|b| WireBridgeSegment {
            start: b.start,
            end: b.end,
            width: b.width,
            template_name: b.template_name.clone(),
        })
        .collect();

    // PresentationWaterArea stores C++ Z-up `[x, y, z]`; convert to Y-up `[x, z, y]`.
    let water_areas = env
        .water_areas
        .iter()
        .map(|wa| WireWaterArea {
            points: wa.points.iter().map(|&[x, y, z]| [x, z, y]).collect(),
            is_river: wa.is_river,
            river_start: wa.river_start,
        })
        .collect();

    let tod_index = env.terrain_water_rules.time_of_day.clamp(0, 5) as usize;
    let wsetting = env
        .terrain_water
        .settings
        .get(tod_index)
        .or_else(|| env.terrain_water.settings.first());
    let mut surface_color = wsetting.map_or([0.12, 0.34, 0.46, 0.80], |s| {
        [
            s.surface_color.0,
            s.surface_color.1,
            s.surface_color.2,
            s.surface_color.3,
        ]
    });
    if surface_color[0] + surface_color[1] + surface_color[2] < 0.02 {
        surface_color = [0.12, 0.34, 0.46, 0.80];
    }
    let water_rules = WireWaterRules {
        water_height: env.terrain_water_rules.position[2],
        surface_color,
        standing_water_color: [
            env.terrain_water.standing_water_color.0,
            env.terrain_water.standing_water_color.1,
            env.terrain_water.standing_water_color.2,
            1.0,
        ],
        transparent_water_depth: env.terrain_water.transparent_water_depth,
        min_water_opacity: env.terrain_water.min_water_opacity,
        additive_blending: env.terrain_water.additive_blending,
        standing_water_texture: env.terrain_water.standing_water_texture.clone(),
        water_texture: wsetting.map_or_else(String::new, |s| s.texture_name.clone()),
        water_repeat_count: wsetting.map_or(1, |s| s.water_repeat_count),
    };

    let authored_scorches = env
        .authored_scorches
        .iter()
        .map(|s| WireScorch {
            location: s.location,
            radius: s.radius,
            kind: s.kind,
        })
        .collect();

    let object_lights: Vec<WireGlobalLight> = env
        .object_global_lights
        .iter()
        .filter_map(|l| l.as_ref().map(convert_global_light))
        .collect();
    let terrain_lights: Vec<WireGlobalLight> = env
        .terrain_global_lights
        .iter()
        .filter_map(|l| l.as_ref().map(convert_global_light))
        .collect();

    let primary_obj = env.primary_object_lighting.as_ref();
    let mut sun_direction = primary_obj
        .map(|l| l.render_light_pos())
        .or(env.sun_direction)
        .unwrap_or([-0.45, 0.82, -0.35]);
    // Convert downward light-travel vector into vector pointing TO the sun.
    if sun_direction[1] < 0.0 {
        sun_direction = [-sun_direction[0], -sun_direction[1], -sun_direction[2]];
    }
    let sun_color = primary_obj
        .map(|l| l.diffuse)
        .or(env.sun_color)
        .unwrap_or([0.95, 0.90, 0.80]);
    let ambient_color = primary_obj
        .map(|l| l.ambient)
        .or(env.ambient_color)
        .unwrap_or([0.38, 0.42, 0.48]);

    let fog_start = env.fog_start.unwrap_or(0.0);
    let fog_end = env.fog_end.unwrap_or(0.0);
    let fog = WireFog {
        enabled: fog_end > fog_start && env.fog_color.is_some(),
        color: env.fog_color.unwrap_or([0.62, 0.70, 0.78]),
        start: fog_start,
        end: fog_end,
    };

    let display_name =
        if env.map_name.contains('/') || env.map_name.contains('\\') || env.map_name.is_empty() {
            map_path
                .replace('\\', "/")
                .rsplit('/')
                .next()
                .unwrap_or(map_path)
                .trim_end_matches(".map")
                .trim_end_matches(".MAP")
                .to_string()
        } else {
            env.map_name.clone()
        };

    WireWorld {
        world_revision,
        map_name: display_name,
        map_path: map_path.to_string(),
        world_min: env.world_min,
        world_max: env.world_max,
        initial_camera_position: env
            .initial_camera_position
            .or_else(|| pf.local.team_base_position.map(|v| v.to_array())),
        is_snow: env.is_snow,
        is_night: env.is_night,
        heightmap,
        texture_classes,
        road_segments,
        bridge_segments,
        water_areas,
        water_rules,
        authored_scorches,
        props,
        lighting: WireLighting {
            sun_direction,
            sun_color,
            ambient_color,
            object_lights,
            terrain_lights,
        },
        fog,
        skybox_enabled: env.skybox_enabled,
        skybox_textures: env.skybox_textures.clone(),
        clear_alpha: env.clear_alpha,
        fog_alpha: env.fog_alpha,
        infantry_light_scale: env.infantry_light_scale.unwrap_or(1.0),
        use_3way_terrain_blends: env.use_3way_terrain_blends.unwrap_or(0) != 0,
    }
}
