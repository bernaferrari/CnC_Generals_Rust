use super::*;
use crate::display::image::{ensure_client_mapped_image, get_mapped_image_collection};
use crate::display::view::{Point3, with_tactical_view_ref};
use crate::drawable_info::DrawableInfo;
use crate::gui::display_string::get_display_string_manager;
use crate::gui::font::{FontDesc, get_font_library};
use crate::language_filter::get_language_filter;
use crate::system::TimeOfDay;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::audio::audio_event_rts::AudioEventRts;
use game_engine::common::audio::dynamic_audio_event_info::DynamicAudioEventInfo;
use game_engine::common::audio::game_audio::get_global_audio_manager;
use game_engine::common::bit_flags::{
    ModelConditionBitFlags, ModelConditionFlags, create_model_condition_flags,
};
use game_engine::common::ini::{TimeOfDay as IniTimeOfDay, get_anim2d_collection, get_global_data};
use game_engine::common::system::game_common::WhichTurretType;
use generals_game_domain::primitives::{FormationID, INVALID_ID, ObjectID};
use generals_sim::weapon::WeaponSlotType;
use generals_presentation::draw::BoneOverrideState;
use gamelogic::helpers::TheGameLogic;
use generals_presentation::draw::ModelDrawState;
use gamelogic::scripting::get_script_engine;
use generals_sim::scripting::frame::TFade;

use gamelogic::object::registry::OBJECT_REGISTRY;
use gamelogic::player::{NO_HOTKEY_SQUAD, NUM_HOTKEY_SQUADS};
use parking_lot::Mutex;
use std::error::Error;
use std::sync::Arc;

impl BasicDrawable {
    // ---------------------------------------------------------------------------
    // 2D icon overlay methods (matches C++ Drawable.cpp drawIconUI, drawHealthBar,
    // drawVeterancy, drawConstructPercent, drawCaption, computeHealthRegion)
    //
    // These methods compute overlay data and store it in self.overlay_data.
    // The actual GPU rendering is handled by the render pipeline later.
    // ---------------------------------------------------------------------------

    /// C++ parity: free function `computeHealthRegion` (Drawable.cpp:2661-2704).
    ///
    /// Projects the object's health-box anchor through the tactical view and
    /// scales width by 1/zoom. Returns `None` when the drawable has no object,
    /// the object is IgnoredInGui (zero dimensions), or world→screen fails.
    ///
    /// Fail-closed residual: uses live object + tactical view when available;
    /// falls back to a previously cached region only when projection is unavailable
    /// but a region was seeded (test / offline icon UI path).
    pub fn compute_health_region(&self) -> Option<IRegion2D> {
        // A live presentation region is output from this draw, never a seeded
        // fallback. C++ recomputes it for the current camera on every draw.
        if dual_world_registry_unavailable() && self.presentation_health_box.is_some() {
            return self.compute_health_region_from_presentation_pose();
        }
        if let Some(region) = self.compute_health_region_from_object() {
            return Some(region);
        }
        // Offline / test path: honor an explicitly seeded region (matches prior stub).
        self.overlay_data.health_region
    }

    fn compute_health_region_from_object(&self) -> Option<IRegion2D> {
        // Wave 977: host empty dual-world → compute screen region from drawable pose residual.
        if dual_world_registry_unavailable() {
            if let Some(region) = self.overlay_data.health_region {
                return Some(region);
            }
            return self.compute_health_region_from_presentation_pose();
        }

        let obj_id = self.object_id?;
        let obj_arc = OBJECT_REGISTRY.get_object(obj_id)?;
        let obj_guard = obj_arc.read().ok()?;

        let (health_box_height, health_box_width) = obj_guard.get_health_box_dimensions();
        // C++: if (!obj->getHealthBoxDimensions(...)) return FALSE;
        if health_box_width <= 0.0 || health_box_height <= 0.0 {
            return None;
        }

        let world = obj_guard.get_health_box_position();
        let world_pt = Point3::new(world.x, world.y, world.z);
        Self::health_region_from_world_point(world_pt, health_box_width)
    }

    /// Wave 977: host presentation pose → health bar from C++ health box geometry.
    fn compute_health_region_from_presentation_pose(&self) -> Option<IRegion2D> {
        if self
            .presentation_kind_names
            .iter()
            .any(|k| k.eq_ignore_ascii_case("IgnoredInGui"))
        {
            return None;
        }
        let pos = self.position;
        let (width, z_off) = self.presentation_health_box?;
        if width <= 0.0 {
            return None;
        }
        let world_pt = Point3::new(pos.x, pos.y, pos.z + z_off);
        Self::health_region_from_world_point(world_pt, width)
    }

    fn health_region_from_world_point(
        world_pt: Point3,
        health_box_width: f32,
    ) -> Option<IRegion2D> {
        let (screen_center, zoom) = with_tactical_view_ref(|view| {
            let screen = view.world_to_screen(&world_pt)?;
            Some((screen, view.zoom()))
        })?;
        Some(Self::health_region_from_screen_center(
            ICoord2D::new(screen_center.x, screen_center.y),
            health_box_width,
            zoom,
        ))
    }

