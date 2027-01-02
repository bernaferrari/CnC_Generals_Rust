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
use generals_game_domain::primitives::NUM_HOTKEY_SQUADS;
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

    /// C++ `computeHealthRegion` (Drawable.cpp:2661-2704): the health box as
    /// the tactical view sees it. Without a box, the region given earlier.
    pub fn compute_health_region(&self) -> Option<IRegion2D> {
        if self.health.health_box.is_some() {
            return self.compute_health_region_from_presentation_pose();
        }
        self.overlay_data.health_region
    }

    /// Wave 977: host presentation pose → health bar from C++ health box geometry.
    fn compute_health_region_from_presentation_pose(&self) -> Option<IRegion2D> {
        if self
            .presentation.kind_names
            .iter()
            .any(|k| k.eq_ignore_ascii_case("IgnoredInGui"))
        {
            return None;
        }
        let pos = self.pose.position;
        let (width, z_off) = self.health.health_box?;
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
        let (width, _) = self.health.health_box?;
        if width <= 0.0 {
            return None;
        }
        let world = glam::Vec3::from_array(self.health.health_box_position?);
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

        let ratio = self.presentation.health_pct.min(1.0);
        if ratio <= 0.0 {
            return;
        }
        let flags = &self.model.model_condition_flags;
        let (fill, outline) = health_bar_colors(
            ratio,
            self.health.under_construction || self.presentation.disabled,
            flags.test(ModelConditionFlags::REALLYDAMAGED),
            flags.test(ModelConditionFlags::DAMAGED),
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
        if self.presentation.health_pct <= 0.0 {
            self.overlay_data.veterancy_level = 0;
            return;
        }
        self.overlay_data.veterancy_level = self.presentation.veterancy_level;
    }

    fn draw_construct_percent(&mut self, camera: Option<&DrawableIconCamera>) {
        let facts = (self.health.under_construction && !self.health.sold).then_some((
            self.health.construction_percent,
            self.health.construction_center_height,
        ));
        self.overlay_data.is_under_construction = facts.is_some();
        self.overlay_data.construction_percent = facts.map_or(0.0, |(percent, _)| percent);
        self.overlay_data.construct_center = facts.and_then(|(_, height)| {
            // Drawable.cpp:3718-3729 projects geometry center, independently
            // of whether the health-box projection produced a screen region.
            let pos = self.pose.position;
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
                Some([self.pose.position.x, self.pose.position.y, self.pose.position.z]);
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
            let now = self.logic_frame;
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
        self.presentation.moused_over = hovered && self.id != DrawableId::INVALID;
    }

    pub(super) fn selected_or_moused_over_for_icon_pips(&self) -> bool {
        self.visibility.selected || self.presentation.selected || self.presentation.moused_over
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

    fn pip_icon_gates_pass(&self) -> bool {
        // C++ drawAmmo/drawContained (`Drawable.cpp:2865-2870`, `:2923-2928`).
        self.show_object_health_enabled()
            && self.selected_or_moused_over_for_icon_pips()
    }

    /// A selected unit shows its control group and the sign of its formation.
    fn queue_ui_text_overlay(&mut self) {
        if !self.visibility.selected && !self.presentation.selected {
            return;
        }
        let group = i32::from(self.presentation.hotkey_group);
        let in_group = (0..NUM_HOTKEY_SQUADS as i32).contains(&group);
        let in_formation = self.presentation.formation_id != 0;
        if in_group {
            self.overlay_data.group_numeral = Some(group as u8);
        }
        self.overlay_data.show_formation |= in_formation;
        self.overlay_data.queue_ui_text |= in_group || in_formation;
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
        if self.presentation.health_pct <= 0.0 || self.presentation.effectively_stealthed {
            self.overlay_data.show_ammo = false;
            return;
        }
        if self.pips.ammo_pip_total == 0 {
            self.overlay_data.show_ammo = false;
            return;
        }
        self.overlay_data.ammo_total = self.pips.ammo_pip_total;
        self.overlay_data.ammo_full = self.pips.ammo_pip_full;
        self.overlay_data.show_ammo = true;
    }

    pub fn draw_contained(&mut self, _health_region: &IRegion2D) {
        // C++ Drawable::drawContained (`Drawable.cpp:2923-2928`).
        if !self.pip_icon_gates_pass() {
            self.overlay_data.show_contained = false;
            return;
        }
        if self.presentation.health_pct <= 0.0 || self.presentation.effectively_stealthed {
            self.overlay_data.show_contained = false;
            return;
        }
        if self.pips.max_garrison == 0 {
            self.overlay_data.show_contained = false;
            return;
        }
        self.overlay_data.contained_total = self.pips.max_garrison;
        self.overlay_data.contained_full = self
            .pips.occupant_count
            .min(self.pips.max_garrison);
        self.overlay_data.contained_infantry_count = self.overlay_data.contained_full;
        self.overlay_data.show_contained = true;
    }

    fn clear_healing_icons(&mut self) {
        if let Some(info) = &mut self.icon_info {
            info.clear_icon(IconType::DefaultHeal);
            info.clear_icon(IconType::StructureHeal);
            info.clear_icon(IconType::VehicleHeal);
        }
    }

    pub fn draw_healing(&mut self, _health_region: &IRegion2D) {
        let healing = self.presentation.health_pct > 0.0
            && self.health.show_healing
            && !self.presentation.kind_names.iter().any(|name| {
                name.eq_ignore_ascii_case("NoHealIcon") || name.eq_ignore_ascii_case("NO_HEAL_ICON")
            });
        self.overlay_data.show_healing = healing;
        self.overlay_data.healing_icon_type = if healing { self.health.healing_icon_type } else { 0 };
        if !healing {
            self.clear_healing_icons();
        }
    }

    pub fn draw_enthusiastic(&mut self, _health_region: &IRegion2D) {
        if self.presentation.health_pct <= 0.0 {
            self.overlay_data.show_enthusiastic = false;
            return;
        }
        self.overlay_data.show_enthusiastic = self.presentation.weapon_bonus_enthusiastic;
        self.overlay_data.show_subliminal = self.presentation.weapon_bonus_subliminal;
    }

    pub fn draw_bombed(&mut self, _health_region: &IRegion2D) {
        if self.presentation.health_pct <= 0.0 {
            self.overlay_data.show_bombed = false;
            self.overlay_data.bomb_type = 0;
            self.overlay_data.bomb_timer_seconds = 0;
            return;
        }
        if self.bomb.is_carbomb {
            self.overlay_data.show_bombed = true;
            self.overlay_data.bomb_type = 3;
            self.overlay_data.bomb_timer_seconds = 0;
        } else if self.bomb.bomb_type != 0 {
            self.overlay_data.show_bombed = true;
            self.overlay_data.bomb_type = self.bomb.bomb_type;
            self.overlay_data.bomb_timer_seconds = self.bomb.bomb_timer_seconds;
        } else {
            self.overlay_data.show_bombed = false;
            self.overlay_data.bomb_type = 0;
            self.overlay_data.bomb_timer_seconds = 0;
        }
    }

    pub fn draw_disabled(&mut self, _health_region: &IRegion2D) {
        if self.presentation.health_pct <= 0.0 {
            self.overlay_data.show_disabled = false;
            return;
        }
        self.observe_disabled_icon(self.presentation.disabled);
    }

    pub fn draw_icon_ui(&mut self) {
        self.draw_icon_ui_with_policy(TheGameLogic::get_draw_icon_ui());
    }

    pub fn draw_icon_ui_with_policy(&mut self, draw_icon_ui: bool) {
        self.draw_icon_ui_with_camera(draw_icon_ui, None);
    }

    pub(crate) fn draw_icon_ui_with_camera(
        &mut self,
        draw_icon_ui: bool,
        camera: Option<&DrawableIconCamera>,
    ) {
        // C++ `setStealthLook` is independent of drawIconUI. Friendly cloak
        // stays VisibleFriendly (translucent); only Invisible hides.
        let look = if self.visibility.hidden_by_stealth {
            StealthLook::Invisible
        } else if self.presentation.effectively_stealthed {
            StealthLook::VisibleFriendly
        } else {
            StealthLook::None
        };
        self.apply_stealth_look(look);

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
        if region.is_none() && self.health.health_box.is_some() {
            self.overlay_data.health_region = None;
            self.clear_icon_ui_overlay();
        }

        if self.presentation.effectively_stealthed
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

        let is_dead = self.presentation.health_pct <= 0.0
            || self
                .presentation.kind_names
                .iter()
                .any(|kind| kind.eq_ignore_ascii_case("IgnoredInGui"));

        if is_dead {
            self.clear_healing_icons();
            self.mark_overlay_visible_if_any_chrome();
            return;
        }

        self.queue_ui_text_overlay();
        if let Some(health_region) = &region {
            self.draw_healing(health_region);
            self.draw_bombed(health_region);
            self.draw_enthusiastic(health_region);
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
