#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

pub(super) fn placement_error(code: u32) -> (&'static str, &'static str) {
    use crate::game_logic::host_production_buildable_command_residual::*;
    match code {
        LBC_RESTRICTED_TERRAIN => ("GUI:CantBuildRestrictedTerrain", "Choose buildable terrain"),
        LBC_NOT_FLAT_ENOUGH => ("GUI:CantBuildNotFlatEnough", "Find flatter ground"),
        LBC_OBJECTS_IN_THE_WAY => ("GUI:CantBuildObjectsInTheWay", "Clear the construction site"),
        LBC_NO_CLEAR_PATH => ("GUI:CantBuildNoClearPath", "The builder cannot reach this site"),
        LBC_SHROUD => ("GUI:CantBuildShroud", "Scout this area first"),
        LBC_TOO_CLOSE_TO_SUPPLIES => ("GUI:CantBuildTooCloseToSupplies", "Move farther from the supplies"),
        _ => ("GUI:CantBuildThere", "Choose another site"),
    }
}

/// C++ `TheGameText->fetch("GUI:MaxSelectionSize").format(count)`; the caller
/// fetches `template` from its receiving GameClient's catalog.
fn format_max_selection_size_message(template: &str, max: i32) -> String {
    if template.contains("%d") || template.contains("%i") {
        return template
            .replace("%d", &max.to_string())
            .replace("%i", &max.to_string());
    }
    if !template.is_empty() && !template.starts_with("MISSING:") {
        return template.to_owned();
    }
    format!("You cannot select more than {max} units.")
}

/// Convert a still-armed FIRE_WEAPON button into Main's authoritative order.
///
/// `ATTACK_OBJECTS_POSITION` deliberately keeps the target object only for
/// click validation.  C++ emits `MSG_DO_WEAPON_AT_LOCATION` in that case, so
/// the host must use the click's terrain position even when the picker also
/// supplied an object ID.
fn resolve_pending_weapon_command(
    weapon: PendingWeaponCommand,
    location: glam::Vec3,
    target_object: Option<crate::game_logic::ObjectId>,
) -> crate::command_system::CommandType {
    let target = match target_object {
        Some(_) if weapon.attacks_object_position() => {
            crate::command_system::WeaponTarget::Location(location)
        }
        Some(target_id) => crate::command_system::WeaponTarget::Object(target_id),
        None => crate::command_system::WeaponTarget::Location(location),
    };
    crate::command_system::CommandType::DoWeapon {
        weapon_slot: weapon.weapon_slot,
        max_shots_to_fire: weapon.max_shots_to_fire,
        target,
    }
}

/// Convert an armed `COMBATDROP` button using C++'s target precedence.
///
/// `CommandXlat::issueCombatDropCommand` emits `MSG_COMBATDROP_AT_OBJECT`
/// when an object was clicked and the button has any
/// `COMMAND_OPTION_NEED_OBJECT_TARGET` bit.  It only falls through to the
/// terrain location when that object route is unavailable and `NEED_TARGET_POS`
/// is present.
fn resolve_pending_combat_drop_command(
    combat_drop: PendingCombatDropCommand,
    location: glam::Vec3,
    target_object: Option<crate::game_logic::ObjectId>,
) -> Option<crate::command_system::CommandType> {
    if let Some(target_id) = target_object.filter(|_| combat_drop.accepts_object_target()) {
        return Some(crate::command_system::CommandType::CombatDrop {
            target: crate::command_system::DropTarget::Object(target_id),
        });
    }
    combat_drop.accepts_position_target().then_some(
        crate::command_system::CommandType::CombatDrop {
            target: crate::command_system::DropTarget::Location(location),
        },
    )
}

/// C++ PlaceEventTranslator illegal place: VoiceNoBuild + NoCanDoSound.
fn play_host_illegal_place_feedback(
    engine: &mut CnCGameEngine,
    builder_id: crate::game_logic::ObjectId,
) {
    let template = engine
        .presentation_ro(builder_id)
        .map(|o| o.template_name.clone())
        .or_else(|| {
            engine
                .game_logic
                .host_object(builder_id)
                .map(|o| o.template_name.clone())
        });
    if let Some(name) = template.as_deref().and_then(resolve_voice_no_build) {
        engine.play_receiving_ui_cue(&name, None);
    }
    engine.play_receiving_ui_cue("NoCanDoSound", None);
}

/// Shared construct-builder identity predicate (audit-7 S-3): mirrors
/// `PresentationFrame::alive_construct_builder_ids` — `KindOf::Dozer` or
/// `KindOf::Worker`, or a template named *dozer/worker/crane/construction*.
/// The arm pick, place confirm, and nearest fallback all share this.
pub(super) fn object_is_construct_builder(o: &crate::presentation_frame::RenderableObject) -> bool {
    use crate::game_logic::KindOf;
    if crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::Dozer)
        || crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::Worker)
    {
        return true;
    }
    let name = o.template_name.to_ascii_lowercase();
    name.contains("dozer")
        || name.contains("worker")
        || name.contains("crane")
        || name.contains("construction")
}

fn resolve_voice_no_build(template_name: &str) -> Option<String> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    let tmpl = factory.find_effective_template(template_name)?;
    let event = tmpl.get_per_unit_sound(&"VoiceNoBuild".to_string())?;
    let name = event.get_event_name();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// SpecialPower.ini `RadiusCursorRadius` from the driving match's catalog.
fn receiving_special_power_radius(
    world: &crate::game_logic::GameLogic,
    template_name: &str,
) -> f32 {
    world
        .receiving_module_content
        .as_ref()
        .and_then(|content| {
            content
                .action_definitions()
                .powers
                .find_template(template_name)
        })
        .map(|template| template.radius_cursor_radius)
        .filter(|radius| *radius > 0.0)
        .unwrap_or(0.0)
}

fn leftover_special_templates_for_cursor(cursor_type: &str) -> &'static [&'static str] {
    match cursor_type {
        "DAISYCUTTER" => &["SuperweaponDaisyCutter"],
        "A10STRIKE" => &["SuperweaponA10ThunderboltMissileStrike"],
        "SCUDSTORM" => &["SuperweaponScudStorm"],
        "PARTICLECANNON" => &["SuperweaponParticleUplinkCannon"],
        "SPYSATELLITE" => &["SpecialPowerSpySatellite"],
        "RADAR" => &["SpecialPowerRadarVanScan"],
        "CARPETBOMB" => &["SuperweaponCarpetBomb"],
        "CLUSTERMINES" => &["SuperweaponClusterMines"],
        "PARADROP" => &["SuperweaponParadropAmerica"],
        "SPYDRONE" => &["SpecialPowerSpyDrone"],
        "NUCLEARMISSILE" => &["SuperweaponNeutronMissile", "SuperweaponNuclearMissile"],
        "EMPPULSE" => &["SuperweaponEMPPulse"],
        "ARTILLERYBARRAGE" => &["SuperweaponArtilleryBarrage"],
        "NAPALMSTRIKE" => &["SuperweaponNapalmStrike"],
        "SPECTREGUNSHIP" => &["SuperweaponSpectreGunship"],
        "ANTHRAXBOMB" => &["SuperweaponAnthraxBomb"],
        "AMBUSH" => &["SuperweaponRebelAmbush"],
        "FRENZY" => &["SpecialPowerFrenzy"],
        "EMERGENCY_REPAIR" => &["SpecialPowerEmergencyRepair"],
        "HELIX_NAPALM_BOMB" => &["HelixNapalmBomb"],
        "AMBULANCE" => &["SpecialPowerAmbulance"],
        _ => &[],
    }
}

fn receiving_special_radius_for_type(
    world: &crate::game_logic::GameLogic,
    cursor_type: &str,
) -> f32 {
    let names = leftover_special_templates_for_cursor(cursor_type);
    for name in names {
        let radius = receiving_special_power_radius(world, name);
        if radius > 0.0 {
            return radius;
        }
    }
    if !names.is_empty() || cursor_type == "OFFENSIVE_SPECIALPOWER" {
        return 0.0;
    }
    crate::ui::construction_panel::RadiusCursorOverlay::radius_for_type(cursor_type)
}

fn leftover_special_template_name_for_power(
    power: &crate::command_system::SpecialPowerType,
) -> Option<&'static str> {
    leftover_special_templates_for_cursor(CnCGameEngine::radius_cursor_type_for_special_power(
        power,
    ))
    .first()
    .copied()
}

/// Whether a shared ControlBar superweapon button can arm this exact parsed
/// module power.
///
/// Retail faction variants intentionally share a Particle Uplink or Nuclear
/// Missile button/cursor family, but the module's `SpecialPowerTemplate`
/// remains the execution authority.  This only joins the three documented
/// variants in each family; it must never turn a template/object name into a
/// special-power capability.
fn parsed_structure_superweapon_matches_button(
    requested: &crate::command_system::SpecialPowerType,
    parsed: &crate::command_system::SpecialPowerType,
) -> bool {
    use crate::command_system::SpecialPowerType as Power;

    matches!(
        (requested, parsed),
        (
            Power::ParticleCannon | Power::SuperweaponParticleCannon | Power::LaserCannon,
            Power::ParticleCannon | Power::SuperweaponParticleCannon | Power::LaserCannon,
        ) | (
            Power::NuclearMissile | Power::NukeNeutronMissile | Power::SuperweaponNeutronMissile,
            Power::NuclearMissile | Power::NukeNeutronMissile | Power::SuperweaponNeutronMissile,
        )
    ) || requested == parsed
}

/// Return the exact parsed module power after the presentation-only button
/// family check.  The returned value, rather than the generic button's
/// baseline enum, is placed in the pending map command.
fn exact_parsed_structure_power_for_button(
    requested: &crate::command_system::SpecialPowerType,
    parsed: crate::command_system::SpecialPowerType,
) -> Option<crate::command_system::SpecialPowerType> {
    parsed_structure_superweapon_matches_button(requested, &parsed).then_some(parsed)
}

/// A command center can expose several independent timers. An unrelated
/// ready power must never replace the named command when its timer is busy.
fn selected_module_for_button<'a>(
    requested: &crate::command_system::SpecialPowerType,
    modules: &'a [generals_presentation::SpecialPowerModulePresentationState],
) -> Option<(crate::command_system::SpecialPowerType, &'a generals_presentation::SpecialPowerModulePresentationState)> {
    modules.iter().find_map(|module| {
        let parsed = crate::command_system::special_power_type_from_template_name(&module.template_name)?;
        Some((exact_parsed_structure_power_for_button(requested, parsed)?, module))
    })
}

/// The real GUARD_AREA cursor query borrows only its driving match.
fn owned_radius_cursor_guard_range(
    world: &crate::game_logic::GameLogic,
    seed: Option<crate::game_logic::ObjectId>,
) -> f32 {
    seed.map_or(0.0, |id| world.host_std_guard_ranges(id).0)
}

// The source shortcut is a local client command, not an order to selected
// objects. Execute the mapped command synchronously on the receiving world so
// its actual result can be reported without a process-wide receipt.
fn execute_named_view_command_center(
    world: &mut crate::game_logic::GameLogic,
    effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
) -> bool {
    let Some(player_id) = world.local_player_id() else {
        return false;
    };
    let Some(command_type) = crate::command_system::command_type_from_button_name("Command_ViewCommandCenter") else {
        return false;
    };
    let command = crate::command_system::GameCommand {
        command_type,
        player_id,
        command_id: 0,
        timestamp: crate::platform::wall_time_now(),
        selected_units: Vec::new(),
        modifier_keys: crate::command_system::ModifierKeys::default(),
    };
    matches!(
        crate::command_executor::CommandExecutor::new_with_effects(world, player_id, effects.reborrow())
            .execute_command(command),
        Ok(crate::command_system::CommandResult::Success)
    )
}

impl CnCGameEngine {
    /// C++ `TheInGameUI->getGUICommand()` option bits, or `None` when no
    /// GUI command is armed (force-attack then uses current-selection pick).
    pub(super) fn host_armed_gui_command_options(&self) -> Option<u32> {
        if let Some(kind) = self.pending_map_command.as_ref() {
            return Some(kind.command_option_bits().unwrap_or(0));
        }
        #[cfg(feature = "game_client")]
        {
            if let Some(pending) = self
                .game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .get_pending_command()
            {
                return Some(pending.options);
            }
            if let Some(pending) = self
                .game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .get_pending_special_power()
            {
                return Some(pending.options);
            }
        }
        None
    }

    /// C++ `ControlBarCallback.cpp:251-261`: the radar executes an armed
    /// special power only when its button requires a target position.  Other
    /// armed GUI commands are deliberately not radar context commands.
    pub(super) fn pending_minimap_special_power_accepts_position(&self) -> bool {
        let Some(kind) = self.pending_map_command.as_ref() else {
            return false;
        };
        matches!(
            kind,
            PendingMapCommand::SpecialPower(_) | PendingMapCommand::ShortcutSpecialPower { .. }
        ) && (self.pending_command_option_bits(kind) & Self::NEED_TARGET_POS) != 0
    }

    /// Prime the immutable host-side barrel-topology catalogue for every
    /// Object template actually present in a freshly loaded world.
    ///
    /// C++ asks each live Drawable for its current W3DModelDraw barrel count
    /// immediately before a shot. Main keeps GameLogic and WGPU ownership
    /// separate, so models are allowed to enter the shared AssetManager only
    /// at this successful world boundary; simulation then uses a cache-only
    /// query keyed by the current exact ModelCondition state. We prewarm all
    /// finite source Condition/Transition states for active templates so a
    /// later FIRING/DAMAGED/upgrade transition never opens an archive from a
    /// fixed combat step.
    fn prewarm_host_weapon_barrel_topologies_for_loaded_world(&mut self) {
        let template_names: Vec<String> = self
            .game_logic
            .host_objects()
            .registered_values()
            .map(|object| object.template_name.trim())
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if template_names.is_empty() {
            return;
        }
        let active_selections: Vec<(String, u128)> = self
            .game_logic
            .host_objects()
            .registered_values()
            .filter_map(|object| {
                let name = object.template_name.trim();
                (!name.is_empty()).then(|| (name.to_string(), object.model_condition_bits))
            })
            .collect();

        let Ok(mut manager) = self.application_assets.lock() else {
            warn!("Weapon barrel topology prewarm skipped: asset manager mutex poisoned");
            return;
        };

        let source_stats =
            manager.prewarm_weapon_barrel_topology_models_for_objects(template_names.iter());
        let active_stats =
            manager.prewarm_weapon_barrel_topologies_for_object_conditions(active_selections);
        if source_stats.requested != 0 || active_stats.requested != 0 {
            debug!(
                "Prewarmed host W3D barrel topology: source requested={} hits={} resolved={} missing={}; active requested={} hits={} resolved={} missing={}",
                source_stats.requested,
                source_stats.cache_hits,
                source_stats.resolved,
                source_stats.missing,
                active_stats.requested,
                active_stats.cache_hits,
                active_stats.resolved,
                active_stats.missing,
            );
        }
    }

    pub(super) fn commit_pending_map_command(
        &mut self,
        location: glam::Vec3,
        target_object: Option<crate::game_logic::ObjectId>,
    ) {
        let Some(kind) = self.pending_map_command.clone() else {
            return;
        };
        let player_id = self.current_player_id;
        // C++ resolves shortcut sources again when a target is chosen. This
        // is independent of the UI selection and rejects a vanished source.
        let selected = if let PendingMapCommand::ShortcutSpecialPower {
            command_name,
            power_name,
            ..
        } = &kind
        {
            match self
                .game_logic
                .shortcut_command_source(player_id, command_name, power_name)
            {
                Ok(Some(source)) => vec![source],
                Ok(None) | Err(_) => return,
            }
        } else {
            self.ui_selected_ids(player_id)
        };
        let allows_empty = matches!(kind, PendingMapCommand::PlaceBeacon);
        if selected.is_empty() && !allows_empty {
            return;
        }
        // C++ CommandXlat.cpp:1505-1629 — NEED_TARGET_* relationship nulls the
        // object; invalid DO_COMMAND leaves the GUI command armed.
        let filtered_target = self.filter_pending_map_target(&kind, target_object);
        if !self.pending_map_command_currently_valid(&kind, filtered_target) {
            // C++ CommandXlat.cpp:1505-1629 — invalid DO_COMMAND stays armed.
            return;
        }
        // Repeated Shift-clicks extend the same attack-move or repair
        // sequence. A normal click or explicit cancellation leaves targeting.
        let repeat = self.modern_shift_order() && matches!(kind,
            PendingMapCommand::AttackMove | PendingMapCommand::UnitAbility(PendingUnitAbility::Repair)
        );
        if !repeat {
            let _ = self.pending_map_command.take();
            if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
                ui.clear_attack_move_to_mode();
            }
            self.clear_radius_cursor_overlays();
        }
        // C++ GUICommandTranslator.cpp:471-473: keep selection for one
        // alternate-mouse blank LMB after a completed non-context GUI command.
        self.host_set_prevent_left_click_deselection(true);