    fn compute_health_region_from_receiving_camera(
        &self,
        camera: &DrawableIconCamera,
    ) -> Option<IRegion2D> {
        let (width, _) = self.presentation_health_box?;
        if width <= 0.0 {
            return None;
        }
        let world = glam::Vec3::from_array(self.presentation_health_box_position?);
        let (screen, on_screen) = camera.project(world)?;
        on_screen.then(|| Self::health_region_from_screen_center(screen, width, camera.zoom))
    }

    fn health_region_from_screen_center(
        screen_center: ICoord2D,
        health_box_width: f32,
        zoom: f32,
    ) -> IRegion2D {
        // C++: widthScale = 1.0f / zoom; height forced to 3.0 after scale.
        let zoom = if zoom.abs() < f32::EPSILON { 1.0 } else { zoom };
        let health_box_width = health_box_width / zoom;
        let health_box_height = 3.0_f32;

        let lo_x = (screen_center.x as f32 - health_box_width * 0.45) as i32;
        let lo_y = (screen_center.y as f32 - health_box_height * 0.5) as i32;
        let hi_x = (lo_x as f32 + health_box_width) as i32;
        let hi_y = (lo_y as f32 + health_box_height) as i32;

        IRegion2D::new(
            ICoord2D::new(lo_x, lo_y),
            ICoord2D::new(hi_x, hi_y),
        )
    }

    fn draw_health_bar(&mut self, health_region: &IRegion2D) {
        // C++ Drawable::drawHealthBar (`Drawable.cpp:3825-3937`).
        self.overlay_data.health_region = Some(*health_region);
        self.overlay_data.health_bar_visible = false;

        if !self.show_object_health_enabled() || !self.selected_or_moused_over_for_icon_pips() {
            return;
        }
        if self.is_object_kind_of(generals_sim::kind_of::classic::KindOf::ForceAttackable) {
            return;
        }

        let use_presentation = dual_world_registry_unavailable() || self.object_id.is_none();
        let (health, max_health, under_construction, disabled_not_held, really_damaged, damaged) =
            if use_presentation {
                // Wave 1114: dual health-bar residual fail-closed on dead presentation.
                if self.presentation_health_pct <= 0.0 {
                    return;
                }
                // The presentation sync stamps the damage bits onto this drawable
                // every frame via `react_to_body_damage_state_change`
                // (impl_update.rs `stamp_presentation_object_residual`), so the
                // model-condition flags are authoritative here, exactly like C++
                // reading `m_conditionState`.
                (
                    self.presentation_health_pct,
                    1.0,
                    self.presentation_under_construction,
                    self.presentation_disabled,
                    self.model_condition_flags
                        .test(ModelConditionFlags::REALLYDAMAGED),
                    self.model_condition_flags.test(ModelConditionFlags::DAMAGED),
                )
            } else {
                let Some(obj_id) = self.object_id else {
                    return;
                };
                let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
                    return;
                };
                let Ok(obj_guard) = obj_arc.read() else {
                    return;
                };
                let health = obj_guard.get_health();
                let max_health = obj_guard.get_max_health();
                if max_health == 0.0 || health == 0.0 {
                    return;
                }
                use game_engine::common::thing::update_module::DisabledType;
                use generals_sim::object::BodyDamageType;
                let disabled_not_held =
                    obj_guard.is_disabled() && !obj_guard.is_disabled_by_type(DisabledType::Held);
                // C++ reads the Drawable's `m_conditionState` bits, which are written
                // only by `reactToBodyDamageStateChange` from the object's body damage
                // state. The legacy (non-dual-world) path never syncs those bits onto
                // the client BasicDrawable, so derive them from the same source of
                // truth: the body module's damage state. The bit mapping is exactly
                // C++ TheDamageMap / reactToBodyDamageStateChange: Damaged -> DAMAGED,
                // ReallyDamaged -> REALLY_DAMAGED, Pristine/Rubble -> neither of the
                // two bits this color shift tests.
                let body_damage_state = obj_guard
                    .get_body_module()
                    .and_then(|body| body.lock().ok().map(|guard| guard.get_damage_state()))
                    .unwrap_or(BodyDamageType::Pristine);
                (
                    health,
                    max_health,
                    obj_guard.is_under_construction(),
                    disabled_not_held,
                    body_damage_state == BodyDamageType::ReallyDamaged,
                    body_damage_state == BodyDamageType::Damaged,
                )
            };

