//! Drawable icon types, Anim2D-backed icons, and icon snapshot/xfer.

use super::*;
use crate::system::{Anim2D, Anim2DCollection};
use game_engine::common::ini::Anim2DTemplate;
pub use generals_presentation::drawable_archive::{DrawableIconArchive, IconType};
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::sync::Arc;

/// The receiving client's animation definitions, by name.
#[derive(Default)]
pub(crate) struct DrawableIconTemplates(HashMap<String, Arc<RwLock<Anim2DTemplate>>>);

impl DrawableIconTemplates {
    pub(crate) fn admit(
        templates: &game_engine::common::ini::ini_animation::OwnedAnim2DTemplates,
    ) -> Self {
        Self(
            templates
                .iter()
                .filter_map(|(name, _)| {
                    let template = templates.detached_template(name)?;
                    Some((name.to_owned(), Arc::new(RwLock::new(template))))
                })
                .collect(),
        )
    }
}

/// An icon whose animation starts when it is first drawn.
#[derive(Debug, Clone)]
struct PendingIcon {
    kind: IconType,
    template: String,
    /// The image a save continues with.
    frame: Option<u32>,
}

/// Icon information for drawable objects
#[derive(Debug, Clone)]
pub struct IconInfo {
    pub icons: HashMap<IconType, Anim2DIcon>,
    pub keep_till_frame: HashMap<IconType, u32>,
    // The compact world snapshot can arrive before HUD templates are bound.
    // Only the full client archive carries the rest of the Anim2D state.
    pending: Vec<PendingIcon>,
}

impl Default for IconInfo {
    fn default() -> Self {
        Self::new()
    }
}

impl IconInfo {
    pub fn new() -> Self {
        Self {
            icons: HashMap::new(),
            keep_till_frame: HashMap::new(),
            pending: Vec::new(),
        }
    }

    pub fn set_icon(
        &mut self,
        icon_type: IconType,
        icon: Anim2DIcon,
        duration_frames: u32,
        current_frame: u32,
    ) {
        self.clear_icon(icon_type);
        self.icons.insert(icon_type, icon);
        self.keep_till_frame
            .insert(icon_type, current_frame.wrapping_add(duration_frames));
    }

    pub fn clear_icon(&mut self, icon_type: IconType) {
        self.pending.retain(|pending| pending.kind != icon_type);
        self.icons.remove(&icon_type);
        self.keep_till_frame.remove(&icon_type);
    }

    pub fn update(&mut self, logic_frame: u32) {
        self.keep_till_frame.retain(|kind, deadline| {
            // Drawable.cpp:2826-2857 includes the emoticon's last frame,
            // whereas the bomb icons expire on it (3600-3604).
            let keep = match *kind {
                IconType::Emoticon => *deadline >= logic_frame,
                // Shown until its condition ends, not for a time.
                _ if *deadline == 0 => true,
                _ => *deadline > logic_frame,
            };
            if !keep {
                self.icons.remove(kind);
                self.pending.retain(|pending| pending.kind != *kind);
            }
            keep
        });
    }

    /// Drawable.cpp:5185-5234 enumerates occupied slots, including retained
    /// animations with no expiry, in DrawableIconType order.
    pub(super) fn capture_visuals(&self) -> Vec<(String, u32, String, u32)> {
        let mut result = Vec::with_capacity(self.icons.len() + self.pending.len());
        for kind in IconType::XFER_ORDER {
            let (name, frame) = if let Some(icon) = self.icons.get(&kind) {
                let frame = u32::from(icon.anim.lock().get_current_frame());
                (icon.template_name(), frame)
            } else if let Some(pending) = self.pending.iter().find(|entry| entry.kind == kind) {
                (pending.template.as_str(), pending.frame.unwrap_or(0))
            } else {
                continue;
            };
            let keep = self.keep_till_frame.get(&kind).copied().unwrap_or(0);
            result.push((kind.name().to_owned(), keep, name.to_owned(), frame));
        }
        result
    }

    pub(super) fn from_visuals(entries: &[(String, u32, String, u32)]) -> Option<Self> {
        let mut info = Self::new();
        info.restore_missing_visuals(entries);
        (!info.pending.is_empty()).then_some(info)
    }

