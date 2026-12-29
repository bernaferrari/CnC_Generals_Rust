//! Live TheRadar hooks: Object ctor addObject color + map-load newMap.
//!
//! C++ `Object` ctor (`Object.cpp:473`) always `TheRadar->addObject(this)`.
//! `Radar::addObject` (`Radar.cpp:376-443`) colors disguise / garrison /
//! player. `TerrainLogic` (`TerrainLogic.cpp:2589`) calls `TheRadar->newMap`.
//!
//! Stay off sides_list / polygon — this only binds radar extent + blips.

#![allow(unused_imports, non_snake_case)]
use super::super::*;
use game_engine::common::system::radar::{RadarBridgeSample, RadarTerrainPaintSource};

use game_engine::common::system::radar::{
    Coord3D, RADAR_CELL_HEIGHT, RADAR_CELL_WIDTH, RadarMapSource, RadarObject, RadarObjectInsert,
    RadarPriorityType,
};

pub(crate) struct HostRadarMapState {
    min: Coord3D,
    max: Coord3D,
    ready: bool,
    samples: Vec<(f32, bool)>,
    colors: Vec<Option<[f32; 3]>>,
    bridges: Vec<Option<RadarBridgeSample>>,
    bridge_colors: std::collections::BTreeMap<String, [f32; 3]>,
    pub(crate) water_color: [f32; 3],
}

impl HostRadarMapState {
    const fn empty() -> Self {
        Self {
            min: Coord3D {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            max: Coord3D {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            ready: false,
            samples: Vec::new(),
            colors: Vec::new(),
            bridges: Vec::new(),
            bridge_colors: std::collections::BTreeMap::new(),
            water_color: [140.0 / 255.0, 140.0 / 255.0, 1.0],
        }
    }

    /// Immutable effective content is admitted once, never selected by a refresh.
    fn admit_effective_definitions(
        &mut self,
        (r, g, b): (f32, f32, f32),
        roads: &game_engine::common::ini::ini_road::TerrainRoadCollection,
    ) {
        self.water_color = if r > 1.0 || g > 1.0 || b > 1.0 {
            [r / 255.0, g / 255.0, b / 255.0]
        } else {
            [r, g, b]
        };
        self.bridge_colors = roads
            .iter_bridges()
            .map(|template| {
                let color = template.radar_color;
                (
                    template.name.as_str().to_owned(),
                    [
                        color.r as f32 / 255.0,
                        color.g as f32 / 255.0,
                        color.b as f32 / 255.0,
                    ],
                )
            })
            .collect();
    }

    fn sample_index(&self, world_x: f32, world_y: f32) -> Option<usize> {
        const W: usize = 128;
        const H: usize = 128;
        let span_x = self.max.x - self.min.x;
        let span_y = self.max.y - self.min.y;
        if span_x <= f32::EPSILON || span_y <= f32::EPSILON {
            return None;
        }
        let x = ((world_x - self.min.x) / span_x * W as f32).floor() as i32;
        let y = ((world_y - self.min.y) / span_y * H as f32).floor() as i32;
        let x = x.clamp(0, W as i32 - 1) as usize;
        let y = y.clamp(0, H as i32 - 1) as usize;
        Some(y * W + x)
    }

    fn sample(&self, world_x: f32, world_y: f32) -> Option<(f32, bool)> {
        self.samples
            .get(self.sample_index(world_x, world_y)?)
            .copied()
    }
}

impl Default for HostRadarMapState {
    fn default() -> Self {
        Self::empty()
    }
}

#[cfg(test)]
#[path = "radar_sampling_tests.rs"]
mod sampling_tests;

impl RadarMapSource for HostRadarMapState {
    fn map_extent(&self) -> Option<(Coord3D, Coord3D)> {
        self.ready.then_some((self.min, self.max))
    }
    fn sample_cell(&self, x: f32, y: f32) -> Option<(f32, bool)> {
        self.sample(x, y)
    }
}

impl RadarTerrainPaintSource for HostRadarMapState {
    fn terrain_color_at(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        self.colors.get(self.sample_index(x, y)?).copied().flatten()
    }
    fn bridge_at(&self, world: &Coord3D) -> Option<RadarBridgeSample> {
        self.bridges
            .get(self.sample_index(world.x, world.y)?)
            .copied()
            .flatten()
    }
}

fn pack_player_color_argb(rgb: (u8, u8, u8)) -> u32 {
    crate::game_logic::host_radar::pack_player_color_argb(rgb)
}

fn host_to_radar_coord(pos: glam::Vec3) -> Coord3D {
    // C++ radar plane is XY; host world plane is XZ (Y-up).
    Coord3D::new(pos.x, pos.z, pos.y)
}

fn store_radar_map_extent(
    state: &mut HostRadarMapState,
    min: glam::Vec3,
    max: glam::Vec3,
) -> Option<(Coord3D, Coord3D)> {
    let lo = host_to_radar_coord(min);
    let hi = host_to_radar_coord(max);
    if (hi.x - lo.x).abs() <= f32::EPSILON || (hi.y - lo.y).abs() <= f32::EPSILON {
        return None;
    }
    if state.min.x != lo.x || state.min.y != lo.y || state.max.x != hi.x || state.max.y != hi.y {
        state.colors.clear();
        state.bridges.clear();
    }
    state.min = lo;
    state.max = hi;
    state.ready = true;
    Some((lo, hi))
}

fn authored_radar_priority(template_name: &str) -> Option<RadarPriorityType> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    let tmpl = factory.find_effective_template(template_name)?;
    match tmpl.get_radar_priority() {
        game_engine::common::thing::thing_template::RadarPriorityType::NotOnRadar => {
            Some(RadarPriorityType::NotOnRadar)
        }
        game_engine::common::thing::thing_template::RadarPriorityType::Structure => {
            Some(RadarPriorityType::Structure)
        }
        game_engine::common::thing::thing_template::RadarPriorityType::Unit => {
            Some(RadarPriorityType::Unit)
        }
        game_engine::common::thing::thing_template::RadarPriorityType::LocalUnitOnly => {
            Some(RadarPriorityType::LocalUnitOnly)
        }
        game_engine::common::thing::thing_template::RadarPriorityType::Invalid => None,
    }
}

#[inline]
fn radar_priority_for_object(obj: &Object) -> RadarPriorityType {
    let mut priority = match obj.thing().template.vision.radar_priority {
        1 => RadarPriorityType::NotOnRadar,
        2 => RadarPriorityType::Structure,
        3 => RadarPriorityType::Unit,
        4 => RadarPriorityType::LocalUnitOnly,
        _ => {
            // Receiving templates already parsed `RadarPriority` at admission;
            // skip the legacy `ThingFactory` lookup for admitted `INVALID` props/trees.
            if obj.thing().template.modules.receiving_object_definition.is_some()
                && obj.thing().template.matches_name(&obj.identity.template_name)
            {
                RadarPriorityType::Invalid
            } else {
                authored_radar_priority(&obj.identity.template_name)
                    .unwrap_or(RadarPriorityType::Invalid)
            }
        }
    };
    // C++ Object.cpp:6254-6267 infer only when template is INVALID.
    if priority == RadarPriorityType::Invalid {
        if obj.thing().template.transport.garrison_contain_max.is_some() || obj.thing().template.capture.capturable {
            priority = RadarPriorityType::Structure;
        }
    }
    // C++ Object.cpp:6270 IS_CARBOMB forces UNIT after infer.
    if obj.is_car_bomb() {
        priority = RadarPriorityType::Unit;
    }
    // Unparsed live templates have no leftover INI; keep KindOf residual.
    if priority == RadarPriorityType::Invalid {
        if obj.is_kind_of(KindOf::Structure) {
            priority = RadarPriorityType::Structure;
        } else if obj.is_kind_of(KindOf::Infantry)
            || obj.is_kind_of(KindOf::Vehicle)
            || obj.is_kind_of(KindOf::Aircraft)
            || obj.is_kind_of(KindOf::Hero)
        {
            priority = RadarPriorityType::Unit;
        }
    }
    priority
}

impl GameLogic {
    pub fn radar_water_color(&self) -> [f32; 3] {
        self.view.radar_map.water_color
    }

