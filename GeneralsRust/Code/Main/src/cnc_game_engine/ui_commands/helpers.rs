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
                .map(|o| o.identity.template_name.clone())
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
        .definitions.object_content.receiving_module_content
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

fn special_templates_for_cursor(cursor_type: &str) -> &'static [&'static str] {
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
    let names = special_templates_for_cursor(cursor_type);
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

fn special_template_name_for_power(
    power: &crate::command_system::SpecialPowerType,
) -> Option<&'static str> {
    special_templates_for_cursor(CnCGameEngine::radius_cursor_type_for_special_power(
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
        timestamp: game_engine::common::clock::wall_time(),
        selected_units: Vec::new(),
        modifier_keys: crate::command_system::ModifierKeys::default(),
    };
    matches!(
        crate::command_executor::CommandExecutor::new_with_effects(world, player_id, effects.reborrow())
            .execute_command(command),
        Ok(crate::command_system::CommandResult::Success)
    )
}