    pub(super) fn restore_missing_visuals(&mut self, entries: &[(String, u32, String, u32)]) {
        for (name, keep, template, frame) in entries {
            if let Some(kind) = IconType::from_name(name)
                && !self.icons.contains_key(&kind)
            {
                self.clear_icon(kind);
                self.keep_till_frame.insert(kind, *keep);
                self.pending.push(PendingIcon {
                    kind,
                    template: template.clone(),
                    frame: Some(*frame),
                });
            }
        }
    }

    /// Show the named animation until `deadline`. One that already runs goes on.
    pub(super) fn show_until(&mut self, kind: IconType, template: &str, deadline: u32) {
        let shown = self.icons.get(&kind).map(Anim2DIcon::template_name).or_else(|| {
            let pending = self.pending.iter().find(|entry| entry.kind == kind)?;
            Some(pending.template.as_str())
        });
        if shown != Some(template) {
            self.clear_icon(kind);
            self.pending.push(PendingIcon {
                kind,
                template: template.to_owned(),
                frame: None,
            });
        }
        self.keep_till_frame.insert(kind, deadline);
    }

    /// Capture icons in the fixed C++ Drawable xfer order.
    pub fn capture_archive(&self) -> Result<Vec<DrawableIconArchive>, String> {
        let mut entries = Vec::with_capacity(self.icons.len());
        for icon_type in IconType::XFER_ORDER {
            let Some(icon) = self.icons.get(&icon_type) else {
                continue;
            };
            entries.push(DrawableIconArchive {
                icon_type,
                keep_till_frame: *self.keep_till_frame.get(&icon_type).unwrap_or(&0),
                template_name: icon.template_name().to_string(),
                anim: icon.anim.lock().capture_archive_state(),
            });
        }
        Ok(entries)
    }

    /// Reconstruct icon state using the same template-resolution split as the
    /// positional loader. Constructor frame/random observations still happen
    /// before the saved continuation is applied.
    pub fn from_archive(
        entries: &[DrawableIconArchive],
        icon_templates: &DrawableIconTemplates,
    ) -> Result<Option<Self>, String> {
        if entries.is_empty() {
            return Ok(None);
        }
        let mut info = Self::new();
        for entry in entries {
            let template = icon_templates.0.get(&entry.template_name).ok_or_else(|| {
                format!("Unknown receiving Anim2D template '{}'", entry.template_name)
            })?;
            let icon = Anim2DIcon {
                anim: Anim2D::new_for_restore(Arc::clone(template)),
                template_name: entry.template_name.clone(),
            };
            icon.anim.lock().apply_archive_state(entry.anim);
            info.icons.insert(entry.icon_type, icon);
            info.keep_till_frame
                .insert(entry.icon_type, entry.keep_till_frame);
        }
        Ok(Some(info))
    }
}

impl BasicDrawable {
    pub(crate) fn observe_disabled_icon(&mut self, disabled: bool) {
        self.overlay_data.show_disabled = disabled;
        if !disabled {
            if let Some(icons) = self.icon_info.as_mut() {
                icons.clear_icon(IconType::Disabled);
            }
        }
    }

    /// Draw the icons this frame's overlay asks for.
    pub(crate) fn draw_hud_icons(&mut self, region: &IRegion2D, canvas: &mut HudIconCanvas<'_>) {
        let overlay = &self.overlay_data;
        let mut layers: Vec<&[IconType]> = Vec::new();
        if overlay.show_emoticon {
            layers.push(&[IconType::Emoticon]);
        }
        if overlay.show_healing {
            layers.push(match overlay.healing_icon_type {
                1 => &[IconType::StructureHeal],
                2 => &[IconType::VehicleHeal],
                _ => &[IconType::DefaultHeal],
            });
        }
        if overlay.show_bombed {
            layers.push(match overlay.bomb_type {
                2 => &[IconType::BombRemote],
                3 => &[IconType::CarBomb],
                _ => &[IconType::BombRemote, IconType::BombTimed],
            });
        }
        if overlay.show_enthusiastic {
            layers.push(if overlay.show_subliminal {
                &[IconType::EnthusiasticSubliminal]
            } else {
                &[IconType::Enthusiastic]
            });
        }
        if overlay.show_disabled {
            layers.push(&[IconType::Disabled]);
        }
        for stack in layers {
            self.draw_icon_stack(stack, region, canvas);
        }
    }