    /// Admit frozen native tile colors for this exact map. No render/global lookup on refresh.
    pub fn admit_radar_terrain_colors(
        &mut self,
        colors: Vec<Option<[f32; 3]>>,
        water: [f32; 3],
    ) -> bool {
        if colors.len() != 128 * 128 {
            return false;
        }
        self.view.radar_map.colors = colors;
        self.view.radar_map.water_color = water;
        self.host_radar_refresh_terrain();
        true
    }

    fn host_player_color(&self, player_id: Option<u32>, team: Team) -> u32 {
        if let Some(id) = player_id {
            if let Some(player) = self.roster.players.get(&id) {
                return pack_player_color_argb(
                    player.house_color_rgb_at(self.lighting_rules().time_of_day),
                );
            }
        }
        if let Some(player) = self.roster.players.values().find(|p| p.team == team) {
            return pack_player_color_argb(
                player.house_color_rgb_at(self.lighting_rules().time_of_day),
            );
        }
        0xFFC8_C8C8
    }

    fn host_player_index(&self, player_id: Option<u32>, team: Team) -> i32 {
        if let Some(id) = player_id {
            return id as i32;
        }
        self.roster.players
            .values()
            .find(|p| p.team == team)
            .map(|p| p.id as i32)
            .unwrap_or(-1)
    }

    fn host_local_player(&self) -> Option<&Player> {
        self.local_player_id().and_then(|id| self.roster.players.get(&id))
    }

    /// C++ `Player::getRelationship(clientPlayer->getDefaultTeam()) != ALLIES`.
    /// Uses the live player-relation map (scripted diplomacy / campaign
    /// `playerAllies` / lobby `alliance_team`), not faction `Team` equality.
    fn host_owner_is_ally_of_local(&self, owner_id: Option<u32>) -> bool {
        use game_engine::common::game_common::Relationship;
        let Some(local) = self.host_local_player() else {
            return true;
        };
        let Some(oid) = owner_id else {
            return false;
        };
        self.player_relationship(oid, local.id) == Relationship::Allies
    }

    /// C++ StealthUpdate retains the copied player index independently of faction.
    fn host_disguised_player_id(&self, obj: &Object) -> Option<u32> {
        obj.sensors.disguise.shown_player_id
    }

    /// C++ `ContainModuleInterface::getApparentControllingPlayer(local)`.
    /// Stealth-garrison hide returns the original team's player to non-allies.
    fn host_contain_apparent(&self, obj: &Object, owner_color: u32) -> (Option<i32>, Option<u32>) {
        let occupants = obj.contained_unit_ids();
        let hide = obj
            .work.building_data
            .as_ref()
            .is_some_and(|bd| bd.hide_garrisoned_state);
        if occupants.is_empty() && !hide {
            return (None, None);
        }

        let current_owner = obj.owner_player_id;
        if hide && !self.host_owner_is_ally_of_local(current_owner) {
            if let Some(original) = obj
                .work.building_data
                .as_ref()
                .filter(|data| data.original_team.is_some())
            {
                return match original.original_garrison_player_id {
                    Some(id) => (
                        Some(id as i32),
                        self.roster.players.get(&id).map(|player| {
                            pack_player_color_argb(
                                player.house_color_rgb_at(self.lighting_rules().time_of_day),
                            )
                        }),
                    ),
                    None => (Some(-1), None), // explicitly ownerless original, never guess a faction player
                };
            }
        }

        if let Some(pid) = current_owner {
            if !occupants.is_empty() {
                let color = self
                    .roster.players
                    .get(&pid)
                    .map(|p| {
                        pack_player_color_argb(
                            p.house_color_rgb_at(self.lighting_rules().time_of_day),
                        )
                    })
                    .unwrap_or(owner_color);
                return (Some(pid as i32), Some(color));
            }
        }

        let occupant_owner = occupants.first().copied().and_then(|uid| {
            self.objects.get(&uid).and_then(|occupant| {
                occupant.owner_player_id.or_else(|| {
                    self.roster.players
                        .values()
                        .find(|p| p.team == occupant.team)
                        .map(|p| p.id)
                })
            })
        });
        if let Some(pid) = occupant_owner {
            let color = self
                .roster.players
                .get(&pid)
                .map(|p| {
                    pack_player_color_argb(p.house_color_rgb_at(self.lighting_rules().time_of_day))
                })
                .unwrap_or(owner_color);
            (Some(pid as i32), Some(color))
        } else {
            (None, None)
        }
    }

