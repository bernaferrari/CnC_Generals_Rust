//! Anim2D system (ported from GameClient/System/Anim2D.cpp).

use crate::gui::ui_renderer::UIRect;
use game_engine::common::ini::{Anim2DMode, Anim2DTemplate};
use parking_lot::Mutex;
pub use generals_presentation::drawable_archive::Anim2DArchiveState;
use std::sync::{Arc, Weak};

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Anim2DStatus: u8 {
        const NONE = 0x00;
        const FROZEN = 0x01;
        const REVERSED = 0x02;
        const COMPLETE = 0x04;
    }
}

/// 2D animation instance.
pub struct Anim2D {
    current_frame: u16,
    last_update_frame: u32,
    template: Arc<RwLock<Anim2DTemplate>>,
    status: Anim2DStatus,
    min_frame: u16,
    max_frame: u16,
    frames_between_updates: u32,
    alpha: f32,
    collection_system: Option<Weak<Mutex<Anim2DCollection>>>,
}

use parking_lot::RwLock;

impl Anim2D {
    pub fn new(
        template: Arc<RwLock<Anim2DTemplate>>,
        collection_system: Option<Arc<Mutex<Anim2DCollection>>>,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Arc<Mutex<Self>> {
        // The C++ constructor leaves registered animations stamped at zero.
        let anim = Self::new_detached(template, 0, client_random);
        if let Some(collection) = collection_system {
            Self::attach_to_collection(&anim, &collection);
        }
        anim
    }

    pub(crate) fn new_for_restore(template: Arc<RwLock<Anim2DTemplate>>) -> Arc<Mutex<Self>> {
        Self::new_detached(template, 0, &mut Default::default())
    }

    fn new_detached(
        template: Arc<RwLock<Anim2DTemplate>>,
        initial_stamp: u32,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Arc<Mutex<Self>> {
        let mut anim = Self {
            current_frame: 0,
            last_update_frame: 0,
            template: template.clone(),
            status: Anim2DStatus::NONE,
            min_frame: 0,
            max_frame: template.read().get_num_frames().saturating_sub(1),
            frames_between_updates: template.read().get_num_frames_between_updates() as u32,
            alpha: 1.0,
            collection_system: None,
        };
        if template.read().is_randomized_start_frame() {
            anim.randomize_current_frame_at(client_random, initial_stamp);
        } else {
            anim.reset_at(initial_stamp);
        }
        Arc::new(Mutex::new(anim))
    }

    pub(crate) fn attach_to_collection(
        animation: &Arc<Mutex<Self>>,
        collection: &Arc<Mutex<Anim2DCollection>>,
    ) {
        let mut instance = animation.lock();
        if let Some(owner) = instance.collection_system.as_ref().and_then(Weak::upgrade) {
            debug_assert!(Arc::ptr_eq(&owner, collection), "Anim2D owner changed");
            return;
        }
        instance.collection_system = Some(Arc::downgrade(collection));
        drop(instance);
        collection.lock().register_animation(animation);
    }

    pub fn capture_archive_state(&self) -> Anim2DArchiveState {
        Anim2DArchiveState {
            current_frame: self.current_frame,
            last_update_frame: self.last_update_frame,
            status_bits: self.status.bits(),
            min_frame: self.min_frame,
            max_frame: self.max_frame,
            frames_between_updates: self.frames_between_updates,
            alpha: self.alpha,
        }
    }

    pub fn apply_archive_state(&mut self, archive: Anim2DArchiveState) {
        self.current_frame = archive.current_frame;
        self.last_update_frame = archive.last_update_frame;
        self.status = Anim2DStatus::from_bits_truncate(archive.status_bits);
        self.min_frame = archive.min_frame;
        self.max_frame = archive.max_frame;
        self.frames_between_updates = archive.frames_between_updates;
        self.alpha = archive.alpha;

        // Match `Anim2D::xfer` load: clamp the restored current frame against
        // the receiving template, while retaining every other saved value.
        let max = self.template.read().get_num_frames();
        if max > 0 {
            self.current_frame = self.current_frame.min(max.saturating_sub(1));
        }
    }

    pub fn get_current_frame(&self) -> u16 {
        self.current_frame
    }

    pub fn set_current_frame_at(&mut self, frame: u16, logic_frame: u32) {
        let template = self.template.read();
        if frame >= template.get_num_frames() {
            return;
        }

        self.current_frame = frame;
        self.last_update_frame = logic_frame;
    }

    pub fn randomize_current_frame_at(
        &mut self,
        client_random: &mut game_engine::common::random_value::RandomState,
        logic_frame: u32,
    ) {
        let max = self.template.read().get_num_frames();
        if max == 0 {
            return;
        }
        let frame = client_random.next_int(0, (max - 1) as i32) as u16;
        self.set_current_frame_at(frame, logic_frame);
    }

    pub fn reset_at(&mut self, logic_frame: u32) {
        let anim_mode = self.template.read().get_anim_mode();
        match anim_mode {
            Anim2DMode::Once | Anim2DMode::Loop | Anim2DMode::PingPong => {
                self.set_current_frame_at(self.min_frame, logic_frame);
            }
            Anim2DMode::OnceBackwards
            | Anim2DMode::LoopBackwards
            | Anim2DMode::PingPongBackwards => {
                self.set_current_frame_at(self.max_frame, logic_frame);
            }
            Anim2DMode::Invalid => {}
        }
    }

    pub fn set_status(&mut self, status: Anim2DStatus) {
        self.status.insert(status);
    }

    pub fn clear_status(&mut self, status: Anim2DStatus) {
        self.status.remove(status);
    }

    pub fn get_status(&self) -> Anim2DStatus {
        self.status
    }

    pub fn set_alpha(&mut self, alpha: f32) {
        self.alpha = alpha;
    }

    pub fn get_alpha(&self) -> f32 {
        self.alpha
    }

    /// Play only the last `seconds` of a countdown that shows one second per image.
    pub(crate) fn start_countdown(&mut self, seconds: u32, logic_frame: u32) {
        let last = u32::from(self.template.read().get_num_frames().saturating_sub(1));
        self.min_frame = (last - seconds.min(last)) as u16;
        self.reset_at(logic_frame);
    }

    /// Size of the current image, if the receiving client has it.
    pub(crate) fn frame_size(
        &self,
        images: &crate::display::image::ImageCollection,
    ) -> Option<(i32, i32)> {
        let template = self.template.read();
        let image = images.find_image_by_name(template.get_frame_name(self.current_frame)?)?;
        Some((image.get_image_width(), image.get_image_height()))
    }

    pub(crate) fn draw_sized_with_receiving_images(
        &self,
        rect: UIRect,
        images: &mut crate::display::image::ImageCollection,
        renderer: &mut crate::gui::UIRenderer,
    ) {
        let template = self.template.read();
        let Some(name) = template.get_frame_name(self.current_frame) else {
            return;
        };
        self.draw_frame_from_images(images, name, rect, renderer);
    }

    fn draw_frame_from_images(
        &self,
        images: &mut crate::display::image::ImageCollection,
        name: &str,
        rect: UIRect,
        renderer: &mut crate::gui::UIRenderer,
    ) {
        let Some(image) = images.find_image_by_name_mut(name) else {
            return;
        };
        if image.get_gpu_texture().is_none() {
            let _ = image.create_gpu_texture(renderer.device(), renderer.queue());
        }
        let Some(gpu) = image.get_gpu_texture() else {
            return;
        };
        let uv = image.get_uv();
        renderer.draw_textured_rect(
            rect,
            Arc::new(gpu.view().clone()),
            argb_to_rgba_u8(0xFFFF_FFFF, self.alpha),
            Some(UIRect::new(uv.min.x, uv.min.y, uv.width(), uv.height())),
            0.0,
        );
    }

    pub fn try_next_frame_at(&mut self, logic_frame: u32) {
        if self.frames_between_updates == 0 {
            return;
        }

        if logic_frame.wrapping_sub(self.last_update_frame) < self.frames_between_updates {
            return;
        }

        let anim_mode = self.template.read().get_anim_mode();
        match anim_mode {
            Anim2DMode::Once => {
                if self.current_frame < self.max_frame {
                    self.set_current_frame_at(self.current_frame + 1, logic_frame);
                } else {
                    self.set_status(Anim2DStatus::COMPLETE);
                }
            }
            Anim2DMode::OnceBackwards => {
                if self.current_frame > self.min_frame {
                    self.set_current_frame_at(self.current_frame - 1, logic_frame);
                } else {
                    self.set_status(Anim2DStatus::COMPLETE);
                }
            }
            Anim2DMode::Loop => {
                if self.current_frame == self.max_frame {
                    self.set_current_frame_at(self.min_frame, logic_frame);
                } else {
                    self.set_current_frame_at(self.current_frame + 1, logic_frame);
                }
            }
            Anim2DMode::LoopBackwards => {
                if self.current_frame > self.min_frame {
                    self.set_current_frame_at(self.current_frame - 1, logic_frame);
                } else {
                    self.set_current_frame_at(self.max_frame, logic_frame);
                }
            }
            Anim2DMode::PingPong | Anim2DMode::PingPongBackwards => {
                if self.status.contains(Anim2DStatus::REVERSED) {
                    if self.current_frame == self.min_frame {
                        self.set_current_frame_at(self.current_frame + 1, logic_frame);
                        self.clear_status(Anim2DStatus::REVERSED);
                    } else {
                        self.set_current_frame_at(self.current_frame - 1, logic_frame);
                    }
                } else if self.current_frame == self.max_frame {
                    self.set_current_frame_at(self.current_frame - 1, logic_frame);
                    self.set_status(Anim2DStatus::REVERSED);
                } else {
                    self.set_current_frame_at(self.current_frame + 1, logic_frame);
                }
            }
            Anim2DMode::Invalid => {}
        }
    }

}

impl Drop for Anim2D {
    fn drop(&mut self) {
        if let Some(collection) = self.collection_system.as_ref().and_then(|c| c.upgrade()) {
            collection
                .lock()
                .unregister_animation_ptr(self as *const Anim2D);
        }
    }
}

/// Anim2D collection system (tracks instances, templates are in common INI store).
pub struct Anim2DCollection {
    instances: Vec<Weak<Mutex<Anim2D>>>,
    last_logic_frame: Option<u32>,
}

impl Default for Anim2DCollection {
    fn default() -> Self {
        Self::new()
    }
}

impl Anim2DCollection {
    pub fn new() -> Self {
        Self {
            instances: Vec::new(),
            last_logic_frame: None,
        }
    }

    pub fn update_at(&mut self, logic_frame: u32) {
        if self.last_logic_frame == Some(logic_frame) {
            return;
        }
        self.last_logic_frame = Some(logic_frame);
        self.instances.retain(|weak| {
            if let Some(anim) = weak.upgrade() {
                let mut anim = anim.lock();
                if !anim.status.contains(Anim2DStatus::FROZEN) {
                    anim.try_next_frame_at(logic_frame);
                }
                true
            } else {
                false
            }
        });
    }

    pub fn register_animation(&mut self, anim: &Arc<Mutex<Anim2D>>) {
        self.instances.push(Arc::downgrade(anim));
    }

    fn unregister_animation_ptr(&mut self, anim_ptr: *const Anim2D) {
        self.instances.retain(|weak| {
            weak.upgrade()
                .map(|anim| Arc::as_ptr(&anim) as *const Anim2D != anim_ptr)
                .unwrap_or(false)
        });
    }
}

fn argb_to_rgba_u8(color: u32, alpha: f32) -> [f32; 4] {
    let a = ((color >> 24) & 0xFF) as f32 / 255.0;
    let r = ((color >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color >> 8) & 0xFF) as f32 / 255.0;
    let b = (color & 0xFF) as f32 / 255.0;
    let a = (a * alpha).clamp(0.0, 1.0);
    [r, g, b, a]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::image::{ICoord2D, Image, ImageCollection};
    use game_engine::common::ascii_string::AsciiString;

    #[test]
    fn frame_size_is_the_natural_size_of_an_image_the_client_has() {
        let mut image = Image::with_name("Known");
        image.set_image_size(ICoord2D::new(64, 48));
        let mut images = ImageCollection::new();
        images.add_image(image);

        for (name, expected) in [("Known", Some((64, 48))), ("Missing", None)] {
            let mut template = Anim2DTemplate::new(AsciiString::from("Signal"));
            template.allocate_images(1);
            template.store_image_name(Some(name.to_string())).unwrap();
            let anim = Anim2D::new(Arc::new(RwLock::new(template)), None, &mut Default::default());
            assert_eq!(anim.lock().frame_size(&images), expected);
        }
    }

    #[test]
    fn countdown_starts_as_many_images_before_the_end_as_seconds_are_left() {
        let mut template = Anim2DTemplate::new(AsciiString::from("BombTimed"));
        template.allocate_images(21);
        let anim = Anim2D::new(Arc::new(RwLock::new(template)), None, &mut Default::default());
        for (seconds, expected) in [(0, 20), (5, 15), (20, 0), (60, 0)] {
            anim.lock().start_countdown(seconds, 300);
            assert_eq!(anim.lock().get_current_frame(), expected);
        }
    }
}
