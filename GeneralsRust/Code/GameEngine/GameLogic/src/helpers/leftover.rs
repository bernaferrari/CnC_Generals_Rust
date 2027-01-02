// UI, radar, EVA, script-engine, and victory leftover helpers
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

#[derive(Debug, Default)]
pub(crate) struct InGameUIState {
    messages: Vec<String>,
    idle_workers: IdleWorkerEvents,
    last_selection_frame: UnsignedInt,
    superweapons: Vec<SuperweaponEntry>,
    /// Pending DISABLE_INPUT / ENABLE_INPUT cinematic lock (None = no request).
    cinematic_input_lock: Option<bool>,
}

#[derive(Debug, Clone)]
struct SuperweaponEntry {
    player_index: Int,
    power_name: String,
    object_id: ObjectID,
    template_id: u32,
    /// C++ `SuperweaponInfo` countdown source: the owning module's ready
    /// frame at attach, or frame + ReloadTime for a fresh full recharge.
    ready_frame: UnsignedInt,
}

/// TheInGameUI singleton - in-game user interface (matching C++ TheInGameUI)
pub(crate) struct TheInGameUI;

impl TheInGameUI {

    pub(crate) fn add_superweapon(
        world: Option<&crate::system::engine_stores::WorldServices>,
        player_index: Int,
        power_name: String,
        object_id: ObjectID,
        template: &SpecialPowerTemplate,
    ) {
        // C++ addSuperweapon (InGameUI.cpp:548-580): the strip counts down
        // from the owning module's ready frame. A live module wins; a fresh
        // attach without one starts a full recharge (frame + ReloadTime).
        let ready_frame = crate::object::registry::OBJECT_REGISTRY
            .get_object(object_id)
            .and_then(|obj| {
                obj.read().ok().and_then(|guard| {
                    guard.with_special_power_module_interface_by_name(&power_name, |sp| {
                        sp.get_ready_frame()
                    })
                })
            })
            .unwrap_or_else(|| TheGameLogic::get_frame() + template.get_reload_time());
        Self::add_superweapon_at_ready_frame(
            world,
            player_index,
            power_name,
            object_id,
            template,
            ready_frame,
        );
    }

    /// Admit a countdown already observed from its receiving simulation owner.
    /// The native UI store never discovers a Core world to derive its deadline.
    pub(crate) fn add_superweapon_at_ready_frame(
        world: Option<&crate::system::engine_stores::WorldServices>,
        player_index: Int,
        power_name: String,
        object_id: ObjectID,
        template: &SpecialPowerTemplate,
        ready_frame: UnsignedInt,
    ) {
        if let Some(w) = world {
            let ui = w.in_game_ui();
            let mut state = ui.write();
            state.superweapons.retain(|entry| {
                !(entry.player_index == player_index
                    && entry.object_id == object_id
                    && entry.template_id == template.get_id())
            });
            state.superweapons.push(SuperweaponEntry {
                player_index,
                power_name,
                object_id,
                template_id: template.get_id(),
                ready_frame,
            });
        }
    }

    /// Remove a worker from the idle worker UI list.
    pub(crate) fn remove_idle_worker(object: &crate::object::Object, player_index: Int) {
        let world = object.owning_world_services();
        let world = world.as_deref();
        if let Some(w) = world {
            w.in_game_ui().write().idle_workers.remove(object.get_id(), player_index);
        }
    }

    /// Add a worker to the idle worker UI list.
    pub(crate) fn add_idle_worker(object: &crate::object::Object, player_index: Int) {
        let world = object.owning_world_services();
        let world = world.as_deref();
        if let Some(w) = world {
            w.in_game_ui().write().idle_workers.add(object.get_id(), player_index);
        }
    }

