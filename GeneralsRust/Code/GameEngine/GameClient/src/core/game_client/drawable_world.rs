//! Actual CPU Drawable lifetimes and their receiving-client identity.
//!
//! Object associations, inverse lookup, and validated runtime binding reads
//! operate on this owner. GameClient still coordinates creation, updates,
//! destruction callbacks, and Xfer in their original order.
//! Construction allocates inert containers and never publishes client state.

use super::*;

/// Presentation lifetime: candidate construction owns both Drawable identity and
/// its particle namespace. Committing a map moves them together.
pub struct DrawableWorld {
    pub(super) auxiliary_identity: std::sync::Arc<()>,
    pub(super) state: DrawableState,
    pub(crate) particles: Option<crate::effects::particle_manager::ParticleSystemManager>,
}
impl DrawableWorld {
    pub fn new() -> Self {
        Self {
            auxiliary_identity: std::sync::Arc::new(()),
            state: DrawableState::new(),
            particles: Some(crate::effects::particle_manager::ParticleSystemManager::new()),
        }
    }
    pub fn particle_systems(&self) -> &crate::effects::particle_manager::ParticleSystemManager {
        self.particles
            .as_ref()
            .expect("DrawableWorld particle manager")
    }
    pub fn particle_systems_mut(
        &mut self,
    ) -> &mut crate::effects::particle_manager::ParticleSystemManager {
        self.particles
            .as_mut()
            .expect("DrawableWorld particle manager")
    }
}
impl std::ops::Deref for DrawableWorld {
    type Target = DrawableState;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}
impl std::ops::DerefMut for DrawableWorld {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.state
    }
}
/// Drawable-only loan permits particle callbacks to borrow the same world's
/// manager without taking either owner out of its lifetime.
pub struct DrawableState {
    pub(super) fx: crate::fx_list::FxClientState,
    pub(super) tracer_ray: std::sync::Arc<crate::effects::TracerRayEffectStores>,
    pub(super) beacons: crate::system::beacon_display::BeaconDisplayState,
    pub(super) next_drawable_id: DrawableId,
    pub(super) reserved_archive_ids: Option<game_engine::common::fast_hash::FxHashSet<DrawableId>>,
    pub(super) ray_effects: crate::effects::ray_effect_registry::RayEffectSystem,
    /// C++ GameClient.cpp480 prepends each newly constructed Drawable.
    pub(super) native_drawable_order: Vec<DrawableId>,
    pub(super) owned_laser_order: Vec<DrawableId>,
    pub(super) drawable_map: game_engine::common::fast_hash::FxHashMap<DrawableId, Box<dyn Drawable>>,
    pub(super) drawable_object_map: game_engine::common::fast_hash::FxHashMap<ObjectID, DrawableId>,
    /// Runtime-only direct binding metadata. C++ reconstructs associations
    /// around loaded Drawables; this table does not enter Xfer.
    pub(super) presentation_direct_drawable_bindings:
        game_engine::common::fast_hash::FxHashMap<DrawableId, PresentationDirectDrawableBinding>,
    /// Survives world invalidation so reused IDs do not inherit old bindings.
    pub(super) next_presentation_direct_binding_generation: u64,
    pub(super) text_bearing_drawables: Vec<DrawableId>,
    /// Weak registrations for the owned Drawable icons, including staged restores.
    pub(super) anim2d: std::sync::Arc<parking_lot::Mutex<crate::system::Anim2DCollection>>,
    // Last field: Drawable destructors run before their resource manager clears.
    pub(super) projected_decals: super::native_projected_resources::NativeProjectedDecals,
}

impl DrawableState {
    pub fn new() -> Self {
        Self {
            fx: Default::default(),
            tracer_ray: Default::default(),
            beacons: Default::default(),
            next_drawable_id: DrawableId(1),
            reserved_archive_ids: None,
            ray_effects: Default::default(),
            native_drawable_order: Vec::new(),
            owned_laser_order: Vec::new(),
            drawable_map: game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(super::super::DRAWABLE_HASH_SIZE, Default::default()),
            drawable_object_map: game_engine::common::fast_hash::FxHashMap::default(),
            presentation_direct_drawable_bindings: Default::default(),
            next_presentation_direct_binding_generation: 1,
            text_bearing_drawables: Vec::new(),
            anim2d: Default::default(),
            projected_decals: Default::default(),
        }
    }