        let command_type = match kind {
            PendingMapCommand::AttackMove => crate::command_system::CommandType::AttackMoveTo {
                destination: location,
                max_shots: -1,
            },
            PendingMapCommand::Guard(mode) => {
                if let Some(tid) = filtered_target {
                    crate::command_system::CommandType::Guard {
                        target: crate::command_system::GuardTarget::Object(tid),
                        mode,
                    }
                } else {
                    crate::command_system::CommandType::Guard {
                        target: crate::command_system::GuardTarget::Position(location),
                        mode,
                    }
                }
            }
            PendingMapCommand::SetRallyPoint => {
                crate::command_system::CommandType::SetRallyPoint { location }
            }
            PendingMapCommand::CombatDrop(combat_drop) => {
                let Some(command) = resolve_pending_combat_drop_command(
                    combat_drop.clone(),
                    location,
                    filtered_target,
                ) else {
                    self.pending_map_command = Some(PendingMapCommand::CombatDrop(combat_drop));
                    return;
                };
                command
            }
            PendingMapCommand::SpecialPower(power_type)
            | PendingMapCommand::ShortcutSpecialPower { power_type, .. } => {
                let target = if let Some(tid) = filtered_target {
                    crate::command_system::PowerTarget::Object(tid)
                } else {
                    crate::command_system::PowerTarget::Location(location)
                };
                crate::command_system::CommandType::DoSpecialPower { power_type, target }
            }
            PendingMapCommand::Weapon(weapon) => {
                resolve_pending_weapon_command(weapon, location, filtered_target)
            }
            PendingMapCommand::PlaceBeacon => crate::command_system::CommandType::PlaceBeacon {
                location,
                text: String::new(),
            },
            PendingMapCommand::UnitAbility(ability) => {
                let Some(tid) = filtered_target else {
                    self.pending_map_command = Some(PendingMapCommand::UnitAbility(ability));
                    return;
                };
                match ability {
                    PendingUnitAbility::Hijack => {
                        crate::command_system::CommandType::Hijack { target_id: tid }
                    }
                    PendingUnitAbility::Sabotage => {
                        crate::command_system::CommandType::Sabotage { target_id: tid }
                    }
                    PendingUnitAbility::CaptureBuilding => {
                        crate::command_system::CommandType::CaptureBuilding { target_id: tid }
                    }
                    PendingUnitAbility::SnipeVehicle => {
                        crate::command_system::CommandType::SnipeVehicle { target_id: tid }
                    }
                    PendingUnitAbility::PlantTimedDemoCharge => {
                        crate::command_system::CommandType::PlantTimedDemoCharge { target_id: tid }
                    }
                    PendingUnitAbility::PlantRemoteDemoCharge => {
                        crate::command_system::CommandType::PlantRemoteDemoCharge { target_id: tid }
                    }
                    PendingUnitAbility::StealCashHack => {
                        crate::command_system::CommandType::StealCashHack { target_id: tid }
                    }
                    PendingUnitAbility::DisableVehicleHack => {
                        crate::command_system::CommandType::DisableVehicleHack { target_id: tid }
                    }
                    PendingUnitAbility::HackerDisableBuilding => {
                        crate::command_system::CommandType::HackerDisableBuilding { target_id: tid }
                    }
                    PendingUnitAbility::DisguiseAsVehicle => {
                        crate::command_system::CommandType::DisguiseAsVehicle { target_id: tid }
                    }
                    PendingUnitAbility::PlantBoobyTrap => {
                        crate::command_system::CommandType::PlantBoobyTrap { target_id: tid }
                    }
                    PendingUnitAbility::ConvertToCarbomb => {
                        crate::command_system::CommandType::ConvertToCarbomb { target_id: tid }
                    }
                    PendingUnitAbility::Repair => {
                        crate::command_system::CommandType::Repair { target_id: tid }
                    }
                }
            }
        };
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: selected,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }

    const NEED_TARGET_ENEMY_OBJECT: u32 = 0x0000_0001;
    const NEED_TARGET_NEUTRAL_OBJECT: u32 = 0x0000_0002;
    const NEED_TARGET_ALLY_OBJECT: u32 = 0x0000_0004;
    const NEED_TARGET_POS: u32 = 0x0000_0020;
    const NEED_OBJECT_TARGET: u32 = Self::NEED_TARGET_ENEMY_OBJECT
        | Self::NEED_TARGET_NEUTRAL_OBJECT
        | Self::NEED_TARGET_ALLY_OBJECT;

    fn filter_pending_map_target(
        &self,
        kind: &PendingMapCommand,
        target_object: Option<crate::game_logic::ObjectId>,
    ) -> Option<crate::game_logic::ObjectId> {
        let Some(tid) = target_object else {
            return None;
        };
        let options = self.pending_command_option_bits(kind);
        if options & Self::NEED_OBJECT_TARGET == 0 {
            return Some(tid);
        }
        if self.pending_target_relationship_allowed(options, tid) {
            Some(tid)
        } else {
            None
        }
    }

    fn pending_command_option_bits(&self, kind: &PendingMapCommand) -> u32 {
        if let Some(bits) = kind.command_option_bits() {
            return bits;
        }
        match kind {
            PendingMapCommand::SpecialPower(power) => special_power_pending_options(power),
            PendingMapCommand::UnitAbility(_) => {
                Self::NEED_TARGET_ENEMY_OBJECT
                    | Self::NEED_TARGET_NEUTRAL_OBJECT
                    | Self::NEED_TARGET_ALLY_OBJECT
            }
            _ => 0,
        }
    }

    fn pending_target_relationship_allowed(
        &self,
        options: u32,
        target: crate::game_logic::ObjectId,
    ) -> bool {
        let needs_enemy = options & Self::NEED_TARGET_ENEMY_OBJECT != 0;
        let needs_neutral = options & Self::NEED_TARGET_NEUTRAL_OBJECT != 0;
        let needs_ally = options & Self::NEED_TARGET_ALLY_OBJECT != 0;
        if !(needs_enemy || needs_neutral || needs_ally) {
            return true;
        }
        if let Some(hint) = self.presentation_target_hint(target) {
            if needs_enemy && hint.is_enemy_of_local {
                return true;
            }
            if needs_ally && hint.is_friendly_of_local {
                return true;
            }
            if needs_neutral && hint.is_neutral {
                return true;
            }
            return false;
        }
        if let Some(obj) = self.game_logic.host_object(target) {
            let local_team = self
                .last_presentation_frame
                .as_ref()
                .map(|f| f.local_team)
                .or(self.host_match_local_team)
                .unwrap_or(obj.team);
            if needs_ally && obj.team == local_team {
                return true;
            }
            if needs_neutral && obj.team == crate::game_logic::Team::Neutral {
                return true;
            }
            if needs_enemy && obj.team != local_team && obj.team != crate::game_logic::Team::Neutral
            {
                return true;
            }
        }
        false
    }

    fn pending_map_command_currently_valid(
        &self,
        kind: &PendingMapCommand,
        filtered_target: Option<crate::game_logic::ObjectId>,
    ) -> bool {
        let options = self.pending_command_option_bits(kind);
        let needs_object = options & Self::NEED_OBJECT_TARGET != 0;
        let needs_pos = options & Self::NEED_TARGET_POS != 0;
        match kind {
            PendingMapCommand::UnitAbility(_) => filtered_target.is_some(),
            PendingMapCommand::SpecialPower(_)
            | PendingMapCommand::ShortcutSpecialPower { .. }
            | PendingMapCommand::Weapon(_) => {
                if needs_object && !needs_pos {
                    filtered_target.is_some()
                } else {
                    true
                }
            }
            _ => true,
        }
    }

    pub(super) fn host_command_xlat_multiplayer_meta(&self) -> bool {
        self.host_is_in_multiplayer_game() && !self.presentation_or_boot_in_replay_game()
    }

    pub(super) fn cancel_structure_placement_from_ui(&mut self) {
        if let Some(source) = self
            .pending_structure_placement
            .take()
            .and_then(|pending| pending.source)
        {
            self.game_logic.clear_special_power_construction(source);
        }
        self.game_hud_mut()
            .construction_panel
            .clear_structure_placement();
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            ui.place_build_available(None, None);
            ui.clear_pending_special_power();
        }
    }

    pub(super) fn clear_structure_placement_anchor(&mut self) {
        if let Some(pending) = self.pending_structure_placement.as_mut() {
            pending.anchor = None;
            pending.row_drag = false;
            pending.row = Default::default();
        }
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            ui.set_placement_start(None);
        }
    }

    pub(super) fn radius_cursor_type_for_special_power(
        power: &crate::command_system::SpecialPowerType,
    ) -> &'static str {
        use crate::command_system::SpecialPowerType as P;
        match power {
            P::ParticleCannon | P::SuperweaponParticleCannon | P::LaserCannon => "PARTICLECANNON",
            P::NuclearMissile
            | P::NukeNeutronMissile
            | P::SuperweaponNeutronMissile
            | P::BlackMarketNuke
            | P::DetonateDirtyNuke => "NUCLEARMISSILE",
            P::ScudStorm => "SCUDSTORM",
            P::Airstrike => "A10STRIKE",
            P::CarpetBomb | P::EarlyChinaCarpetBomb | P::AirForceCarpetBomb => "CARPETBOMB",
            P::DaisyCutter | P::FuelAirBomb => "DAISYCUTTER",
            P::Paradrop | P::InfantryParadrop | P::TankParadrop => "PARADROP",
            P::NapalmStrike => "NAPALMSTRIKE",
            P::Artillery => "ARTILLERYBARRAGE",
            P::EmpPulse => "EMPPULSE",
            P::SpectreGunship => "SPECTREGUNSHIP",
            P::SpySatellite | P::CiaIntelligence => "SPYSATELLITE",
            P::ClusterMines => "CLUSTERMINES",
            P::Ambush | P::TerrorCell => "AMBUSH",
            P::Frenzy | P::EarlyFrenzy => "FRENZY",
            P::AnthraxBomb => "ANTHRAXBOMB",
            P::EmergencyRepair | P::EarlyEmergencyRepair => "EMERGENCY_REPAIR",
            P::SpyDrone => "SPYDRONE",
            P::RadarScan => "RADAR",
            _ => "OFFENSIVE_SPECIALPOWER",
        }
    }

    /// C++ InGameUI::setRadiusCursor uses the pending command's weapon slot.
    pub(super) fn resolve_radius_cursor_radius(&self, cursor_type: &str) -> f32 {
        let seed = self.ui_selection_seed_id();
        if cursor_type == "GUARD_AREA" {
            return self.radius_cursor_guard_range(seed);
        }
        let slot = match self.pending_map_command.as_ref() {
            Some(PendingMapCommand::Weapon(weapon)) => weapon.weapon_slot.concrete(),
            _ => Some(generals_sim::weapon::WeaponSlotType::Primary),
        };
        let radii = seed
            .zip(slot)
            .and_then(|(id, slot)| self.game_logic.weapon_cursor_radii(id, slot));
        match cursor_type {
            "ATTACK_DAMAGE_AREA" => radii.map_or(0.0, |radii| radii.damage),
            "ATTACK_SCATTER_AREA" => radii.map_or(0.0, |radii| radii.scatter),
            "ATTACK_CONTINUE_AREA" | "CLEARMINES" => {
                radii.map_or(0.0, |radii| radii.continue_attack)
            }
            _ => {
                let special = self.leftover_special_power_radius_cursor(cursor_type);
                if special > 0.0 { special } else { 0.0 }
            }
        }
    }

    fn radius_cursor_guard_range(&self, seed: Option<crate::game_logic::ObjectId>) -> f32 {
        owned_radius_cursor_guard_range(&self.game_logic, seed)
    }

    fn leftover_special_power_radius_cursor(&self, cursor_type: &str) -> f32 {
        #[cfg(feature = "game_client")]
        {
            if let Some(pending) = self
                .game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .get_pending_special_power()
            {
                if let Some(radius) = self
                    .game_logic
                    .receiving_module_content
                    .as_ref()
                    .and_then(|content| {
                        content
                            .action_definitions()
                            .powers
                            .find_template_by_id(pending.power_id)
                    })
                    .map(|template| template.radius_cursor_radius)
                    .filter(|radius| *radius > 0.0)
                {
                    return radius;
                }
            }
        }
        if let Some(
            PendingMapCommand::SpecialPower(power)
            | PendingMapCommand::ShortcutSpecialPower {
                power_type: power, ..
            },
        ) = self.pending_map_command.as_ref()
        {
            if let Some(name) = leftover_special_template_name_for_power(power) {
                let radius = receiving_special_power_radius(&self.game_logic, name);
                if radius > 0.0 {
                    return radius;
                }
            }
        }
        receiving_special_radius_for_type(&self.game_logic, cursor_type)
    }

    pub(super) fn arm_radius_cursor_for_pending(&mut self, cursor_type: &str) {
        use crate::ui::construction_panel::RadiusCursorOverlay;
        let r = self.resolve_radius_cursor_radius(cursor_type);
        if r <= 0.0 {
            return;
        }
        if self.is_rmb_scrolling {
            self.update_mouse_world_position();
        }
        let mut ov = RadiusCursorOverlay::new(cursor_type, r);
        let loc = self.mouse_world_position;
        ov.centre = (loc.x, loc.z);
        self.game_hud_mut()
            .construction_panel
            .set_radius_overlay(Some(ov));
    }

    pub(super) fn clear_radius_cursor_overlays(&mut self) {
        self.game_hud_mut()
            .construction_panel
            .clear_radius_overlay();
    }

    /// C++ `MSG_META_TOGGLE_ATTACKMOVE` (`ControlBarCommandProcessing.cpp:608`,
    /// `CommandXlat.cpp:3178`): toggle attack-move mode on/off and mirror it on
    /// `InGameUISubsystem`. The mode clears once a map command executes
    /// (`CommandXlat.cpp:3690,3762`, `ControlBarCallback.cpp:309`).
    pub(super) fn toggle_attack_move_from_ui(&mut self) {
        if matches!(
            self.pending_map_command,
            Some(PendingMapCommand::AttackMove)
        ) {
            self.pending_map_command = None;
            self.clear_radius_cursor_overlays();
            if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
                ui.clear_attack_move_to_mode();
            }
        } else {
            self.cancel_structure_placement_from_ui();
            self.pending_map_command = Some(PendingMapCommand::AttackMove);
            self.arm_radius_cursor_for_pending("ATTACK_CONTINUE_AREA");
            if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
                ui.set_attack_move_to_mode(true);
            }
        }
    }

    pub(super) fn sync_pending_map_command_radius_cursor(&mut self) {
        let Some(kind) = self.pending_map_command.clone() else {
            // Keep structure placement path separate; clear only if no pending map cmd.
            return;
        };
        let cursor = match kind {
            PendingMapCommand::AttackMove => "ATTACK_CONTINUE_AREA",
            PendingMapCommand::Guard(_) => "GUARD_AREA",
            PendingMapCommand::SetRallyPoint => "FRIENDLY_SPECIALPOWER",
            PendingMapCommand::CombatDrop(_) => "COMBATDROP",
            PendingMapCommand::PlaceBeacon => "RADAR",
            PendingMapCommand::SpecialPower(ref p)
            | PendingMapCommand::ShortcutSpecialPower {
                power_type: ref p, ..
            } => Self::radius_cursor_type_for_special_power(p),
            PendingMapCommand::Weapon(ref weapon) if weapon.uses_mine_clearing_weapon_set() => {
                "CLEARMINES"
            }
            PendingMapCommand::Weapon(_) => "ATTACK_DAMAGE_AREA",
            PendingMapCommand::UnitAbility(_) => "OFFENSIVE_SPECIALPOWER",
        };
        // Ensure overlay exists (re-arm if missing).
        if self
            .game_hud()
            .construction_panel
            .radius_overlay()
            .is_none()
        {
            self.arm_radius_cursor_for_pending(cursor);
        }
        let loc = self.mouse_world_position;
        self.game_hud_mut()
            .construction_panel
            .sync_radius_overlay_cursor(loc.x, loc.z);
    }

    pub(super) fn sync_pending_structure_placement_cursor(&mut self) {
        let Some(placement) = self.pending_structure_placement.as_ref() else {
            return;
        };
        let (template, source, facing) = (placement.template.clone(), placement.source, placement.facing);
        let loc = self.placement_origin(placement.anchor);
        let team = self.local_team_for_ui();
        let code = self.host_legal_build_code_at_for_preview(team, loc, &template, source, facing);
        let legal = code == crate::game_logic::host_production_buildable_command_residual::LBC_OK;
        let row = self.preview_build_row(loc, legal);
        if let Some(placement) = self.pending_structure_placement.as_mut() {
            placement.row = row;
            placement.preview_code = code;
        }
        if self.game_hud().construction_panel.pending_structure_placement() != Some(template.as_str()) {
            let (_, footprint) = self.game_logic.placement_preview_facts(&template);
            self.game_hud_mut().construction_panel.arm_structure_placement_with_facts(template, facing, footprint);
        }
        self.game_hud_mut()
            .construction_panel
            .sync_structure_placement_cursor(loc.x, loc.z, legal);
    }

    pub(super) fn begin_structure_placement_from_ui(&mut self, template_name: &str) {
        let selected = self.ui_selected_ids(self.current_player_id);
        let source = selected
            .iter()
            .copied()
            .find(|&id| self.ui_object_is_dozer(id))
            .or_else(|| selected.first().copied())
            .or_else(|| {
                self.pending_structure_placement
                    .as_ref()
                    .and_then(|pending| pending.source)
            });
        self.arm_structure_placement(template_name, source);
    }

    /// The producing object remains fixed when the selected objects change.
    pub(super) fn begin_structure_placement_from_ui_for_source(
        &mut self,
        template_name: &str,
        source: crate::game_logic::ObjectId,
    ) {
        self.arm_structure_placement(template_name, Some(source));
    }

    fn arm_structure_placement(
        &mut self,
        template_name: &str,
        source: Option<crate::game_logic::ObjectId>,
    ) {
        if template_name.trim().is_empty() {
            return;
        }
        self.cancel_structure_placement_from_ui();
        self.pending_map_command = None;
        self.clear_radius_cursor_overlays();
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            ui.clear_attack_move_to_mode();
        }
        let (facing, footprint) = self.game_logic.placement_preview_facts(template_name);
        self.game_hud_mut()
            .construction_panel
            .arm_structure_placement_with_facts(template_name.to_owned(), facing, footprint);
        self.pending_structure_placement = Some(PendingStructurePlacement {
            template: template_name.to_owned(),
            source,
            facing,
            anchor: None,
            grid_sites: [None; 2],
            row_drag: false,
            row: Default::default(),
            neighborhood: Default::default(),
            preview_code: crate::game_logic::host_production_buildable_command_residual::LBC_OK,
        });
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            ui.place_build_available(Some(template_name.to_owned()), source.map(|id| id.0));
            ui.set_placement_angle(facing);
        }
    }

    /// Pick nearest alive friendly construct builder (dozer/worker) for placement.
    pub(super) fn find_nearest_friendly_dozer(
        &self,
        player_id: u32,
        location: glam::Vec3,
    ) -> Option<crate::game_logic::ObjectId> {
        // Wave 219: team prefers presentation freeze, then host player boot residual.
        let team = self
            .last_presentation_frame
            .as_ref()
            .map(|f| f.local_team())
            .or_else(|| self.ui_player_team(player_id))
            .unwrap_or(crate::game_logic::Team::USA);
        let frame = self.last_presentation_frame.as_ref()?;
        let cands: Vec<_> = frame
            .objects
            .iter()
            .filter_map(|o| {
                if o.destroyed || o.sold || o.disabled || o.team != team {
                    return None;
                }
                if !object_is_construct_builder(o) {
                    return None;
                }
                if !crate::unit_control::UnitControlSystem::presentation_is_selectable(o) {
                    return None;
                }
                Some(
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id: o.id,
                        team: o.team,
                        position: o.position,
                        is_alive: true,
                        is_neutral: false,
                        under_construction: o.under_construction,
                        combat_kind: true,
                        effectively_stealthed: false,
                        is_air: false,
                        eject_invulnerable: false,
                    },
                )
            })
            .collect();
        generals_sim::target_acquisition::pick_nearest_target_xz(
            None,
            (location.x, location.z),
            cands,
            f32::MAX,
            |_| true,
        )
        .map(|(id, _, _)| id)
    }

    pub(super) fn is_wall_structure_template(&self, template_name: &str) -> bool {
        let key = resolve_ui_structure_template_name(template_name);
        self.game_logic
            .templates
            .get(&key)
            .is_some_and(|template| template.is_kind_of(crate::game_logic::KindOf::LineBuild))
    }

    pub(super) fn host_selection_can_set_rally(&self) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let ids = self.ui_selected_ids(self.current_player_id);
        if ids.is_empty() {
            return false;
        }
        ids.iter().all(|id| {
            frame
                .objects
                .iter()
                .find(|o| o.id == *id)
                .map(|o| {
                    !o.destroyed
                        && frame.is_owned_by_local(o)
                        && crate::presentation_frame::PresentationFrame::object_has_kind(
                            o,
                            crate::game_logic::KindOf::AutoRallypoint,
                        )
                })
                .unwrap_or(false)
        })
    }

    /// Presentation-owned object identity for UI/command residual (InGame).
    /// Live GameLogic is boot residual only when no frame is installed.
    #[inline]
    pub(super) fn presentation_ro(
        &self,
        id: crate::game_logic::ObjectId,
    ) -> Option<&crate::presentation_frame::RenderableObject> {
        self.last_presentation_frame
            .as_ref()?
            .objects
            .iter()
            .find(|o| o.id == id)
    }

    /// Admit cancellation of one production-queue slot without mutating the
    /// world at input time. Presentation (or the boot live-logic fallback when
    /// no frame exists) is only input-time validation; `cancel_production_at_index`
    /// runs when the command phase executes the queued order.
    pub(super) fn host_queue_cancel_production_at_index(
        &mut self,
        player_id: u32,
        id: crate::game_logic::ObjectId,
        queue_index: usize,
    ) -> bool {
        let slot_exists = if self.last_presentation_frame.is_none() {
            self.game_logic
                .host_object(id)
                .and_then(|object| object.building_data.as_ref())
                .is_some_and(|building| queue_index < building.production_queue.len())
        } else {
            self.presentation_ro(id)
                .is_some_and(|object| queue_index < object.production_queue.len())
        };
        if !slot_exists {
            return false;
        }
        let Ok(queue_index) = u32::try_from(queue_index) else {
            return false;
        };
        // Explicit cancellation always wins over automatic replenishment.
        self.production_loops.stop(id);
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::CancelProductionAtIndex {
                queue_index,
            },
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: vec![id],
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
        true
    }

    /// Queue-head cancellation used by Delete/Ctrl+Delete.  No queue row is
    /// removed optimistically here: the paid production entry, refund, and HUD
    /// queue display all become authoritative when the queued command executes
    /// and the next presentation frame is published.
    pub(super) fn host_queue_cancel_production_head(
        &mut self,
        id: crate::game_logic::ObjectId,
    ) -> bool {
        self.host_queue_cancel_production_at_index(self.current_player_id, id, 0)
    }

    pub(super) fn live_max_select_count(&self) -> i32 {
        #[cfg(feature = "game_client")]
        {
            let v = self
                .game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .get_max_select_count();
            if v != 0 {
                return v;
            }
        }
        game_engine::common::ini::ini_in_game_ui::get_in_game_ui_settings()
            .map(|s| s.max_selection_size)
            .unwrap_or(-1)
    }

    fn cap_selection_ids(
        &mut self,
        mut ids: Vec<crate::game_logic::ObjectId>,
    ) -> Vec<crate::game_logic::ObjectId> {
        let max = self.live_max_select_count();
        if max > 0 && ids.len() > max as usize {
            ids.truncate(max as usize);
            if !self.displayed_max_selection_warning {
                self.displayed_max_selection_warning = true;
                let template = self.receiving_game_text("GUI:MaxSelectionSize").0;
                let msg = format_max_selection_size_message(&template, max);
                self.host_push_info_message(&msg);
            }
        } else if max > 0 {
            self.displayed_max_selection_warning = false;
        }
        ids
    }

    /// C++ evaluateSoloNexus: clicking a member selects/commands the nexus.
    fn remap_angry_mob_selection_ids(
        &self,
        ids: Vec<crate::game_logic::ObjectId>,
    ) -> Vec<crate::game_logic::ObjectId> {
        use crate::game_logic::host_angry_mob::remap_angry_mob_selection_id;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let remapped = self
                .host_game_logic()
                .host_object(id)
                .map(|o| {
                    remap_angry_mob_selection_id(o.angry_mob_member, o.angry_mob_nexus_id, o.id)
                })
                .unwrap_or(id);
            if !out.contains(&remapped) {
                out.push(remapped);
            }
        }
        out
    }

    /// C++ `ControlBar::onDrawableSelected` / empty `onDrawableDeselected`:
    /// `TheInGameUI->setGUICommand(NULL)`. `selectDrawable` only notifies when
    /// a drawable becomes selected. `setGUICommand` is a playback no-op.
    fn cancel_armed_gui_command_on_selection_change(
        &mut self,
        new_ids: &[crate::game_logic::ObjectId],
    ) {
        if self
            .game_logic
            .replay_pending
            .recorder_owned()
            .is_playback()
        {
            return;
        }
        let newly_selected = new_ids.iter().any(|id| !self.selected_objects.contains(id));
        let deselected_all = new_ids.is_empty() && !self.selected_objects.is_empty();
        if !newly_selected && !deselected_all {
            return;
        }
        if self.pending_map_command.take().is_some() {
            self.clear_radius_cursor_overlays();
        }
        #[cfg(feature = "game_client")]
        {
            let ui = self
                .game_client
                .in_game_ui_subsystem_mut()
                .expect("receiving InGameUI initialized");
            ui.clear_attack_move_to_mode();
            ui.clear_pending_command();
            ui.clear_pending_special_power();
        }
    }

    /// Admit the authoritative half of a selection change without executing it.
    /// The command queue is the single user-input FIFO, so this selection keeps
    /// its exact position relative to move/attack/control-bar commands admitted
    /// before or after it; the logic-frame command phase performs the writeback.
    pub(super) fn host_admit_selection_command(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
        play_voice: bool,
    ) {
        let command_type = if play_voice {
            crate::command_system::CommandType::CreateSelectedGroup {
                create_new: true,
                units: ids,
            }
        } else {
            crate::command_system::CommandType::CreateSelectedGroupNoSound {
                create_new: true,
                units: ids,
            }
        };
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            // Ownership validation must not reject enemy/civilian point selection;
            // CreateSelectedGroup carries its authoritative object list in the
            // command payload, not in the issuing-selection capture.
            selected_units: Vec::new(),
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }

    /// C++ `SelectionXlat`: drawable/UI selection is synchronous client
    /// feedback, while `MSG_CREATE_SELECTED_GROUP` is only admitted here and
    /// executes authoritatively in the logic-frame command phase.
    #[inline]
    pub(super) fn host_set_selection(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
    ) {
        let ids = self.remap_angry_mob_selection_ids(ids);
        let ids = self.cap_selection_ids(ids);
        self.cancel_armed_gui_command_on_selection_change(&ids);
        let already =
            self.selected_objects == ids && self.host_match_selected_ids.as_ref() == Some(&ids);
        if !already {
            self.host_admit_selection_command(player_id, ids.clone(), true);
        }
        self.host_write_selection_residuals(player_id, ids);
    }

    /// C++ `MSG_CREATE_SELECTED_GROUP_NO_SOUND` / `MSG_ADD_TEAM` /
    /// `MSG_REMOVE_FROM_SELECTED_GROUP` — update selection without VoiceSelect.
    pub(super) fn host_set_selection_no_sound(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
    ) {
        let ids = self.remap_angry_mob_selection_ids(ids);
        let ids = self.cap_selection_ids(ids);
        self.cancel_armed_gui_command_on_selection_change(&ids);
        let already =
            self.selected_objects == ids && self.host_match_selected_ids.as_ref() == Some(&ids);
        if !already {
            self.host_admit_selection_command(player_id, ids.clone(), false);
        }
        self.host_write_selection_residuals(player_id, ids);
    }

    /// Reflect an already-applied Player selection in native UI state without
    /// writing it back through GameLogic. Player squad operations may preserve
    /// duplicate IDs in C++ order while the drawable/UI selection is unique.
    pub(super) fn host_mirror_owned_selection(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
    ) {
        let ids = self.remap_angry_mob_selection_ids(ids);
        let ids = self.cap_selection_ids(ids);
        let mut seen = std::collections::HashSet::new();
        let ids: Vec<_> = ids.into_iter().filter(|id| seen.insert(*id)).collect();
        self.cancel_armed_gui_command_on_selection_change(&ids);
        self.host_write_selection_residuals(player_id, ids);
    }

    fn host_write_selection_residuals(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
    ) {
        self.selected_objects = ids.clone();
        self.host_match_selected_ids = Some(ids.clone());
        if let Some(pres) = self
            .last_presentation_frame
            .as_mut()
            .map(std::rc::Rc::make_mut)
        {
            let selected_set: std::collections::HashSet<_> = ids.iter().copied().collect();
            for o in &mut pres.objects {
                o.selected = selected_set.contains(&o.id);
            }
            pres.selected = ids;
        }
        let _ = player_id;
    }

    /// Load the requested map or the default fallback, returning only an
    /// identity that actually reached GameLogic's successful map-load tail.
    /// `None` means neither map could be loaded and callers must not enter a
    /// match state.
    #[inline]
    pub(super) fn host_load_map_or_default(
        &mut self,
        map_name: &str,
        preloaded_chunky: Option<crate::game_logic::script_loader::OwnedChunkyMapPreload>,
    ) -> Option<String> {
        if let Err(reason) = self.rejected_native_worlds.validate_admission() {
            warn!("Cannot admit map after native failure: {reason}");
            return None;
        }

        // Wave 579/871/918/922: load_map_or_fallback residual (single authority boundary).
        // A warm residual alone is not proof that a world exists: a previous
        // failed map attempt may have been interrupted between Loading and its
        // cleanup. Skip only when the authoritative map is also playable and
        // agrees with that identity.
        if self.host_match_map_name.as_deref() == Some(map_name)
            && self.game_logic.isInGame()
            && self.game_logic.get_current_map_name() == map_name
        {
            return Some(map_name.to_string());
        }
        if let Err(error) = self.game_logic.validate_map_replacement_preflight() {
            warn!("Cannot replace outgoing map: {error}");
            return None;
        }
        // The old engine loan owns outgoing Objects; the new candidate below
        // owns only its subsequent attempt. Never discard old Client first.
        if let Err(error) = self.with_native_camera_input_effects(|world, effects, _| {
            world.destroy_all_objects_immediate_with_effects_checked(effects)
        }) {
            warn!("Cannot retire outgoing map Objects: {error}");
            return None;
        }
        // Clear stale match residuals before map identity changes.
        self.host_clear_match_residuals();
        #[cfg(feature = "game_client")]
        let active_load_screen = if self.loading_overlay_active {
            self.active_load_screen
        } else {
            None
        };
        #[cfg(feature = "game_client")]
        let mut last_load_screen_progress = None::<(f32, String)>;

        let epoch = self.next_native_world_epoch();
        // This existing direct route is intentionally non-atomic. Retire old
        // Client before the loader clears its still-valid old logical objects.
        // A failed requested+fallback load leaves an empty, unplayable world.
        #[cfg(feature = "game_client")]
        if let Err(error) = self.game_client.retire_native_drawable_world_for_replace() {
            warn!("Cannot retire previous native map before direct load: {error}");
            return None;
        }
        self.render_pipeline.invalidate_world_visual_state();
        let mut native_candidate =
            super::map_native_admission::NativeMapCandidate::with_epoch(epoch);
        #[cfg(feature = "game_client")]
        let policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        #[cfg(feature = "game_client")]
        let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
        #[cfg(feature = "game_client")]
        let map_text = self.game_client.ensure_game_text_store();
        #[cfg(feature = "game_client")]
        let game_client = std::cell::RefCell::new(&mut self.game_client);
        #[cfg(feature = "game_client")]
        let control_bar = &mut self.control_bar;
        #[cfg(feature = "game_client")]
        let mut rank_ui = |event| {
            super::map_native_admission::deliver_map_rank_ui(&game_client, control_bar, event)
        };
        #[cfg(feature = "game_client")]
        let (draw_services, mut load_surface) = self
            .render_pipeline
            .borrow_native_draw_services_and_load_surface();
        #[cfg(feature = "game_client")]
        let mut attempt = match native_candidate.attempt(
            draw_services,
            &mut self.graphics_system,
            self.current_player_id,
            policy,
            &mut retirement,
            super::map_native_admission::receiving_candidate_audio(&self.subsystem_manager),
        ) {
            Ok(attempt) => attempt.with_pristine_bones(self.application_assets.as_ref())
                .with_game_text(map_text)
                .with_rank_ui(&mut rank_ui),
            Err(error) => {
                warn!("Cannot lend native map admission: {error}");
                return None;
            }
        };
        #[cfg(feature = "game_client")]
        self.game_logic.require_native_drawable_owner();
        #[cfg(feature = "game_client")]
        let native = Some(&mut attempt as &mut dyn crate::game_logic::NativeMapAdmission);
        #[cfg(not(feature = "game_client"))]
        let native = None;
        #[cfg(feature = "game_client")]
        let audio_locality = self.game_logic.receiving_audio_locality_for_player(-1);
        #[cfg(feature = "game_client")]
        let audio_view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        #[cfg(feature = "game_client")]
        if let Err(error) = self.menu_audio.require_bound() {
            warn!("Native map load audio unavailable: {error}");
            return None;
        }
        #[cfg(feature = "game_client")]
        let menu_audio = &mut self.menu_audio;
        #[cfg(feature = "game_client")]
        if game_client.borrow().ui_renderer().is_none() {
            warn!("Native map load has no receiving UI renderer");
            return None;
        }
        #[cfg(gpui_menu_native)]
        let gpui_menu = &mut self.gpui_menu;
        #[cfg(gpui_menu_native)]
        let game_window = &self.window;
        #[cfg(feature = "game_client")]
        let mut present_load =
            |services: game_client::gui::load_screen::LoadScreenDrawServices<'_>| {
                #[cfg(gpui_menu_native)]
                if let (Some(menu), Some(kind)) = (gpui_menu.as_mut(), active_load_screen) {
                    if menu.native_loading.is_some() {
                        return Ok(());
                    }
                    menu.show_map_loading(game_window, services.windows, kind);
                }
                let renderer = services
                    .renderer
                    .ok_or_else(|| "native load screen has no receiving UI renderer".to_owned())?;
                let mut draw = crate::graphics::ui_render_pass::NativeUiDraw::new(
                    renderer,
                    services.windows,
                    services.display.fx().draw_facts(),
                    services.mouse,
                    services.ime,
                )
                .for_load_screen();
                load_surface.present(&mut |frame, radar| draw.flush(frame, radar))
            };
        #[cfg(feature = "game_client")]
        let mut load_screen_presentation_pump =
            game_client::gui::load_screen::LoadScreenPresentationPump::for_native(
                &mut present_load,
            );
        let requested_campaign_context = self
            .campaign_manager
            .map_context_for(map_name)
            .with_base_victory_rules(Arc::clone(&self.map_victory_rules));
        let fallback_campaign_context = self
            .campaign_manager
            .map_context_for(DEFAULT_SKIRMISH_MAP)
            .with_base_victory_rules(Arc::clone(&self.map_victory_rules));
        if let Some(preload) = preloaded_chunky {
            self.game_logic
                .install_owned_chunky_map_preload(map_name, preload);
        }
        let loaded = if self.game_logic.game_mode() == GameMode::Shell {
            self.game_logic
                .load_map_with_campaign_context_and_progress_and_native_checked(
                    map_name,
                    requested_campaign_context,
                    |_, _, _, _| Ok(()),
                    native,
                )
                .map(|accepted| accepted.then(|| map_name.to_owned()))
        } else if self.game_logic.game_mode() == GameMode::Replay {
            self.game_logic
                .load_map_with_campaign_context_and_progress_and_native_checked(
                    map_name,
                    requested_campaign_context,
                    |audio_random, audio_policy, progress, phase| {
                        #[cfg(feature = "game_client")]
                        if let Some(kind) = active_load_screen {
                            let progress = progress.clamp(0.0, 1.0);
                            let mut audio = menu_audio.lend(
                                audio_random,
                                audio_policy,
                                audio_locality,
                                audio_view,
                            );
                            let mut client = game_client.borrow_mut();
                            let (mut load_owner, _default_pump) =
                                client.split_load_screen_services(&mut audio);
                            Self::pump_cpp_load_screen_progress(
                                &mut load_screen_presentation_pump,
                                kind,
                                progress,
                                load_owner.runtime_mut(),
                            )?;
                            last_load_screen_progress = Some((progress, phase.to_string()));
                        }
                        #[cfg(not(feature = "game_client"))]
                        let _ = (progress, phase);
                        Ok(())
                    },
                    native,
                )
                .map(|accepted| accepted.then(|| map_name.to_owned()))
        } else {
            #[cfg(feature = "game_client")]
            {
                if let Some(kind) = active_load_screen {
                    self.game_logic
                        .load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked(
                            map_name,
                            DEFAULT_SKIRMISH_MAP,
                            requested_campaign_context,
                            fallback_campaign_context,
                            |audio_random, audio_policy, progress, phase| {
                                let progress = progress.clamp(0.0, 1.0);
                                let mut audio = menu_audio.lend(
                                    audio_random,
                                    audio_policy,
                                    audio_locality,
                                    audio_view,
                                );
                                let mut client = game_client.borrow_mut();
                                let (mut load_owner, _default_pump) =
                                    client.split_load_screen_services(&mut audio);
                                Self::pump_cpp_load_screen_progress(
                                    &mut load_screen_presentation_pump,
                                    kind,
                                    progress,
                                    load_owner.runtime_mut(),
                                )?;
                                last_load_screen_progress = Some((progress, phase.to_string()));
                                Ok(())
                            },
                            native,
                        )
                } else {
                    self.game_logic
                        .load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked(
                            map_name,
                            DEFAULT_SKIRMISH_MAP,
                            requested_campaign_context,
                            fallback_campaign_context,
                            |_, _, _, _| Ok(()),
                            native,
                        )
                }
            }
            #[cfg(not(feature = "game_client"))]
            {
                self.game_logic
                    .load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked(
                        map_name,
                        DEFAULT_SKIRMISH_MAP,
                        requested_campaign_context,
                        fallback_campaign_context,
                        |_, _, _, _| Ok(()),
                        native,
                    )
            }
        };

        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                // The loader already attempted ordered logical/native cleanup.
                // Never replay failed destructor callbacks through raw discard.
                #[cfg(feature = "game_client")]
                drop(attempt);
                if !native_candidate.retirement_complete() {
                    self.rejected_native_worlds
                        .retain(None, native_candidate, error.clone());
                }
                warn!("Direct native map admission failed: {error}");
                return None;
            }
        };
        #[cfg(feature = "game_client")]
        drop(attempt);
        #[cfg(feature = "game_client")]
        drop(rank_ui);
        #[cfg(feature = "game_client")]
        drop(game_client);

        #[cfg(feature = "game_client")]
        drop(load_screen_presentation_pump);
        #[cfg(feature = "game_client")]
        drop(present_load);
        #[cfg(feature = "game_client")]
        drop(load_surface);

        #[cfg(feature = "game_client")]
        if let Some((progress, phase)) = last_load_screen_progress {
            // The map callback has already updated and drawn the .wnd screen.
            // Only synchronize host-owned status after releasing the mutable
            // GameLogic borrow; calling update_shell_loading_progress here
            // would issue a duplicate final frame pump.
            self.startup_last_reported_progress = progress;
            if !phase.trim().is_empty() {
                self.startup_loading_phase = phase;
            }
        }

        let Some(loaded) = loaded else {
            warn!(
                "Failed to load requested map '{}' and fallback '{}'",
                map_name, DEFAULT_SKIRMISH_MAP
            );
            return None;
        };
        // The new logical world is now authoritative. Prime exact source W3D
        // topology before a post-load combat tick can accept a shot; failure
        // remains cache-miss/one-barrel fail-closed rather than doing I/O from
        // `Weapon::privateFireWeapon`'s Rust equivalent.
        self.prewarm_host_weapon_barrel_topologies_for_loaded_world();
        // The old native world was retired before this in-place load.
        // Move the successfully admitted candidate owners into the receiver,
        // then commit their reserved identity. Failure cannot restore the old
        // logical world; this direct route is intentionally non-atomic.
        #[cfg(feature = "game_client")]
        let pending_audio = match native_candidate
            .install_owned_worlds(&mut self.game_client, &mut self.render_pipeline)
        {
            Ok(audio) => audio,
            Err((error, mut rejected)) => {
                let cleanup = (|| -> Result<(), String> {
                    use crate::game_logic::NativeMapAdmission;
                    let policy = super::native_view_effects::receiving_native_drawable_policy_for(
                        &self.game_logic,
                    );
                    let mut retirement =
                        game_client::core::game_client::NativeParticleRetirementService;
                    let mut attempt = rejected
                        .attempt(
                            self.render_pipeline.borrow_native_draw_services(),
                            &mut self.graphics_system,
                            self.current_player_id,
                            policy,
                            &mut retirement,
                            super::map_native_admission::receiving_candidate_audio(
                                &self.subsystem_manager,
                            ),
                        )?
                        .with_pristine_bones(self.application_assets.as_ref());
                    self.game_logic
                        .destroy_all_objects_immediate_with_effects_checked(&mut attempt.effects())
                        .map_err(|error| error.to_string())?;
                    attempt.discard_attempt()
                })();
                if let Err(reason) = &cleanup {
                    self.rejected_native_worlds
                        .retain(None, rejected, reason.clone());
                }
                warn!("Cannot install direct native map: {error}; cleanup={cleanup:?}");
                return None;
            }
        };
        #[cfg(not(feature = "game_client"))]
        let pending_audio = native_candidate.install_visuals(&mut self.render_pipeline);
        self.commit_native_world_epoch(epoch);
        if let Err(error) = pending_audio.admit_to_live(
            super::native_audio_effects::NativeAudioService::receiving(&mut self.subsystem_manager)
                .as_mut(),
        ) {
            // This existing direct loader is non-atomic: the world is already
            // installed. Surface a terminal admission failure; do not claim a
            // successful map result or discard its concrete diagnostic.
            error!("Cannot complete direct native map audio admission: {error}");
            return None;
        }
        self.invalidate_presentation_terrain_cache();
        if loaded != map_name {
            warn!(
                "Failed to load requested map '{}'; loaded fallback '{}'",
                map_name, loaded
            );
        }
        self.host_match_map_name = Some(loaded.clone());
        self.host_stamp_sim_timing_residuals();
        Some(loaded)
    }

    pub(super) fn host_center_camera_and_request_focus(
        &mut self,
        world_pos: glam::Vec3,
    ) -> glam::Vec3 {
        self.host_player_look_at(world_pos);
        if matches!(self.current_state, GameState::InGame | GameState::Paused) {
            self.update_mouse_world_position();
            self.sync_context_mouse_cursor();
        }
        self.game_logic.session_view.target
    }

    /// Wave 577: host start-new-game residual with faction team (optional skirmish AI).
    #[inline]
    pub(super) fn host_start_new_game_with_faction(
        &mut self,
        mode: crate::game_logic::GameMode,
        faction_team: crate::game_logic::Team,
        setup_skirmish_ai: bool,
    ) -> Result<(), String> {
        self.host_start_new_game_with_faction_in_session(
            mode,
            faction_team,
            setup_skirmish_ai,
            false,
            false,
        )
    }

    pub(super) fn host_start_new_game_with_faction_in_session(
        &mut self,
        mode: crate::game_logic::GameMode,
        faction_team: crate::game_logic::Team,
        setup_skirmish_ai: bool,
        is_campaign: bool,
        is_challenge: bool,
    ) -> Result<(), String> {
        // Wave 577/871/921/933: start_new_game via session-control authority.
        // Clear prior match residuals; stamp mode/team immediately for peels.
        self.host_clear_match_residuals();
        let player_id = self.current_player_id;
        let op = crate::game_logic::SessionControlOp::StartNewGameInCampaignSession {
            mode,
            player_id,
            faction_team,
            setup_skirmish_ai,
            player_template: None,
            is_campaign,
            is_challenge,
        };
        if !self.with_native_camera_input_effects(|world, effects, _| {
            world.apply_session_control_op_with_effects(op, effects)
        })? {
            return Err("Faction session startup was rejected".into());
        }
        self.host_match_game_mode = Some(mode);
        self.host_match_local_team = Some(faction_team);
        self.host_match_local_player_id = Some(self.current_player_id);
        self.host_stamp_sim_timing_residuals();
        Ok(())
    }

    /// Start a Campaign/Challenge session from its exact C++ PlayerTemplate.
    ///
    /// This intentionally has a separate authority payload from the legacy
    /// Team-only helper above: no-template skirmish/runtime callers therefore
    /// cannot inherit a stale selected General.
    #[inline]
    pub(super) fn host_start_new_game_with_player_template(
        &mut self,
        mode: crate::game_logic::GameMode,
        faction_team: crate::game_logic::Team,
        player_template: crate::game_logic::PlayerTemplateIdentity,
        is_challenge: bool,
    ) -> Result<bool, String> {
        self.host_clear_match_residuals();
        let player_id = self.current_player_id;
        let op = crate::game_logic::SessionControlOp::StartNewGameInCampaignSession {
            mode,
            player_id,
            player_template: Some(player_template),
            faction_team,
            setup_skirmish_ai: false,
            is_campaign: true,
            is_challenge,
        };
        let accepted = self.with_native_camera_input_effects(|world, effects, _| {
            world.apply_session_control_op_with_effects(op, effects)
        })?;
        if !accepted || self
            .game_logic
            .player_template_identity(player_id)
            .is_none()
        {
            // The identity was generation/index validated before this call,
            // but the Common store is still checked at the GameLogic boundary.
            // Do not let a late invalidation proceed into map load as a generic
            // base-faction match.
            log::error!(
                "Rejecting host Campaign/Challenge start: PlayerTemplate binding for player {} did not survive session reset",
                player_id
            );
            return Ok(false);
        }
        self.host_match_game_mode = Some(mode);
        self.host_match_local_team = Some(faction_team);
        self.host_match_local_player_id = Some(self.current_player_id);
        self.host_stamp_sim_timing_residuals();
        Ok(true)
    }

    /// Input may flush commands before the next fixed step. Lend the same
    /// actual UI here so construction callbacks retain their original phase.
    pub(super) fn host_apply_command_pipeline_op(
        &mut self,
        op: crate::game_logic::CommandPipelineOp,
    ) -> bool {
        #[cfg(feature = "game_client")]
        let receiving_callback_observation = self.receiving_control_bar_callback_observation();
        #[cfg(feature = "game_client")]
        let window_manager_owner = self.game_client.window_manager_owner();
        #[cfg(feature = "game_client")]
        let mut script_window_messages = Vec::new();
        #[cfg(feature = "game_client")]
        let (frame, snow, presence, command_hints, script_window_effects, script_window_stream, script_game_text) =
            self.game_client
                .split_frame_snow_drawable_script_ui_and_hints(&mut script_window_messages);
        #[cfg(feature = "game_client")]
        let cinematic_window = &self.window;
        #[cfg(feature = "game_client")]
        let mut cinematic_cursor = |visible| cinematic_window.set_cursor_visible(visible);
        #[cfg(feature = "game_client")]
        let cinematic_input = super::mouse::CinematicInputLoan {
            local_player: self.current_player_id,
            modes: &mut self.look_at_modes,
            selected: &mut self.selected_objects,
            selected_receipt: &mut self.host_match_selected_ids,
            presentation: &mut self.last_presentation_frame,
            rotating: &mut self.is_mmb_rotating,
            rotate_anchor: &mut self.mmb_anchor,
            scrolling: &mut self.is_rmb_scrolling,
            scroll_anchor: &mut self.rmb_scroll_anchor,
            held: [
                &mut self.camera_rotate_left_held,
                &mut self.camera_rotate_right_held,
                &mut self.camera_zoom_in_held,
                &mut self.camera_zoom_out_held,
            ],
            waypoint: &mut self.sticky_waypoint_mode,
            dragging: &mut self.is_dragging,
            selection_start: &mut self.selection_start,
            selection_screen: &mut self.selection_start_screen,
            cursor_visible: &mut cinematic_cursor,
        };
        #[cfg(feature = "game_client")]
        let mut ui = super::control_bar_viewport::NativeScriptUi::new(
            snow,
            &mut self.control_bar,
            window_manager_owner,
        )
        .with_cinematic_input(cinematic_input)
        .with_game_text(script_game_text)
        .with_window_effects(
            {
                let mut effects = script_window_effects;
                effects.admit_control_bar_callback_observation(receiving_callback_observation);
                effects
            },
            script_window_stream,
        )
        .with_command_hints(command_hints, frame.frame())
        .with_menu_audio_receipts(&self.menu_audio);
        let mut audio =
            super::native_audio_effects::NativeAudioService::receiving(&mut self.subsystem_manager);
        #[cfg(feature = "game_client")]
        let (poses, terrain) = self
            .render_pipeline
            .borrow_native_installed_poses_and_terrain();
        #[cfg(feature = "game_client")]
        let policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        #[cfg(feature = "game_client")]
        let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
        #[cfg(feature = "game_client")]
        let mut view = super::native_view_effects::NativeRendererViewEffects::new(
            poses,
            &mut self.graphics_system,
            presence,
            self.host_direct_visual_world_epoch,
            self.current_player_id,
            policy,
            &mut retirement,
        );
        #[cfg(feature = "game_client")]
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(self.application_assets.as_ref()),
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: audio.as_mut().map(|service| service.receiver()),
            terrain: terrain
                .map(|terrain| terrain as &mut dyn crate::game_logic::NativeTerrainEffects),
            ui: Some(&mut ui),
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: Some(&mut view),
        };
        #[cfg(not(feature = "game_client"))]
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(self.application_assets.as_ref()),
            audio: audio.as_mut().map(|service| service.receiver()),
            ..Default::default()
        };
        self.game_logic
            .apply_command_pipeline_op_with_effects(op, &mut effects)
    }

    /// Legacy/test-only explicit command drain with Command SFX feedback.
    ///
    /// Real user input must use [`Self::host_admit_user_command`] instead:
    /// C++ admits translated commands at input time but executes them only in
    /// the logic-frame command phase. Keep this drain for tests and runtime
    /// harnesses that intentionally exercise the pre-cutover synchronous path.
    pub(super) fn host_process_commands_with_command_sound(&mut self) {
        // Wave 576/870/914/915/918/932: process + Command SFX via command-pipeline authority.
        // Empty queue skips process dual-write and Command SFX (no has_pending dual-read).
        if !self
            .host_apply_command_pipeline_op(crate::game_logic::CommandPipelineOp::ProcessIfNeeded)
        {
            return;
        }
        self.play_sound_effect(SoundType::Command);
        // Skip mid-command stamp when presentation freeze owns clocks.
        if self.last_presentation_frame.is_none() {
            self.host_stamp_sim_timing_residuals();
        }
    }

    /// Wave 584: host queue-command residual (no immediate process flush).
    #[inline]
    pub(super) fn host_queue_command(&mut self, command: crate::command_system::GameCommand) {
        if let Some(session) = self.live_multiplayer.as_ref() {
            if let Err(err) = session.send_game_command(&command) {
                warn!("Failed to broadcast live multiplayer command: {err}");
            }
            return;
        }
        // Wave 584/872/874/916/932: host queue residual via command-pipeline authority.
        // Queue-only path does not stamp sim timing — process/tick residuals own clocks.
        let _ = self
            .game_logic
            .apply_command_pipeline_op(crate::game_logic::CommandPipelineOp::Queue { command });
    }

    /// C++ input-translation voice feedback (`pickAndPlayUnitVoiceResponse`).
    /// It observes the receiving UI selection while the local input is
    /// translated, never the deferred authoritative command-phase execution.
    /// Replay/network/AI execution does not pass through this admission seam.

    fn host_play_input_command_voice(&mut self, command: &crate::command_system::GameCommand) {
        use crate::command_system::CommandType;
        if command.player_id != self.local_player_id_for_ui() {
            return;
        }
        let selected = self.ui_selected_ids(command.player_id);
        if selected.is_empty() {
            return;
        }
        match &command.command_type {
            CommandType::MoveTo { .. } | CommandType::AttackMoveTo { .. } => {
                self.game_logic
                    .queue_input_move_voice(&selected, false, None, false);
            }
            CommandType::DoSalvage { .. } => {
                self.game_logic
                    .queue_input_move_voice(&selected, false, None, true);
            }
            CommandType::ForceMoveTo { destination } => {
                self.game_logic.queue_input_move_voice(
                    &selected,
                    false,
                    Some(*destination),
                    false,
                );
            }
            CommandType::AddWaypoint { .. } => {
                self.game_logic
                    .queue_input_move_voice(&selected, true, None, false);
            }
            CommandType::GetRepaired { .. } | CommandType::GetHealed { .. } => {
                self.game_logic
                    .queue_input_move_voice(&selected, false, None, false);
            }
            CommandType::AttackObject { target_id } => {
                self.game_logic
                    .queue_input_attack_object_voice(&selected, *target_id, false);
            }
            CommandType::ForceAttackObject { target_id } => {
                self.game_logic
                    .queue_input_attack_object_voice(&selected, *target_id, true);
            }
            CommandType::ForceAttackGround { .. } => {
                self.game_logic
                    .queue_input_force_attack_ground_voice(&selected);
            }
            CommandType::Guard { .. } => {
                self.game_logic.queue_input_guard_voice(&selected);
            }
            _ => {}
        }
    }

    /// Admit one real user command without executing it.
    ///
    /// This is the input-time-safe half of the C++ seam: validation, cursor or
    /// target arming, UI selection mirroring, feedback, and single-use greying
    /// may happen synchronously at the callsite, while authoritative command
    /// execution waits for the logic-frame command phase.
    #[inline]
    pub(super) fn host_admit_user_command(&mut self, command: crate::command_system::GameCommand) {
        self.admit_order(command, self.modern_shift_order());
    }

    fn admit_order(&mut self, command: crate::command_system::GameCommand, append: bool) {
        self.host_play_input_command_voice(&command);
        if let Some(command) = self.plan_user_order(command, append) {
            self.queue_ground_order(command);
        }
    }

    /// Legacy/test-only: queue a GameCommand then flush with Command SFX.
    #[inline]
    pub(super) fn host_queue_and_process_command(
        &mut self,
        command: crate::command_system::GameCommand,
    ) {
        // Legacy synchronous residual retained for tests/runtime harnesses.
        self.host_queue_command(command);
        self.host_process_commands_with_command_sound();
    }

    /// Legacy/test-only: queue + process without Command SFX.
    /// Real user input belongs on [`Self::host_admit_user_command`].
    #[inline]
    pub(super) fn host_queue_and_process_command_silent(
        &mut self,
        command: crate::command_system::GameCommand,
    ) {
        // Wave 576/578/871/914/918/922/932: silent queue+process via command-pipeline authority.
        // Skip mid-command stamp when presentation freeze owns clocks.
        let processed = self.host_apply_command_pipeline_op(
            crate::game_logic::CommandPipelineOp::QueueAndProcess { command },
        );
        if processed && self.last_presentation_frame.is_none() {
            self.host_stamp_sim_timing_residuals();
        }
    }

    /// Effective C++ `InGameUI::m_inputEnabled`. Main keeps a script-side
    /// mirror plus the receiving client subsystem; either one being false must
    /// close gameplay input routing.
    pub(super) fn host_effective_input_enabled(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            self.game_logic.script_input_enabled()
                && self
                    .game_client
                    .in_game_ui_subsystem()
                    .map(|ui| ui.get_input_enabled())
                    .unwrap_or(true)
        }
        #[cfg(not(feature = "game_client"))]
        {
            self.game_logic.script_input_enabled()
        }
    }

    /// Clear Main-owned latched input modes on the enabled→disabled edge.
    /// This is the host half of C++ InGameUI::setInputEnabled; unlike script
    /// cinematic DisableInput it must not deselect the player's units.
    fn host_clear_modes_for_input_disable(&mut self) {
        self.meta_force_attack_held = false;
        self.meta_force_move_held = false;
        self.sticky_waypoint_mode = false;
        self.camera_rotate_left_held = false;
        self.camera_rotate_right_held = false;
        self.camera_zoom_in_held = false;
        self.camera_zoom_out_held = false;

        self.is_dragging = false;
        self.selection_start = None;
        self.selection_start_screen = None;
        self.left_click_release_behavior = LeftMouseReleaseBehavior::Selection;
        self.lmb_context_started_physically = false;

        // Disabled input must not leave scroll/rotate gestures latched when
        // their button release is swallowed by the gameplay-input gate.
        self.stop_rmb_lookat_scroll();
        self.rmb_scroll_started_physically = false;
        self.is_mmb_rotating = false;
        self.mmb_anchor = None;
    }

    /// Set both Rust mirrors of the single C++ InGameUI input bit.
    pub(super) fn host_set_input_enabled(&mut self, enabled: bool) {
        let was_enabled = self.host_effective_input_enabled();
        self.game_logic.set_script_input_enabled(enabled);
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            ui.set_input_enabled(enabled);
        }
        if was_enabled && !enabled {
            self.host_clear_modes_for_input_disable();
        }
    }

    /// C++ GameLogic::setGamePaused input/mouse memory. Only a pause edge
    /// captures memory; repeated unpause calls must not overwrite or resurrect
    /// input that was disabled before the first pause.
    fn host_apply_pause_input_transition(&mut self, paused: bool) {
        if paused {
            self.pause_input_enabled_memory = self.host_effective_input_enabled();
            #[cfg(feature = "game_client")]
            {
                self.pause_mouse_visible_memory = self
                    .game_client
                    .input_mouse()
                    .map(|mouse| mouse.get_visibility())
                    .unwrap_or(true);
                if let Some(mouse) = self.game_client.input_mouse_mut() {
                    mouse.set_visibility(true);
                    mouse.set_cursor(game_client::input::MouseCursor::Arrow);
                }
            }
            if self.pause_input_enabled_memory {
                self.host_set_input_enabled(false);
            }
            return;
        }

        #[cfg(feature = "game_client")]
        if let Some(mouse) = self.game_client.input_mouse_mut() {
            mouse.set_visibility(self.pause_mouse_visible_memory);
        }
        if self.pause_input_enabled_memory {
            self.host_set_input_enabled(true);
        }
    }


    pub(super) fn host_set_paused(&mut self, paused: bool) {
        self.host_set_paused_with_music(paused, true);
    }

    pub(super) fn host_set_paused_with_music(&mut self, paused: bool, pause_music: bool) {
        // Wave 575/601/867/892/913/933: pause residual via session-control authority.
        // Engine.game_paused and GameLogic.is_paused must stay one flag like C++
        // GameEngine.cpp:749. The residual skip only avoids rewriting the host
        // latch; the session-control op must still land or a leftover quit/load
        // pause pins logic_frame at 0 while status reports paused=false.
        let pause_edge = self.game_paused != paused;
        if pause_edge {
            self.game_paused = paused;
        }
        self.host_game_logic_mut()
            .apply_session_control_op(crate::game_logic::SessionControlOp::SetPaused {
                paused,
                pause_music,
            })
            .expect("pause session operation cannot fail");
        if pause_edge {
            self.host_apply_pause_input_transition(paused);
        }

        // Compose freeze residual without dual-read when presentation freeze owns
        // script time (InGame). Boot path still probes live is_time_frozen once.
        let script_frozen = if let Some(pres) = self.last_presentation_frame.as_ref() {
            pres.time_frozen_for_simulation
        } else {
            // Wave 902: fail-closed boot residual (no is_time_frozen dual-read).
            false
        };
        self.host_match_time_frozen = Some(script_frozen || paused);
    }

    pub(super) fn boot_local_player_id_from_host(&self) -> u32 {
        // Wave 574/892/897: prefer stamped host_match_local_player_id before host residual.
        if let Some(id) = self.host_match_local_player_id {
            return id;
        }
        // Wave 897: host current_player_id residual (no player_exists/min_player dual-read).
        self.current_player_id
    }

    /// Local/human player id for UI command issue. Prefers presentation freeze.
    /// Wave 574: boot path via `boot_local_player_id_from_host`.
    /// Wave 607: via `host_local_player_id_for_ui`.
    pub(super) fn local_player_id_for_ui(&self) -> u32 {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_local_player_id_for_ui()
    }

    /// Local/human player id for UI command issue. Prefers presentation freeze.
    /// Wave 574: boot path via `boot_local_player_id_from_host`.
    pub(super) fn host_local_player_id_for_ui(&self) -> u32 {
        // Wave 607: host UI residual helper.
        // Wave 240/555: presentation freeze owns local player residual when installed.
        if self.last_presentation_frame.is_some() {
            return self
                .presentation_or_boot_local_player_id()
                .unwrap_or(self.current_player_id);
        }
        // Wave 574: boot residual via shared host probe helper.
        self.boot_local_player_id_from_host()
    }

    /// Local team for UI. Prefers presentation freeze.
    /// Wave 607: via `host_local_team_for_ui`.
    pub(super) fn local_team_for_ui(&self) -> crate::game_logic::Team {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_local_team_for_ui()
    }

    /// Local team for UI. Prefers presentation freeze.
    pub(super) fn host_local_team_for_ui(&self) -> crate::game_logic::Team {
        // Wave 607: host UI residual helper.
        // Wave 240/555: via presentation_or_boot_local_team helper.
        self.presentation_or_boot_local_team()
    }

    /// Wave 573: boot residual player roster probe (no presentation freeze).
    /// Shared by `ui_player_info` and `presentation_or_boot_diplomacy_players`.
    pub(super) fn boot_player_info_from_host(
        &self,
        player_id: u32,
    ) -> Option<crate::presentation_frame::PresentationPlayerInfo> {
        // Wave 573/897: prefer stamped diplomacy residual / presentation freeze.
        if let Some(players) = self.host_match_diplomacy_players.as_ref() {
            return players.iter().find(|p| p.id == player_id).cloned();
        }
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return pres.players.iter().find(|p| p.id == player_id).cloned();
        }
        // Wave 897: fail-closed boot default (no dual-read).
        let _ = player_id;
        None
    }

    pub(super) fn ui_player_info(
        &self,
        player_id: u32,
    ) -> Option<crate::presentation_frame::PresentationPlayerInfo> {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_ui_player_info(player_id)
    }

    /// Wave 234/549: player roster probe prefers presentation freeze.
    /// When freeze is installed, missing player_info fails closed (no host
    /// player_* dual-read mid-frame). Boot residual without freeze unchanged.
    /// Wave 573: boot path via `boot_player_info_from_host`.
    pub(super) fn host_ui_player_info(
        &self,
        player_id: u32,
    ) -> Option<crate::presentation_frame::PresentationPlayerInfo> {
        // Wave 607/846: host UI residual helper.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            // Wave 549: presentation freeze owns player roster residual — even if miss.
            return frame.player_info(player_id).cloned();
        }
        if let Some(players) = self.host_match_diplomacy_players.as_ref() {
            return players.iter().find(|p| p.id == player_id).cloned();
        }
        // Wave 573: boot residual via shared host probe helper.
        self.boot_player_info_from_host(player_id)
    }

    #[inline]
    /// Wave 607: via `host_ui_player_team`.
    pub(super) fn ui_player_team(&self, player_id: u32) -> Option<crate::game_logic::Team> {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_ui_player_team(player_id)
    }

    #[inline]
    pub(super) fn host_ui_player_team(&self, player_id: u32) -> Option<crate::game_logic::Team> {
        // Wave 607: host UI residual helper.
        self.ui_player_info(player_id).map(|p| p.team)
    }

    #[inline]
    /// Wave 607: via `host_ui_player_name`.
    pub(super) fn ui_player_name(&self, player_id: u32) -> Option<String> {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_ui_player_name(player_id)
    }

    #[inline]
    pub(super) fn host_ui_player_name(&self, player_id: u32) -> Option<String> {
        // Wave 607: host UI residual helper.
        self.ui_player_info(player_id).map(|p| p.name)
    }

    #[inline]
    /// Wave 575: local team name via presentation_or_boot_local_team (freeze prefer).
    /// Wave 607: via `host_ui_local_player_team_name`.
    pub(super) fn ui_local_player_team_name(&self) -> Option<String> {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_ui_local_player_team_name()
    }

    #[inline]
    /// Wave 575: local team name via presentation_or_boot_local_team (freeze prefer).
    pub(super) fn host_ui_local_player_team_name(&self) -> Option<String> {
        // Wave 607: host UI residual helper.
        // Wave 575: prefer presentation-or-boot local team residual.
        Some(
            self.presentation_or_boot_local_team()
                .get_name()
                .to_string(),
        )
    }

    /// Native wheel, HAG easing and reset observe this session's current script
    /// default, including actions admitted after the last presentation frame.
    pub(super) fn ui_script_default_camera_max_height(&self) -> f32 {
        self.host_ui_script_default_camera_max_height()
    }

    pub(super) fn host_ui_script_default_camera_max_height(&self) -> f32 {
        // Wave 607: native operation adapter; completed frames remain UI outputs.
        self.game_logic.script_default_camera_max_height()
    }

    pub(super) fn ui_script_default_camera_pitch(&self) -> f32 {
        self.host_ui_script_default_camera_pitch()
    }

    pub(super) fn host_ui_script_default_camera_pitch(&self) -> f32 {
        // Wave 609: native reset observes the receiving session's current default.
        self.game_logic.script_default_camera_pitch()
    }

    /// Wave 609: via `host_ui_selection_seed_id`.
    pub(super) fn ui_selection_seed_id(&self) -> Option<crate::game_logic::ObjectId> {
        // Wave 609: thin wrapper — UI/presentation residual via host helper.
        self.host_ui_selection_seed_id()
    }

    pub(super) fn host_ui_selection_seed_id(&self) -> Option<crate::game_logic::ObjectId> {
        // Wave 609/850: host UI/presentation residual helper.
        // Wave 215/544: when a presentation freeze is installed, empty selection
        // seed fails closed (no host player_selected_objects dual-read mid-frame).
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            if let Some(id) = frame.selected.first().copied() {
                return Some(id);
            }
            if let Some(id) = frame.selection_ids_for_consumers().first().copied() {
                return Some(id);
            }
            // Wave 544: presentation freeze owns selection seed residual — even if empty.
            return None;
        }
        if let Some(id) = self.selected_objects.first().copied() {
            return Some(id);
        }
        // Wave 850/905: host-stamped selection residual before fail-closed boot.
        if let Some(ids) = self.host_match_selected_ids.as_ref() {
            return ids.first().copied();
        }
        None
    }

    /// Wave 234: local science purchase points prefer presentation freeze.
    /// Wave 610: via `host_ui_local_science_purchase_points`.
    pub(super) fn ui_local_science_purchase_points(&self) -> i32 {
        // Wave 610: thin wrapper — residual via host helper.
        self.host_ui_local_science_purchase_points()
    }

    /// Wave 234: local science purchase points prefer presentation freeze.
    pub(super) fn host_ui_local_science_purchase_points(&self) -> i32 {
        // Wave 610/868: host residual helper.
        // Presentation freeze first, then host-stamped residual, then boot probe.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            return frame.local_science_purchase_points();
        }
        if let Some(v) = self.host_match_local_science_purchase_points {
            return v;
        }
        // Wave 905: fail-closed boot default (no player_science dual-read).
        0
    }

    /// Wave 238: local economy prefers presentation freeze.
    /// Wave 609: via `host_ui_local_economy`.
    pub(super) fn ui_local_economy(
        &self,
    ) -> (
        i32, /*money*/
        i32, /*power*/
        i32, /*max_power*/
    ) {
        // Wave 609: thin wrapper — UI/presentation residual via host helper.
        self.host_ui_local_economy()
    }

    /// Wave 238: local economy prefers presentation freeze.
    pub(super) fn host_ui_local_economy(
        &self,
    ) -> (
        i32, /*money*/
        i32, /*power*/
        i32, /*max_power*/
    ) {
        // Wave 609: host UI/presentation residual helper.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            let money = frame.local_supplies as i32;
            let power = frame.local_power;
            let max_power = frame.local_power_produced.max(0);
            return (money, power, max_power);
        }
        // Wave 905: fail-closed boot default (no player_economy dual-read).
        (0, 0, 0)
    }

    #[inline]
    pub(super) fn ui_object_alive(&self, id: crate::game_logic::ObjectId) -> bool {
        // Presentation-only identity for InGame UI residual.
        self.presentation_ro(id)
            .is_some_and(|o| !o.destroyed && o.health_current > 0.0)
    }

    #[inline]
    pub(super) fn ui_object_is_dozer(&self, id: crate::game_logic::ObjectId) -> bool {
        // Presentation-only identity for InGame UI residual. Shares the
        // construct-builder predicate with the placement builder pick;
        // sold/disabled fail closed like alive_construct_builder_ids.
        self.presentation_ro(id).is_some_and(|o| {
            !o.destroyed
                && !o.sold
                && !o.disabled
                && o.health_current > 0.0
                && object_is_construct_builder(o)
        })
    }

    #[inline]
    pub(super) fn ui_object_can_produce(&self, id: crate::game_logic::ObjectId) -> bool {
        // Wave 215: presentation-only (no live GameLogic dual-read residual).
        self.presentation_ro(id).is_some_and(|o| {
            o.can_produce && !o.destroyed && !o.under_construction && o.health_current > 0.0
        })
    }

    #[inline]
    pub(super) fn ui_object_under_construction(&self, id: crate::game_logic::ObjectId) -> bool {
        // Wave 215: presentation-only (no live GameLogic dual-read residual).
        self.presentation_ro(id)
            .is_some_and(|o| o.under_construction && !o.destroyed && o.health_current > 0.0)
    }

    #[inline]
    pub(super) fn ui_special_power_ready(&self, id: crate::game_logic::ObjectId) -> bool {
        // Wave 215: presentation-only (no live GameLogic dual-read residual).
        self.presentation_ro(id).is_some_and(|o| {
            o.special_power_ready && !o.destroyed && o.health_current > 0.0 && !o.under_construction
        })
    }

    /// Presentation special-power type residual when ready.
    #[inline]
    pub(super) fn ui_special_power_type_if_ready(
        &self,
        id: crate::game_logic::ObjectId,
    ) -> Option<crate::command_system::SpecialPowerType> {
        // Presentation-only identity for InGame UI residual.
        let o = self.presentation_ro(id)?;
        if o.destroyed || o.health_current <= 0.0 {
            return None;
        }
        o.special_power_ready_template_name
            .as_deref()
            .and_then(crate::command_system::special_power_type_from_template_name)
    }

    /// Wave 610: via `host_ui_selected_ids`.
    pub(super) fn ui_selected_ids(&self, player_id: u32) -> Vec<crate::game_logic::ObjectId> {
        // Wave 610: thin wrapper — residual via host helper.
        self.host_ui_selected_ids(player_id)
    }

    pub(super) fn host_ui_selected_ids(&self, player_id: u32) -> Vec<crate::game_logic::ObjectId> {
        // Wave 610: host residual helper.
        // Wave 215: presentation freeze owns InGame selection residual (fail-closed)
        // even if empty). No GameLogic get_player / player_selected_objects dual-read.
        let _ = player_id;
        crate::game_logic::host_ui_selected_ids_from_residuals(
            self.last_presentation_frame.as_deref(),
            &self.selected_objects,
            self.host_match_selected_ids.as_deref(),
        )
    }

    pub(super) fn place_structure_from_ui(&mut self, template_name: &str, location: glam::Vec3) {
        self.confirm_structure_placement(template_name, location, None);
    }

    pub(super) fn confirm_structure_placement(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        line_end: Option<glam::Vec3>,
    ) -> bool {
        self.confirm_build_order(template_name, location, line_end, false)
    }

    pub(super) fn confirm_build_order(
        &mut self, template_name: &str, location: glam::Vec3,
        line_end: Option<glam::Vec3>, from_layout: bool,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::LBC_OK;

        let template = resolve_ui_structure_template_name(template_name);
        if template.is_empty()
            || !location.x.is_finite()
            || !location.z.is_finite()
            || line_end.is_some_and(|end| !end.is_finite())
        {
            return false;
        }

        // Prefer presentation local player/team freeze; selected from engine selection residual.
        let player_id = self.local_player_id_for_ui();
        let team = self.local_team_for_ui();

        // Wave 219: selection via presentation-first ui_selected_ids.
        let mut selected = self.ui_selected_ids(player_id);
        // C++ PlaceEventTranslator.cpp:160-164 — the confirm builds with the
        // armed pending place source; it never re-picks a different builder.
        // Wave 924: structure place builder threads the armed source.
        let armed_source = self
            .pending_structure_placement
            .as_ref()
            .and_then(|pending| pending.source);
        let orientation = self.pending_structure_placement.as_ref().map_or_else(
            || self.game_logic.placement_preview_facts(&template).0,
            |pending| pending.facing,
        );
        if let Some(source) = armed_source {
            // Thread the armed source like the sneak-attack branch below.
            selected = vec![source];
        } else {
            let is_dozer = |id: crate::game_logic::ObjectId| self.ui_object_is_dozer(id);
            let dozers: Vec<_> = selected
                .iter()
                .copied()
                .filter(|&id| is_dozer(id))
                .collect();

            if !dozers.is_empty() {
                selected = dozers;
            }
            // C++ residual: if no builder in selection, auto-pick nearest friendly dozer/worker.
            if selected.is_empty() || !selected.iter().any(|&id| is_dozer(id)) {
                if let Some(auto) = self.find_nearest_friendly_dozer(player_id, location) {
                    selected = vec![auto];
                    self.host_set_selection(player_id, selected.clone());
                }
            }
        }

        if selected.is_empty() {
            // C++ PlaceEventTranslator.cpp:70-77 — a missing builder cancels the
            // whole placement; it is never silently re-armed for another try.
            log::info!("PlaceStructureAt {template_name} canceled — no construct builder");
            self.runtime_host_last_gameplay_cmd = "construct_fail_no_dozer".into();
            self.cancel_structure_placement_from_ui();
            return false;
        }

        let builder_id = selected.first().copied();
        // PlaceEventTranslator asks CanMake before location legality. Resolve
        // it from the receiving producer, including the exact transient
        // ProductionUpdate button installed by SPECIAL_POWER_CONSTRUCT.
        let cmt = builder_id.map(|id| self.game_logic.can_make_unit_for_place(id, &template));
        if let Some(cmt) =
            cmt.filter(|cmt| *cmt != game_engine::common::system::build_assistant::CanMakeType::Ok)
        {
            if self.report_placement_can_make_failure(cmt) {
                return false;
            }
            self.cancel_structure_placement_from_ui();
            return false;
        }

        // C++ confirms canMakeUnit before isLocationLegalToBuild.
        // The player can turn the footprint without moving the cursor. Recheck
        // the released orientation even if a preview was cached this frame.
        let lbc = self.with_native_camera_input_effects(|logic, effects, _| {
            use crate::game_logic::host_production_buildable_command_residual::{
                LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
            };
            logic.legal_build_code_at_angle_for_builder_ex_with_effects(
                team, location, &template, orientation, builder_id,
                LOCAL_LEGAL_IGNORE_STEALTHED | LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK,
                effects,
            )
        });

        if lbc != LBC_OK {
            if self.pending_structure_placement.is_none() {
                self.arm_structure_placement(template_name, builder_id);
            } else {
                self.clear_structure_placement_anchor();
            }
            // C++ InGameUI::displayCantBuildMessage resolves the chosen label.
            let (cpp_key, _) = placement_error(lbc);
            let (msg, _) = self.receiving_game_text(cpp_key);
            self.host_push_info_message(&msg);
            if let Some(id) = builder_id {
                play_host_illegal_place_feedback(self, id);
            }

            return false;
        }

        if let Some(source_id) = builder_id {
            if let Some(pending) = self
                .game_logic
                .pending_special_power_construction_for_template(source_id, &template)
            {
                let Some(power_type) = crate::command_system::special_power_type_from_template_name(
                    &pending.special_power_name,
                ) else {
                    self.host_reject_control_bar_request(
                        "admitted special-power construction lost its power mapping",
                    );
                    self.cancel_structure_placement_from_ui();
                    return false;
                };
                self.host_admit_user_command(crate::command_system::GameCommand {
                    command_type: crate::command_system::CommandType::DoSpecialPowerWithMetadata {
                        power_type,
                        special_power_name: pending.special_power_name,
                        command_button_name: pending.command_button_name,
                        options_bits: pending.options_bits,
                        source_object_id: source_id.0,
                        target: crate::command_system::PowerTarget::LocationFacing {
                            pos: location,
                            angle: orientation,
                        },
                    },
                    player_id,
                    command_id: 0,
                    timestamp: crate::platform::wall_time_now(),
                    selected_units: selected.clone(),
                    modifier_keys: crate::command_system::ModifierKeys::default(),
                });
                self.cancel_structure_placement_from_ui();
                return true;
            }
        }

        let previous_site = self.pending_structure_placement.as_ref().and_then(|p| p.grid_sites[0]);
        self.cancel_structure_placement_from_ui();
        if let Some(builder_id) = builder_id.filter(|id| Some(*id) != armed_source) {
            self.game_logic.clear_special_power_construction(builder_id);
        }
        // C++ InGameUI.cpp:2981 protects the next alternate-mouse blank LMB.
        self.host_set_prevent_left_click_deselection(true);
        self.play_sound_effect(SoundType::Command);

        // Keep the same builder and facing for consecutive Shift placements.
        if !from_layout && self.modern_shift_order() && line_end.is_none() {
            self.arm_structure_placement(template_name, builder_id);
            self.apply_structure_placement_angle(orientation);
            if !self.is_wall_structure_template(template_name)
                && let Some(next) = self.pending_structure_placement.as_mut()
            {
                next.grid_sites = [Some(location), previous_site];
            }
        }
        let command_type = match line_end {
            Some(end) => crate::command_system::CommandType::DozerConstructLineFacing {
                template_name: template,
                start: location,
                end,
                orientation,
            },
            None => crate::command_system::CommandType::DozerConstruct {
                template_name: template,
                location,
                orientation,
            },
        };
        self.admit_order(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: selected,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        }, from_layout || self.modern_shift_order());
        true
    }

    /// C++ retains placement for failures that show a retry message.
    pub(super) fn report_placement_can_make_failure(
        &mut self,
        failure: game_engine::common::system::build_assistant::CanMakeType,
    ) -> bool {
        use game_engine::common::system::build_assistant::CanMakeType;
        if failure == CanMakeType::NoMoney {
            let player_id = self.local_player_id_for_ui();
            self.game_logic.try_eva_insufficient_funds(player_id);
        }
        if let Some(key) = failure.placement_failure_message() {
            let (message, _) = self.receiving_game_text(key);
            self.host_push_info_message(&message);
            true
        } else {
            false
        }
    }

    /// HDB targeting is armed from the frozen presentation frame.  The live
    /// executor repeats C++ ActionManager authority later; this preflight only
    /// prevents a stale control-bar click from manufacturing a cursor for a
    /// name-matched Hacker whose paired module is missing, paused, or cooling
    /// down.
    pub(super) fn host_control_bar_selection_has_ready_hacker_disable(
        &self,
        selected: &[crate::game_logic::ObjectId],
    ) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        selected.iter().any(|id| {
            frame.objects.iter().any(|object| {
                object.id == *id
                    && frame.is_owned_by_local(object)
                    && !object.destroyed
                    && !object.sold
                    && !object.disabled
                    && object.hacker_disable_building_capable
                    && object.hacker_disable_building_ready
            })
        })
    }

    pub(super) fn host_reject_control_bar_request(&mut self, reason: &str) {
        // C++ leftover-WND rejects are silent except CanMake `GUI:*` labels.
        debug!("Control Bar host request rejected: {reason}");
    }

    /// Cancel production queue head on selected producers residual (Delete key).
    pub(super) fn cancel_selected_production_queue_head(&mut self) -> bool {
        let player_id = self.current_player_id;
        // Wave 219: selection via presentation-first ui_selected_ids.
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            return false;
        }
        let mut any = false;
        for id in selected {
            if self.host_queue_cancel_production_head(id) {
                any = true;
            }
        }
        if any {
            self.play_sound_effect(SoundType::Command);
        }
        any
    }

    /// Cancel entire production queue on selected producers residual (Ctrl+Delete).
    pub(super) fn cancel_all_selected_production(&mut self) -> bool {
        let player_id = self.current_player_id;
        // Wave 219: selection via presentation-first ui_selected_ids.
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            return false;
        }
        let mut any = false;
        for id in selected {
            // Commands execute later, so snapshot the displayed queue length
            // before admission. Repeating positional index zero is intentional:
            // each executed command removes the then-current head, matching the
            // synchronous drain order without mutating the world at input time.
            let queue_len = if self.last_presentation_frame.is_none() {
                self.game_logic
                    .host_object(id)
                    .and_then(|object| object.building_data.as_ref())
                    .map(|building| building.production_queue.len())
                    .unwrap_or(0)
            } else {
                self.presentation_ro(id)
                    .map(|object| object.production_queue.len())
                    .unwrap_or(0)
            };
            for _ in 0..queue_len {
                if self.host_queue_cancel_production_head(id) {
                    any = true;
                }
            }
        }
        if any {
            self.play_sound_effect(SoundType::Command);
        }
        any
    }

    pub(super) fn cancel_unit_production_from_ui(
        &mut self,
        template_name: &str,
        production_id: u32,
        queue_index: usize,
    ) {
        let _ = template_name;
        let player_id = self.current_player_id;
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            return;
        }
        let producers: Vec<_> = selected
            .iter()
            .copied()
            .filter(|&id| self.ui_object_can_produce(id))
            .collect();
        let targets = if producers.is_empty() {
            selected
        } else {
            producers
        };
        // C++ ControlBarCommandProcessing.cpp:466-479 — cancel the clicked
        // slot productionID. Host ProductionItem aliases production_id as index.
        let cancel_index = if production_id != 0 {
            production_id as usize
        } else {
            queue_index
        };
        let mut any = false;
        // C++ ControlBarCommandProcessing.cpp:469-479 — one producer, one slot.
        if let Some(&id) = targets.first() {
            if self.host_queue_cancel_production_at_index(player_id, id, cancel_index) {
                any = true;
            }
        }
        if any {
            self.play_sound_effect(SoundType::Command);
        }
    }

    pub(super) fn cancel_upgrade_production_from_ui(
        &mut self,
        upgrade_name: &str,
        _production_id: u32,
        _queue_index: usize,
    ) {
        let player_id = self.current_player_id;
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            return;
        }
        let producers: Vec<_> = selected
            .iter()
            .copied()
            .filter(|&id| self.ui_object_can_produce(id))
            .collect();
        let targets = if producers.is_empty() {
            selected
        } else {
            producers
        };
        // C++ ControlBarCommandProcessing.cpp:592-601 — MSG_CANCEL_UPGRADE
        // by name on the single UI producer. Do not also cancel_at_index:
        // execute_cancel_upgrade already refunds and strips the queue entry.
        if let Some(&id) = targets.first() {
            self.host_admit_user_command(crate::command_system::GameCommand {
                command_type: crate::command_system::CommandType::CancelUpgrade {
                    upgrade_name: upgrade_name.to_string(),
                },
                player_id,
                command_id: 0,
                timestamp: crate::platform::wall_time_now(),
                selected_units: vec![id],
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
        }
    }

    pub(super) fn modern_production_enabled(&self) -> bool {
        self.modern_camera_enabled()
            && self.live_multiplayer.is_none()
            && matches!(
                self.game_logic.game_mode(),
                crate::game_logic::GameMode::SinglePlayer | crate::game_logic::GameMode::Skirmish
            )
    }

    pub(super) fn queue_unit_production_from_ui(&mut self, template_name: &str, quantity: u32) {
        if template_name.trim().is_empty() || quantity == 0 {
            return;
        }
        let player_id = self.local_player_id_for_ui();
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            log::debug!(
                "QueueUnitProduction ignored — no selection for '{}'",
                template_name
            );
            return;
        }
        // Prefer constructed producers in selection residual (presentation-first).
        let producers: Vec<_> = selected
            .iter()
            .copied()
            .filter(|&id| self.ui_object_can_produce(id))
            .collect();
        if self.modern_production_enabled() && producers.len() > 1 {
            let Some(frame) = self.last_presentation_frame.as_ref() else { return };
            let lanes = producers.iter().filter_map(|&id| {
                let producer = self.presentation_ro(id)?;
                if !frame.is_owned_by_local(producer) || producer.sold || producer.disabled {
                    return None;
                }
                // Multiple clicks during a planning pause share a frozen frame.
                // Include commands already admitted but not executed yet.
                let mut depth = producer.production_queue.len();
                for queued in &self.game_logic.command_queue {
                    if queued.player_id == player_id && queued.selected_units.contains(&id) {
                        use crate::command_system::CommandType;
                        match &queued.command_type {
                            CommandType::QueueUnitCreate { quantity, .. } => {
                                depth = depth.saturating_add(*quantity as usize);
                            }
                            CommandType::QueueUpgrade { .. } => depth = depth.saturating_add(1),
                            CommandType::CancelProductionAtIndex { .. } => depth = depth.saturating_sub(1),
                            _ => {}
                        }
                    }
                }
                Some((id, depth, producer.production_paused))
            });
            let batches = distribute_training(lanes, quantity);
            // QueueUnitCreate in retail replays has no factory ID. Bracket each
            // batch with the same silent selection messages a player can issue.
            // UI selection never changes and replay follows the same FIFO.
            if !batches.is_empty() {
                for (id, count) in batches {
                    self.host_admit_selection_command(player_id, vec![id], false);
                    self.admit_training(player_id, vec![id], template_name, count);
                }
                self.host_admit_selection_command(player_id, selected, false);
            }
            return;
        }
        let units = if producers.is_empty() { selected } else { producers };
        self.admit_training(player_id, units, template_name, quantity);
    }

    pub(super) fn admit_training(
        &mut self,
        player_id: u32,
        units: Vec<crate::game_logic::ObjectId>,
        template_name: &str,
        quantity: u32,
    ) {
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::QueueUnitCreate {
                template_name: template_name.to_string(),
                quantity,
            },
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: units,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }

    /// C++ ControlBar named command button residual (Upgrade/Cancel/Stop/…).

    pub(super) fn arm_pending_unit_ability(&mut self, ability: PendingUnitAbility) {
        if self.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
        }
        self.pending_map_command = Some(PendingMapCommand::UnitAbility(ability));
        self.arm_radius_cursor_for_pending("OFFENSIVE_SPECIALPOWER");
    }

    pub(super) fn issue_view_command_center_from_ui(&mut self) -> bool {
        if self.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
        }
        play_named_command_button_unit_specific_sound(self, "Command_ViewCommandCenter");
        self.with_native_camera_input_effects(|world, effects, _input| {
            execute_named_view_command_center(world, effects)
        })
    }

    pub(super) fn issue_named_command_from_ui(&mut self, command_name: &str) {
        let Some(command_type) = crate::command_system::command_type_from_button_name(command_name)
        else {
            log::debug!("IssueCommand unmapped: {command_name}");
            return;
        };
        if matches!(command_type, crate::command_system::CommandType::ViewCommandCenter) {
            self.issue_view_command_center_from_ui();
            return;
        }

        if self.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
        }
        // C++ ControlBarCommandProcessing.cpp:183-189 — every command-button
        // activation plays UnitSpecificSound with the local player index.
        play_named_command_button_unit_specific_sound(self, command_name);

        // C++ ControlBar: AttackMove toggles InGameUI::m_attackMoveToMode
        // (ControlBarCommandProcessing.cpp:608 -> CommandXlat.cpp:3178), and
        // clears after the map click (CommandXlat.cpp:3690, 3762).
        match command_type {
            crate::command_system::CommandType::AttackMoveTo { .. } => {
                self.toggle_attack_move_from_ui();
                return;
            }
            crate::command_system::CommandType::Guard { mode, .. } => {
                self.pending_map_command = Some(PendingMapCommand::Guard(mode));
                self.arm_radius_cursor_for_pending("GUARD_AREA");
                return;
            }
            crate::command_system::CommandType::SetRallyPoint { .. } => {
                self.pending_map_command = Some(PendingMapCommand::SetRallyPoint);
                self.arm_radius_cursor_for_pending("FRIENDLY_SPECIALPOWER");
                return;
            }
            crate::command_system::CommandType::CombatDrop { .. } => {
                self.pending_map_command = Some(PendingMapCommand::CombatDrop(
                    PendingCombatDropCommand::position_only(),
                ));
                self.arm_radius_cursor_for_pending("COMBATDROP");
                return;
            }
            crate::command_system::CommandType::DoSpecialPower { ref power_type, .. }
                if generals_sim::command::special_power_is_no_target(power_type) =>
            {
                // Leftover ActionManager::can_do_special_power / C++ CommandXlat
                // no-option MSG_DO_SPECIAL_POWER. CIA, CommunicationsDownload,
                // DetonateDirtyNuke, RemoteCharges detonate, BattlePlan*, Baikonur.
            }
            crate::command_system::CommandType::DoSpecialPower { power_type, .. } => {
                // Resolve SW type from selected ready structure residual.
                // Named buttons (SpySatellite, ParticleCannon, …) prefer their type.
                let player_id = self.current_player_id;
                // Wave 219: selection via presentation-first ui_selected_ids.
                let selected = self.ui_selected_ids(player_id);
                let requested = power_type.clone();
                let mut resolved = None;
                for id in &selected {
                    if let Some(object) = self.presentation_ro(*id) {
                        if object.destroyed || object.health_current <= 0.0 || object.under_construction {
                            continue;
                        }
                        if let Some((power, module)) = selected_module_for_button(
                            &requested, &object.special_power_module_states,
                        ) {
                            if module.ready && !module.in_use && !module.detonate_without_charges {
                                resolved = Some(power);
                                break;
                            }
                            continue;
                        }
                    }
                    if self.ui_special_power_ready(*id) {
                        if let Some(p) = self.ui_special_power_type_if_ready(*id) {
                            if let Some(parsed) =
                                exact_parsed_structure_power_for_button(&requested, p)
                            {
                                // Keep the exact parsed module identity.  The shared
                                // UI button family is presentation-only; execution
                                // must charge and fire the selected retail variant.
                                resolved = Some(parsed);
                                break;
                            }
                        }
                    }
                    // Live host special-power ready is boot residual only (no presentation UI residual).
                    // Wave 584: boot special-power ready residual via helper.
                    if self.last_presentation_frame.is_none()
                        && self.host_is_special_power_ready_for(*id, &requested)
                    {
                        resolved = Some(requested.clone());
                        break;
                    }
                }
                // Only the generic hotkey has no specific module identity.
                if resolved.is_none() && matches!(
                    command_name.trim().to_ascii_lowercase().replace('_', "").as_str(),
                    "commandspecialpower" | "commanddospecialpower" | "specialpower" | "dospecialpower"
                ) {
                    for id in &selected {
                        if let Some(p) = self.ui_special_power_type_if_ready(*id) {
                            resolved = Some(p);
                            break;
                        }
                        // Presentation special_power residual is authoritative for InGame UI.
                    }
                }
                let Some(power) = resolved else {
                    return;
                };
                if generals_sim::command::special_power_is_no_target(&power) {
                    let player_id = self.local_player_id_for_ui();
                    let selected = self.ui_selected_ids(player_id);
                    if selected.is_empty() {
                        return;
                    }
                    self.host_admit_user_command(
                        crate::command_system::GameCommand {
                            command_type: crate::command_system::CommandType::DoSpecialPower {
                                power_type: power,
                                target: crate::command_system::PowerTarget::None,
                            },
                            player_id,
                            command_id: 0,
                            timestamp: crate::platform::wall_time_now(),
                            selected_units: selected,
                            modifier_keys: crate::command_system::ModifierKeys::default(),
                        },
                    );
                    return;
                }
                // Map before move into pending.  The same table also serves
                // native ControlBar special-power requests, so faction module
                // variants retain their authored radius cursor.
                let cursor = Self::radius_cursor_type_for_special_power(&power);
                self.pending_map_command = Some(PendingMapCommand::SpecialPower(power));
                self.arm_radius_cursor_for_pending(cursor);
                return;
            }
            crate::command_system::CommandType::PlaceBeacon { .. } => {
                // C++ MSG_META_PLACE_BEACON: MP and not replay; refuse at MaxBeacons.
                if !self.host_command_xlat_multiplayer_meta() {
                    return;
                }
                let player_id = self.local_player_id_for_ui();
                if !crate::command_executor::host_local_player_can_place_beacon(
                    &self.game_logic,
                    player_id,
                ) {
                    return;
                }
                self.pending_map_command = Some(PendingMapCommand::PlaceBeacon);
                self.arm_radius_cursor_for_pending("RADAR");
                return;
            }
            // Unit special-ability buttons: arm target click residual.
            crate::command_system::CommandType::Hijack { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::Hijack);
                return;
            }
            crate::command_system::CommandType::Sabotage { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::Sabotage);
                return;
            }
            crate::command_system::CommandType::CaptureBuilding { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::CaptureBuilding);
                return;
            }
            crate::command_system::CommandType::SnipeVehicle { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::SnipeVehicle);
                return;
            }
            crate::command_system::CommandType::PlantTimedDemoCharge { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::PlantTimedDemoCharge);
                return;
            }
            crate::command_system::CommandType::PlantRemoteDemoCharge { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::PlantRemoteDemoCharge);
                return;
            }
            crate::command_system::CommandType::StealCashHack { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::StealCashHack);
                return;
            }
            crate::command_system::CommandType::DisableVehicleHack { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::DisableVehicleHack);
                return;
            }
            crate::command_system::CommandType::HackerDisableBuilding { .. } => {
                let selected = self.ui_selected_ids(self.current_player_id);
                if !self.host_control_bar_selection_has_ready_hacker_disable(&selected) {
                    return;
                }
                self.arm_pending_unit_ability(PendingUnitAbility::HackerDisableBuilding);
                return;
            }
            crate::command_system::CommandType::DisguiseAsVehicle { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::DisguiseAsVehicle);
                return;
            }
            crate::command_system::CommandType::PlantBoobyTrap { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::PlantBoobyTrap);
                return;
            }
            crate::command_system::CommandType::ConvertToCarbomb { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::ConvertToCarbomb);
                return;
            }
            crate::command_system::CommandType::Repair { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::Repair);
                return;
            }
            crate::command_system::CommandType::PurchaseScience { science_name } => {
                // C++ populatePurchaseScience / Alt+G opens the screen only.
                // Named science is the clicked purchase (GameLogicDispatch.cpp:1961).
                if science_name.trim().is_empty() {
                    self.try_purchase_next_generals_science();
                } else {
                    let player_id = self.current_player_id;
                    self.host_admit_user_command(crate::command_system::GameCommand {
                        command_type: crate::command_system::CommandType::PurchaseScience {
                            science_name: science_name.clone(),
                        },
                        player_id,
                        command_id: 0,
                        timestamp: crate::platform::wall_time_now(),
                        selected_units: Vec::new(),
                        modifier_keys: crate::command_system::ModifierKeys::default(),
                    });
                }
                return;
            }
            crate::command_system::CommandType::ResumeConstruction { .. } => {
                self.resume_selected_construction();
                return;
            }
            crate::command_system::CommandType::Cheer => {
                // C++ MSG_META_ALL_CHEER only in multiplayer.
                if !self.host_is_in_multiplayer_game() {
                    return;
                }
                // C++ CommandXlat.cpp:3473 — play MiscAudio AllCheerSound
                // before appending MSG_DO_CHEER.
                play_all_cheer_sound(&gamelogic::helpers::TheAudio::of(
                    &self.game_logic.world_services,
                ));
            }
            crate::command_system::CommandType::RemoveBeacon => {
                if !self.host_command_xlat_multiplayer_meta() {
                    return;
                }
            }
            _ => {}
        }

        let mut command_type = command_type;
        // Prefer engine current player; fall back to lowest id residual.
        let player_id = self.local_player_id_for_ui();

        // Wave 219: selection via presentation-first ui_selected_ids.
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty()
            && !matches!(
                command_type,
                crate::command_system::CommandType::Stop
                    | crate::command_system::CommandType::Scatter
                    | crate::command_system::CommandType::ViewCommandCenter
                    | crate::command_system::CommandType::ViewLastRadarEvent
                    | crate::command_system::CommandType::PlaceBeacon { .. }
                    | crate::command_system::CommandType::RemoveBeacon
                    | crate::command_system::CommandType::SetBeaconText { .. }
                    | crate::command_system::CommandType::SelfDestruct { .. }
                    | crate::command_system::CommandType::EnableRetaliationMode { .. }
            )
        {
            return;
        }
        match &mut command_type {
            crate::command_system::CommandType::DozerCancelConstruct { object_id }
            | crate::command_system::CommandType::Sell { object_id } => {
                if let Some(id) = selected.first() {
                    *object_id = *id;
                }
            }
            crate::command_system::CommandType::ResumeConstruction { target_id } => {
                // Prefer unfinished structure in selection residual.
                let unfinished = selected
                    .iter()
                    .copied()
                    .find(|&id| self.ui_object_under_construction(id));
                if let Some(id) = unfinished.or_else(|| selected.first().copied()) {
                    *target_id = id;
                }
            }
            _ => {}
        }
        if named_command_is_single_use(&self.game_logic.command_definitions(), command_name) {
            for id in &selected {
                if let Some(obj) = self.game_logic.host_object_mut(*id) {
                    obj.mark_single_use_command_used();
                }
            }
        }
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: selected,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }
}