    /// C++ `InGameUI::objectChangedTeam` — move superweapon timers with the object.
    pub(crate) fn object_changed_team(world: Option<&crate::system::engine_stores::WorldServices>, object_id: ObjectID, old_player: i32, new_player: i32) {
        if old_player < 0 || new_player < 0 {
            return;
        }
        if let Some(w) = world {
            let ui = w.in_game_ui();
            let mut state = ui.write();
            for entry in &mut state.superweapons {
                if entry.object_id == object_id && entry.player_index == old_player {
                    entry.player_index = new_player;
                }
            }
        }
    }
}

pub(crate) struct TheRadar;

impl TheRadar {
    pub(crate) fn get() -> Option<&'static Self> {
        static RADAR: TheRadar = TheRadar;
        Some(&RADAR)
    }

    pub(crate) fn queue_terrain_refresh(&self) {
        let radar = get_radar_system();
        if let Ok(mut guard) = radar.write() {
            guard.queue_terrain_refresh();
        }
    }
}

/// C++ `TheControlBar->triggerRadarAttackGlow()` leftover + live consume hook.
pub struct TheControlBar;

impl TheControlBar {
    /// C++ `TheControlBar->triggerRadarAttackGlow()` of `world`'s engine.
    pub fn trigger_radar_attack_glow_in(world: &crate::system::engine_stores::WorldServices) {
        world
            .session_flags()
            .radar_attack_glow
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// C++ Radar.cpp:1180,1188,1206,1218,1261: resolve `TheAudio->getMiscAudio()->m_radar...Sound`
/// from the world's parsed `MiscAudio` (falling back to the retail AudioEvent names, NOT
/// the INI key names with trailing `Sound`), for `player_index`.
pub(crate) fn radar_notify_audio_event_for_world(
    world: &crate::system::engine_stores::WorldServices,
    event_name: &str,
    player_index: i32,
) -> Option<AudioEventRts> {
    let misc_audio_guard = world.common().ini.asset_defs.read();
    let misc = &misc_audio_guard.misc_audio;
    let configured = |ev: &game_engine::common::ini::ini_misc_audio::AudioEventRTS,
                      fallback: &'static str|
     -> String {
        let name = ev.playable_event_name();
        if !name.is_empty() {
            name.to_owned()
        } else {
            fallback.to_owned()
        }
    };
    let resolved = match event_name {
        "RadarHarvesterUnderAttackSound" => configured(
            &misc.radar_harvester_under_attack_sound,
            "RadarNotifyHarvesterUnderAttack",
        ),
        "RadarStructureUnderAttackSound" => configured(
            &misc.radar_structure_under_attack_sound,
            "RadarNotifyStructureUnderAttack",
        ),
        "RadarUnitUnderAttackSound" => configured(
            &misc.radar_unit_under_attack_sound,
            "RadarNotifyUnitUnderAttack",
        ),
        "RadarUnderAttackSound" => configured(
            &misc.radar_under_attack_sound,
            "RadarNotifyUnderAttack",
        ),
        // Retail Speech.ini: RadarNotifyInfiltrationSound = NoSound.
        "RadarInfiltrationSound" => configured(&misc.radar_infiltration_sound, ""),
        other => other.to_owned(),
    };
    let _ = misc;
    if resolved.is_empty() || resolved.eq_ignore_ascii_case("NoSound") {
        return None;
    }
    let mut event = AudioEventRts::with_event_name(&resolved);
    if player_index >= 0 {
        event.set_player_index(player_index);
    }
    Some(event)
}

/// Terrain visual effects bridge (matching C++ TheTerrainVisual).
pub(crate) struct TheTerrainVisual;

fn terrain_visuals() -> Arc<crate::system::engine_stores::WorldServices> {
    crate::system::engine_stores::active_services()
}

impl TheTerrainVisual {
    pub(crate) fn get() -> Option<&'static Self> {
        static VISUAL: OnceLock<TheTerrainVisual> = OnceLock::new();
        Some(VISUAL.get_or_init(|| TheTerrainVisual))
    }

    /// C++ `TheTerrainRenderObject->addProp(drawID, pos, orientation, scale, modelName)`.
    pub(crate) fn add_prop(
        &self,
        drawable_id: u32,
        position: Coord3D,
        angle: Real,
        scale: Real,
        model_name: &str,
    ) {
        if model_name.is_empty() {
            return;
        }
        let location = [position.x, position.y, position.z];
        let visuals = terrain_visuals();
        let hook = visuals
            .client_visuals()
            .hooks
            .lock()
            .terrain_visual_add_prop;
        if let Some(hook) = hook {
            hook(drawable_id, location, angle, scale, model_name);
        } else {
            visuals
                .client_visuals()
                .terrain_visual_pending_props
                .lock()
                .push((drawable_id, location, angle, scale, model_name.to_string()));
        }
    }
}

pub(crate) use generals_sim::eva::EvaEvent;

#[derive(Debug, Default)]
pub(crate) struct EvaState {
    pub(crate) enabled: bool,
    pub(crate) queued: Vec<EvaEvent>,
}

impl EvaState {
    pub(crate) fn new_enabled() -> Self {
        Self {
            enabled: true,
            queued: Vec::new(),
        }
    }
}

pub struct TheEva;

impl TheEva {