    fn host_radar_insert_spec(&self, obj: &Object) -> RadarObjectInsert {
        let local = self.host_local_player();
        let local_id = local.map(|p| p.id);
        let local_active = local.is_none_or(|player| player.is_active());
        let priority = radar_priority_for_object(obj);
        self.host_radar_insert_spec_with_context(obj, priority, local_id, local_active, None, None)
    }

    fn host_radar_insert_spec_with_context(
        &self,
        obj: &Object,
        priority: RadarPriorityType,
        local_id: Option<u32>,
        local_active: bool,
        ally_mask: Option<u32>,
        player_colors: Option<&[Option<u32>; 16]>,
    ) -> RadarObjectInsert {
        let owner_id = obj.owner_player_id;
        let owner_color = match (player_colors, owner_id) {
            (Some(colors), Some(pid)) if (pid as usize) < colors.len() => colors[pid as usize]
                .unwrap_or_else(|| self.host_player_color(owner_id, obj.team)),
            _ => self.host_player_color(owner_id, obj.team),
        };
        let owner_index = self.host_player_index(owner_id, obj.team);
        let local_index = local_id.map(|id| id as i32).unwrap_or(-1);
        let is_local = owner_id.is_some() && owner_id == local_id;

        let is_disguiser = obj.is_kind_of(KindOf::Disguiser);
        let disguised = obj.status.disguised;
        let (disguised_index, disguised_color) = if disguised {
            if let Some(pid) = self.host_disguised_player_id(obj) {
                (pid as i32, self.host_player_color(Some(pid), obj.team))
            } else {
                (-1, owner_color)
            }
        } else {
            (-1, owner_color)
        };

        let (contain_apparent_player_index, contain_apparent_color) =
            self.host_contain_apparent(obj, owner_color);

        let pos = obj.get_position();
        let mut radar_obj = RadarObject::new(obj.id.0);
        radar_obj.world_pos = host_to_radar_coord(pos);
        radar_obj.priority = priority;
        radar_obj.is_local = is_local;
        radar_obj.is_stealth = obj.status.stealthed;
        radar_obj.is_detected = obj.status.detected;
        radar_obj.is_disguised = disguised;
        // C++ `calcStealthedStatusForPlayer` forces ALLIES when
        // `!player->isPlayerActive()` ("Observer players are friends to
        // everyone!"). `is_temporarily_hidden` reconstructs INVISIBLE from
        // `is_enemy`, so inactive locals must not stamp enemy stealth.
        let owner_is_ally = match (ally_mask, owner_id) {
            (Some(mask), Some(pid)) if pid < 32 => (mask & (1u32 << pid)) != 0,
            _ => self.host_owner_is_ally_of_local(owner_id),
        };
        let observer_is_friendly = owner_is_ally || !local_active;
        radar_obj.is_enemy = !observer_is_friendly;

        radar_obj.is_hero = self.host_object_is_hero(obj);

        // C++ StealthDetectorUpdate DetectionRange (or VisionRange fallback).
        // RadarSystem::update_stealth_detection only reveals when these are set.
        radar_obj.can_detect_stealth = obj.sensors.detector.enabled;
        radar_obj.radar_range = if obj.sensors.detector.enabled {
            obj.effective_detection_range()
        } else {
            0.0
        };
        // OBJECT_STATUS_DETECTED at insert → not STEALTHLOOK_INVISIBLE.
        radar_obj.stealth_revealed = radar_obj.is_detected || radar_obj.is_disguised;
        radar_obj.drawable_hidden = obj.display.appearance.drawable_hidden || obj.abilities.interactions.hijacker.in_vehicle;
        // C++ RadarObject::isTemporarilyHidden uses the *local* drawable
        // getStealthLook() == STEALTHLOOK_INVISIBLE. Own/ally CamoNetting is
        // VISIBLE_FRIENDLY and still blips. Do not trust camo_stealth_look
        // (enemy-observer residual written by the camo tick).
        let local_look = crate::game_logic::host_upgrades::calc_stealthed_status_for_player(
            obj.status.stealthed,
            obj.status.detected,
            observer_is_friendly,
            is_disguiser,
            disguised,
        );
        radar_obj.hidden_by_stealth = matches!(
            local_look,
            crate::game_logic::host_upgrades::HostCamoStealthLook::Invisible
        );

        radar_obj.color = owner_color;

        // C++ Object::getIndicatorColor — custom (NAMED_CUSTOM_COLOR) first.
        let indicator_color = obj.display.appearance.custom_indicator_color.unwrap_or(owner_color);

        RadarObjectInsert {
            object: radar_obj,
            is_disguiser,
            disguised,
            disguised_player_index: disguised_index,
            owner_player_index: owner_index,
            local_player_index: local_index,
            owner_is_ally_of_local: owner_is_ally,

            local_player_active: local_active,
            contain_apparent_player_index,
            contain_apparent_color,
            indicator_color,
            owner_player_color: owner_color,
            disguised_player_color: disguised_color,
        }
    }

    #[cfg(test)]
    /// Bind terrain extent into TheRadar (`Radar::newMap`) without touching
    /// sides_list / polygon. Force-reset so a reload does not keep stale blips.
    pub(in super::super) fn host_radar_on_map_loaded(&mut self) {
        self.host_radar_on_map_loaded_with_effects(&mut Default::default())
    }

    pub(in super::super) fn host_radar_on_map_loaded_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self.host_radar_new_map_with_extent(self.battle.bounds.world_min, self.battle.bounds.world_max) {
            return;
        }
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        for id in ids {
            self.host_radar_add_object_with_effects(id, effects);
        }
    }

    /// C++ Radar::newMap precedes the per-object boundary notifications.
    pub(crate) fn host_radar_new_map_with_extent(&mut self, min: Vec3, max: Vec3) -> bool {
        self.rebuild_host_radar_provider_admission();
        self.view.radar_map.colors.clear();
        self.view.radar_map.bridges.clear();
        let water_color = self
            .lighting_rules()
            .water_definitions
            .transparency()
            .radar_water_color;
        self.view.radar_map
            .admit_effective_definitions(water_color, self.definitions.map_definitions.terrain_road_definitions.effective());
        if store_radar_map_extent(&mut self.view.radar_map, min, max).is_none() {
            return false;
        }
        self.paint_new_host_radar();
        true
    }