    pub(super) fn admit_native_drawable(&mut self, id: DrawableId, drawable: Box<dyn Drawable>) {
        if !self.native_drawable_order.contains(&id) {
            self.native_drawable_order.insert(0, id);
        }
        self.drawable_map.insert(id, drawable);
    }

    /// A decoding receiver is absent from both live lookup and visitation until
    /// decoding succeeds. An early error drops the detached node, never a live ID.
    pub(super) fn take_native_drawable_for_load(
        &mut self,
        id: DrawableId,
    ) -> Option<(Box<dyn Drawable>, usize)> {
        let drawable = self.drawable_map.remove(&id)?;
        let position = self
            .native_drawable_order
            .iter()
            .position(|known| *known == id)
            .expect("registered native decoding receiver has its canonical roster node");
        self.native_drawable_order.remove(position);
        self.owned_laser_order.retain(|known| *known != id);
        Some((drawable, position))
    }

    pub(super) fn restore_native_drawable_after_load(
        &mut self,
        id: DrawableId,
        drawable: Box<dyn Drawable>,
        position: usize,
    ) {
        if let Some(basic) = drawable.downcast_ref::<BasicDrawable>() {
            basic.register_restored_hud_icons(&self.anim2d);
        }
        self.native_drawable_order.insert(position, id);
        self.drawable_map.insert(id, drawable);
    }

    pub(super) fn alloc_drawable_id(&mut self) -> DrawableId {
        // GameClient.cpp:461–467 uses unsigned wraparound. Keep the invalid
        // sentinel and occupied/reserved IDs out of new Drawable lifetimes.
        loop {
            let id = self.next_drawable_id;
            self.next_drawable_id = DrawableId(id.0.wrapping_add(1));
            if id != DrawableId::INVALID
                && !self.drawable_map.contains_key(&id)
                && !self.reserved_archive_ids.as_ref().is_some_and(|ids| ids.contains(&id))
            {
                return id;
            }
        }
    }

    pub(super) fn alloc_binding_generation(&mut self) -> u64 {
        let generation = self.next_presentation_direct_binding_generation.max(1);
        self.next_presentation_direct_binding_generation = generation
            .checked_add(1)
            .expect("native Drawable lifetime generation exhausted");
        generation
    }

    pub(super) fn bind_drawable_to_object(
        &mut self,
        drawable_id: DrawableId,
        object_id: ObjectID,
    ) -> GameClientResult<()> {
        // C++ binds an actual live Drawable receiver. Reject an unresolved Rust
        // handle before changing another Drawable's association or runtime key.
        if !self.drawable_map.contains_key(&drawable_id) {
            return Err(GameClientError::DrawableNotFound(drawable_id));
        }
        let old_object_id = self
            .drawable_map
            .get(&drawable_id)
            .and_then(|drawable| drawable.get_object_id());

        // C++ `Drawable::friend_bindToObject` does not reset its volatile
        // shroud state when it is rebound to the same Object.  Retain the
        // direct binding only for that fully validated no-op association;
        // any owner change, displacement, or broken inverse map is a new
        // visual lifetime and must receive a fresh key on the next host sync.
        let retains_same_direct_binding = old_object_id == Some(object_id)
            && self.drawable_object_map.get(&object_id).copied() == Some(drawable_id)
            && self
                .presentation_direct_drawable_bindings
                .get(&drawable_id)
                .is_some_and(|binding| {
                    binding.binding_key.object_id == object_id
                        && binding.binding_key.drawable_id == drawable_id
                });
        if !retains_same_direct_binding {
            self.presentation_direct_drawable_bindings
                .remove(&drawable_id);
        }

        if let Some(old_object_id) = old_object_id {
            if old_object_id != object_id
                && self.drawable_object_map.get(&old_object_id).copied() == Some(drawable_id)
            {
                self.drawable_object_map.remove(&old_object_id);
            }
        }

        if let Some(previous_drawable_id) = self.drawable_object_map.get(&object_id).copied() {
            if previous_drawable_id != drawable_id {
                if let Some(previous_drawable) = self.drawable_map.get_mut(&previous_drawable_id) {
                    previous_drawable.set_object_id(None);
                }
                self.presentation_direct_drawable_bindings
                    .remove(&previous_drawable_id);
            }
        }

        if let Some(drawable) = self.drawable_map.get_mut(&drawable_id) {
            drawable.set_object_id(Some(object_id));
            self.drawable_object_map.insert(object_id, drawable_id);
            Ok(())
        } else {
            Err(GameClientError::DrawableNotFound(drawable_id))
        }
    }