/// C++ ControlBarCommandProcessing.cpp:183-189.
fn play_named_command_button_unit_specific_sound(
    engine: &mut CnCGameEngine,
    command_name: &str,
) {
    let Some(event_name) =
        named_command_unit_specific_sound(&engine.game_logic.command_definitions(), command_name)
    else {
        return;
    };
    engine.play_receiving_ui_cue(&event_name, Some(engine.local_player_id_for_ui()));
}

/// The receiving catalog's `UnitSpecificSound` event for a command button.
fn named_command_unit_specific_sound(definitions: &game_engine::common::ini::command_definitions::CommandDefinitions, command_name: &str) -> Option<String> {
    {
        let Some(button) = definitions.find_command_button(command_name) else {
            return None;
        };
        let name = button.unit_specific_sound.playable_event_name();
        (!name.is_empty()).then(|| name.to_string())
    }
}

/// C++ ControlBarCommandProcessing.cpp:167-178.
fn named_command_is_single_use(definitions: &game_engine::common::ini::command_definitions::CommandDefinitions, command_name: &str) -> bool {
    let Some(button) = definitions.find_command_button(command_name) else {
        return false;
    };
    button.options.one_shot
        || (button.options_bits
            & crate::game_logic::host_production_buildable_command_residual::COMMAND_OPTION_SINGLE_USE_COMMAND)
            != 0
}

