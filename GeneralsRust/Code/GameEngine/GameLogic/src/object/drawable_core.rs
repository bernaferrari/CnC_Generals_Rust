//! Drawable construction, module registration, and core tint/module state.
//!
//! The implementation remains on the canonical `Drawable` type so callers
//! retain the original API while the behavior is organized by responsibility.

use super::*;

impl Drawable {
    /// Create a new Drawable
    pub(crate) fn new(
        drawable_id: DrawableID,
        object_id: ObjectID,
        model_name: String,
        _drawable_type: DrawableType,
    ) -> Self {
        Drawable {
            drawable_id: normalize_drawable_id(drawable_id),
            object_id,
            object_ref: None,
            visual_owner: None,
            pose: DrawablePose::default(),
            visibility: DrawableVisibility::default(),
            geometry: DrawableGeometry {
                model_name,
                bounding_box: BoundingBox {
                    min: Coord3D::new(-1.0, -1.0, -1.0),
                    max: Coord3D::new(1.0, 1.0, 1.0),
                },
                bounding_sphere: BoundingSphere {
                    center: Coord3D::new(0.0, 0.0, 0.0),
                    radius: 1.0,
                },
            },
            animation: DrawableAnimation::default(),
            material: DrawableMaterial::default(),
            tint: DrawableTint::default(),
            drawable_status_bits: 0x00000002, // DRAWABLE_STATUS_SHADOWS
            fade: Default::default(),
            expiration_date: 0,
            effects: DrawableEffects::default(),
            selection: DrawableSelection::default(),
            decal: DrawableDecal::default(),
            modules: Vec::new(),
            stealth: DrawableStealth::default(),
            weather: DrawableWeather::default(),
            audio: DrawableAudio::default(),
        }
    }

    pub(crate) fn allocate_drawable_id_in(
        world: &crate::system::engine_stores::WorldServices,
    ) -> DrawableID {
        allocate_local_drawable_id(&world.session_flags().next_drawable_id)
    }

    /// Advance the receiving counter past an ID restored from a snapshot.
    pub(crate) fn retain_restored_drawable_id(
        world: &crate::system::engine_stores::WorldServices,
        restored: DrawableID,
    ) {
        world
            .session_flags()
            .next_drawable_id
            .fetch_max(restored.saturating_add(1), Ordering::Relaxed);
    }

    pub(crate) fn get_drawable_id(&self) -> DrawableID {
        self.drawable_id
    }

    pub(crate) fn set_drawable_id(&mut self, drawable_id: DrawableID) {
        // Drawable.cpp:4100-4119 assigns the incoming id verbatim; Object::xfer
        // relies on that exact behavior to restore INVALID_DRAWABLE_ID (zero).
        self.drawable_id = drawable_id;
    }

    pub(crate) fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    /// Register a draw module instance with the drawable.
    pub(crate) fn add_module(
        &mut self,
        interface_mask: ModuleInterfaceType,
        name: AsciiString,
        tag: AsciiString,
        module_data: ModuleDataHandle,
        mut module: Box<dyn Module>,
    ) -> DrawableModuleHandle {
        // C++ constructs draw modules before `friend_bindToObject`.  Do not
        // bind them to INVALID_ID or notify them during construction; W3D
        // modules resolve their owning Object only after the real association
        // exists.  A module dynamically added to an already bound Drawable is
        // the one legitimate immediate-notification case.
        let is_bound = self
            .object_ref
            .as_ref()
            .and_then(|weak| weak.upgrade())
            .is_some();
        if is_bound {
            with_draw_module_mut(module.as_mut(), |draw| {
                draw.bind_owner_id(self.object_id);
            });
            module.on_drawable_bound_to_object();
        }
        let entry = Arc::new(DrawModuleEntry::new(
            name,
            tag,
            interface_mask,
            module_data,
            module,
        ));
        self.modules.push(Arc::clone(&entry));
        DrawableModuleHandle::new(entry)
    }

    /// Bind the visual world at drawable creation, before weapon callbacks can
    /// enqueue recoil. No active-world lookup occurs when the weapon fires.
    pub(crate) fn bind_visual_owner(&mut self, owner: DrawableVisualOwner) {
        self.visual_owner = Some(owner);
    }