    pub(super) fn find_drawable_by_id(&self, id: DrawableId) -> Option<&dyn Drawable> {
        self.drawable_map.get(&id).map(|d| d.as_ref())
    }

    pub(super) fn find_drawable_by_id_mut(
        &mut self,
        id: DrawableId,
    ) -> Option<&mut Box<dyn Drawable>> {
        self.drawable_map.get_mut(&id)
    }

    pub(super) fn get_drawable_for_object(&self, object_id: ObjectID) -> Option<DrawableId> {
        self.drawable_object_map.get(&object_id).copied()
    }

    pub(super) fn presentation_direct_drawable_state(
        &self,
        host_epoch: u64,
        object_id: ObjectID,
    ) -> Option<PresentationDirectDrawableState> {
        self.direct_drawable_sample(host_epoch, object_id).map(|(state, _)| state)
    }

    /// Resolve the guarded association once. A second observation of the same
    /// Drawable can borrow it here without repeating all three index lookups.
    pub(super) fn direct_drawable_sample(
        &self,
        host_epoch: u64,
        object_id: ObjectID,
    ) -> Option<(PresentationDirectDrawableState, &dyn Drawable)> {
        // Epoch zero belongs only to the legacy convenience ensure helper.
        // Main's direct host pipeline starts at one and is the only route that
        // may expose a renderable direct binding key.
        if host_epoch == 0 {
            return None;
        }
        let drawable_id = self.drawable_object_map.get(&object_id)?;
        let binding = self
            .presentation_direct_drawable_bindings
            .get(drawable_id)?;
        let binding_key = binding.binding_key;
        if binding_key.host_epoch != host_epoch
            || binding_key.object_id != object_id
            || binding_key.drawable_id != *drawable_id
        {
            return None;
        }
        let drawable = self.drawable_map.get(drawable_id)?;
        if drawable.get_object_id() != Some(object_id) {
            return None;
        }
        let scene_effectively_hidden = drawable.scene_effectively_hidden()?;
        let fully_obscured = drawable.fully_obscured_by_shroud()?;
        Some((
            PresentationDirectDrawableState {
                binding_key,
                scene_effectively_hidden,
                fully_obscured,
            },
            drawable.as_ref(),
        ))
    }

    pub(super) fn presentation_direct_fully_obscured(&self, object_id: ObjectID) -> Option<bool> {
        let drawable_id = self.drawable_object_map.get(&object_id)?;
        let host_epoch = self
            .presentation_direct_drawable_bindings
            .get(drawable_id)?
            .binding_key
            .host_epoch;
        self.presentation_direct_drawable_state(host_epoch, object_id)
            .map(|state| state.fully_obscured)
    }
}

impl Default for DrawableWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl GameClient {
    pub fn particle_systems(&self) -> &crate::effects::particle_manager::ParticleSystemManager {
        self.drawables
            .particles
            .as_ref()
            .expect("GameClient particle manager")
    }
    pub fn particle_systems_mut(
        &mut self,
    ) -> &mut crate::effects::particle_manager::ParticleSystemManager {
        self.drawables
            .particles
            .as_mut()
            .expect("GameClient particle manager")
    }
}

impl NativeDrawableOwner<'_> {
    pub fn create_light_pulse(&mut self, pulse: crate::fx_list::DisplayLightPulse) -> bool {
        let admitted = self.drawables.fx.create_display_light_pulse(pulse);
        // The native scene consumes the light directly; legacy pulse receipts
        // are not another growing writable presentation stream.
        self.drawables.fx.drain_display_light_pulses();
        admitted
    }
}
impl GameClient {
    pub fn dynamic_lights(&self) -> &[crate::fx_list::DisplayDynamicLight] {
        self.drawables.fx.scene.lights()
    }

    pub fn fx(&self) -> &crate::fx_list::FxClientState {
        &self.drawables.fx
    }

    pub fn fx_mut(&mut self) -> &mut crate::fx_list::FxClientState {
        &mut self.drawables.fx
    }

    pub fn script_runtime(&self) -> &crate::core::script_action_runtime::ScriptActionRuntime {
        &self.script_runtime
    }

    pub fn script_runtime_mut(
        &mut self,
    ) -> &mut crate::core::script_action_runtime::ScriptActionRuntime {
        &mut self.script_runtime
    }

    pub fn tracer_ray_effect_stores(
        &self,
    ) -> std::sync::Arc<crate::effects::TracerRayEffectStores> {
        std::sync::Arc::clone(&self.drawables.tracer_ray)
    }