        let ratio = (health / max_health).clamp(0.0, 1.0);
        let (fill, outline) = health_bar_colors(
            ratio,
            under_construction || disabled_not_held,
            really_damaged,
            damaged,
        );
        self.overlay_data.health_ratio = ratio;
        self.overlay_data.health_fill = fill;
        self.overlay_data.health_outline = outline;
        self.overlay_data.health_bar_visible = true;
        self.overlay_data.visible = true;
    }

    /// C++ `Drawable::s_veterancyImage[level]` (`Drawable.cpp:254-257`).
    /// Regular (0) has no chevron; Veteran/Elite/Heroic use SCVeter1-3.
    pub fn veterancy_image_name(level: u8) -> Option<&'static str> {
        match level {
            1 => Some("SCVeter1"),
            2 => Some("SCVeter2"),
            0 => None,
            _ => Some("SCVeter3"),
        }
    }

    fn draw_veterancy(&mut self, _health_region: &IRegion2D) {
        // Wave 970: host empty dual-world → presentation veterancy residual.
        if dual_world_registry_unavailable() {
            // Wave 1114: dual veterancy residual fail-closed on dead presentation.
            if self.presentation_health_pct <= 0.0 {
                self.overlay_data.veterancy_level = 0;
                return;
            }
            self.overlay_data.veterancy_level = self.presentation_veterancy_level;
            return;
        }

        if let Some(obj_id) = self.object_id {
            let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
                return;
            };
            let Ok(obj_guard) = obj_arc.read() else {
                return;
            };
            if obj_guard.with_experience_tracker(|_| ()).is_some() {
                self.overlay_data.veterancy_level = obj_guard.get_veterancy_level() as u8;
            }
        }
    }

    fn draw_construct_percent(&mut self, camera: Option<&DrawableIconCamera>) {
        let facts = if dual_world_registry_unavailable() {
            (self.presentation_under_construction && !self.presentation_sold).then_some((
                self.presentation_construction_percent,
                self.presentation_construction_center_height,
            ))
        } else {
            self.object_id.and_then(|id| OBJECT_REGISTRY.get_object(id)).and_then(|object| {
                let object = object.read().ok()?;
                (object.is_under_construction()
                    && !object.test_status(generals_sim::object::ObjectStatusTypes::Sold))
                .then(|| (
                    object.get_construction_percent() as f32 / 100.0,
                    object.get_geometry_info().get_z_delta_to_center_position(),
                ))
            })
        };
        self.overlay_data.is_under_construction = facts.is_some();
        self.overlay_data.construction_percent = facts.map_or(0.0, |(percent, _)| percent);
        self.overlay_data.construct_center = facts.and_then(|(_, height)| {
            // Drawable.cpp:3718-3729 projects geometry center, independently
            // of whether the health-box projection produced a screen region.
            let pos = self.position;
            let screen = if let Some(camera) = camera {
                let center = glam::Vec3::new(pos.x, pos.y + height, pos.z);
                camera.project(center).map(|(screen, _)| screen)
            } else {
                let center = Point3::new(pos.x, pos.y, pos.z + height);
                with_tactical_view_ref(|view| view.world_to_screen_tri_return(&center).1)
                    .map(|screen| ICoord2D::new(screen.x, screen.y))
            }?;
            (screen.x >= 1).then_some(screen)
        });
        // Nothing to count until work begins; the ghost says it is planned.
        let begun = self.overlay_data.construction_percent > 0.;
        self.overlay_data.construct_text = self.overlay_data.construct_center.filter(|_| begun)
            .map(|_| format_under_construction_desc(self.overlay_data.construction_percent));
    }

    /// C++ `Drawable::drawCaption` (Drawable.cpp:3737-3768) never reads the
    /// health-bar region — it projects the drawable center independently — so
    /// the caller invokes it unconditionally, exactly like C++.
    pub fn draw_caption(&mut self) {
        if let Some(caption) = self.caption_text.as_ref() {
            self.overlay_data.caption = Some(caption.clone());
            self.overlay_data.caption_world =
                Some([self.position.x, self.position.y, self.position.z]);
            self.overlay_data.visible = true;
        } else {
            self.overlay_data.caption = None;
            self.overlay_data.caption_world = None;
        }
    }

    /// C++ `Drawable::drawEmoticon` (Drawable.cpp:2826-2860) is called with a
    /// possibly-NULL region and guards internally: the emoticon draws only
    /// when the region exists and the icon is still active; otherwise the
    /// icon is cleared.
    pub fn draw_emoticon(&mut self, health_region: Option<&IRegion2D>) {
        // C++ parity: Drawable.cpp drawEmoticon (lines 2826-2857)
        if let Some(icon_info) = &self.icon_info {
            let now = self.current_frame;
            if icon_info.icons.contains_key(&IconType::Emoticon) {
                let active = health_region.is_some()
                    && icon_info
                        .keep_till_frame
                        .get(&IconType::Emoticon)
                        .is_some_and(|&frame| frame >= now);
                self.overlay_data.show_emoticon = active;
                if !active {
                    self.clear_emoticon();
                }
            }
        }
    }

    /// Admit the receiving client's current hover once for this presentation
    /// traversal. UI-text and icon gates read the same completed draw facts.
    pub fn admit_presentation_moused_over(&mut self, hovered: bool) {
        self.presentation_moused_over = hovered && self.id != DrawableId::INVALID;
    }

    pub(super) fn selected_or_moused_over_for_icon_pips(&self) -> bool {
        self.selected || self.presentation_selected || self.presentation_moused_over
    }

    fn show_object_health_enabled(&self) -> bool {
        get_global_data()
            .map(|data| data.read().diagnostics.show_object_health)
            .unwrap_or(false)
    }

    fn icon_ui_allowed(&self, draw_icon_ui: bool) -> bool {
        // C++ Drawable::drawIconUI (`Drawable.cpp:2740`).
        if !draw_icon_ui || self.icon_ui_hidden_by_shroud() {
            return false;
        }
        let fade = get_script_engine()
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().map(|engine| engine.get_fade()))
            .unwrap_or(TFade::None);
        fade == TFade::None
    }

    fn is_local_player_object(&self) -> bool {
        if dual_world_registry_unavailable() {
            // Host residual: selected/moused units are the local player's chrome.
            return self.selected_or_moused_over_for_icon_pips();
        }
        let Some(obj_id) = self.object_id else {
            return false;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return false;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return false;
        };
        obj_guard.is_locally_controlled()
    }

    fn pip_icon_gates_pass(&self) -> bool {
        // C++ drawAmmo/drawContained (`Drawable.cpp:2865-2870`, `:2923-2928`).
        self.show_object_health_enabled()
            && self.selected_or_moused_over_for_icon_pips()
            && self.is_local_player_object()
    }

    fn draws_any_ui_text_with_group(&self, group: Option<Option<u8>>) -> bool {
        if !self.selected && !self.presentation_selected {
            return false;
        }
        if group.is_none() || dual_world_registry_unavailable() || self.object_id.is_none() {
            let group = group.map(|value| value.map(i32::from).unwrap_or(NO_HOTKEY_SQUAD))
                .unwrap_or(self.presentation_hotkey_group as i32);
            if group > NO_HOTKEY_SQUAD && group < NUM_HOTKEY_SQUADS as i32 {
                return true;
            }
            return self.presentation_formation_id != 0;
        }
        let Some(obj_id) = self.object_id else {
            return false;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return false;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return false;
        };
        if !obj_guard.is_locally_controlled() {
            return false;
        }
        if group.flatten().is_some() {
            return true;
        }
        obj_guard.get_formation_id() != FormationID::NONE
    }

    fn queue_ui_text_overlay(&mut self, group: Option<Option<u8>>) {
        if !self.draws_any_ui_text_with_group(group) {
            return;
        }
        self.overlay_data.queue_ui_text = true;
        if group.is_none() || dual_world_registry_unavailable() || self.object_id.is_none() {
            let group = group.map(|value| value.map(i32::from).unwrap_or(NO_HOTKEY_SQUAD))
                .unwrap_or(self.presentation_hotkey_group as i32);
            if group > NO_HOTKEY_SQUAD && group < NUM_HOTKEY_SQUADS as i32 {
                self.overlay_data.group_numeral = Some(group as u8);
            }
            if self.presentation_formation_id != 0 {
                self.overlay_data.show_formation = true;
            }
            return;
        }
        let Some(obj_id) = self.object_id else {
            return;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };
        if let Some(group_number) = group.flatten() {
            self.overlay_data.group_numeral = Some(group_number);
        }
        if obj_guard.get_formation_id() != FormationID::NONE {
            self.overlay_data.show_formation = true;
        }
    }

    fn clear_icon_ui_overlay(&mut self) {
        self.overlay_data.visible = false;
        self.overlay_data.health_bar_visible = false;
        self.overlay_data.show_ammo = false;
        self.overlay_data.show_contained = false;
        self.overlay_data.show_healing = false;
        self.overlay_data.show_disabled = false;
        self.overlay_data.show_enthusiastic = false;
        self.overlay_data.show_bombed = false;
        self.overlay_data.show_emoticon = false;
        self.overlay_data.queue_ui_text = false;
        self.overlay_data.group_numeral = None;
        self.overlay_data.show_formation = false;
        self.overlay_data.construct_text = None;
        self.overlay_data.construct_center = None;
        self.overlay_data.is_under_construction = false;
    }

    fn mark_overlay_visible_if_any_chrome(&mut self) {
        let o = &self.overlay_data;
        if o.health_bar_visible
            || o.construct_center.is_some()
            || o.show_ammo
            || o.show_contained
            || o.show_healing
            || o.show_disabled
            || o.show_enthusiastic
            || o.show_bombed
            || o.show_emoticon
            || o.queue_ui_text
            || o.veterancy_level > 0
            || o.caption.as_ref().is_some_and(|c| !c.is_empty())
        {
            self.overlay_data.visible = true;
        }
    }

    pub fn draw_ammo(&mut self, _health_region: &IRegion2D) {
        // C++ Drawable::drawAmmo (`Drawable.cpp:2865-2870`).
        if !self.pip_icon_gates_pass() {
            self.overlay_data.show_ammo = false;
            return;
        }
        if dual_world_registry_unavailable() {
            // Wave 1114: dual ammo residual fail-closed on dead presentation.
            if self.presentation_health_pct <= 0.0 || self.presentation_effectively_stealthed {
                self.overlay_data.show_ammo = false;
                return;
            }
            if self.presentation_ammo_pip_total == 0 {
                self.overlay_data.show_ammo = false;
                return;
            }
            self.overlay_data.ammo_total = self.presentation_ammo_pip_total;
            self.overlay_data.ammo_full = self.presentation_ammo_pip_full;
            self.overlay_data.show_ammo = true;
            return;
        }

        // C++ gates on: TheGlobalData->m_showObjectHealth && (isSelected() || mousedOver)
        //              && obj->getControllingPlayer() == ThePlayerList->getLocalPlayer()
        if !self.selected_or_moused_over_for_icon_pips() {
            self.overlay_data.show_ammo = false;
            return;
        }

        let Some(obj_id) = self.object_id else {
            return;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };

        // C++ calls obj->getAmmoPipShowingInfo(numTotal, numFull).
        // The Rust Object doesn't have this method yet, so we query via weapon set.
        // For parity, we store the ammo state for the render pipeline.
        let (total, full) = obj_guard.get_ammo_pip_info();
        if total == 0 {
            self.overlay_data.show_ammo = false;
            return;
        }
        self.overlay_data.ammo_total = total as u8;
        self.overlay_data.ammo_full = full as u8;
        self.overlay_data.show_ammo = true;
    }

    pub fn draw_contained(&mut self, _health_region: &IRegion2D) {
        // C++ Drawable::drawContained (`Drawable.cpp:2923-2928`).
        if !self.pip_icon_gates_pass() {
            self.overlay_data.show_contained = false;
            return;
        }
        if dual_world_registry_unavailable() {
            // Wave 1114: dual contain residual fail-closed on dead presentation.
            if self.presentation_health_pct <= 0.0 || self.presentation_effectively_stealthed {
                self.overlay_data.show_contained = false;
                return;
            }
            if self.presentation_max_garrison == 0 {
                self.overlay_data.show_contained = false;
                return;
            }
            self.overlay_data.contained_total = self.presentation_max_garrison;
            self.overlay_data.contained_full = self
                .presentation_occupant_count
                .min(self.presentation_max_garrison);
            self.overlay_data.contained_infantry_count = self.overlay_data.contained_full;
            self.overlay_data.show_contained = true;
            return;
        }

        let Some(obj_id) = self.object_id else {
            return;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };

        let Some(contain_arc) = obj_guard.get_contain() else {
            self.overlay_data.show_contained = false;
            return;
        };
        let Ok(contain_guard) = contain_arc.lock() else {
            return;
        };

        let (num_total, num_full, show_pips) = contain_guard.get_container_pips_to_show();
        if !show_pips || num_full == 0 {
            self.overlay_data.show_contained = false;
            return;
        }

        self.overlay_data.contained_full = num_full.max(0).min(u8::MAX as i32) as u8;
        self.overlay_data.contained_total = num_total.max(0).min(u8::MAX as i32) as u8;
        self.overlay_data.show_contained = true;

        // C++ counts infantry among contained items for green/blue color coding
        let contained_objects = contain_guard.get_contained_objects();
        let mut infantry_count: u8 = 0;
        for &cid in contained_objects.iter() {
            if let Some(c_arc) = OBJECT_REGISTRY.get_object(cid) {
                if let Ok(c_guard) = c_arc.read() {
                    if c_guard.is_kind_of(generals_sim::kind_of::classic::KindOf::Infantry) {
                        infantry_count = infantry_count.saturating_add(1);
                    }
                }
            }
        }
        self.overlay_data.contained_infantry_count = infantry_count;
    }

    fn clear_healing_icons(&mut self) {
        if let Some(info) = &mut self.icon_info {
            info.clear_icon(IconType::DefaultHeal);
            info.clear_icon(IconType::StructureHeal);
            info.clear_icon(IconType::VehicleHeal);
        }
    }

    pub fn draw_healing(&mut self, _health_region: &IRegion2D) {
        // Wave 983: host empty dual-world → presentation healing residual.
        if dual_world_registry_unavailable() {
            let healing = self.presentation_health_pct > 0.0
                && self.presentation_show_healing
                && !self.presentation_kind_names.iter().any(|name| {
                    name.eq_ignore_ascii_case("NoHealIcon") || name.eq_ignore_ascii_case("NO_HEAL_ICON")
                });
            self.overlay_data.show_healing = healing;
            self.overlay_data.healing_icon_type = if healing { self.presentation_healing_icon_type } else { 0 };
            if !healing {
                self.clear_healing_icons();
            }
            return;
        }

        // C++ parity: Drawable.cpp drawHealing (lines 3212-3301)
        // Shows healing icon when last healing was within HEALING_ICON_DISPLAY_TIME (90 frames = 3s).
        const HEALING_ICON_DISPLAY_TIME: u32 = 90; // 3 seconds at 30 FPS

        let Some(obj_id) = self.object_id else {
            return;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };

        if obj_guard.is_kind_of(generals_sim::kind_of::classic::KindOf::NoHealIcon) {
            self.overlay_data.show_healing = false;
            self.clear_healing_icons();
            return;
        }

        let mut show_healing = false;
        if let Some(body_arc) = obj_guard.get_body_module() {
            if let Ok(body_guard) = body_arc.lock() {
                let health = body_guard.get_health();
                let max_health = body_guard.get_max_health();
                if health != max_health {
                    let last_heal = body_guard.get_last_healing_timestamp();
                    let now = self.current_frame;
                    // C++ guards against early-game false positives
                    if now > HEALING_ICON_DISPLAY_TIME
                        && now.saturating_sub(last_heal) <= HEALING_ICON_DISPLAY_TIME
                    {
                        show_healing = true;
                    }
                }
            }
        }

        self.overlay_data.show_healing = show_healing;

        if show_healing {
            // C++ picks icon type based on KindOf
            if obj_guard.is_kind_of(generals_sim::kind_of::classic::KindOf::Structure) {
                self.overlay_data.healing_icon_type = 1; // ICON_STRUCTURE_HEAL
            } else if obj_guard.is_kind_of(generals_sim::kind_of::classic::KindOf::Vehicle) {
                self.overlay_data.healing_icon_type = 2; // ICON_VEHICLE_HEAL
            } else {
                self.overlay_data.healing_icon_type = 0; // ICON_DEFAULT_HEAL
            }
        } else {
            // Kill any existing healing icon (matches C++ else branch)
            self.clear_healing_icons();
        }
    }

    pub fn draw_enthusiastic(&mut self, _health_region: &IRegion2D) {
        // Wave 972: host empty dual-world → presentation enthusiastic residual.
        if dual_world_registry_unavailable() {
            // Wave 1114: dual enthusiastic residual fail-closed on dead presentation.
            if self.presentation_health_pct <= 0.0 {
                self.overlay_data.show_enthusiastic = false;
                return;
            }
            self.overlay_data.show_enthusiastic = self.presentation_weapon_bonus_enthusiastic;
            return;
        }

        // C++ parity: Drawable.cpp drawEnthusiastic (lines 3306-3373)
        let Some(obj_id) = self.object_id else {
            return;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };

        use gamelogic::common::types::WeaponBonusConditionFlags;
        let bonus = obj_guard.get_weapon_bonus_condition();
        let has_enthusiastic = bonus.contains(WeaponBonusConditionFlags::ENTHUSIASTIC);
        let has_subliminal = bonus.contains(WeaponBonusConditionFlags::SUBLIMINAL);

        if has_enthusiastic {
            self.overlay_data.show_enthusiastic = true;
            self.overlay_data.show_subliminal = has_subliminal;
        } else {
            self.overlay_data.show_enthusiastic = false;
            self.overlay_data.show_subliminal = false;
            if let Some(ref mut icon_info) = self.icon_info {
                icon_info.clear_icon(IconType::Enthusiastic);
                icon_info.clear_icon(IconType::EnthusiasticSubliminal);
            }
        }
    }

    pub fn draw_demoralized(&mut self, _health_region: &IRegion2D) {
        // Wave 987: C++ ALLOW_DEMORALIZE is off in retail Zero Hour.
        // TheWeaponBonusNames uses DEMORALIZED_OBSOLETE; demoralized icon residual
        // is fail-closed on both host empty dual-world and dual-world registry paths.
        // (Drawable.cpp drawDemoralized is #ifdef ALLOW_DEMORALIZE.)
        let _ = (
            dual_world_registry_unavailable(),
            self.object_id,
            _health_region,
        );
        self.overlay_data.show_demoralized = false;
    }

    pub fn draw_bombed(&mut self, _health_region: &IRegion2D) {
        // Wave 972: host empty dual-world → presentation carbomb residual.
        if dual_world_registry_unavailable() {
            // Wave 1114: dual bombed residual fail-closed on dead presentation.
            if self.presentation_health_pct <= 0.0 {
                self.overlay_data.show_bombed = false;
                self.overlay_data.bomb_type = 0;
                self.overlay_data.bomb_timer_seconds = 0;
                return;
            }
            if self.presentation_is_carbomb {
                self.overlay_data.show_bombed = true;
                self.overlay_data.bomb_type = 3;
                self.overlay_data.bomb_timer_seconds = 0;
            } else if self.presentation_bomb_type != 0 {
                self.overlay_data.show_bombed = true;
                self.overlay_data.bomb_type = self.presentation_bomb_type;
                self.overlay_data.bomb_timer_seconds = self.presentation_bomb_timer_seconds;
            } else {
                self.overlay_data.show_bombed = false;
                self.overlay_data.bomb_type = 0;
                self.overlay_data.bomb_timer_seconds = 0;
            }
            return;
        }

        // C++ parity: Drawable.cpp drawBombed (lines 3435-3609)
        let Some(obj_id) = self.object_id else {
            return;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };

        // C++ WEAPONSET_CARBOMB && controllingPlayer == localPlayer.
        if obj_guard.test_weapon_set_flag(generals_sim::weapon::WeaponSetType::CarBomb)
            && obj_guard.is_locally_controlled()
        {
            self.overlay_data.show_bombed = true;
            self.overlay_data.bomb_type = 3; // car bomb
            self.overlay_data.bomb_timer_seconds = 0;
            return;
        }

        let sticky = obj_guard
            .find_update_module("StickyBombUpdate")
            .and_then(|handle| {
                handle.with_module(|module| {
                    module
                        .get_sticky_bomb_control_interface()
                        .and_then(|sticky| {
                            if sticky.get_target() == INVALID_ID {
                                return None;
                            }
                            Some((sticky.is_timed_bomb(), sticky.get_detonation_frame()))
                        })
                })
            });
        if let Some((timed, die_frame)) = sticky {
            self.overlay_data.show_bombed = true;
            if timed {
                self.overlay_data.bomb_type = 1;
                let now = TheGameLogic::get_frame();
                let remaining = die_frame.saturating_sub(now);
                self.overlay_data.bomb_timer_seconds = ((remaining as f32) / 30.0).ceil() as u32;
            } else {
                self.overlay_data.bomb_type = 2;
                self.overlay_data.bomb_timer_seconds = 0;
            }
        } else {
            self.overlay_data.show_bombed = false;
            self.overlay_data.bomb_type = 0;
            self.overlay_data.bomb_timer_seconds = 0;
            if let Some(icon_info) = &mut self.icon_info {
                let now = self.current_frame;
                let expired_timed = icon_info
                    .keep_till_frame
                    .get(&IconType::BombTimed)
                    .is_none_or(|&f| f <= now);
                let expired_remote = icon_info
                    .keep_till_frame
                    .get(&IconType::BombRemote)
                    .is_none_or(|&f| f <= now);
                if expired_timed {
                    icon_info.clear_icon(IconType::BombTimed);
                }
                if expired_remote {
                    icon_info.clear_icon(IconType::BombRemote);
                }
            }
        }
    }

    pub fn draw_disabled(&mut self, _health_region: &IRegion2D) {
        // Wave 972: host empty dual-world → presentation disabled residual.
        if dual_world_registry_unavailable() {
            // Wave 1114: dual disabled residual fail-closed on dead presentation.
            if self.presentation_health_pct <= 0.0 {
                self.overlay_data.show_disabled = false;
                return;
            }
            self.observe_disabled_icon(self.presentation_disabled);
            return;
        }

        // C++ parity: Drawable.cpp drawDisabled (lines 3614-3667)
        // Checks: DISABLED_HACKED || DISABLED_PARALYZED || DISABLED_EMP ||
        //         DISABLED_SUBDUED || DISABLED_UNDERPOWERED
        let Some(obj_id) = self.object_id else {
            return;
        };
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };

        use game_engine::common::thing::update_module::DisabledType;
        let is_disabled = obj_guard.is_disabled_by_type(DisabledType::DisabledHacked)
            || obj_guard.is_disabled_by_type(DisabledType::Paralyzed)
            || obj_guard.is_disabled_by_type(DisabledType::DisabledEmp)
            || obj_guard.is_disabled_by_type(DisabledType::DisabledSubdued)
            || obj_guard.is_disabled_by_type(DisabledType::DisabledUnderpowered);

        drop(obj_guard);
        self.observe_disabled_icon(is_disabled);
    }

    pub fn draw_icon_ui(&mut self) {
        self.draw_icon_ui_with_policy(TheGameLogic::get_draw_icon_ui());
    }

    /// Native Main supplies the driving session flag; standalone callers keep
    /// the explicit Core wrapper above. This does not publish a second flag.
    pub fn draw_icon_ui_with_policy(&mut self, draw_icon_ui: bool) {
        self.draw_icon_ui_with_group(draw_icon_ui, None);
    }

    pub fn draw_icon_ui_with_group(&mut self, draw_icon_ui: bool, group: Option<Option<u8>>) {
        self.draw_icon_ui_with_group_and_camera(draw_icon_ui, group, None);
    }

    pub(crate) fn draw_icon_ui_with_group_and_camera(
        &mut self,
        draw_icon_ui: bool,
        group: Option<Option<u8>>,
        camera: Option<&DrawableIconCamera>,
    ) {
        // C++ `setStealthLook` is independent of drawIconUI. Friendly cloak
        // stays VisibleFriendly (translucent); only Invisible hides.
        if dual_world_registry_unavailable() {
            let look = if self.hidden_by_stealth {
                StealthLook::Invisible
            } else if self.presentation_effectively_stealthed {
                StealthLook::VisibleFriendly
            } else {
                StealthLook::None
            };
            self.apply_stealth_look(look);
        }

        // C++ Drawable::drawIconUI (`Drawable.cpp:2738-2788`).
        if !self.icon_ui_allowed(draw_icon_ui) || camera.is_some_and(|camera| camera.fx_pitch < 0.0) {
            self.clear_icon_ui_overlay();
            return;
        }

        // Dead or detached units can return before queue_ui_text_overlay.
        self.overlay_data.queue_ui_text = false;
        self.overlay_data.group_numeral = None;
        self.overlay_data.show_formation = false;
        let region = if let Some(camera) = camera {
            self.compute_health_region_from_receiving_camera(camera)
        } else {
            self.compute_health_region()
        };
        if region.is_none() && self.presentation_health_box.is_some() {
            self.overlay_data.health_region = None;
            self.clear_icon_ui_overlay();
        }

        if dual_world_registry_unavailable()
            && self.presentation_effectively_stealthed
            && !self.selected_or_moused_over_for_icon_pips()
        {
            self.clear_icon_ui_overlay();
            return;
        }
        if let Some(health_region) = &region {
            self.draw_health_bar(health_region);
        }
        // Drawable.cpp:2755-2758 — emoticon, caption and construct percent are
        // invoked unconditionally with a possibly-absent health-bar region.
        self.draw_emoticon(region.as_ref());
        self.draw_caption();
        self.draw_construct_percent(camera);

        let is_dead = if group.is_none() || dual_world_registry_unavailable() {
            self.presentation_health_pct <= 0.0
                || self
                    .presentation_kind_names
                    .iter()
                    .any(|k| k == "IgnoredInGui" || k.eq_ignore_ascii_case("ignoredingui"))
        } else {
            let Some(obj_id) = self.object_id else {
                self.mark_overlay_visible_if_any_chrome();
                return;
            };
            let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
                self.mark_overlay_visible_if_any_chrome();
                return;
            };
            let Ok(obj_guard) = obj_arc.read() else {
                return;
            };
            obj_guard.is_effectively_dead()
                || obj_guard.is_kind_of(generals_sim::kind_of::classic::KindOf::IgnoredInGui)
        };

        if is_dead {
            self.clear_healing_icons();
            self.mark_overlay_visible_if_any_chrome();
            return;
        }

        self.queue_ui_text_overlay(group);
        if let Some(health_region) = &region {
            self.draw_healing(health_region);
            self.draw_bombed(health_region);
            self.draw_enthusiastic(health_region);
            self.draw_demoralized(health_region);
            self.draw_disabled(health_region);
            self.draw_ammo(health_region);
            self.draw_contained(health_region);
            self.draw_veterancy(health_region);
        }
        self.mark_overlay_visible_if_any_chrome();
    }
}

