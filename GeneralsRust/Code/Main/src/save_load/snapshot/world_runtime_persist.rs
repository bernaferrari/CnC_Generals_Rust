//! Typed world records for presentation, terrain, radar, and scripts.

use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::system::radar::{
    Coord3D, ICoord2D, MAX_RADAR_EVENTS, RGBAColorInt, RadarEvent, RadarEventType,
};
use generals_sim::scripting::continuation::ScriptContinuation;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NamedTimerPersist {
    pub name: String,
    pub text: String,
    pub is_countdown: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ScriptCounterPersist {
    pub name: String,
    pub value: i32,
    pub is_countdown_timer: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ScriptFlagPersist {
    pub name: String,
    pub value: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ScriptActivePersist {
    pub name: String,
    pub is_group: bool,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NamedRevealPersist {
    pub reveal_name: String,
    pub waypoint_name: String,
    pub radius_to_reveal: f32,
    pub player_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WaterUpdatePersist {
    pub trigger_id: i32,
    pub water_name: String,
    pub change_per_frame: f32,
    pub target_height: f32,
    pub damage_amount: f32,
    pub current_height: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RadarEventPersist {
    pub event_type: u8,
    pub active: bool,
    pub create_frame: u32,
    pub die_frame: u32,
    pub fade_frame: u32,
    pub color1: [u8; 4],
    pub color2: [u8; 4],
    pub world_loc: [f32; 3],
    pub radar_loc: [i32; 2],
    pub sound_played: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawableXferPersist {
    pub object_id: u32,
    pub selection_flash_remaining: u32,
    pub selection_flash_color: Option<[f32; 3]>,
    pub decal_opacity_fade_target: f32,
    pub decal_opacity_fade_rate: f32,
    pub decal_opacity: f32,
    pub terrain_decal: u8,
    pub sub_object_visibility: crate::game_logic::host_sub_objects_upgrade::HostSubObjectVisibility,
    pub explicit_opacity: f32,
    pub drawable_status: u32,
    pub tint_status: u32,
    pub prev_tint_status: u32,
    pub fade_mode: u8,
    pub time_elapsed_fade: u32,
    pub time_to_fade: u32,
    pub has_loco_info: bool,
    pub loco_pitch: f32,
    pub loco_pitch_rate: f32,
    pub loco_roll: f32,
    pub loco_roll_rate: f32,
    pub loco_yaw: f32,
    pub loco_accel_pitch: f32,
    pub loco_accel_pitch_rate: f32,
    pub loco_accel_roll: f32,
    pub loco_accel_roll_rate: f32,
    pub stealth_opacity: f32,
    pub effective_stealth_opacity: f32,
    pub heat_vision_opacity: f32,
    pub instance_scale: f32,
    pub expiration_date: u32,
    pub hidden: bool,
    pub hidden_by_stealth: bool,
    pub overlay_icons: Vec<crate::game_logic::DrawableOverlayIcon>,
    pub tint_envelope: crate::game_logic::DrawableTintEnvelopePersist,
}

impl Default for DrawableXferPersist {
    fn default() -> Self {
        Self {
            object_id: 0,
            selection_flash_remaining: 0,
            selection_flash_color: None,
            decal_opacity_fade_target: 0.0,
            decal_opacity_fade_rate: 0.0,
            decal_opacity: 0.0,
            terrain_decal: 8,
            sub_object_visibility:
                crate::game_logic::host_sub_objects_upgrade::HostSubObjectVisibility::default(),
            explicit_opacity: 1.0,
            drawable_status: 0,
            tint_status: 0,
            prev_tint_status: 0,
            fade_mode: 0,
            time_elapsed_fade: 0,
            time_to_fade: 0,
            has_loco_info: false,
            loco_pitch: 0.0,
            loco_pitch_rate: 0.0,
            loco_roll: 0.0,
            loco_roll_rate: 0.0,
            loco_yaw: 0.0,
            loco_accel_pitch: 0.0,
            loco_accel_pitch_rate: 0.0,
            loco_accel_roll: 0.0,
            loco_accel_roll_rate: 0.0,
            stealth_opacity: 1.0,
            effective_stealth_opacity: 1.0,
            heat_vision_opacity: 0.0,
            instance_scale: 1.0,
            expiration_date: 0,
            hidden: false,
            hidden_by_stealth: false,
            overlay_icons: Vec::new(),
            tint_envelope: crate::game_logic::DrawableTintEnvelopePersist::default(),
        }
    }
}

// The v1 wire order and both directions for plain, instance-owned state.
// Fields requiring identity remapping or validation against the receiving
// roster (crews, commands) stay explicit at their respective boundaries.
macro_rules! world_dynamics {
    ($($system:ident.$owner:ident.$name:ident: $ty:ty),+ $(,)?) => {
        #[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
        struct WorldDynamics {
            $($name: $ty,)+
        }

        impl WorldDynamics {
            fn capture(world: &GameLogic) -> Self {
                Self { $($name: world.$system.$owner.$name.clone(),)+ }
            }

            fn restore(&self, world: &mut GameLogic) {
                $(world.$system.$owner.$name.clone_from(&self.$name);)+
            }
        }
    };
}

world_dynamics! {
    battle.environment.landscape: generals_sim::environment::landscape::Landscape,
    battle.environment.atmosphere: generals_sim::environment::atmosphere::Atmosphere,
    logistics.field_operations.fieldcraft: crate::game_logic::fieldcraft::Fieldcraft,
    logistics.field_operations.air_drops: crate::game_logic::air_drops::AirDrops,
    logistics.field_operations.last_bases: crate::game_logic::last_bases::LastBases,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldRuntimeSnapshot {
    pub(super) motion_rules: generals_sim::world_rules::MotionRules,
    pub rank_level_limit: i32,
    pub buildable_overrides: Vec<(String, i32)>,
    pub show_behind_building_markers: bool,
    pub draw_icon_ui: bool,
    pub show_dynamic_lod: bool,
    pub control_bar_overrides: Vec<generals_sim::command::ControlBarSlotOverride>,
    pub rank_points_to_add_at_game_start: i32,
    pub named_timer_display_shown: bool,
    pub named_timers: Vec<NamedTimerPersist>,
    pub superweapon_hidden_by_script: bool,
    pub superweapon_hidden_objects: Vec<u32>,
    pub script_sequential:
        Vec<generals_sim::scripting::sequential_scripts::SequentialScriptSnapshot>,

    pub script_counters: Vec<ScriptCounterPersist>,
    pub script_flags: Vec<ScriptFlagPersist>,
    pub script_actives: Vec<ScriptActivePersist>,
    pub script_named_reveals: Vec<NamedRevealPersist>,

    pub terrain_active_boundary: i32,
    pub polygon_water: Vec<game_engine::polygon_trigger::PolygonWaterElevations>,
    pub water_updates: Vec<WaterUpdatePersist>,
    pub radar_hidden: bool,
    pub radar_forced: bool,
    pub radar_events: Vec<RadarEventPersist>,
    pub radar_next_event: i32,
    pub radar_last_event: i32,
    /// Tactical view used during map admission, separate from the native camera pose.
    pub tactical_view_camera: Option<TacticalViewPersist>,
    pub camera: Option<CameraPersist>,
    pub drawable_xfer: Vec<DrawableXferPersist>,
    /// Script state needed to continue the current mission.
    pub script_engine_tail: Option<ScriptContinuation>,
    pub side_scripts: Option<generals_sim::scripting::side_scripts::SideScriptContinuation>,
    dynamics: WorldDynamics,
    extras: game_engine::common::system::skirmish_game_info::MatchExtras,
    /// Damage and rescues that are due after the saved frame.
    pub(super) crews: crate::game_logic::crew::CrewContinuation,
    /// Inputs already admitted at save time but awaiting a simulation tick.
    pub(super) pending_commands: super::pending_commands::PendingCommands,
}

impl Default for WorldRuntimeSnapshot {
    fn default() -> Self {
        Self {
            motion_rules: Default::default(),
            rank_level_limit: 1000,
            dynamics: Default::default(),
            extras: Default::default(),
            crews: Default::default(),
            pending_commands: Default::default(),
            buildable_overrides: Vec::new(),
            show_behind_building_markers: true,
            draw_icon_ui: true,
            show_dynamic_lod: true,
            control_bar_overrides: Vec::new(),
            rank_points_to_add_at_game_start: 0,
            named_timer_display_shown: true,
            named_timers: Vec::new(),
            superweapon_hidden_by_script: false,
            superweapon_hidden_objects: Vec::new(),
            script_sequential: Vec::new(),

            script_counters: Vec::new(),
            script_flags: Vec::new(),
            script_actives: Vec::new(),
            script_named_reveals: Vec::new(),

            terrain_active_boundary: 0,
            polygon_water: Vec::new(),
            water_updates: Vec::new(),
            radar_hidden: false,
            radar_forced: false,
            radar_events: Vec::new(),
            radar_next_event: 0,
            radar_last_event: -1,
            tactical_view_camera: None,
            camera: None,
            drawable_xfer: Vec::new(),
            script_engine_tail: None,
            side_scripts: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraPersist {
    pub angle: f32,
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub zoom: f32,
}

/// C++ View::xfer v1 saves only raw View angle and logical XYZ position.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TacticalViewPersist {
    pub angle: f32,
    pub position: [f32; 3],
}

impl CameraPersist {
    pub(crate) fn validate(&self) -> SaveLoadResult<()> {
        if !self.angle.is_finite()
            || !self.zoom.is_finite()
            || self.zoom <= 0.0
            || self
                .position
                .iter()
                .chain(&self.target)
                .any(|v| !v.is_finite())
        {
            return Err(SaveLoadError::Corrupted(
                "nonfinite or invalid native camera pose".into(),
            ));
        }
        Ok(())
    }

    /// Attach this driving view's immutable save value to one detached record.
    pub(crate) fn write_to(self, persist: &mut WorldRuntimeSnapshot) {
        persist.camera = Some(self);
    }
}

impl TacticalViewPersist {
    pub(crate) fn validate(&self) -> SaveLoadResult<()> {
        if !self.angle.is_finite() || self.position.iter().any(|v| !v.is_finite()) {
            return Err(SaveLoadError::Corrupted(
                "nonfinite TacticalView position or angle".into(),
            ));
        }
        Ok(())
    }
}

impl WorldRuntimeSnapshot {
    pub(super) fn validate_dynamics(&self, frame: u32) -> SaveLoadResult<()> {
        if !self.dynamics.landscape.valid() || !self.dynamics.atmosphere.valid() {
            return Err(SaveLoadError::Corrupted("invalid landscape or atmospheric state".into()));
        }
        if !self.dynamics.fieldcraft.room.valid_work_shifts(frame) {
            return Err(SaveLoadError::Corrupted("invalid construction shift".into()));
        }
        if !self.dynamics.air_drops.valid_at(frame) {
            return Err(SaveLoadError::Corrupted("invalid air drop state".into()));
        }
        Ok(())
    }

    pub(crate) fn camera(&self) -> Option<CameraPersist> {
        self.camera
    }
}

fn persist_radar_event(event: &RadarEvent) -> RadarEventPersist {
    RadarEventPersist {
        event_type: event.event_type as u8,
        active: event.active,
        create_frame: event.create_frame,
        die_frame: event.die_frame,
        fade_frame: event.fade_frame,
        color1: [
            event.color1.r,
            event.color1.g,
            event.color1.b,
            event.color1.a,
        ],
        color2: [
            event.color2.r,
            event.color2.g,
            event.color2.b,
            event.color2.a,
        ],
        world_loc: [event.world_loc.x, event.world_loc.y, event.world_loc.z],
        radar_loc: [event.radar_loc.x, event.radar_loc.y],
        sound_played: event.sound_played,
    }
}

fn restore_radar_event(entry: &RadarEventPersist) -> RadarEvent {
    RadarEvent {
        event_type: RadarEventType::from_ordinal(i32::from(entry.event_type)),
        active: entry.active,
        create_frame: entry.create_frame,
        die_frame: entry.die_frame,
        fade_frame: entry.fade_frame,
        color1: RGBAColorInt::new(
            entry.color1[0],
            entry.color1[1],
            entry.color1[2],
            entry.color1[3],
        ),
        color2: RGBAColorInt::new(
            entry.color2[0],
            entry.color2[1],
            entry.color2[2],
            entry.color2[3],
        ),
        world_loc: Coord3D::new(entry.world_loc[0], entry.world_loc[1], entry.world_loc[2]),
        radar_loc: ICoord2D::new(entry.radar_loc[0], entry.radar_loc[1]),
        sound_played: entry.sound_played,
    }
}

pub fn capture_world_runtime(game_logic: &GameLogic) -> WorldRuntimeSnapshot {
    #[cfg(feature = "game_client")]
    {
        capture_world_runtime_impl(game_logic, None)
    }
    #[cfg(not(feature = "game_client"))]
    {
        capture_world_runtime_impl(game_logic)
    }
}

#[cfg(feature = "game_client")]
pub fn capture_world_runtime_with_client(
    game_logic: &GameLogic,
    client: &game_client::core::game_client::GameClient,
) -> WorldRuntimeSnapshot {
    capture_world_runtime_impl(game_logic, Some(client))
}

fn capture_world_runtime_impl(
    game_logic: &GameLogic,
    #[cfg(feature = "game_client")] client: Option<&game_client::core::game_client::GameClient>,
) -> WorldRuntimeSnapshot {
    let mut persist = WorldRuntimeSnapshot::default();

    persist.motion_rules = game_logic.rules.motion_rules;
    persist.rank_level_limit = game_logic.rank_level_limit();
    persist.dynamics = WorldDynamics::capture(game_logic);
    persist.extras = game_logic.skirmish_rules().extras;
    persist.crews = crate::game_logic::crew::CrewContinuation::capture(game_logic);
    persist.pending_commands = super::pending_commands::PendingCommands::capture(game_logic);
    game_logic.note_held_up(&mut persist.dynamics.fieldcraft.room);
    persist.show_behind_building_markers = game_logic.show_behind_building_markers();
    persist.draw_icon_ui = game_logic.get_draw_icon_ui();
    persist.show_dynamic_lod = game_logic.show_dynamic_lod();
    persist.rank_points_to_add_at_game_start = game_logic.rank_points_to_add_at_game_start();
    persist.buildable_overrides = game_logic.snapshot_buildable_status_overrides();
    persist.control_bar_overrides = game_logic.control_bar_overrides().snapshot();

    persist.named_timer_display_shown = game_logic.peek_script_named_timer_display_shown();
    persist.named_timers = {
        let mut timers: Vec<NamedTimerPersist> = game_logic
            .peek_script_named_timers()
            .iter()
            .map(|(name, (text, countdown))| NamedTimerPersist {
                name: name.clone(),
                text: text.clone(),
                is_countdown: *countdown,
            })
            .collect();
        timers.sort_by(|a, b| a.name.cmp(&b.name));
        timers
    };
    persist.superweapon_hidden_by_script = !game_logic.peek_script_superweapon_display_enabled();
    persist.superweapon_hidden_objects = {
        let mut ids: Vec<u32> = game_logic
            .peek_script_superweapon_hidden_objects()
            .iter()
            .map(|id| id.0)
            .collect();
        ids.sort_unstable();
        ids
    };

    if let Some(interpreter) = game_logic.script_interpreter() {
        let (counters, flags) = interpreter.frame().variables.snapshot();
        persist.script_counters = counters
            .into_iter()
            .map(|(name, value, is_countdown_timer)| ScriptCounterPersist {
                name,
                value,
                is_countdown_timer,
            })
            .collect();
        persist.script_flags = flags
            .into_iter()
            .map(|(name, value)| ScriptFlagPersist { name, value })
            .collect();
        persist.script_sequential = interpreter.sequential().snapshot_heads();
        persist.script_named_reveals = interpreter
            .snapshot_named_reveals()
            .into_iter()
            .map(
                |(reveal_name, waypoint_name, radius_to_reveal, player_name)| NamedRevealPersist {
                    reveal_name,
                    waypoint_name,
                    radius_to_reveal,
                    player_name,
                },
            )
            .collect();
        let mut tail = interpreter.capture_continuation(game_logic.scenario.scripting.named_script_cache.wire());
        tail.game_difficulty = match game_logic.get_difficulty() {
            crate::ai::AIDifficulty::Easy => 0,
            crate::ai::AIDifficulty::Medium => 1,
            crate::ai::AIDifficulty::Hard => 2,
        };
        persist.script_engine_tail = Some(tail);
    }

    if let Ok(terrain) = game_logic.services.world_services.terrain().read() {
        persist.terrain_active_boundary = terrain.get_active_boundary();
        persist.polygon_water = terrain.get_trigger_areas().snapshot_water_elevations();
        persist.water_updates = terrain
            .snapshot_dynamic_water_entries()
            .into_iter()
            .map(|entry| WaterUpdatePersist {
                trigger_id: entry.trigger_id,
                water_name: entry.water_name.to_string(),
                change_per_frame: entry.change_per_frame,
                target_height: entry.target_height,
                damage_amount: entry.damage_amount,
                current_height: entry.current_height,
            })
            .collect();
    }

    // The GameLogic script residual is the authoritative hidden/forced pair:
    // the frame loop stamps it into this instance radar every update.
    // The same owner contributes the persisted event ring (C++ Radar::xfer).
    persist.radar_hidden = !game_logic.radar_script_enabled();
    persist.radar_forced = game_logic.radar_forced();
    {
        let radar = game_logic.radar();
        let (_, _, events, next, last) = radar.snapshot_persist_state();
        persist.radar_events = events.iter().map(persist_radar_event).collect();
        persist.radar_next_event = next as i32;
        persist.radar_last_event = last.map(|idx| idx as i32).unwrap_or(-1);
    }

    let mut ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    ids.sort();
    for id in ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        let tint_envelope = game_logic
            .view.draw_effects.drawable_tint_envelopes
            .capture(id.0)
            .unwrap_or_default();
        let saved = &object.display.appearance.saved_drawable;
        let mut explicit_opacity = object.display.appearance.drawable_explicit_opacity;
        let mut stealth_opacity = object.display.appearance.camo_friendly_opacity;
        // A headless restore has no client to retain the pulse. Once logic
        // changes the base opacity the previous pulse no longer applies.
        let mut effective_stealth_opacity = saved
            .restored_stealth_opacities
            .filter(|(base, _)| *base == stealth_opacity)
            .map_or(stealth_opacity, |(_, effective)| effective);
        let instance_scale = object.display.appearance.drawable_instance_scale;
        let mut heat_vision_opacity = 0.0;
        let mut tint_status = object.display.appearance.drawable_tint_status;
        let mut prev_tint_status = saved.prev_tint_status;
        let mut hidden = object.display.appearance.drawable_hidden;
        let mut hidden_by_stealth = object.display.appearance.camo_stealth_look == 5;
        let mut expiration_date = saved.expiration_date;
        // Drawable.cpp:5076-5108 transfers the entire motion block even at
        // zero pitch and roll. A live client supplies the allocation flag.
        let mut has_loco_info = saved.has_loco_info
            || saved.loco_pitch != 0.0
            || saved.loco_pitch_rate != 0.0
            || saved.loco_roll != 0.0
            || saved.loco_roll_rate != 0.0
            || saved.loco_yaw != 0.0
            || saved.loco_accel_pitch != 0.0
            || saved.loco_accel_pitch_rate != 0.0
            || saved.loco_accel_roll != 0.0
            || saved.loco_accel_roll_rate != 0.0;
        let mut loco_pitch = saved.loco_pitch;
        let mut loco_pitch_rate = saved.loco_pitch_rate;
        let mut loco_roll = saved.loco_roll;
        let mut loco_roll_rate = saved.loco_roll_rate;
        let mut loco_yaw = saved.loco_yaw;
        let mut loco_accel_pitch = saved.loco_accel_pitch;
        let mut loco_accel_pitch_rate = saved.loco_accel_pitch_rate;
        let mut loco_accel_roll = saved.loco_accel_roll;
        let mut loco_accel_roll_rate = saved.loco_accel_roll_rate;
        let mut overlay_icons = saved.overlay_icons.clone();
        #[cfg(feature = "game_client")]
        if let Some(left) = client.and_then(|client| client.capture_drawable_xfer_visuals(id.0)) {
            explicit_opacity = left.explicit_opacity;
            stealth_opacity = left.stealth_opacity;
            effective_stealth_opacity = left.effective_stealth_opacity;
            // The receiving host owns absolute instance scale; a legacy
            // client mirror must not overwrite it during snapshot capture.
            heat_vision_opacity = left.heat_vision_opacity;
            tint_status = left.tint_status;
            prev_tint_status = left.prev_tint_status;
            hidden = left.hidden;
            hidden_by_stealth = left.hidden_by_stealth;
            expiration_date = left.expiration_date;
            has_loco_info = left.has_loco;
            loco_pitch = left.loco_pitch;
            loco_pitch_rate = left.loco_pitch_rate;
            loco_roll = left.loco_roll;
            loco_roll_rate = left.loco_roll_rate;
            loco_yaw = left.loco_yaw;
            loco_accel_pitch = left.loco_accel_pitch;
            loco_accel_pitch_rate = left.loco_accel_pitch_rate;
            loco_accel_roll = left.loco_accel_roll;
            loco_accel_roll_rate = left.loco_accel_roll_rate;
            // An empty client list means the last icon has disappeared.
            // Drawable.cpp:5190-5234 writes occupied slots in enum order.
            overlay_icons = left
                .overlay_icons
                .into_iter()
                .map(|(name, keep_till_frame, template_name, anim_frame)| {
                    crate::game_logic::DrawableOverlayIcon {
                        name,
                        keep_till_frame,
                        template_name,
                        anim_frame,
                    }
                })
                .collect();
        }
        // STEALTHLOOK_NONE clears the pass before Drawable::xfer writes it
        // (Drawable.cpp:2535-2538,5149). Even zero must override the client's
        // older material when saving between the logic write and the draw.
        let pending_material = object.pending_second_material_pass();
        let heat_vision_opacity = pending_material.unwrap_or(heat_vision_opacity);

        let has_visuals = object.display.appearance.selection_flash.remaining != 0
            || object.display.appearance.terrain_decal.fade_rate != 0.0
            || object.display.appearance.terrain_decal.opacity != 0.0
            || object.display.appearance.terrain_decal.fade_target != 0.0
            || object.display.appearance.terrain_decal.decal_type != 8
            || !object.display.appearance.sub_object_visibility.is_empty()
            || hidden
            || hidden_by_stealth
            || object.display.appearance.drawable_fade_mode != 0
            || (explicit_opacity - 1.0).abs() > f32::EPSILON
            || (instance_scale - 1.0).abs() > f32::EPSILON
            || tint_status != 0
            || prev_tint_status != 0
            || expiration_date != 0
            || pending_material.is_some()
            || heat_vision_opacity > 0.0
            || (stealth_opacity - 1.0).abs() > f32::EPSILON
            || (effective_stealth_opacity - 1.0).abs() > f32::EPSILON
            || has_loco_info
            || !overlay_icons.is_empty()
            || tint_envelope.seen;
        if !has_visuals {
            continue;
        }
        persist.drawable_xfer.push(DrawableXferPersist {
            object_id: id.0,
            selection_flash_remaining: object.display.appearance.selection_flash.remaining,
            selection_flash_color: object.display.appearance.selection_flash.color,
            decal_opacity_fade_target: object.display.appearance.terrain_decal.fade_target,
            decal_opacity_fade_rate: object.display.appearance.terrain_decal.fade_rate,
            decal_opacity: object.display.appearance.terrain_decal.opacity,
            terrain_decal: object.display.appearance.terrain_decal.decal_type,
            sub_object_visibility: object.display.appearance.sub_object_visibility.clone(),
            explicit_opacity,
            drawable_status: u32::from(hidden),
            tint_status,
            prev_tint_status,
            fade_mode: object.display.appearance.drawable_fade_mode,
            // Drawable.cpp:5068-5074 archives progress in logic frames.
            time_elapsed_fade: game_logic
                .get_frame()
                .saturating_sub(object.display.appearance.drawable_fade_start_frame)
                .min(object.display.appearance.drawable_fade_frames),
            time_to_fade: object.display.appearance.drawable_fade_frames,
            has_loco_info,
            loco_pitch,
            loco_pitch_rate,
            loco_roll,
            loco_roll_rate,
            loco_yaw,
            loco_accel_pitch,
            loco_accel_pitch_rate,
            loco_accel_roll,
            loco_accel_roll_rate,
            stealth_opacity,
            effective_stealth_opacity,
            heat_vision_opacity,
            instance_scale,
            expiration_date,
            hidden,
            hidden_by_stealth,
            overlay_icons,
            tint_envelope,
        });
    }

    persist
}

#[cfg(test)]
pub fn restore_world_runtime(
    persist: &WorldRuntimeSnapshot,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    apply_world_runtime(persist, persist.script_engine_tail.as_ref(), game_logic)
}

pub(super) fn apply_world_runtime(
    persist: &WorldRuntimeSnapshot,
    script_tail: Option<&ScriptContinuation>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let command_overrides =
        generals_sim::command::ControlBarOverrides::from_snapshot(&persist.control_bar_overrides)
            .map_err(|error| SaveLoadError::Corrupted(error.into()))?;
    let restored_named_cache = script_tail
        .map(|tail| {
            generals_sim::scripting::named_objects::NamedScriptCache::from_wire(
                &tail.named_objects,
                |id| {
                    game_logic
                        .host_object(id)
                        .map(|object| std::sync::Arc::clone(&object.display.visual_draw_identity_token))
                },
            )
            .map_err(|error| SaveLoadError::Corrupted(error.to_string()))
        })
        .transpose()?;
    // Reject invalid ring references before mutating this candidate or any adapter.
    if persist.radar_events.len() > MAX_RADAR_EVENTS
        || !(0..MAX_RADAR_EVENTS as i32).contains(&persist.radar_next_event)
        || !(-1..MAX_RADAR_EVENTS as i32).contains(&persist.radar_last_event)
    {
        return Err(SaveLoadError::Corrupted(
            "Invalid saved radar ring indices or capacity".into(),
        ));
    }
    // CPP SequentialScript::xfer8143 rejects a retained missing nonzero ID.
    // Team admission precedes this tail; validate the receiver's exact roster
    // before mutating any script engine or resolving names in another world.
    {
        let factory = game_logic.team_factory.lock().map_err(|error| {
            SaveLoadError::Corrupted(format!("Cannot validate saved script teams: {error}"))
        })?;
        for sequence in &persist.script_sequential {
            if sequence.team_id != generals_sim::team::TEAM_ID_INVALID
                && factory.instances().find_by_id(sequence.team_id).is_none()
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "Sequential script '{}' references missing team {}",
                    sequence.script_name, sequence.team_id
                )));
            }
        }
    }
    persist.validate_dynamics(game_logic.get_frame())?;
    persist.crews.validate(
        game_logic.get_frame(),
        |id| game_logic.get_player(id).is_some(),
    ).map_err(|error| SaveLoadError::Corrupted(error.into()))?;
    game_logic.set_rank_level_limit(persist.rank_level_limit);
    persist.dynamics.restore(game_logic);
    game_logic.set_match_extras(persist.extras);
    persist.crews.restore(game_logic);
    persist.pending_commands.restore(game_logic);
    game_logic.restore_held_up();
    game_logic.set_draw_icon_ui(persist.draw_icon_ui);
    game_logic.set_show_behind_building_markers(persist.show_behind_building_markers);
    game_logic.set_show_dynamic_lod(persist.show_dynamic_lod);
    game_logic.set_rank_points_to_add_at_game_start(persist.rank_points_to_add_at_game_start);
    game_logic.restore_buildable_status_overrides(persist.buildable_overrides.clone());
    game_logic.restore_control_bar_overrides(command_overrides);

    game_logic.restore_script_named_timers(
        persist
            .named_timers
            .iter()
            .map(|timer| (timer.name.clone(), timer.text.clone(), timer.is_countdown)),
    );
    game_logic.restore_script_named_timer_display_shown(persist.named_timer_display_shown);
    game_logic.restore_script_superweapon_display_enabled(!persist.superweapon_hidden_by_script);
    game_logic.restore_script_superweapon_hidden_objects(
        persist
            .superweapon_hidden_objects
            .iter()
            .copied()
            .map(ObjectId),
    );

    let counters: Vec<(String, i32, bool)> = persist
        .script_counters
        .iter()
        .map(|c| (c.name.clone(), c.value, c.is_countdown_timer))
        .collect();
    let flags: Vec<(String, bool)> = persist
        .script_flags
        .iter()
        .map(|f| (f.name.clone(), f.value))
        .collect();
    let named_reveals: Vec<(String, String, f32, String)> = persist
        .script_named_reveals
        .iter()
        .map(|reveal| {
            (
                reveal.reveal_name.clone(),
                reveal.waypoint_name.clone(),
                reveal.radius_to_reveal,
                reveal.player_name.clone(),
            )
        })
        .collect();
    game_logic.admit_session_difficulty(script_tail.map_or(1, |tail| tail.game_difficulty));
    if let Some(interpreter) = game_logic.script_interpreter() {
        // ScriptEngine.cpp resets this stamp and omits it from Xfer. Discard
        // the outgoing timeline's stamp after its objects have retired.
        interpreter.set_object_count_changed_frame(0);
        let _ = interpreter.frame_mut().variables.restore(&counters, &flags);
        interpreter.restore_sequence_heads(&persist.script_sequential);
        interpreter.restore_named_reveals(&named_reveals);
        if let Some(tail) = script_tail {
            interpreter.restore_archive_continuation(tail);
        } else {
            interpreter.frame_mut().objects_should_receive_difficulty_bonus = true;
            interpreter.reset_names_for_legacy_load();
        }
    }

    if let Some(cache) = restored_named_cache {
        game_logic.scenario.scripting.named_script_cache = cache;
    } else {
        // An absent historical continuation has no named rows. Never retain
        // the previous running world's pointers or inferred name history.
        game_logic.scenario.scripting.named_script_cache.clear();
    }

    game_logic.restore_script_actives(
        &persist
            .script_actives
            .iter()
            .map(|entry| (entry.name.clone(), entry.is_group, entry.is_active))
            .collect::<Vec<_>>(),
    );

    {
        let handle = game_logic.services.world_services.terrain().clone();
        let mut terrain = handle
            .write()
            .map_err(|_| SaveLoadError::Corrupted("candidate terrain lock poisoned".into()))?;
        let entries = persist
            .water_updates
            .iter()
            .map(
                |entry| generals_sim::terrain::TerrainDynamicWaterSnapshotEntry {
                    trigger_id: entry.trigger_id,
                    water_name: AsciiString::from(entry.water_name.as_str()),
                    change_per_frame: entry.change_per_frame,
                    target_height: entry.target_height,
                    damage_amount: entry.damage_amount,
                    current_height: entry.current_height,
                },
            )
            .collect();
        terrain
            .regions_mut()
            .restore_saved_water(&persist.polygon_water, entries)
            .map_err(SaveLoadError::Corrupted)?;
        terrain.restore_active_boundary_from_snapshot(persist.terrain_active_boundary);
        if !persist.polygon_water.is_empty() {
            game_logic.restore_polygon_water_projection(terrain.geometry(), terrain.regions());
        }
    }

    game_logic.restore_radar_script_state(!persist.radar_hidden, persist.radar_forced);
    {
        let radar = game_logic.radar_mut();
        let mut events = std::array::from_fn(|_| RadarEvent::default());
        for (idx, entry) in persist
            .radar_events
            .iter()
            .take(MAX_RADAR_EVENTS)
            .enumerate()
        {
            events[idx] = restore_radar_event(entry);
        }
        radar.restore_persist_state(
            persist.radar_hidden,
            persist.radar_forced,
            events,
            persist.radar_next_event.max(0) as usize,
            if persist.radar_last_event >= 0 {
                Some(persist.radar_last_event as usize)
            } else {
                None
            },
        );
    }

    let frame = game_logic.get_frame();
    for entry in &persist.drawable_xfer {
        let Some(object) = game_logic.host_object_mut(ObjectId(entry.object_id)) else {
            continue;
        };
        object.display.appearance.selection_flash.remaining = entry.selection_flash_remaining;
        object.display.appearance.selection_flash.color = entry.selection_flash_color;
        object.display.appearance.terrain_decal.fade_target = entry.decal_opacity_fade_target;
        object.display.appearance.terrain_decal.fade_rate = entry.decal_opacity_fade_rate;
        object.display.appearance.terrain_decal.opacity = entry.decal_opacity;
        object.display.appearance.terrain_decal.decal_type = entry.terrain_decal;
        object.display.appearance.sub_object_visibility = entry.sub_object_visibility.clone();
        object.display.appearance.drawable_hidden = entry.hidden || entry.drawable_status != 0;
        object.display.appearance.drawable_fade_mode = entry.fade_mode;
        object.display.appearance.drawable_fade_frames = entry.time_to_fade;
        object.display.appearance.drawable_fade_start_frame = if entry.fade_mode == 0 {
            0
        } else {
            frame.saturating_sub(entry.time_elapsed_fade)
        };
        object.display.appearance.drawable_explicit_opacity = entry.explicit_opacity;
        object.display.appearance.drawable_instance_scale = entry.instance_scale;
        object.display.appearance.drawable_tint_status = entry.tint_status;
        object.display.appearance.saved_drawable = crate::game_logic::object::SavedDrawableState {
            prev_tint_status: entry.prev_tint_status,
            expiration_date: entry.expiration_date,
            restored_stealth_opacities: (entry.stealth_opacity != entry.effective_stealth_opacity)
                .then_some((entry.stealth_opacity, entry.effective_stealth_opacity)),
            has_loco_info: entry.has_loco_info,
            loco_pitch: entry.loco_pitch,
            loco_pitch_rate: entry.loco_pitch_rate,
            loco_roll: entry.loco_roll,
            loco_roll_rate: entry.loco_roll_rate,
            loco_yaw: entry.loco_yaw,
            loco_accel_pitch: entry.loco_accel_pitch,
            loco_accel_pitch_rate: entry.loco_accel_pitch_rate,
            loco_accel_roll: entry.loco_accel_roll,
            loco_accel_roll_rate: entry.loco_accel_roll_rate,
            overlay_icons: entry.overlay_icons.clone(),
        }
        .into();
        object.display.appearance.camo_friendly_opacity = entry.stealth_opacity;
        object.queue_second_material_pass(entry.heat_vision_opacity);
        if entry.hidden_by_stealth {
            object.display.appearance.camo_stealth_look = 5;
        }
        if entry.tint_envelope.seen {
            game_logic
                .view.draw_effects.drawable_tint_envelopes
                .restore(entry.object_id, entry.tint_envelope);
        }
    }
    Ok(())
}

/// Apply the client half of `Drawable::xfer` only after a staged world commits.
/// The logic half above runs against the candidate and never mutates the
/// still-playable client's drawable map.
#[cfg(feature = "game_client")]
pub fn apply_drawable_xfer_to_client(
    drawables: &[DrawableXferPersist],
    game_logic: &GameLogic,
    client: &mut game_client::core::game_client::GameClient,
) {
    apply_drawable_xfer_with_archive_state(drawables, game_logic, client, false);
}

#[cfg(feature = "game_client")]
pub(crate) fn apply_drawable_xfer_with_archive_state(
    drawables: &[DrawableXferPersist],
    game_logic: &GameLogic,
    client: &mut game_client::core::game_client::GameClient,
    client_archive_loaded: bool,
) {
    for entry in drawables {
        let Some(object) = game_logic.host_object(ObjectId(entry.object_id)) else {
            continue;
        };
        let visuals = game_client::drawable::DrawableXferVisualSnapshot {
            explicit_opacity: entry.explicit_opacity,
            stealth_opacity: entry.stealth_opacity,
            effective_stealth_opacity: entry.effective_stealth_opacity,
            instance_scale: object.display.appearance.drawable_instance_scale,
            heat_vision_opacity: entry.heat_vision_opacity,
            tint_status: entry.tint_status,
            prev_tint_status: entry.prev_tint_status,
            hidden: entry.hidden || entry.drawable_status != 0,
            hidden_by_stealth: entry.hidden_by_stealth,
            expiration_date: entry.expiration_date,
            has_loco: entry.has_loco_info,
            loco_pitch: entry.loco_pitch,
            loco_pitch_rate: entry.loco_pitch_rate,
            loco_roll: entry.loco_roll,
            loco_roll_rate: entry.loco_roll_rate,
            loco_yaw: entry.loco_yaw,
            loco_accel_pitch: entry.loco_accel_pitch,
            loco_accel_pitch_rate: entry.loco_accel_pitch_rate,
            loco_accel_roll: entry.loco_accel_roll,
            loco_accel_roll_rate: entry.loco_accel_roll_rate,
            overlay_icons: entry
                .overlay_icons
                .iter()
                .map(|icon| {
                    (
                        icon.name.clone(),
                        icon.keep_till_frame,
                        icon.template_name.clone(),
                        icon.anim_frame,
                    )
                })
                .collect(),
        };
        let _ = client.restore_drawable_xfer(entry.object_id, &visuals, client_archive_loaded);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_command_bar_rows_leave_receiving_runtime_unchanged() {
        use generals_sim::command::ControlBarSlotOverride;

        let mut receiving = GameLogic::new();
        receiving.set_rank_level_limit(4);
        receiving.set_control_bar_override("Factory", 0, Some("Construct"));
        let mut saved = capture_world_runtime(&receiving);
        saved.rank_level_limit = 7;

        let repeated = saved.control_bar_overrides[0].clone();
        let invalid_slot = ControlBarSlotOverride {
            command_set: "Factory".into(),
            slot: u8::MAX,
            button: None,
        };
        for row in [repeated, invalid_slot] {
            saved.control_bar_overrides.push(row);
            assert!(restore_world_runtime(&saved, &mut receiving).is_err());
            assert_eq!(receiving.rank_level_limit(), 4);
            assert_eq!(
                receiving.find_control_bar_override("Factory", 0),
                Some(Some("Construct"))
            );
            saved.control_bar_overrides.pop();
        }
    }

    #[test]
    fn owned_tint_save_restore_isolates_candidate_and_preserves_payload() {
        use crate::game_logic::{Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        fn world() -> (GameLogic, ObjectId) {
            let mut logic = GameLogic::new();
            logic
                .definitions.templates
                .insert("SavedTint".into(), ThingTemplate::new("SavedTint"));
            let id = logic
                .create_object("SavedTint", Team::USA, glam::Vec3::ZERO)
                .unwrap();
            logic
                .host_object_mut(id)
                .unwrap()
                .status
                .disabled.underpowered = true;
            (logic, id)
        }
        let (mut playing, id) = world();
        let color = [0.25, -0.1, 0.0];
        playing
            .host_object_mut(id)
            .unwrap()
            .flash_as_selected_with_color(color);
        let _ = PresentationFrame::try_build_from_logic(&mut playing, 0).unwrap().unit_render_inputs();
        let saved = capture_world_runtime(&playing);
        let bytes = serde_json::to_vec(&saved).unwrap();
        let decoded: WorldRuntimeSnapshot = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&decoded).unwrap(), bytes);
        playing.timing.frame = 30;
        let _ = PresentationFrame::try_build_from_logic(&mut playing, 0).unwrap().unit_render_inputs();
        let before = capture_world_runtime(&playing);
        let (mut candidate, candidate_id) = world();
        assert_eq!(id, candidate_id);
        restore_world_runtime(&decoded, &mut candidate).unwrap();
        let restored = candidate.host_object(id).unwrap();
        assert!(restored.is_selection_flashing());
        assert_eq!(restored.display.appearance.selection_flash.color, Some(color));
        let after = capture_world_runtime(&playing);
        assert_eq!(
            before.drawable_xfer[0].tint_envelope, after.drawable_xfer[0].tint_envelope,
            "restoring a staged candidate must not overwrite the playing object's envelope"
        );
        assert_eq!(
            capture_world_runtime(&candidate).drawable_xfer[0].tint_envelope,
            saved.drawable_xfer[0].tint_envelope
        );
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn pending_material_save_precedes_native_owner_and_restores_once() {
        use crate::game_logic::{Team, ThingTemplate};
        use game_client::core::game_client::{DrawableId, GameClient};
        use game_client::drawable::BasicDrawable;
        fn world() -> (GameLogic, ObjectId) {
            let mut logic = GameLogic::new();
            logic.definitions.templates.insert(
                "PendingMaterial".into(),
                ThingTemplate::new("PendingMaterial"),
            );
            let id = logic
                .create_object("PendingMaterial", Team::USA, glam::Vec3::ZERO)
                .unwrap();
            (logic, id)
        }
        fn client(object_id: ObjectId, opacity: f32) -> GameClient {
            let mut client = GameClient::new().unwrap();
            let mut drawable = BasicDrawable::new(DrawableId(0));
            drawable.set_second_material_pass_opacity(opacity);
            let id = client.register_drawable(Box::new(drawable)).unwrap();
            client.bind_drawable_to_object(id, object_id.0).unwrap();
            client
        }
        let (mut playing, id) = world();
        let live_client = client(id, 0.375);
        assert_eq!(
            capture_world_runtime_with_client(&playing, &live_client).drawable_xfer[0]
                .heat_vision_opacity,
            0.375
        );
        playing
            .host_object_mut(id)
            .unwrap()
            .queue_second_material_pass(0.625);
        let saved = capture_world_runtime_with_client(&playing, &live_client);
        assert_eq!(
            saved.drawable_xfer[0].heat_vision_opacity, 0.625,
            "unadmitted direct write is newer than native residual"
        );
        assert_eq!(
            playing
                .host_object(id)
                .unwrap()
                .pending_second_material_pass(),
            Some(0.625),
            "capture must not acknowledge the command"
        );
        assert_eq!(
            live_client
                .capture_drawable_xfer_visuals(id.0)
                .unwrap()
                .heat_vision_opacity,
            0.375,
            "capture must not mutate native owner"
        );
        let bytes = serde_json::to_vec(&saved).unwrap();
        let decoded: WorldRuntimeSnapshot = serde_json::from_slice(&bytes).unwrap();
        let (mut candidate, candidate_id) = world();
        assert_eq!(id, candidate_id);
        restore_world_runtime(&decoded, &mut candidate).unwrap();
        assert_eq!(
            candidate
                .host_object(id)
                .unwrap()
                .pending_second_material_pass(),
            Some(0.625)
        );
        let mut restored_client = client(id, 0.0);
        apply_drawable_xfer_to_client(&decoded.drawable_xfer, &candidate, &mut restored_client);
        assert_eq!(
            restored_client
                .capture_drawable_xfer_visuals(id.0)
                .unwrap()
                .heat_vision_opacity,
            0.625
        );
        candidate
            .host_object_mut(id)
            .unwrap()
            .acknowledge_second_material_pass(0.625);
        assert_eq!(
            candidate
                .host_object(id)
                .unwrap()
                .pending_second_material_pass(),
            None
        );
        assert_eq!(
            capture_world_runtime_with_client(&candidate, &restored_client).drawable_xfer[0]
                .heat_vision_opacity,
            0.625,
            "acknowledged restore keeps canonical saved residual"
        );
        assert_eq!(
            playing
                .host_object(id)
                .unwrap()
                .pending_second_material_pass(),
            Some(0.625)
        );
    }

    #[test]
    fn world_runtime_defaults_match_cpp_globals() {
        let persist = WorldRuntimeSnapshot::default();
        assert_eq!(persist.rank_level_limit, 1000);
        assert!(persist.draw_icon_ui);
        assert!(persist.show_behind_building_markers);
        assert!(persist.named_timer_display_shown);
        assert!(!persist.radar_hidden);
        assert!(!persist.radar_forced);
    }

}

#[cfg(test)]
#[path = "camera_ownership_tests.rs"]
mod camera_ownership_tests;

#[cfg(test)]
#[path = "world_runtime_persist/absolute_scale_tests.rs"]
mod absolute_scale_tests;

#[cfg(test)]
mod drawable_continuation_tests;