    /// Draw icons on top of each other, all in the place of the last one.
    fn draw_icon_stack(
        &mut self,
        stack: &[IconType],
        region: &IRegion2D,
        canvas: &mut HudIconCanvas<'_>,
    ) {
        for &kind in stack {
            self.start_icon(kind, canvas);
        }
        let bonus_scale = self.bonus_icon_scale();
        let Some(icons) = self.icon_info.as_deref() else {
            return;
        };
        let Some(rect) = stack.last().and_then(|kind| {
            let size = icons.icons.get(kind)?.anim.lock().frame_size(canvas.images)?;
            icon_rect(region, *kind, size, bonus_scale)
        }) else {
            return;
        };
        for icon in stack.iter().filter_map(|kind| icons.icons.get(kind)) {
            icon.anim
                .lock()
                .draw_sized_with_receiving_images(rect, canvas.images, canvas.renderer);
        }
    }

    /// Start the animation of an icon that is not running yet.
    fn start_icon(&mut self, kind: IconType, canvas: &mut HudIconCanvas<'_>) {
        let seconds_left = self.overlay_data.bomb_timer_seconds;
        let logic_frame = self.logic_frame;
        let icons = self.get_icon_info_mut();
        if icons.icons.contains_key(&kind) {
            return;
        }
        let pending = icons
            .pending
            .iter()
            .position(|entry| entry.kind == kind)
            .map(|index| icons.pending.swap_remove(index));
        let name = match &pending {
            Some(pending) if kind == IconType::Emoticon => pending.template.as_str(),
            _ => kind.name(),
        };
        let Some(template) = canvas.templates.0.get(name) else {
            return;
        };
        let icon = Anim2DIcon::new(
            Arc::clone(template),
            Some(Arc::clone(canvas.animations)),
            canvas.random,
        );
        if kind == IconType::BombTimed {
            icon.anim.lock().start_countdown(seconds_left, logic_frame);
        } else if let Some(frame) = pending
            .filter(|pending| pending.template == icon.template_name)
            .and_then(|pending| pending.frame)
        {
            let mut anim = icon.anim.lock();
            let mut state = anim.capture_archive_state();
            state.current_frame = u16::try_from(frame).unwrap_or(u16::MAX);
            anim.apply_archive_state(state);
        }
        icons.icons.insert(kind, icon);
    }

    /// Drawable.cpp:3336-3343.
    fn bonus_icon_scale(&self) -> f32 {
        let is = |kind: &str| self.presentation.kind_names.iter().any(|name| name == kind);
        if is("Structure") || is("HugeVehicle") {
            1.0
        } else if is("Vehicle") {
            0.75
        } else {
            0.5
        }
    }

    pub(crate) fn register_restored_hud_icons(&self, collection: &Arc<Mutex<Anim2DCollection>>) {
        for icon in self.icon_info.iter().flat_map(|info| info.icons.values()) {
            Anim2D::attach_to_collection(&icon.anim, collection);
        }
    }
}

/// What the client lends a drawable to animate and draw its icons.
pub(crate) struct HudIconCanvas<'a> {
    pub animations: &'a Arc<Mutex<Anim2DCollection>>,
    pub templates: &'a DrawableIconTemplates,
    pub images: &'a mut crate::display::image::ImageCollection,
    pub renderer: &'a mut crate::gui::UIRenderer,
    pub random: &'a mut game_engine::common::random_value::RandomState,
}

/// An icon with its running animation.
#[derive(Clone)]
pub struct Anim2DIcon {
    anim: Arc<Mutex<Anim2D>>,
    template_name: String,
}

impl std::fmt::Debug for Anim2DIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Anim2DIcon")
            .field("template_name", &self.template_name)
            .finish()
    }
}