#[cfg(test)]
mod hud_stealth_veterancy_tests {
    use crate::core::game_client::presentation_fixture::overlay_subject;
    use super::super::{BasicDrawable, Drawable, DrawableId, StealthLook};

    #[test]
    fn veterancy_image_names_are_scveter() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(BasicDrawable::veterancy_image_name(0), None);
        assert_eq!(BasicDrawable::veterancy_image_name(1), Some("SCVeter1"));
        assert_eq!(BasicDrawable::veterancy_image_name(2), Some("SCVeter2"));
        assert_eq!(BasicDrawable::veterancy_image_name(3), Some("SCVeter3"));
    }

    #[test]
    fn overlay_refresh_replaces_health_caption_and_selection_for_one_viewer() {
        crate::test_support::ensure_ambient_host();
        let mut local = BasicDrawable::new(DrawableId(42));
        let mut peer = BasicDrawable::new(DrawableId(42));
        let overlay = crate::core::PresentationDrawableSync {
            health_current: 15.0,
            health_max: 60.0,
            selected: true,
            under_construction: true,
            construction_percent: 1.5,
            caption: "Beacon Alpha".into(),
            ..overlay_subject()
        };
        local.apply_presentation_overlay(&overlay, None);
        peer.apply_presentation_overlay(&overlay, None);
        let empty = crate::core::PresentationDrawableSync {
            health_max: 0.0,
            ..overlay_subject()
        };
        local.apply_presentation_overlay(&empty, None);
        local.draw_caption();
        peer.draw_caption();
        assert!(!local.is_selected());
        assert_eq!(local.overlay_data.caption, None);
        assert_eq!(local.overlay_data.health_ratio, 0.0);
        assert!(!local.overlay_data.is_under_construction);
        assert!(peer.is_selected());
        assert_eq!(peer.overlay_data.caption.as_deref(), Some("Beacon Alpha"));
        assert_eq!(peer.overlay_data.health_ratio, 0.25);
        assert!(peer.overlay_data.is_under_construction);
        assert_eq!(peer.overlay_data.construction_percent, 1.0);
    }

    #[test]
    fn friendly_stealth_look_is_translucent_not_hidden() {
        crate::test_support::ensure_ambient_host();
        game_engine::common::ini::init_global_data();
        let mut drawable = BasicDrawable::new(DrawableId(42));
        let overlay = crate::core::PresentationDrawableSync {
            effectively_stealthed: true,
            selected: true,
            veterancy_level: 2,
            ..overlay_subject()
        };
        drawable.apply_presentation_overlay(&overlay, None);
        drawable.draw_icon_ui();
        assert_eq!(drawable.get_stealth_look(), StealthLook::VisibleFriendly);
        assert!(!drawable.is_effectively_hidden());
        assert_eq!(
            BasicDrawable::veterancy_image_name(drawable.overlay_data.veterancy_level),
            Some("SCVeter2")
        );
    }
}