/// C++ CommandXlat.cpp:3473 — `TheAudio->addAudioEvent(&m_allCheerSound)`
/// of the engine whose player cheers.
fn play_all_cheer_sound(audio: &gamelogic::helpers::TheAudio) {
    let _ = audio.add_audio_event(&audio.misc_audio().all_cheer_sound);
}

fn special_power_pending_options(power: &crate::command_system::SpecialPowerType) -> u32 {
    use crate::command_system::SpecialPowerType as P;
    const NEED_ENEMY: u32 = 0x0000_0001;
    const NEED_POS: u32 = 0x0000_0020;
    // Leftover ActionManager::can_do_special_power: no-option immediate fire.
    if generals_sim::command::special_power_is_no_target(power) {
        return 0;
    }
    match power {
        P::BlackLotusStealCash
        | P::BlackLotusDisableVehicle
        | P::HackerDisableBuilding
        | P::MicrowaveDisableBuilding
        | P::CashHack
        | P::RangerCaptureBuilding
        | P::RedGuardCaptureBuilding
        | P::RebelCaptureBuilding
        | P::BlackLotusCaptureBuilding
        | P::DisguiseAsVehiclePower => NEED_ENEMY,
        _ => NEED_POS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_view_command_center_moves_only_receiving_world_and_requires_owned_structure() {
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use glam::Vec3;

        fn world(position: Vec3) -> GameLogic {
            let mut world = GameLogic::new();
            let mut map = game_engine::map_data::MapData::new();
            map.width = 128;
            map.height = 128;
            map.heightmap = vec![0; 128 * 128];
            map.boundaries = vec![glam::IVec2::new(128, 128)];
            world.world_services.terrain().write().unwrap().load_map_data(map);
            world.get_players_mut().insert(0, Player::new(0, Team::USA, "local", true));
            world.get_players_mut().insert(1, Player::new(1, Team::USA, "other", false));
            assert!(world.select_local_player(Some(0)));
            let mut center = ThingTemplate::new("TestCameraCenter");
            center.add_kind_of(KindOf::CommandCenter).add_kind_of(KindOf::Structure).set_health(1000.0);
            world.templates.insert("TestCameraCenter".into(), center);
            let own = world.create_object_for_player("TestCameraCenter", 0, position).unwrap();
            let foreign = world.create_object_for_player("TestCameraCenter", 1, Vec3::new(200., 0., 200.)).unwrap();
            assert_ne!(own, foreign);
            world.get_player_mut(0).unwrap().selected_objects = vec![foreign];
            world.session_view.target = Vec3::new(640., 0., 640.);
            world.session_view.camera.native_camera.initialize_map(0., 300., 37.5, 0.);
            world.session_view.camera.native_camera.set_height(200., 100., 300.);
            world.commit_native_camera_with_effects(&mut Default::default()).unwrap();
            world
        }

        let mut owner = world(Vec3::new(850., 0., 850.));
        let peer = world(Vec3::new(350., 0., 350.));
        assert_eq!(owner.get_player(0).unwrap().selected_objects, peer.get_player(0).unwrap().selected_objects);
        let peer_target = peer.session_view.target;
        let peer_view = peer.session_view.camera.view_matrix;
        let old_view = owner.session_view.camera.view_matrix;
        assert!(execute_named_view_command_center(&mut owner, &mut Default::default()));
        assert!((owner.session_view.target.x - 850.).abs() < 0.1);
        assert!((owner.session_view.target.z - 850.).abs() < 0.1);
        assert_ne!(owner.session_view.camera.view_matrix, old_view);
        assert_eq!(peer.session_view.target, peer_target);
        assert_eq!(peer.session_view.camera.view_matrix, peer_view);
        let foreign = owner.get_player(0).unwrap().selected_objects[0];
        owner.session_view.target = Vec3::new(640., 0., 640.);
        let command = crate::command_system::GameCommand {
            command_type: crate::command_system::command_type_from_button_name("Command_ViewCommandCenter").unwrap(),
            player_id: 0,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: vec![foreign],
            modifier_keys: Default::default(),
        };
        assert!(matches!(
            crate::command_executor::CommandExecutor::new(&mut owner, 0).execute_command(command),
            Ok(crate::command_system::CommandResult::Success)
        ));
        assert!((owner.session_view.target.x - 850.).abs() < 0.1);
        assert_eq!(peer.session_view.target, peer_target);

        let mut no_owned = world(Vec3::new(850., 0., 850.));
        no_owned.get_players_mut().insert(2, Player::new(2, Team::USA, "empty", true));
        assert!(no_owned.select_local_player(Some(2)));
        let before = no_owned.session_view.target;
        assert!(!execute_named_view_command_center(&mut no_owned, &mut Default::default()));
        assert_eq!(no_owned.session_view.target, before);
    }

    #[test]
    fn attack_objects_position_weapon_uses_click_location_and_keeps_shot_budget() {
        let click = glam::Vec3::new(41.0, 0.0, -23.0);
        let command = resolve_pending_weapon_command(
            PendingWeaponCommand {
                weapon_slot: crate::command_system::WeaponSlot::Primary,
                max_shots_to_fire: 1,
                // C++ CommandOption::ATTACK_OBJECTS_POSITION.
                options: 0x0000_1000,
            },
            click,
            Some(crate::game_logic::ObjectId(77)),
        );

        assert_eq!(
            command,
            crate::command_system::CommandType::DoWeapon {
                weapon_slot: crate::command_system::WeaponSlot::Primary,
                max_shots_to_fire: 1,
                target: crate::command_system::WeaponTarget::Location(click),
            }
        );
    }

    #[test]
    fn leftover_no_target_special_powers_do_not_invent_need_pos() {
        use crate::command_system::SpecialPowerType as P;
        const NEED_POS: u32 = 0x0000_0020;
        for power in [
            P::CiaIntelligence,
            P::CommunicationsDownload,
            P::DetonateDirtyNuke,
            P::BurtonRemoteCharges,
            P::DemoKellRemoteCharges,
            P::BaikonurRocket,
            P::BattlePlanBombardment,
            P::BattlePlanHoldTheLine,
            P::BattlePlanSearchAndDestroy,
        ] {
            assert_eq!(
                special_power_pending_options(&power),
                0,
                "{power:?} leftover can_do_special_power is no-option"
            );
        }
        assert_eq!(
            special_power_pending_options(&P::SpySatellite) & NEED_POS,
            NEED_POS
        );
        assert_eq!(
            special_power_pending_options(&P::ParticleCannon) & NEED_POS,
            NEED_POS
        );
    }

    #[test]
    fn retail_combat_drop_keeps_object_click_precedence_over_its_position_option() {
        let click = glam::Vec3::new(41.0, 0.0, -23.0);
        let target_id = crate::game_logic::ObjectId(77);
        // Parsed Command_CombatDrop: enemy | neutral | ally | position |
        // multi-select | context command.
        let retail = PendingCombatDropCommand {
            options: 0x0000_0327,
        };

        assert_eq!(
            resolve_pending_combat_drop_command(retail.clone(), click, Some(target_id)),
            Some(crate::command_system::CommandType::CombatDrop {
                target: crate::command_system::DropTarget::Object(target_id),
            })
        );
        assert_eq!(
            resolve_pending_combat_drop_command(retail, click, None),
            Some(crate::command_system::CommandType::CombatDrop {
                target: crate::command_system::DropTarget::Location(click),
            })
        );
    }

    #[test]
    fn combat_drop_without_a_parsed_target_mode_fails_closed() {
        assert_eq!(
            resolve_pending_combat_drop_command(
                PendingCombatDropCommand { options: 0 },
                glam::Vec3::ZERO,
                Some(crate::game_logic::ObjectId(77)),
            ),
            None
        );
    }

    #[test]
    fn selected_satellite_uses_its_own_timer_in_a_multi_power_command_center() {
        use crate::command_system::SpecialPowerType;
        let module = |name: &str, ready: bool| generals_presentation::SpecialPowerModulePresentationState {
            template_name: name.into(),
            ready,
            percent_ready: if ready { 1. } else { 0. },
            in_use: false,
            detonate_without_charges: false,
        };
        for ready in [true, false] {
            let modules = [
                module("SuperweaponDaisyCutter", !ready),
                module("SpecialPowerSpySatellite", ready),
            ];
            let (power, selected) = selected_module_for_button(&SpecialPowerType::SpySatellite, &modules).unwrap();
            assert_eq!(power, SpecialPowerType::SpySatellite);
            assert_eq!(selected.ready, ready);
            assert!(selected_module_for_button(&SpecialPowerType::SpySatellite, &modules[..1]).is_none());
        }
    }

    #[test]
    fn retail_superweapon_button_family_keeps_exact_parsed_variant_and_cursor() {
        use crate::command_system::{
            SpecialPowerType as Power, special_power_type_from_template_name,
        };

        let supw_particle =
            special_power_type_from_template_name("SupW_SuperweaponParticleUplinkCannon")
                .expect("retail SupW particle power");
        let laser_particle = special_power_type_from_template_name("Lazr_LaserCannon")
            .expect("retail Lazr particle power");
        let supw_neutron = special_power_type_from_template_name("SupW_SuperweaponNeutronMissile")
            .expect("retail SupW neutron power");

        // The shared visual button must return the exact selected module enum,
        // not its baseline representative.  That is what the command executor
        // uses to locate and spend the matching parsed module timer.
        assert_eq!(
            exact_parsed_structure_power_for_button(&Power::ParticleCannon, supw_particle.clone()),
            Some(supw_particle.clone())
        );
        assert_eq!(
            exact_parsed_structure_power_for_button(&Power::NuclearMissile, supw_neutron.clone()),
            Some(supw_neutron.clone())
        );

        assert!(parsed_structure_superweapon_matches_button(
            &Power::ParticleCannon,
            &laser_particle
        ));
        assert!(parsed_structure_superweapon_matches_button(
            &Power::NuclearMissile,
            &supw_neutron
        ));
        assert!(
            !parsed_structure_superweapon_matches_button(&Power::ParticleCannon, &supw_neutron),
            "a ready neutron missile must not satisfy a Particle Uplink button"
        );
        assert_eq!(
            exact_parsed_structure_power_for_button(&Power::ParticleCannon, supw_neutron.clone()),
            None,
            "a named Particle button must not fall through to an unrelated ready neutron module"
        );

        assert_eq!(
            CnCGameEngine::radius_cursor_type_for_special_power(&supw_particle),
            "PARTICLECANNON"
        );
        assert_eq!(
            CnCGameEngine::radius_cursor_type_for_special_power(&laser_particle),
            "PARTICLECANNON"
        );
        assert_eq!(
            CnCGameEngine::radius_cursor_type_for_special_power(&supw_neutron),
            "NUCLEARMISSILE"
        );
    }

    #[test]
    fn max_selection_warning_substitutes_count_not_raw_key() {
        // C++ SelectionXlat.cpp:283-290 / InGameUI.cpp:120-127
        // TheGameText->fetch("GUI:MaxSelectionSize").format(count)
        assert_eq!(
            format_max_selection_size_message("You may only select %d units.", 25),
            "You may only select 25 units."
        );
        let msg = format_max_selection_size_message("MISSING: 'GUI:MaxSelectionSize'", 25);
        assert!(
            !msg.starts_with("GUI:MaxSelectionSize"),
            "live warning must not show the raw GameText key, got {msg:?}"
        );
        assert!(
            msg.contains("25"),
            "localized warning must include the cap, got {msg:?}"
        );
    }

    #[test]
    fn all_cheer_sound_uses_retail_misc_audio_event() {
        // Retail MiscAudio.ini: AllCheerSound = UI_AllCheerSound, read from
        // the cheering engine's own MiscAudio.
        let world = gamelogic::system::engine_stores::new_world_services();
        world.common().ini.misc_audio.write().all_cheer_sound =
            game_engine::common::ini::ini_misc_audio::AudioEventRTS::from_event_name(
                "UI_AllCheerSound".to_string(),
            );
        let audio = gamelogic::helpers::TheAudio::of(&world);
        play_all_cheer_sound(&audio);
        assert_eq!(audio.misc_audio().all_cheer_sound.get_event_name(), "UI_AllCheerSound");
        let peer = gamelogic::system::engine_stores::new_world_services();
        assert_ne!(
            gamelogic::helpers::TheAudio::of(&peer).misc_audio().all_cheer_sound.get_event_name(),
            "UI_AllCheerSound",
            "a peer engine without that MiscAudio.ini does not see it"
        );
    }

    #[test]
    fn command_button_unit_specific_sound_resolves_from_receiving_catalog() {
        // Two instances author the same button name with different sounds;
        // each resolves only its own catalog.
        let a = game_engine::common::common_services::CommonServices::new();
        let b = game_engine::common::common_services::CommonServices::new();
        for (services, sound) in [(&a, "BlackLotusVoiceModeBuilding"), (&b, "PeerVoice")] {
            services
                .ini
                .control_bar
                .write()
                .new_command_button("Command_BlackLotusHackBuilding".to_string())
                .unit_specific_sound =
                game_engine::common::ini::ini_misc_audio::AudioEventRTS::from_event_name(
                    sound.to_string(),
                );
        }
        let da = game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&a);
        let db = game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&b);
        assert_eq!(
            named_command_unit_specific_sound(&da, "Command_BlackLotusHackBuilding").as_deref(),
            Some("BlackLotusVoiceModeBuilding")
        );
        assert_eq!(
            named_command_unit_specific_sound(&db, "Command_BlackLotusHackBuilding").as_deref(),
            Some("PeerVoice")
        );
        let empty = game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&game_engine::common::common_services::CommonServices::new());
        assert_eq!(named_command_unit_specific_sound(&empty, "Command_BlackLotusHackBuilding"), None);
    }

    #[test]
    fn leftover_radius_cursor_attack_ground_is_not_table_zero() {
        assert_eq!(
            receiving_special_radius_for_type(
                &crate::game_logic::GameLogic::new(),
                "OFFENSIVE_SPECIALPOWER"
            ),
            0.0
        );
    }
}