impl Anim2DIcon {
    pub fn new(
        template: Arc<RwLock<Anim2DTemplate>>,
        collection: Option<Arc<Mutex<Anim2DCollection>>>,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Self {
        let template_name = template.read().get_name().as_str().to_string();
        let anim = Anim2D::new(template, collection, client_random);
        Self {
            anim,
            template_name,
        }
    }

    pub fn template_name(&self) -> &str {
        &self.template_name
    }
}

/// Where an icon goes relative to the health bar (Drawable.cpp:2826-3667).
/// Bomb icons grow with the bar; the others keep the size of their image.
fn icon_rect(
    bar: &IRegion2D,
    kind: IconType,
    (width, height): (i32, i32),
    bonus_scale: f32,
) -> Option<crate::gui::ui_renderer::UIRect> {
    // The icon should clear the health bar without covering the passenger pips.
    const BOMB_ICON_EXTRA_OFFSET: i32 = 5;
    let bar_width = bar.width() as f32;
    let centered_at = |share: f32, width: i32| {
        (bar.lo.x as f32 + bar_width * share - width as f32 * 0.5) as i32
    };
    let below_bar_middle = |share: f32| {
        let size = (bar_width * share) as i32;
        let height = (size as f32 / width as f32 * height as f32) as i32;
        let y = (bar.lo.y as f32 + bar.height() as f32 * 0.5) as i32 + BOMB_ICON_EXTRA_OFFSET;
        (centered_at(0.5, size), y, size, height)
    };
    if width <= 0 || height <= 0 {
        return None;
    }
    let (x, y, width, height) = match kind {
        IconType::DefaultHeal | IconType::StructureHeal | IconType::VehicleHeal => {
            (centered_at(0.75, width), bar.lo.y - height, width, height)
        }
        IconType::Disabled => (bar.lo.x, bar.lo.y - height, width, height),
        IconType::Emoticon => (centered_at(0.5, width), bar.hi.y - height, width, height),
        IconType::Enthusiastic | IconType::EnthusiasticSubliminal => {
            let width = (width as f32 * bonus_scale) as i32;
            let height = (height as f32 * bonus_scale) as i32;
            let y = (bar.hi.y as f32 + height as f32 * 0.25) as i32;
            (centered_at(0.25, width), y, width, height)
        }
        IconType::CarBomb => below_bar_middle(0.5),
        IconType::BombTimed | IconType::BombRemote => below_bar_middle(0.65),
        // The original never draws these above a unit.
        IconType::Demoralized
        | IconType::BattleplanBombard
        | IconType::BattleplanHoldTheLine
        | IconType::BattleplanSearchAndDestroy => return None,
    };
    Some(crate::gui::ui_renderer::UIRect::new(
        x as f32,
        y as f32,
        width as f32,
        height as f32,
    ))
}

#[cfg(test)]
mod icon_layout_tests {
    use super::*;
    use crate::gui::ui_renderer::UIRect;

    fn rect(bar_width: i32, kind: IconType, bonus_scale: f32) -> UIRect {
        let bar = IRegion2D::new(ICoord2D::new(100, 60), ICoord2D::new(100 + bar_width, 64));
        icon_rect(&bar, kind, (18, 12), bonus_scale).unwrap()
    }

    #[test]
    fn heal_and_disabled_icons_sit_on_the_bar_at_their_own_size() {
        for (bar_width, x) in [(40, 121.0), (80, 151.0)] {
            for kind in [
                IconType::DefaultHeal,
                IconType::VehicleHeal,
                IconType::StructureHeal,
            ] {
                assert_eq!(rect(bar_width, kind, 1.0), UIRect::new(x, 48.0, 18.0, 12.0));
            }
            assert_eq!(
                rect(bar_width, IconType::Disabled, 1.0),
                UIRect::new(100.0, 48.0, 18.0, 12.0)
            );
        }
    }

    #[test]
    fn bomb_icons_grow_with_the_bar_and_keep_their_shape() {
        assert_eq!(
            rect(80, IconType::CarBomb, 1.0),
            UIRect::new(120.0, 67.0, 40.0, 26.0)
        );
        assert_eq!(
            rect(80, IconType::BombTimed, 1.0),
            UIRect::new(114.0, 67.0, 52.0, 34.0)
        );
    }

    #[test]
    fn emoticon_and_bonus_icons_use_their_image_size() {
        assert_eq!(
            rect(80, IconType::Emoticon, 1.0),
            UIRect::new(131.0, 52.0, 18.0, 12.0)
        );
        assert_eq!(
            rect(80, IconType::Enthusiastic, 0.5),
            UIRect::new(115.0, 65.0, 9.0, 6.0)
        );
    }

    #[test]
    fn a_running_animation_survives_repeated_requests_and_a_new_name_replaces_it() {
        let mut icons = IconInfo::new();
        icons.show_until(IconType::Emoticon, "Cheer", 10);
        icons.pending[0].frame = Some(3);
        icons.show_until(IconType::Emoticon, "Cheer", 12);
        assert_eq!(icons.pending[0].frame, Some(3));
        assert_eq!(icons.keep_till_frame[&IconType::Emoticon], 12);
        icons.show_until(IconType::Emoticon, "Alert", 20);
        assert_eq!(icons.pending.len(), 1);
        assert_eq!(icons.pending[0].template, "Alert");
        assert_eq!(icons.pending[0].frame, None);
    }
}