    fn paint_new_host_radar(&mut self) {
        self.host_radar_rescan_terrain();
        let (lo, hi) = self.view.radar_map.map_extent().expect("admitted radar extent");
        let heights = self.view.radar_map.sample_grid(
            lo,
            (hi.x - lo.x) / RADAR_CELL_WIDTH as f32,
            (hi.y - lo.y) / RADAR_CELL_HEIGHT as f32,
        );
        self.view.radar.set_water_radar_color(self.view.radar_map.water_color);
        self.view.radar.new_map_owned_with_paint(lo, hi, &heights, Some(&self.view.radar_map));
    }

    /// Sample leftover TerrainLogic + live height into the 128x128 radar cache.
    pub(in super::super) fn host_radar_rescan_terrain(&mut self) {
        let (lo, hi, ready) = (self.view.radar_map.min, self.view.radar_map.max, self.view.radar_map.ready);
        if !ready {
            return;
        }
        let span_x = hi.x - lo.x;
        let span_y = hi.y - lo.y;
        if span_x <= f32::EPSILON || span_y <= f32::EPSILON {
            return;
        }
        const W: u32 = 128;
        const H: u32 = 128;
        let x_sample = span_x / W as f32;
        let y_sample = span_y / H as f32;
        // terrain_height_at ordinarily obtains this same read borrow for each
        // bridge query. Pass it explicitly so a queued writer cannot cause a
        // recursive read acquisition halfway through the grid.
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let geometry = terrain.geometry();
        let logical_loaded = geometry.height_map.has_height_map();
        let mut samples = Vec::with_capacity((W * H) as usize);
        let mut bridges = Vec::with_capacity((W * H) as usize);
        let mut min_z = f32::MAX;
        let mut max_z = f32::MIN;
        for y in 0..H {
            for x in 0..W {
                let wx = lo.x + x as f32 * x_sample;
                let wy = lo.y + y as f32 * y_sample;
                let world = glam::Vec3::new(wx, 0.0, wy);
                let mut height = self
                    .terrain_height_with_geometry(world, geometry)
                    .unwrap_or(0.0);
                let mut water = !logical_loaded
                    && self
                        .battle.terrain
                        .as_ref()
                        .is_some_and(|t| t.is_underwater_at_world(world));
                if self.battle.terrain.is_none() {
                    height = geometry.height_map.get_ground_height(wx, wy, None);
                }
                water = water
                    || terrain.regions().underwater_height_at(wx, wy, &geometry.height_map).is_some();
                min_z = min_z.min(height);
                max_z = max_z.max(height);
                samples.push((height, water));
                let loc = glam::Vec3::new(wx, wy, height);
                let bridge = geometry.bridges.find_at(&loc).and_then(|bridge| {
                    let info = bridge.get_bridge_info();
                    let object = self.objects.get(&ObjectId(info.bridge_object_id))?;
                    if object.active_body_ledger.body_damage_state
                        == generals_sim::object::BodyDamageType::Rubble
                    {
                        return None;
                    }
                    let color = self
                        .view.radar_map
                        .bridge_colors
                        .get(bridge.get_bridge_template_name().as_str())
                        .copied()
                        .unwrap_or([1.0, 1.0, 1.0]);
                    Some(RadarBridgeSample {
                        color,
                        height: (info.from_left.z
                            + info.from_right.z
                            + info.to_left.z
                            + info.to_right.z)
                            / 4.0,
                    })
                });
                bridges.push(bridge);
            }
        }
        drop(terrain);
        {
            let guard = &mut self.view.radar_map;
            if min_z.is_finite() && max_z.is_finite() && max_z > min_z {
                guard.min.z = min_z;
                guard.max.z = max_z;
            }
            guard.samples = samples;
            guard.bridges = bridges;
        }
    }

    #[cfg(test)]
    /// C++ `TheRadar->addObject` from Object ctor / mid-game spawn.
    pub(in super::super) fn host_radar_add_object(&mut self, id: ObjectId) {
        self.host_radar_add_object_with_effects(id, &mut Default::default())
    }

    pub(in super::super) fn host_radar_add_object_with_effects(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.admit_host_radar_provider_with_effects(id, effects);
        if !self.view.radar.has_map_extent()
            && store_radar_map_extent(&mut self.view.radar_map, self.battle.bounds.world_min, self.battle.bounds.world_max).is_some()
        {
            self.paint_new_host_radar();
        }
        let Some(obj) = self.objects.get(&id) else {
            return;
        };
        if !radar_priority_for_object(obj).is_visible() {
            return;
        }
        let spec = self.host_radar_insert_spec(obj);
        {
            let radar = &mut self.view.radar;
            radar.add_live_object(spec);
        }
    }

    /// C++ W3DRadar reads the live Object after ThingFactory return and placement.
    pub(in super::super) fn host_radar_observe_object_position(&mut self, id: ObjectId) {
        self.work.frame_scratch.radar_live_cache.remove(&id);
        if let Some(object) = self.objects.get_registered(&id) {
            self.view.radar
                .set_object_world_position(id.0, host_to_radar_coord(object.get_position()));
        }
    }

    /// C++ `TheRadar->removeObject` from Object dtor / destroy list.
    pub(in super::super) fn host_radar_remove_object(&mut self, id: ObjectId) {
        self.work.frame_scratch.radar_live_cache.remove(&id);
        {
            let radar = &mut self.view.radar;
            radar.remove_object(id.0);
        }
    }

    #[cfg(test)]
    /// C++ `RadarObject::isTemporarilyHidden` + overlay draw use live Object
    /// pose/stealth each frame. Re-stamp every host object so cloaking,
    /// detection, and movement update the blip.
    pub(in super::super) fn host_radar_sync_live_objects(&mut self) {
        self.host_radar_sync_live_objects_with_effects(&mut Default::default())
    }

