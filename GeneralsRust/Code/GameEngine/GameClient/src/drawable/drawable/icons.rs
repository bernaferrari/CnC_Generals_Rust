//! Drawable icon types, Anim2D-backed icons, and icon snapshot/xfer.

use super::*;
use crate::system::{Anim2D, Anim2DCollection};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{Anim2DTemplate, get_anim2d_collection};
pub use generals_presentation::drawable_archive::{DrawableIconArchive, IconType};
use parking_lot::{Mutex, RwLock};
use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

// Drawable.cpp:266-268, 3260-3294, 3642-3658. These animations are
// owned by the drawable until their condition ends, not by a frame timer.
const RETAINED_ICONS: [IconType; 4] = [
    IconType::DefaultHeal,
    IconType::StructureHeal,
    IconType::VehicleHeal,
    IconType::Disabled,
];

#[derive(Default)]
pub(crate) struct DrawableIconTemplates(HashMap<IconType, Arc<RwLock<Anim2DTemplate>>>);

impl DrawableIconTemplates {
    pub(crate) fn admit(
        templates: &game_engine::common::ini::ini_animation::OwnedAnim2DTemplates,
    ) -> Self {
        Self(
            RETAINED_ICONS
                .into_iter()
                .filter_map(|kind| {
                    let template = templates.detached_template(kind.name())?;
                    Some((kind, Arc::new(RwLock::new(template))))
                })
                .collect(),
        )
    }
}

/// Definitions available to this drawable's receiving HUD and archive reader.
#[derive(Clone, Copy)]
pub(crate) enum DrawableIconContent<'a> {
    Compatibility,
    Receiving(&'a DrawableIconTemplates),
}