#[cfg(test)]
#[path = "ui_commands/guard_owner_tests.rs"]
mod guard_owner_tests;

/// A Modern click is one order across the selected factories. Preserve the
/// assignment order so a partly affordable batch still goes to the shortest
/// queues first. A paused queue is a last resort. The simulation still applies
/// authored queue limits, prerequisite checks and actual costs per unit.
fn distribute_training(
    lanes: impl Iterator<Item = (crate::game_logic::ObjectId, usize, bool)>,
    quantity: u32,
) -> Vec<(crate::game_logic::ObjectId, u32)> {
    use crate::game_logic::host_production_buildable_command_residual::MAX_BUILD_QUEUE_BUTTONS_RESIDUAL as LIMIT;
    let mut lanes: Vec<_> = lanes.collect();
    let mut batches = Vec::new();
    for _ in 0..quantity.min(LIMIT as u32) {
        let Some((id, queued, _)) = lanes.iter_mut()
            .filter(|(_, queued, _)| *queued < LIMIT)
            .min_by_key(|(_, queued, paused)| (*paused, *queued))
        else {
            // Preserve the authoritative queue-full message for stale clicks.
            if batches.is_empty() && let Some((id, _, _)) = lanes.first() {
                batches.push((*id, 1));
            }
            break;
        };
        *queued += 1;
        if let Some((previous, count)) = batches.last_mut() && *previous == *id {
            *count += 1;
        } else {
            batches.push((*id, 1));
        }
    }
    batches
}

#[cfg(test)]
mod modern_production_tests {
    use super::distribute_training;
    use crate::game_logic::ObjectId;

    #[test]
    fn modern_production_assigns_five_total_in_shortest_queue_order() {
        let (a, b, c) = (ObjectId(4), ObjectId(7), ObjectId(8));
        let lanes = [(a, 2, false), (b, 0, false), (c, 0, true)];
        assert_eq!(distribute_training(lanes.into_iter(), 1), [(b, 1)]);
        assert_eq!(distribute_training(lanes.into_iter(), 5), [(b, 2), (a, 1), (b, 1), (a, 1)]);
        assert_eq!(distribute_training([(a, 8, false), (b, 9, false), (c, 7, true)].into_iter(), 5),
            [(a, 1), (c, 2)]);
        assert!(distribute_training(std::iter::empty(), 5).is_empty());
    }
}