    pub(in super::super) fn host_radar_sync_live_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(local_id) = self.host_local_player().map(|local| local.id) {
            if let Ok(mut shroud) = self.services.world_services.shroud().lock() {
                shroud.refresh_radar_shroud_for_player_into(local_id, self.timing.frame, &mut self.view.radar);
            }
        }
        {
            let objects = &self.objects;
            let radar = &mut self.view.radar;
            let mut stale: Vec<u32> = Vec::new();
            for obj in radar.get_all_objects() {
                if objects.get_registered(&ObjectId(obj.object_id)).is_none() {
                    stale.push(obj.object_id);
                }
            }
            for id in stale {
                radar.remove_object(id);
                self.work.frame_scratch.radar_live_cache.remove(&ObjectId(id));
            }
        }
        if !self.view.radar.has_map_extent()
            && store_radar_map_extent(&mut self.view.radar_map, self.battle.bounds.world_min, self.battle.bounds.world_max).is_some()
        {
            self.paint_new_host_radar();
            self.work.frame_scratch.radar_live_cache.clear();
        }
        self.view.radar.prepare_live_object_refresh();
        let local = self.host_local_player();
        let local_id = local.map(|p| p.id);
        let local_active = local.is_none_or(|player| player.is_active());
        let time_of_day = self.lighting_rules().time_of_day;
        let mut ally_mask = 0u32;
        let mut player_colors = [None::<u32>; 16];
        for (&pid, player) in &self.roster.players {
            if pid < 32 && self.host_owner_is_ally_of_local(Some(pid)) {
                ally_mask |= 1u32 << pid;
            }
            if (pid as usize) < player_colors.len() {
                player_colors[pid as usize] =
                    Some(pack_player_color_argb(player.house_color_rgb_at(time_of_day)));
            }
        }
        let can_cache_radar = !self
            .services.world_services
            .common()
            .system
            .has_radar_data_sink
            .load(std::sync::atomic::Ordering::Acquire);
        let cache_context = (local_id, local_active, ally_mask, time_of_day as u8);
        if !can_cache_radar
            || self.work.frame_scratch.radar_live_cache_context != Some(cache_context)
            || (!self.work.frame_scratch.radar_live_cache.is_empty() && self.view.radar.get_all_objects().next().is_none())
        {
            self.work.frame_scratch.radar_live_cache.clear();
            self.work.frame_scratch.radar_live_cache_context = can_cache_radar.then_some(cache_context);
        }
        let has_providers = !self.special_ops.recon.host_radar.providers.is_empty();
        let mut specs = std::mem::take(&mut self.work.frame_scratch.radar_sync_specs_scratch);
        specs.clear();
        let mut provider_ids: Vec<ObjectId> = Vec::new();
        let mut dead_ids: Vec<ObjectId> = Vec::new();
        for (&id, obj) in self.objects.registered() {
            // The cache is cleared on viewer, alliance and lighting changes.
            if can_cache_radar
                && self.objects.is_resting(&id)
                && self.work.frame_scratch.radar_live_cache.contains_key(&id)
                && !(has_providers && self.special_ops.recon.host_radar.providers.contains_key(&id))
            {
                continue;
            }
            if !obj.is_alive() {
                dead_ids.push(id);
                continue;
            }
            let needs_provider = !obj.armament.upgrades.applied_modules.pending_radar_disabled_edges.is_empty()
                || obj
                    .thing()
                    .template
                    .vision.radar_upgrade_rules
                    .as_ref()
                    .is_some_and(|rules| {
                        !rules.is_empty()
                            || !obj.armament.upgrades.applied_modules.radar_upgrade_executed.is_empty()
                            || !obj.armament.upgrades.applied_modules.radar_upgrade_contributors.is_empty()
                    })
                || (has_providers && self.special_ops.recon.host_radar.providers.contains_key(&id));
            if needs_provider {
                provider_ids.push(id);
                continue;
            }
            let priority = radar_priority_for_object(obj);
            if !priority.is_visible() {
                self.work.frame_scratch.radar_live_cache.remove(&id);
                continue;
            }
            if can_cache_radar && obj.contained_unit_ids().is_empty() {
                let pos = obj.get_position();
                let hide_garrison = obj
                    .work.building_data
                    .as_ref()
                    .is_some_and(|bd| bd.hide_garrisoned_state);
                let flags = u16::from(obj.status.stealthed)
                    | (u16::from(obj.status.detected) << 1)
                    | (u16::from(obj.status.disguised) << 2)
                    | (u16::from(obj.display.appearance.drawable_hidden) << 3)
                    | (u16::from(obj.abilities.interactions.hijacker.in_vehicle) << 4)
                    | (u16::from(obj.sensors.detector.enabled) << 5)
                    | (u16::from(obj.is_hero()) << 6)
                    | (u16::from(hide_garrison) << 7)
                    | (u16::from(obj.is_kind_of(KindOf::Disguiser)) << 8);
                let det_range_bits = if obj.sensors.detector.enabled {
                    obj.effective_detection_range().to_bits()
                } else {
                    0
                };
                let key = (
                    obj.display.visual_object_generation,
                    [pos.x.to_bits(), pos.y.to_bits(), pos.z.to_bits()],
                    obj.owner_player_id,
                    priority as u8,
                    flags,
                    obj.display.appearance.custom_indicator_color,
                    obj.sensors.disguise.shown_player_id,
                    det_range_bits,
                    obj.team as usize,
                );
                if self.work.frame_scratch.radar_live_cache.get(&id) == Some(&key) {
                    continue;
                }
                self.work.frame_scratch.radar_live_cache.insert(id, key);
            } else {
                self.work.frame_scratch.radar_live_cache.remove(&id);
            }
            specs.push(self.host_radar_insert_spec_with_context(
                obj,
                priority,
                local_id,
                local_active,
                Some(ally_mask),
                Some(&player_colors),
            ));
        }
        self.view.radar.add_live_objects_batch(specs.drain(..));
        self.work.frame_scratch.radar_sync_specs_scratch = specs;
        for id in dead_ids {
            self.view.radar.remove_object(id.0);
            self.work.frame_scratch.radar_live_cache.remove(&id);
        }
        for id in provider_ids {
            self.host_radar_add_object_with_effects(id, effects);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, ThingTemplate};
    use game_engine::common::system::radar::resolve_radar_object_color;
    use glam::Vec3;

    /// C++ Radar.cpp:118-125 queries live Drawable stealth/pose each update.
    #[test]
    fn host_radar_sync_updates_position_and_stealth() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA", true));
        logic.add_player(Player::new(2, Team::China, "China", false));

        let mut tpl = ThingTemplate::new("RadarInfantry");
        tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("RadarInfantry".into(), tpl);

        let id = logic
            .create_object_for_player("RadarInfantry", 2, Vec3::new(10.0, 0.0, 20.0))
            .expect("spawn");
        logic.host_radar_add_object(id);

        {
            let radar = logic.radar();
            let blip = radar
                .get_all_objects()
                .find(|o| o.object_id == id.0)
                .expect("blip");
            assert!((blip.world_pos.x - 10.0).abs() < 0.01);
            assert!(!blip.is_stealth);
            assert!(!blip.is_temporarily_hidden());
        }