    /// C++ `Eva::setEnabled` (Eva.cpp:371-377) on `world`'s Eva.
    pub fn set_enabled_in(
        world: &crate::system::engine_stores::WorldServices,
        enabled: bool,
    ) -> Result<(), GameError> {
        Self::set_enabled_on(world.eva(), enabled)
    }

    /// C++ `Eva::setEnabled` on one Eva owner (a world's, or the one its
    /// script engine was built with).
    pub(crate) fn set_enabled_on(
        eva: &std::sync::Mutex<EvaState>,
        enabled: bool,
    ) -> Result<(), GameError> {
        let mut guard = eva.lock().map_err(|_| GameError::LockError)?;
        guard.enabled = enabled;
        if !enabled {
            guard.queued.clear();
        }
        Ok(())
    }

    pub fn is_enabled_in(world: &crate::system::engine_stores::WorldServices) -> Result<bool, GameError> {
        let guard = world.eva().lock().map_err(|_| GameError::LockError)?;
        Ok(guard.enabled)
    }

    /// Hand `world`'s pending logic EVA events to that world's client Eva.
    pub fn drain_events_in(
        world: &crate::system::engine_stores::WorldServices,
    ) -> Result<Vec<EvaEvent>, GameError> {
        let mut guard = world.eva().lock().map_err(|_| GameError::LockError)?;
        Ok(std::mem::take(&mut guard.queued))
    }
}

/// TheScriptEngine singleton facade for minimal global script state.
/// Legacy callbacks follow the engine driving the synchronous operation.
/// Outside that scope, standalone callers retain the process-slot fallback.
pub struct TheScriptEngine;

impl TheScriptEngine {

    pub(crate) fn set_global_difficulty(difficulty: Int) {
        // This atomic is the standalone bootstrap adapter. A live callback
        // changes only its driving engine, never another game's bootstrap.
        if !crate::scripting::engine::is_script_engine_active() {
            store_global_difficulty(difficulty);
        }
        let mapped = match difficulty {
            0 => crate::player::GameDifficulty::Easy,
            1 => crate::player::GameDifficulty::Normal,
            2 => crate::player::GameDifficulty::Hard,
            _ => crate::player::GameDifficulty::Normal,
        };
        let _ = crate::scripting::engine::with_script_engine_mut(|engine| {
            engine.set_global_difficulty(mapped);
        });
    }

    pub fn signal_ui_interact(hook_name: &str) {
        let _ = crate::scripting::engine::with_script_engine_mut(|engine| {
            engine.signal_ui_interact(hook_name);
        });
    }

    pub(crate) fn notify_of_object_creation_or_destruction() {
        let _ = crate::scripting::engine::with_script_engine_mut(|engine| {
            engine.notify_of_object_creation_or_destruction();
        });
    }