/// Icon information for drawable objects
#[derive(Debug, Clone)]
pub struct IconInfo {
    pub icons: HashMap<IconType, Arc<dyn Icon>>,
    pub keep_till_frame: HashMap<IconType, u32>,
    // The compact world snapshot can arrive before HUD templates are bound.
    // Only the full client archive carries the rest of the Anim2D state.
    pending: Vec<(IconType, String, u32)>,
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
        icon: Arc<dyn Icon>,
        duration_frames: u32,
        current_frame: u32,
    ) {
        self.clear_icon(icon_type);
        self.icons.insert(icon_type, icon);
        self.keep_till_frame
            .insert(icon_type, current_frame.wrapping_add(duration_frames));
    }

    pub fn clear_icon(&mut self, icon_type: IconType) {
        self.pending.retain(|(kind, ..)| *kind != icon_type);
        self.icons.remove(&icon_type);
        self.keep_till_frame.remove(&icon_type);
    }

    pub fn update(&mut self, logic_frame: u32) {
        self.keep_till_frame.retain(|kind, deadline| {
            // Drawable.cpp:2826-2857 includes the emoticon's last frame,
            // whereas the bomb icons expire on it (3600-3604).
            let keep = match *kind {
                IconType::Emoticon => *deadline >= logic_frame,
                _ if *deadline == 0 && RETAINED_ICONS.contains(kind) => true,
                _ => *deadline > logic_frame,
            };
            if !keep {
                self.icons.remove(kind);
                self.pending.retain(|(pending, ..)| pending != kind);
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
                let frame = icon.as_any().downcast_ref::<Anim2DIcon>()
                    .map_or(0, |icon| u32::from(icon.anim.lock().get_current_frame()));
                (icon.anim2d_template_name().unwrap_or(kind.name()), frame)
            } else if let Some((_, name, frame)) = self.pending.iter().find(|entry| entry.0 == kind) {
                (name.as_str(), *frame)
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
                self.pending.push((kind, template.clone(), *frame));
            }
        }
    }

    /// Capture icons in the fixed C++ Drawable xfer order.
    pub fn capture_archive(&self) -> Result<Vec<DrawableIconArchive>, String> {
        let mut entries = Vec::with_capacity(self.icons.len());
        for icon_type in IconType::XFER_ORDER {
            let Some(icon) = self.icons.get(&icon_type) else {
                continue;
            };
            let anim_icon = icon
                .as_any()
                .downcast_ref::<Anim2DIcon>()
                .ok_or_else(|| "Icon is not Anim2D-backed".to_string())?;
            entries.push(DrawableIconArchive {
                icon_type,
                keep_till_frame: *self.keep_till_frame.get(&icon_type).unwrap_or(&0),
                template_name: anim_icon.template_name().to_string(),
                anim: anim_icon.anim.lock().capture_archive_state(),
            });
        }
        Ok(entries)
    }

    /// Reconstruct icon state using the same template-resolution split as the
    /// positional loader. Constructor frame/random observations still happen
    /// before the saved continuation is applied.
    pub fn from_archive(
        entries: &[DrawableIconArchive],
        icon_content: DrawableIconContent<'_>,
    ) -> Result<Option<Self>, String> {
        if entries.is_empty() {
            return Ok(None);
        }
        let mut info = Self::new();
        for entry in entries {
            let icon = match (entry.icon_type, icon_content) {
                (kind, DrawableIconContent::Receiving(templates))
                    if RETAINED_ICONS.contains(&kind) =>
                {
                    let template = templates
                        .0
                        .get(&kind)
                        .filter(|template| {
                            template.read().get_name().as_str() == entry.template_name
                        })
                        .ok_or_else(|| {
                            format!(
                                "Unknown receiving Anim2D template '{}'",
                                entry.template_name
                            )
                        })?;
                    Anim2DIcon {
                        anim: Anim2D::new_for_restore(Arc::clone(template)),
                        template_name: entry.template_name.clone(),
                    }
                }
                _ => Anim2DIcon::from_template_name(
                    &entry.template_name,
                    &mut game_engine::common::random_value::RandomState::default(),
                )?,
            };
            icon.anim.lock().apply_archive_state(entry.anim);
            info.icons.insert(entry.icon_type, Arc::new(icon));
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

    pub(crate) fn hud_icon_for_draw(
        &mut self,
        kind: IconType,
        collection: &Arc<Mutex<Anim2DCollection>>,
        content: DrawableIconContent<'_>,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Option<&Anim2DIcon> {
        use std::collections::hash_map::Entry;
        let icons = self.get_icon_info_mut();
        let stored = match icons.icons.entry(kind) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let icon = match content {
                    DrawableIconContent::Receiving(templates) => Anim2DIcon::new(
                        Arc::clone(templates.0.get(&kind)?),
                        Some(Arc::clone(collection)),
                        client_random,
                    ),
                    DrawableIconContent::Compatibility => {
                        Anim2DIcon::from_template_name_in_collection(
                            kind.name(),
                            Some(Arc::clone(collection)),
                            client_random,
                        )
                        .ok()?
                    }
                };
                if let Some(index) = icons.pending.iter().position(|entry| entry.0 == kind) {
                    let (_, template, frame) = icons.pending.swap_remove(index);
                    if template == icon.template_name() {
                        let mut anim = icon.anim.lock();
                        let mut state = anim.capture_archive_state();
                        state.current_frame = u16::try_from(frame).unwrap_or(u16::MAX);
                        anim.apply_archive_state(state);
                    }
                }
                entry.insert(Arc::new(icon))
            }
        };
        stored.as_any().downcast_ref::<Anim2DIcon>()
    }

    pub(crate) fn register_restored_hud_icons(&self, collection: &Arc<Mutex<Anim2DCollection>>) {
        if let Some(info) = &self.icon_info {
            for kind in RETAINED_ICONS {
                if let Some(icon) = info.icons.get(&kind) {
                    icon.attach_to_anim2d_collection(collection);
                }
            }
        }
    }
}

/// Trait for drawable icons
pub trait Icon: std::fmt::Debug + Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn render(&self, position: Vector3, size: Vector3, renderer: &mut crate::gui::UIRenderer);
    fn render_with_receiving_images(
        &self,
        _rect: crate::gui::ui_renderer::UIRect,
        _images: &mut crate::display::image::ImageCollection,
        _renderer: &mut crate::gui::UIRenderer,
    ) {
    }
    fn anim2d_template_name(&self) -> Option<&str> {
        None
    }
    fn attach_to_anim2d_collection(&self, _collection: &Arc<Mutex<Anim2DCollection>>) {}
}