    pub fn beacons(&self) -> &crate::system::beacon_display::BeaconDisplayState {
        &self.drawables.beacons
    }

    pub fn beacons_mut(&mut self) -> &mut crate::system::beacon_display::BeaconDisplayState {
        &mut self.drawables.beacons
    }

    pub fn draw_schedule_mut(
        &mut self,
    ) -> &mut crate::display::client_draw_schedule::ClientDrawScheduleState {
        &mut self.draw_schedule
    }

    fn ensure_client_stores(
        &mut self,
    ) -> &std::sync::Arc<parking_lot::RwLock<ClientStoreDefs>> {
        self.client_stores.get_or_insert_with(|| {
            std::sync::Arc::new(parking_lot::RwLock::new(ClientStoreDefs::default()))
        })
    }

    pub fn ensure_mapped_image_collection(
        &mut self,
    ) -> game_engine::common::owned_lock::ProjectedRwLock<
        ClientStoreDefs,
        crate::display::image::ImageCollection,
    > {
        let stores = std::sync::Arc::clone(self.ensure_client_stores());
        game_engine::common::owned_lock::ProjectedRwLock::new(
            stores,
            |g| &g.mapped_image_collection,
            |g| &mut g.mapped_image_collection,
        )
    }

    /// Returns true the first time `key` is seen for this client (log it).
    pub fn note_startup_shell_image_log(&mut self, key: &str) -> bool {
        self.startup_shell_image_reported.insert(key.to_string())
    }

    pub fn ensure_weather_setting(
        &mut self,
    ) -> game_engine::common::owned_lock::ProjectedRwLock<
        ClientStoreDefs,
        crate::snow::WeatherSetting,
    > {
        let stores = std::sync::Arc::clone(self.ensure_client_stores());
        if stores.read().weather_setting.is_none() {
            // Read common weather outside the client_stores write lock to avoid cross-lock ordering.
            let initial = game_engine::common::ini::ini_weather::get_weather_setting()
                .map(|common| crate::snow::WeatherSetting::from_common(&common))
                .unwrap_or_default();
            stores.write().weather_setting.get_or_insert(initial);
        }
        game_engine::common::owned_lock::ProjectedRwLock::new(
            stores,
            |g| g.weather_setting.as_ref().expect("weather_setting initialized"),
            |g| g.weather_setting.as_mut().expect("weather_setting initialized"),
        )
    }


    pub fn ensure_draw_group_info(
        &mut self,
    ) -> std::sync::Arc<std::sync::RwLock<crate::draw_group_info::DrawGroupInfo>> {
        self.draw_group_info
            .get_or_insert_with(|| {
                std::sync::Arc::new(std::sync::RwLock::new(
                    crate::draw_group_info::DrawGroupInfo::default(),
                ))
            })
            .clone()
    }

    pub fn ensure_game_text_store(
        &mut self,
    ) -> std::sync::Arc<std::sync::RwLock<crate::game_text::GameText>> {
        std::sync::Arc::clone(&self.game_text_store)
    }

    /// Borrow this client's existing text catalog for a synchronous UI phase.
    pub fn game_text_store(&mut self) -> &std::sync::RwLock<crate::game_text::GameText> {
        &*self.game_text_store
    }

    /// Replace map-specific labels for one receiving GameText owner.
    pub fn admit_map_text(&mut self, map_path: &std::path::Path) {
        Self::admit_map_text_to_store(self.game_text_store(), map_path);
    }

    /// Used by a native map attempt while the Client is lent to load-screen drawing.
    pub fn admit_map_text_to_store(
        store: &std::sync::RwLock<crate::game_text::GameText>,
        map_path: &std::path::Path,
    ) {
        let mut text = write_or_recover(store);
        text.reset_owned();
        if let Some(directory) = map_path.parent() {
            for name in ["map.str", "Map.str"] {
                let path = directory.join(name);
                if path.is_file() {
                    if let Err(error) = text.load_map_strings(&path) {
                        log::warn!("Failed to load map text '{}': {error}", path.display());
                    }
                    break;
                }
            }
        }
    }

    /// Admit labels supplied by the receiving map's mounted file provider.
    pub fn admit_map_text_to_store_from_contents(
        store: &std::sync::RwLock<crate::game_text::GameText>,
        contents: Option<&str>,
    ) {
        let mut text = write_or_recover(store);
        text.reset_owned();
        if let Some(contents) = contents {
            text.replace_map_strings(contents);
        }
    }