        logic.set_fixture_object_position(id, Vec3::new(80.0, 0.0, 90.0));
        if let Some(obj) = logic.host_object_mut(id) {
            obj.status.stealthed = true;
            obj.status.detected = false;
        }
        logic.host_radar_sync_live_objects();

        let radar = logic.radar();
        let blip = radar
            .get_all_objects()
            .find(|o| o.object_id == id.0)
            .expect("moved blip");
        assert!(
            (blip.world_pos.x - 80.0).abs() < 0.01,
            "blip must track live pose, got {}",
            blip.world_pos.x
        );
        assert!(
            (blip.world_pos.y - 90.0).abs() < 0.01,
            "host XZ maps to radar XY"
        );
        assert!(blip.is_stealth);
        assert!(
            blip.is_temporarily_hidden(),
            "enemy cloak after spawn must hide the blip"
        );

        let retired = logic.objects.remove_owned(&id).unwrap();
        logic.host_radar_sync_live_objects();
        assert_eq!(retired.id, id);
        assert!(logic.radar().get_all_objects().all(|blip| blip.object_id != id.0));
    }

    #[test]
    fn host_radar_authored_not_on_radar_is_dropped() {
        host_radar_authored_not_on_radar_is_dropped_case();
    }

    fn host_radar_authored_not_on_radar_is_dropped_case() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA", true));
        let mut tpl = ThingTemplate::new("Decoy");
        tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
        tpl.vision.radar_priority = 1; // NOT_ON_RADAR
        logic.definitions.templates.insert("Decoy".into(), tpl);
        let id = logic
            .create_object_for_player("Decoy", 1, Vec3::new(2.0, 0.0, 2.0))
            .expect("spawn");
        logic.host_radar_add_object(id);
        let radar = logic.radar();
        assert!(
            radar.get_all_objects().all(|o| o.object_id != id.0),
            "authored NOT_ON_RADAR must not leak a KindOf infantry blip"
        );
    }

    #[test]
    fn host_radar_hidden_drawable_skips_blip() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA", true));
        logic.add_player(Player::new(2, Team::China, "China", false));
        let mut tpl = ThingTemplate::new("HiddenHijacker");
        tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("HiddenHijacker".into(), tpl);
        let id = logic
            .create_object_for_player("HiddenHijacker", 2, Vec3::new(5.0, 0.0, 5.0))
            .expect("spawn");
        if let Some(obj) = logic.host_object_mut(id) {
            obj.display.appearance.drawable_hidden = true;
        }
        logic.host_radar_add_object(id);
        let radar = logic.radar();
        let blip = radar
            .get_all_objects()
            .find(|o| o.object_id == id.0)
            .expect("blip");
        assert!(
            blip.drawable_hidden && blip.is_temporarily_hidden(),
            "hijacker/script-hidden drawable must drop off the radar"
        );
    }

    #[test]
    fn host_radar_contained_hero_marks_container() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA", true));
        let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
        humvee.add_kind_of(KindOf::Vehicle).set_health(200.0);
        logic
            .definitions.templates
            .insert("AmericaVehicleHumvee".into(), humvee);
        let mut burton = ThingTemplate::new("ColonelBurton");
        burton
            .add_kind_of(KindOf::Hero)
            .add_kind_of(KindOf::Infantry)
            .set_health(100.0);
        logic.definitions.templates.insert("ColonelBurton".into(), burton);
        let container = logic
            .create_object_for_player("AmericaVehicleHumvee", 1, Vec3::new(2.0, 0.0, 2.0))
            .expect("humvee");
        let hero = logic
            .create_object_for_player("ColonelBurton", 1, Vec3::new(2.0, 0.0, 2.0))
            .expect("burton");
        if let Some(obj) = logic.host_object_mut(container) {
            obj.transit.occupants.push(hero);
        }
        assert!(
            logic.unit_is_hero(container),
            "C++ Object::isHero walks contained KINDOF_HERO"
        );
        logic.host_radar_add_object(container);
        let radar = logic.radar();
        let blip = radar
            .get_all_objects()
            .find(|o| o.object_id == container.0)
            .expect("blip");
        assert!(
            blip.is_hero,
            "Chinook/Humvee carrying Burton is a hero blip"
        );
    }

    #[test]
    fn host_radar_carbomb_forces_unit_priority() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA", true));
        let mut tpl = ThingTemplate::new("CivCar");
        tpl.add_kind_of(KindOf::Vehicle).set_health(100.0);
        logic.definitions.templates.insert("CivCar".into(), tpl);
        let id = logic
            .create_object_for_player("CivCar", 1, Vec3::new(1.0, 0.0, 1.0))
            .expect("spawn");
        let _ = logic.host_object_mut(id);
        logic
            .with_object_veterancy_feedback_and_partition(id, |obj, audio, feedback, partition| {
                obj.apply_convert_to_car_bomb_from_with_partition_owner(
                    None, audio, feedback, partition, 0,
                );
            })
            .expect("actual radar car owner");
        logic.host_radar_add_object(id);
        let radar = logic.radar();
        let blip = radar
            .get_all_objects()
            .find(|o| o.object_id == id.0)
            .expect("blip");
        assert_eq!(blip.priority, RadarPriorityType::Unit);
    }

    #[test]
    fn host_create_radar_event_sets_last_event() {
        use game_engine::common::system::radar::RadarEventType;
        let mut logic = GameLogic::new();
        logic.host_create_radar_event(Vec3::new(40.0, 0.0, 80.0), RadarEventType::Construction);
        let radar = logic.radar();
        let loc = radar.get_last_event_loc().expect("last event");
        assert!((loc.x - 40.0).abs() < 0.01);
        assert!((loc.y - 80.0).abs() < 0.01);
    }

    fn pack_rgb(rgb: (u8, u8, u8)) -> u32 {
        crate::game_logic::host_radar::pack_player_color_argb(rgb)
    }

    fn insert_spec_for(logic: &GameLogic, id: crate::game_logic::ObjectId) -> RadarObjectInsert {
        let obj = logic.host_object(id).expect("object");
        logic.host_radar_insert_spec(obj)
    }

    /// C++ Radar.cpp:415 — same-faction FFA is not ALLIES.
    #[test]
    fn host_radar_ffa_same_faction_stealth_hides() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "USA-A", true);
        local.alliance_team = 1;
        local.color_rgb = (0, 80, 200);
        let mut other = Player::new(1, Team::USA, "USA-B", false);
        other.alliance_team = 2;
        other.color_rgb = (200, 40, 40);
        logic.add_player(local);
        logic.add_player(other);

        let mut tpl = ThingTemplate::new("Pathfinder");
        tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("Pathfinder".into(), tpl);
        let id = logic
            .create_object_for_player("Pathfinder", 1, Vec3::new(10.0, 0.0, 10.0))
            .expect("spawn");
        if let Some(obj) = logic.host_object_mut(id) {
            obj.status.stealthed = true;
            obj.status.detected = false;
        }
        let spec = insert_spec_for(&logic, id);
        assert!(
            !spec.owner_is_ally_of_local,
            "FFA same-faction must use Player relationship, not Team"
        );
        assert!(spec.object.is_enemy);
        assert!(
            spec.object.is_temporarily_hidden(),
            "enemy same-faction stealth must hide"
        );
    }

    /// Campaign `PLAYER_SET_RELATIONSHIP` / map playerAllies.
    #[test]
    fn host_radar_campaign_ally_stealth_stays_visible() {
        use game_engine::common::game_common::Relationship;
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "PlyrAmerica", true);
        local.color_rgb = (0, 80, 200);
        let mut china = Player::new(1, Team::China, "PlyrChina", false);
        china.color_rgb = (200, 40, 40);
        local.set_map_relationship(1, Relationship::Allies);
        china.set_map_relationship(0, Relationship::Allies);
        logic.add_player(local);
        logic.add_player(china);

        let mut tpl = ThingTemplate::new("RedGuard");
        tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("RedGuard".into(), tpl);
        let id = logic
            .create_object_for_player("RedGuard", 1, Vec3::new(12.0, 0.0, 12.0))
            .expect("spawn");
        if let Some(obj) = logic.host_object_mut(id) {
            obj.status.stealthed = true;
            obj.status.detected = false;
        }
        let spec = insert_spec_for(&logic, id);
        assert!(
            spec.owner_is_ally_of_local,
            "scripted Allies must win over faction Team"
        );
        assert!(!spec.object.is_enemy);
        assert!(
            !spec.object.is_temporarily_hidden(),
            "allied stealth is VISIBLE_FRIENDLY"
        );
    }

    /// Disguise color comes from the copied player's house color.
    #[test]
    fn host_radar_disguise_uses_copied_player_color() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "USA", true);
        local.alliance_team = 1;
        local.color_rgb = (0, 80, 200);
        let mut gla = Player::new(1, Team::GLA, "GLA", false);
        gla.alliance_team = 2;
        gla.color_rgb = (40, 180, 40);
        let mut china = Player::new(2, Team::China, "China", false);
        china.alliance_team = 3;
        china.color_rgb = (200, 40, 40);
        logic.add_player(local);
        logic.add_player(gla);
        logic.add_player(china);

        let mut tpl = ThingTemplate::new("BombTruck");
        tpl.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Disguiser)
            .set_health(200.0);
        logic.definitions.templates.insert("BombTruck".into(), tpl);
        let id = logic
            .create_object_for_player("BombTruck", 1, Vec3::new(8.0, 0.0, 8.0))
            .expect("spawn");
        if let Some(obj) = logic.host_object_mut(id) {
            obj.status.disguised = true;
            obj.sensors.disguise.shown_team = Some(Team::China);
            obj.sensors.disguise.shown_player_id = Some(2);
        }
        let spec = insert_spec_for(&logic, id);
        assert!(!spec.owner_is_ally_of_local);
        assert_eq!(spec.disguised_player_index, 2);
        assert_eq!(spec.disguised_player_color, pack_rgb((200, 40, 40)));
        assert_eq!(
            resolve_radar_object_color(&spec),
            pack_rgb((200, 40, 40)),
            "non-ally must see disguise player color, not GLA"
        );
    }

    /// Same-faction FFA: disguise is not skipped via Team equality.
    #[test]
    fn host_radar_ffa_same_faction_disguise_recolors() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "USA-A", true);
        local.alliance_team = 1;
        local.color_rgb = (0, 80, 200);
        let mut other = Player::new(1, Team::USA, "USA-B", false);
        other.alliance_team = 2;
        other.color_rgb = (200, 40, 40);
        logic.add_player(local);
        logic.add_player(other);

        let mut tpl = ThingTemplate::new("BombTruck");
        tpl.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Disguiser)
            .set_health(200.0);
        logic.definitions.templates.insert("BombTruck".into(), tpl);
        let id = logic
            .create_object_for_player("BombTruck", 1, Vec3::new(8.0, 0.0, 8.0))
            .expect("spawn");
        if let Some(obj) = logic.host_object_mut(id) {
            obj.status.disguised = true;
            obj.sensors.disguise.shown_team = Some(Team::USA);
            obj.sensors.disguise.shown_player_id = Some(0);
        }
        let spec = insert_spec_for(&logic, id);
        assert!(
            !spec.owner_is_ally_of_local,
            "FFA USA-vs-USA must not skip disguise"
        );
        assert_eq!(
            spec.disguised_player_index, 0,
            "copied player is the other USA slot, not first-of-faction owner"
        );
        assert_eq!(
            resolve_radar_object_color(&spec),
            pack_rgb((0, 80, 200)),
            "enemy sees local USA color, not the truck's true red"
        );
    }

    /// C++ GarrisonContain::getApparentControllingPlayer — non-allies see original owner.
    #[test]
    fn host_radar_stealth_garrison_uses_original_player_color() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::China, "China", true);
        local.alliance_team = 1;
        local.color_rgb = (200, 40, 40);
        let mut usa = Player::new(1, Team::USA, "USA", false);
        usa.alliance_team = 2;
        usa.color_rgb = (0, 80, 200);
        let mut civ = Player::new(9, Team::Neutral, "Civilian", false);
        civ.color_rgb = (160, 160, 160);
        logic.add_player(local);
        logic.add_player(usa);
        logic.add_player(civ);

        let mut bunker_tpl = ThingTemplate::new("CivBunker");
        bunker_tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
        bunker_tpl.transport.garrison_contain_max = Some(5);
        logic.definitions.templates.insert("CivBunker".into(), bunker_tpl);

        let mut ninja_tpl = ThingTemplate::new("JarmenKell");
        ninja_tpl
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::StealthGarrison)
            .set_health(120.0);
        logic.definitions.templates.insert("JarmenKell".into(), ninja_tpl);

        let bunker = logic
            .create_object("CivBunker", Team::Neutral, Vec3::ZERO)
            .expect("bunker");
        // C++ Object.cpp:297 gives map civilians the neutral player's default
        // team. Neutral faction admission alone does not select a host owner.
        {
            let (bunker, events, partition) = logic
                .host_object_ownership_partition_mut(bunker)
                .expect("civilian bunker");
            bunker.set_team_and_owner_with_partition_owner(
                Team::Neutral,
                Some(9),
                events,
                partition,
            );
        }
        assert_eq!(logic.host_object(bunker).unwrap().owner_player_id, Some(9));
        let ninja = logic
            .create_object_for_player("JarmenKell", 1, Vec3::new(2.0, 0.0, 0.0))
            .expect("ninja");
        {
            let (obj, ownership_events, partition) = logic
                .host_object_ownership_partition_mut(bunker)
                .expect("bunker mut");
            if let Some(bd) = obj.work.building_data.as_mut() {
                bd.original_team = Some(Team::Neutral);
                bd.original_garrison_player_id = Some(9);
                bd.hide_garrisoned_state = true;
                bd.garrisoned_units.push(ninja);
                bd.max_garrison = 5;
            }
            obj.set_team_and_owner_with_partition_owner(
                Team::USA,
                Some(1),
                ownership_events,
                partition,
            );
        }

        let spec = insert_spec_for(&logic, bunker);
        let color = resolve_radar_object_color(&spec);
        assert_eq!(
            spec.contain_apparent_player_index,
            Some(9),
            "non-ally must see original civilian controller"
        );
        assert_eq!(
            color,
            pack_rgb((160, 160, 160)),
            "stealth garrison must not paint USA on the enemy LeftHUD, got {color:#010x}"
        );
    }

    /// Allies still see the occupier's color.
    #[test]
    fn host_radar_stealth_garrison_ally_sees_occupant_color() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "USA-A", true);
        local.alliance_team = 7;
        local.color_rgb = (0, 80, 200);
        let mut ally = Player::new(1, Team::USA, "USA-B", false);
        ally.alliance_team = 7;
        ally.color_rgb = (80, 160, 255);
        let mut civ = Player::new(9, Team::Neutral, "Civilian", false);
        civ.color_rgb = (160, 160, 160);
        logic.add_player(local);
        logic.add_player(ally);
        logic.add_player(civ);

        let mut bunker_tpl = ThingTemplate::new("CivBunker");
        bunker_tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
        bunker_tpl.transport.garrison_contain_max = Some(5);
        logic.definitions.templates.insert("CivBunker".into(), bunker_tpl);
        let mut ninja_tpl = ThingTemplate::new("JarmenKell");
        ninja_tpl
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::StealthGarrison)
            .set_health(120.0);
        logic.definitions.templates.insert("JarmenKell".into(), ninja_tpl);

        let bunker = logic
            .create_object("CivBunker", Team::Neutral, Vec3::ZERO)
            .expect("bunker");
        // C++ Object.cpp:297 gives map civilians the neutral player's default
        // team. Neutral faction admission alone does not select a host owner.
        {
            let (bunker, events, partition) = logic
                .host_object_ownership_partition_mut(bunker)
                .expect("civilian bunker");
            bunker.set_team_and_owner_with_partition_owner(
                Team::Neutral,
                Some(9),
                events,
                partition,
            );
        }
        assert_eq!(logic.host_object(bunker).unwrap().owner_player_id, Some(9));
        let ninja = logic
            .create_object_for_player("JarmenKell", 1, Vec3::new(2.0, 0.0, 0.0))
            .expect("ninja");
        {
            let (obj, ownership_events, partition) = logic
                .host_object_ownership_partition_mut(bunker)
                .expect("bunker mut");
            if let Some(bd) = obj.work.building_data.as_mut() {
                bd.original_team = Some(Team::Neutral);
                bd.original_garrison_player_id = Some(9);
                bd.hide_garrisoned_state = true;
                bd.garrisoned_units.push(ninja);
                bd.max_garrison = 5;
            }
            obj.set_team_and_owner_with_partition_owner(
                Team::USA,
                Some(1),
                ownership_events,
                partition,
            );
        }

        let spec = insert_spec_for(&logic, bunker);
        assert_eq!(
            spec.contain_apparent_player_index,
            Some(1),
            "ally must see occupier, not civilian original"
        );
        assert_eq!(resolve_radar_object_color(&spec), pack_rgb((80, 160, 255)));
    }

    /// C++ StealthUpdate.cpp:481-485 — defeated/observer local is ALLIES.
    #[test]
    fn host_radar_defeated_local_sees_enemy_stealth_blip() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "USA", true);
        local.is_alive = false;
        local.color_rgb = (0, 80, 200);
        let mut china = Player::new(1, Team::China, "China", false);
        china.color_rgb = (200, 40, 40);
        logic.add_player(local);
        logic.add_player(china);

        let mut tpl = ThingTemplate::new("Pathfinder");
        tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("Pathfinder".into(), tpl);
        let id = logic
            .create_object_for_player("Pathfinder", 1, Vec3::new(10.0, 0.0, 10.0))
            .expect("spawn");
        if let Some(obj) = logic.host_object_mut(id) {
            obj.status.stealthed = true;
            obj.status.detected = false;
        }
        let spec = insert_spec_for(&logic, id);
        assert!(
            !spec.local_player_active,
            "defeated local is not isPlayerActive"
        );
        assert!(
            !spec.owner_is_ally_of_local,
            "relationship stays Enemies; only stealth look is forced Allies"
        );
        assert!(
            !spec.object.is_enemy,
            "inactive local must not reconstruct STEALTHLOOK_INVISIBLE"
        );
        assert!(
            !spec.object.is_temporarily_hidden(),
            "defeated local sees undetected enemy stealth as VISIBLE_FRIENDLY"
        );

        if let Some(p) = logic.roster.players.get_mut(&0) {
            p.is_alive = true;
            p.is_observer = true;
        }
        let observer = insert_spec_for(&logic, id);
        assert!(!observer.local_player_active);
        assert!(
            !observer.object.is_temporarily_hidden(),
            "observer local also sees enemy stealth blips"
        );
    }
}