    /// Visual hooks in this Drawable's bound world. Legacy Drawables constructed
    /// without a visual owner retain their active-service compatibility fallback.
    pub(crate) fn visual_hook_port(&self) -> Option<crate::helpers::ClientVisualHookPort> {
        if let Some(owner) = self.visual_owner.as_ref() {
            return owner.visual_hook_port();
        }
        crate::system::engine_stores::try_active_services()
            .map(|services| crate::helpers::ClientVisualHandle::new(services).visual_hook_port())
    }

    /// Iterate every registered DRAW module, matching C++ `getDrawModules()` walks.
    pub(crate) fn for_each_draw_module_mut<F>(&self, mut func: F)
    where
        F: FnMut(&mut dyn DrawModule),
    {
        for entry in self.draw_entries() {
            entry.with_module(|module| with_draw_module_mut(module, &mut func));
        }
    }

    /// Enable or disable sway effects (used by topple logic).
    pub(crate) fn set_swaying_enabled(&mut self, enabled: bool) {
        self.animation.swaying_enabled = enabled;
    }

    /// Set tint status bit(s) on this drawable.
    pub(crate) fn set_tint_status(&mut self, status_bits: TintStatus) {
        self.tint.status.set(status_bits);
    }

    /// C++ `Drawable::setColorTintEnvelope` — copy the full envelope curve.
    pub(crate) fn copy_color_tint_envelope_from(&mut self, other: &Drawable) {
        self.tint.color_tint_envelope = other.tint.color_tint_envelope.clone();
        self.material.color_tint = other.material.color_tint;
        self.tint.status = other.tint.status;
    }

    /// C++ overlord aircraft copies only when `getColorTintEnvelope()` is non-null.
    pub(crate) fn copy_color_tint_envelope_if_present(&mut self, other: &Drawable) {
        if other.tint.color_tint_envelope.is_some() {
            self.copy_color_tint_envelope_from(other);
        }
    }

    /// C++ `Drawable::getShouldAnimate(considerPower)`.
    pub(crate) fn get_should_animate(&self, consider_power: bool) -> bool {
        // CPP Drawable.cpp:604 uses the bound Object pointer, never an ID lookup.
        let Some(object) = self.get_object() else {
            return true;
        };
        let Ok(obj) = object.read() else {
            return true;
        };
        object_should_animate(&obj, consider_power)
    }

    pub(crate) fn get_instance_scale(&self) -> Real {
        self.pose.instance_scale
    }

    pub(crate) fn set_indicator_color(&mut self, color: Color) {
        self.tint.indicator_color = color;
        let packed = ((color.r as i32) << 16) | ((color.g as i32) << 8) | (color.b as i32);
        let facts = self.model_draw_context();
        self.for_each_draw_module_mut(|draw| {
            if let Some(interface) = draw.get_object_draw_interface_mut() {
                interface.replace_indicator_color_with_context(packed, &facts);
            }
        });
    }

    /// Clear tint status bit(s) on this drawable.
    pub(crate) fn clear_tint_status(&mut self, status_bits: TintStatus) {
        self.tint.status.clear(status_bits);
    }

    /// Test tint status bit(s).
    pub(crate) fn test_tint_status(&self, status_bits: TintStatus) -> bool {
        self.tint.status.is_set(status_bits)
    }

    // Borrow entries for synchronous visits. Only snapshot handles when the
    // caller needs them to outlive the drawable borrow, e.g. binding callbacks.
    pub(super) fn entries_with_interface(
        &self,
        interface: ModuleInterfaceType,
    ) -> impl Iterator<Item = &Arc<DrawModuleEntry>> {
        self.modules
            .iter()
            .filter(move |entry| entry.mask().0 & interface.0 != 0)
    }

    pub(super) fn draw_entries(&self) -> impl Iterator<Item = &Arc<DrawModuleEntry>> {
        self.entries_with_interface(ModuleInterfaceType::DRAW)
    }

    pub(super) fn first_draw_entry(&self) -> Option<&Arc<DrawModuleEntry>> {
        self.draw_entries().next()
    }

    /// Retrieve all registered drawable modules.
    pub(crate) fn modules(&self) -> Vec<DrawableModuleHandle> {
        self.modules
            .iter()
            .cloned()
            .map(DrawableModuleHandle::new)
            .collect()
    }
}