/// Anim2D-backed drawable icon (parity with C++ Anim2D icons).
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

    pub fn from_template_name(
        name: &str,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<Self, String> {
        Self::from_template_name_in_collection(name, None, client_random)
    }

    fn from_template_name_in_collection(
        name: &str,
        collection: Option<Arc<Mutex<Anim2DCollection>>>,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<Self, String> {
        let template_name = name.to_string();
        let name_key = AsciiString::from(name);
        let template = get_anim2d_collection()
            .and_then(|collection| collection.read().find_template(&name_key))
            .ok_or_else(|| format!("Unknown Anim2D template '{}'", template_name))?;
        Ok(Self::new(template, collection, client_random))
    }

    pub fn template_name(&self) -> &str {
        &self.template_name
    }

    pub(crate) fn draw_above_health_bar(
        &self,
        region: &IRegion2D,
        kind: IconType,
        content: DrawableIconContent<'_>,
        images: Option<&mut crate::display::image::ImageCollection>,
        renderer: &mut crate::gui::UIRenderer,
    ) {
        // SCALE_ICONS_WITH_ZOOM_ML is disabled in the retail build.
        let mut anim = self.anim.lock();
        match content {
            DrawableIconContent::Receiving(templates) => {
                let (Some(template), Some(images)) = (templates.0.get(&kind), images) else {
                    return;
                };
                let dimensions = template
                    .read()
                    .get_frame_name(anim.get_current_frame())
                    .and_then(|name| images.find_image_by_name(name))
                    .map(|image| (image.get_image_width(), image.get_image_height()));
                if let Some((width, height)) = dimensions {
                    let (x, y) = icon_position(region, kind, width, height);
                    anim.draw_sized_with_receiving_images(
                        crate::gui::ui_renderer::UIRect::new(
                            x as f32,
                            y as f32,
                            width as f32,
                            height as f32,
                        ),
                        images,
                        renderer,
                    );
                }
            }
            DrawableIconContent::Compatibility => {
                let width = anim.get_current_frame_width() as i32;
                let height = anim.get_current_frame_height() as i32;
                let (x, y) = icon_position(region, kind, width, height);
                anim.draw(x, y, renderer);
            }
        }
    }
}

fn icon_position(region: &IRegion2D, kind: IconType, width: i32, height: i32) -> (i32, i32) {
    let x = if kind == IconType::Disabled {
        region.lo.x
    } else {
        (region.lo.x as f32 + region.width() as f32 * 0.75 - width as f32 * 0.5) as i32
    };
    (x, region.lo.y - height)
}

impl Icon for Anim2DIcon {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn render(&self, position: Vector3, size: Vector3, renderer: &mut crate::gui::UIRenderer) {
        let mut anim = self.anim.lock();
        anim.draw_sized(
            position.x as i32,
            position.y as i32,
            size.x as i32,
            size.y as i32,
            renderer,
        );
    }

    fn render_with_receiving_images(
        &self,
        rect: crate::gui::ui_renderer::UIRect,
        images: &mut crate::display::image::ImageCollection,
        renderer: &mut crate::gui::UIRenderer,
    ) {
        self.anim
            .lock()
            .draw_sized_with_receiving_images(rect, images, renderer);
    }

    fn anim2d_template_name(&self) -> Option<&str> {
        Some(self.template_name())
    }

    fn attach_to_anim2d_collection(&self, collection: &Arc<Mutex<Anim2DCollection>>) {
        Anim2D::attach_to_collection(&self.anim, collection);
    }
}

#[cfg(test)]
mod retained_icon_tests {
    use super::*;
    use game_engine::common::ini::ini_animation::OwnedAnim2DTemplates;

    #[test]
    fn heal_frames_keep_authored_size_and_follow_three_quarters_of_bar_width() {
        for (width, expected_x) in [(40, 121), (80, 151)] {
            let region = IRegion2D::new(ICoord2D::new(100, 60), ICoord2D::new(100 + width, 64));
            for kind in [
                IconType::DefaultHeal,
                IconType::VehicleHeal,
                IconType::StructureHeal,
            ] {
                assert_eq!(icon_position(&region, kind, 18, 12), (expected_x, 48));
            }
            assert_eq!(
                icon_position(&region, IconType::Disabled, 18, 12),
                (100, 48)
            );
        }
    }
}