    pub fn is_time_frozen() -> Bool {
        crate::scripting::engine::with_script_engine_ref(|engine| engine.is_time_frozen())
            .unwrap_or(false)
    }
}

fn leftover_player_is_playable_living(player: &crate::player::Player) -> bool {
    !player.is_player_observer()
        && player.get_player_type() != crate::player::PlayerType::Neutral
        && !player.is_defeated()
}

/// C++ `areAllies`: mutual ALLIES and not the same player.
fn leftover_players_are_allies(a: &crate::player::Player, b: &crate::player::Player) -> bool {
    if a.get_player_index() == b.get_player_index() {
        return false;
    }
    a.is_allied_with_player(b) && b.is_allied_with_player(a)
}

/// C++ `isLocalAlliedDefeat` evaluated directly against an explicit world.
pub(crate) fn victory_is_local_allied_defeat_in(
    stores: &crate::system::engine_stores::WorldServices,
) -> Bool {
    let flags = stores.session_flags();
    if flags.local_allied_victory.load(Ordering::Relaxed) {
        return false;
    }
    if flags.victory_flags_from_live.load(Ordering::Relaxed) {
        return flags.local_allied_defeat.load(Ordering::Relaxed);
    }
    player_list_is_local_allied_defeat_in(stores.players())
}

/// C++ `isLocalDefeat` evaluated directly against an explicit world.
pub(crate) fn victory_is_local_defeat_in(
    stores: &crate::system::engine_stores::WorldServices,
) -> Bool {
    if local_player_is_observer_in(stores.players()) {
        return false;
    }
    if stores
        .session_flags()
        .local_player_defeated
        .load(Ordering::Relaxed)
    {
        return true;
    }
    local_player_is_individually_defeated_in(stores.players())
}

fn player_list_is_local_allied_defeat_in(
    player_list_arc: &std::sync::Arc<std::sync::RwLock<crate::player::PlayerList>>,
) -> bool {
    let Ok(list) = player_list_arc.read() else {
        return false;
    };
    let Some(local_arc) = list.get_local_player().cloned() else {
        return false;
    };
    let Ok(local) = local_arc.read() else {
        return false;
    };

    let mut first_living: Option<std::sync::Arc<std::sync::RwLock<crate::player::Player>>> = None;
    let mut multiple_alliances = false;
    for player_arc in list.iter() {
        let Ok(player) = player_arc.read() else {
            continue;
        };
        if !leftover_player_is_playable_living(&player) {
            continue;
        }
        if let Some(first_arc) = &first_living {
            let Ok(first) = first_arc.read() else {
                continue;
            };
            if !leftover_players_are_allies(&first, &player) {
                multiple_alliances = true;
                break;
            }
        } else {
            first_living = Some(std::sync::Arc::clone(player_arc));
        }
    }
    drop(list);

    if multiple_alliances {
        return false;
    }
    if local.is_player_observer() {
        return true;
    }
    let Some(first_arc) = first_living else {
        // Everyone playable is dead: C++ m_singleAllianceRemaining + !hasAchievedVictory.
        return true;
    };
    let Ok(alive) = first_arc.read() else {
        return true;
    };
    // Defeat only when the remaining alliance is not the local player's.
    local.get_player_index() != alive.get_player_index()
        && !leftover_players_are_allies(&local, &alive)
}

fn local_player_is_observer_in(
    player_list_arc: &std::sync::Arc<std::sync::RwLock<crate::player::PlayerList>>,
) -> bool {
    let Ok(list) = player_list_arc.read() else {
        return false;
    };
    list.get_local_player()
        .and_then(|player| player.read().ok().map(|guard| guard.is_player_observer()))
        .unwrap_or(false)
}

fn local_player_is_individually_defeated_in(
    player_list_arc: &std::sync::Arc<std::sync::RwLock<crate::player::PlayerList>>,
) -> bool {
    let Ok(list) = player_list_arc.read() else {
        return false;
    };
    list.get_local_player()
        .and_then(|player| {
            player
                .read()
                .ok()
                .map(|guard| guard.is_defeated() || guard.is_player_dead())
        })
        .unwrap_or(false)
}