    pub fn ensure_global_language_data(
        &mut self,
    ) -> std::sync::Arc<std::sync::RwLock<crate::global_language::GlobalLanguageData>> {
        self.global_language_data
            .get_or_insert_with(crate::global_language::get_global_language_data)
            .clone()
    }

    pub fn ensure_language_filter(
        &mut self,
    ) -> std::sync::Arc<std::sync::RwLock<crate::language_filter::LanguageFilter>> {
        self.language_filter
            .get_or_insert_with(crate::language_filter::get_language_filter)
            .clone()
    }

    pub fn ensure_smudge_manager(
        &mut self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>> {
        self.smudge_manager
            .get_or_insert_with(|| {
                std::sync::Arc::new(std::sync::Mutex::new(
                    crate::system::smudge::SmudgeManager::new(),
                ))
            })
            .clone()
    }


    pub fn ensure_translator_presentation_residual(
        &mut self,
    ) -> game_engine::common::owned_lock::ProjectedRwLock<
        ClientStoreDefs,
        crate::presentation_translator_residual::TranslatorPresentationResidual,
    > {
        let stores = std::sync::Arc::clone(self.ensure_client_stores());
        game_engine::common::owned_lock::ProjectedRwLock::new(
            stores,
            |g| &g.translator_presentation_residual,
            |g| &mut g.translator_presentation_residual,
        )
    }


    /// This client's LAN lobby (`TheLANGameInfo`, owned by its UI tree).
    pub fn lan_setup(
        &self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::gui::lan_setup::LanSetup>> {
        self.window_manager_owner.lan_setup()
    }

    /// Snapshot the active LAN or GameSpy lobby for GENREP header recording,
    /// matching C++ `Recorder.cpp:583-605` (`TheLAN->GetMyGame()` / `TheGameSpyGame`).
    pub fn network_recording_lobby(
        &self,
        is_internet: bool,
    ) -> Option<(game_engine::common::recorder::ReplayGameInfo, i32)> {
        if !is_internet {
            let setup_handle = self.lan_setup();
            let setup = lock_or_recover(&setup_handle);
            let lobby = setup.game_info();
            if lobby.get_num_players() == 0 {
                return None;
            }
            return Some(lobby.to_replay_game_info());
        }

        #[cfg(feature = "online_ui")]
        {
            use game_engine::common::recorder::{ReplayGameInfo, ReplaySlot};

            crate::gamespy_game::with_gamespy_game_info(
                |game| {
                    if game.get_num_players() == 0 {
                        return None;
                    }
                    let mut info = ReplayGameInfo::new();
                    info.map = game.get_map().to_string();
                    info.seed = game.get_seed() as u32;
                    let crc_interval = game.get_crc_interval();
                    info.crc_interval = if crc_interval > 0 {
                        crc_interval as u32
                    } else {
                        100
                    };
                    info.local_ip = game.get_local_ip();
                    info.in_game = game.is_in_game();
                    info.in_progress = game.is_game_in_progress();
                    info.use_stats = game.get_use_stats();
                    info.map_crc = game.get_map_crc();
                    info.map_size = game.get_map_size();
                    info.map_contents_mask = game.get_map_contents_mask() as u32;
                    info.superweapon_restriction = u32::from(game.get_superweapon_restriction());
                    info.starting_cash = game.get_starting_cash().count_money();
                    info.old_factions_only = game.old_factions_only();

                    for index in 0..info.slots.len() {
                        let Some(slot) = game.get_slot(index) else {
                            continue;
                        };
                        let state = slot.get_state();
                        let occupied = slot.is_occupied();
                        let human = slot.is_human();
                        let template = slot.get_player_template();
                        info.slots[index] = ReplaySlot {
                            name: slot.get_name().to_string(),
                            ip: slot.get_ip(),
                            is_human: human,
                            is_observer: occupied
                                && template == crate::gui::skirmish_setup::PLAYERTEMPLATE_OBSERVER,
                            is_occupied: occupied,
                            color: slot.get_color(),
                            player_template: template,
                            start_pos: slot.get_start_pos(),
                            team: slot.get_team_number(),
                            nat: slot.get_nat_behavior() as i32,
                            port: u32::from(slot.get_port()),
                            accepted: slot.is_accepted(),
                            has_map: slot.has_map(),
                            ai_difficulty: match state {
                                crate::SlotState::EasyAI => 1,
                                crate::SlotState::MedAI => 2,
                                crate::SlotState::BrutalAI => 3,
                                _ => 0,
                            },
                            is_open: slot.is_open(),
                        };
                    }
                    // C++ Recorder.cpp:603: localIndex = TheGameSpyGame->getLocalSlotNum().
                    Some((info, game.get_local_slot_num()))
                },
                Some(&self.window_manager_owner),
            )
        }
        #[cfg(not(feature = "online_ui"))]
        {
            None
        }
    }

    /// This client's `TheSkirmishGameInfo` lobby (owned by its UI tree).
    pub fn skirmish_setup(
        &self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>> {
        // `TheSkirmishGameInfo` lives on this client's UI tree so window
        // handlers reach it through their `WindowManagerOwner` loan.
        self.window_manager_owner.skirmish_setup()
    }


    pub fn set_host_command_authority(
        &mut self,
        sink: Option<
            std::sync::Arc<
                dyn Fn(&[crate::message_stream::game_message::GameMessage]) + Send + Sync,
            >,
        >,
    ) {
        self.host_command_authority = sink;
    }

    pub fn host_command_authority(
        &self,
    ) -> Option<
        &(dyn Fn(&[crate::message_stream::game_message::GameMessage]) + Send + Sync),
    > {
        self.host_command_authority.as_deref()
    }

    pub fn ensure_font_library(
        &mut self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::gui::font::FontLibrary>> {
        self.font_library
            .get_or_insert_with(|| {
                std::sync::Arc::new(std::sync::Mutex::new(
                    crate::gui::font::FontLibrary::new(),
                ))
            })
            .clone()
    }

    pub fn next_render_bridge_line_id(&self) -> u64 {
        self.render_bridge_next_line_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    pub fn win_draw_image_commands(&self) -> &std::sync::atomic::AtomicUsize {
        &self.win_draw_image_commands
    }

    pub fn shipped_ui_draw_commands(&self) -> &std::sync::atomic::AtomicUsize {
        &self.shipped_ui_draw_commands
    }

    pub fn text_entry_draw_cnt(&self) -> &std::sync::atomic::AtomicU8 {
        &self.text_entry_draw_cnt
    }

    pub fn next_asset_id(&self) -> u64 {
        self.asset_id_counter
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    pub fn ensure_header_template_manager(
        &mut self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::gui::header_template::HeaderTemplateManager>> {
        self.header_template_manager
            .get_or_insert_with(|| {
                std::sync::Arc::new(std::sync::Mutex::new(
                    crate::gui::header_template::HeaderTemplateManager::new(),
                ))
            })
            .clone()
    }

    pub fn ensure_snow_manager(
        &mut self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::snow::SnowManager>> {
        self.snow_manager
            .get_or_insert_with(|| {
                std::sync::Arc::new(std::sync::Mutex::new(crate::snow::SnowManager::new()))
            })
            .clone()
    }

    pub fn snow_manager_opt(
        &self,
    ) -> Option<std::sync::Arc<std::sync::Mutex<crate::snow::SnowManager>>> {
        self.snow_manager.clone()
    }

    pub fn ensure_supply_and_tech_images(
        &mut self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::map_util::TechAndSupplyImages>> {
        self.supply_and_tech_images
            .get_or_insert_with(|| {
                std::sync::Arc::new(std::sync::Mutex::new(
                    crate::map_util::TechAndSupplyImages::default(),
                ))
            })
            .clone()
    }

    pub fn ensure_map_cache_manager(
        &mut self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::map_util::MapCache>> {
        self.ensure_map_cache_manager_with(crate::map_util::MapCache::new_owned)
    }

    pub fn ensure_map_cache_manager_with(
        &mut self,
        make_cache: impl FnOnce() -> crate::map_util::MapCache,
    ) -> std::sync::Arc<std::sync::Mutex<crate::map_util::MapCache>> {
        if let Some(cache) = &self.map_cache_manager {
            return std::sync::Arc::clone(cache);
        }
        let cache = std::sync::Arc::new(std::sync::Mutex::new(make_cache()));
        self.window_manager_owner.bind_skirmish_map_cache(&cache);
        self.map_cache_manager = Some(std::sync::Arc::clone(&cache));
        cache
    }

    pub fn ensure_video_player_slot(&mut self) -> crate::video_player::VideoPlayerHandle {
        self.video_player_slot
            .get_or_insert_with(|| std::sync::Arc::new(std::sync::Mutex::new(None)))
            .clone()
    }

    pub fn video_player_slot_opt(&self) -> Option<crate::video_player::VideoPlayerHandle> {
        self.video_player_slot.clone()
    }

}
