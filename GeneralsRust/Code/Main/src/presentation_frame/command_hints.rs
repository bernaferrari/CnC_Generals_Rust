//! The cursor and orders must classify the same frozen objects, including
//! hidden occupants and targets that disappeared before the next frame.
use super::PresentationFrame;
use crate::command_system::{PresentationSelectedUnitHint, PresentationTargetHint};
use crate::game_logic::{KindOf, ObjectId};

impl PresentationFrame {
    /// Presentation-frozen selected-unit capabilities for RMB classification.
    pub(crate) fn selected_unit_hints(
        &self,
        ids: &[ObjectId],
    ) -> Vec<PresentationSelectedUnitHint> {
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            let Some(o) = self.objects.by_id(id) else {
                continue;
            };
            if o.destroyed
                || o.health_current <= 0.0
                || o.construction.sold
                || o.construction.under_construction
                || o.stealth.masked
                || o.disables.disabled
                || o.selection.unselectable
            {
                continue;
            }
            // C++ construction/structure repair authority is `KINDOF_DOZER`.
            // Preserve it in the frozen input instead of classifying a unit
            // by its UI name (a harvester/worker is not necessarily a dozer).
            let is_worker = Self::object_has_kind(o, KindOf::Dozer);
            // Gather authorization is an authored capability, not a template
            // naming convention.  C++ marks Chinooks, Supply Trucks, and GLA
            // Workers with KINDOF_HARVESTER.
            let is_resource_collector = Self::object_has_kind(o, KindOf::Harvester);
            let can_attack = o.weapon.present;
            let can_move = o.is_mobile;
            let capture_power = o.capture.capture_power;
            let capture_power_ready = o.capture.capture_power_ready;
            let can_capture =
                capture_power != crate::game_logic::CapturePowerKind::None && capture_power_ready;
            let can_repair = is_worker;
            let is_damaged = o.health_max > 0.0 && o.health_current + 0.01 < o.health_max;
            let is_vehicle = Self::object_has_kind(o, KindOf::Vehicle);
            let is_aircraft = Self::object_has_kind(o, KindOf::Aircraft);
            let is_infantry = Self::object_has_kind(o, KindOf::Infantry);
            let is_above_terrain = o.orders.airborne_target
                || (o.terrain.ground_height_from_terrain && o.position.y > o.terrain.ground_height + 0.01);
            out.push(PresentationSelectedUnitHint {
                id,
                is_alive: true,
                is_resource_collector,
                is_worker,
                can_attack,
                can_move,
                can_request_service: o.occupants.contained_by.is_none(),
                can_capture,
                template_name: o.template_name.clone(),
                pilot_promotion_source_owner: o.experience.pilot_promotion_source_owner,
                reject_unmanned: Self::object_has_kind(o, KindOf::RejectUnmanned),
                can_repair,
                is_damaged,
                is_vehicle,
                is_aircraft,
                is_above_terrain,
                is_infantry,
                transport_slot_count: o.transport.transport_slot_count,
                stored_supplies: o.supply.stored_supplies,
                has_authored_supply: o.supply.authored_carried_boxes.is_some_and(|boxes| boxes != 0),
                is_controlled_by_local: self.is_owned_by_local(o),
                authors_hijacked_vehicle_crate_collide: o.capture.authors_hijacked_vehicle_crate_collide,
                capture_power,
                capture_power_ready,
                is_salvager: Self::object_has_kind(o, KindOf::Salvager),
                can_override_special_power_destination: o
                    .special_power.override_destination
                    .is_some(),
            });
        }
        out
    }

    pub(crate) fn target_hint(&self, id: ObjectId) -> Option<PresentationTargetHint> {
        let o = self.objects.by_id(id)?;
        if o.destroyed || o.construction.sold || o.stealth.masked || self.box_pick_hides_non_local(o) {
            return None;
        }
        let is_neutral = o.team == crate::game_logic::Team::Neutral;
        let is_enemy = self.is_enemy_of_local(o);
        let is_structure = o.commands.object_type
            == crate::presentation_frame::PresentationObjectType::Building
            || Self::object_has_kind(o, KindOf::Structure);
        let is_resource = Self::object_has_kind(o, KindOf::Harvestable)
            || Self::object_has_kind(o, KindOf::Resource);
        let enter_available_capacity = self
            .normal_enter_available_capacity_for_local(o)
            .unwrap_or(0);
        let can_be_entered = enter_available_capacity > 0;
        let is_damaged = o.health_max > 0.0 && o.health_current + 0.01 < o.health_max;
        let is_friendly = !is_neutral && self.is_allied_with_local(o);
        // Freeze exact Object INI KindOf service tags.  The executor repeats
        // these pairings against live authority when consuming the command.
        let provides_heal = Self::object_has_kind(o, KindOf::HealPad);
        let provides_aircraft_repair = Self::object_has_kind(o, KindOf::FSAirfield);
        let provides_vehicle_repair = Self::object_has_kind(o, KindOf::RepairPad);
        // C++ treats a non-stealthed occupant as a GarrisonContain gate, but
        // checks friendly contained occupants separately for every target.
        // Freeze both, including stale references which must fail closed.
        let (capture_nonstealthed_garrison_count, capture_friendly_garrison_count) = o
            .occupants.garrisoned_units
            .iter()
            .fold((0u16, 0u16), |counts, occupant_id| {
                let Some(occupant) = self.objects.by_id(*occupant_id) else {
                    return (
                        counts.0.saturating_add(o.capture.capture_garrisonable as u16),
                        counts.1.saturating_add(1),
                    );
                };
                (
                    counts
                        .0
                        .saturating_add((o.capture.capture_garrisonable && !occupant.stealth.stealthed) as u16),
                    counts
                        .1
                        .saturating_add(self.is_allied_with_local(occupant) as u16),
                )
            });
        Some(PresentationTargetHint {
            id,
            is_alive: o.health_current > 0.0,
            is_structure,
            is_resource,
            under_construction: o.construction.under_construction,
            sold: o.construction.sold,
            team: o.team,
            is_enemy_of_local: is_enemy,
            is_neutral,
            template_name: o.template_name.clone(),
            can_be_entered,
            enter_available_capacity,
            enter_uses_transport_slots: o.normal_enter_uses_transport_slots(),
            enter_requires_infantry: o.normal_enter_requires_infantry(),
            enter_forbids_aircraft: o.normal_enter_forbids_aircraft(),
            pilot_promotion_target_owner: o.experience.pilot_promotion_target_owner,
            enter_disabled_subdued: o.disables.subdued,
            enter_is_rider_change: o.transport.contain_module_kind
                == crate::game_logic::ContainModuleKind::RiderChange,
            rider_change_allowed_templates: o.transport.rider_change_allowed_templates.clone(),
            is_damaged,
            is_friendly_of_local: is_friendly,
            // ActionManager keys service on KindOf, not ObjectType::Building.
            provides_vehicle_repair,
            provides_aircraft_repair,
            provides_heal,
            can_provide_service: o.occupants.contained_by.is_none(),
            dock_kind: o.supply.dock_kind,
            dock_controller_is_local: self.is_owned_by_local(o),
            stored_supplies: o.supply.stored_supplies,
            has_authored_supply: o.supply.authored_warehouse_boxes != 0,
            capturable: o.capture.capturable,
            immune_to_capture: o.capture.immune_to_capture,
            capture_garrisonable: o.capture.capture_garrisonable,
            capture_nonstealthed_garrison_count,
            capture_friendly_garrison_count,
            capture_target_effectively_stealthed: o.stealth.effectively_stealthed,
            is_crate: o.selection.is_crate,
            is_salvage_crate: o.selection.is_salvage_crate,
            is_vehicle: Self::object_has_kind(o, KindOf::Vehicle),
            is_aircraft: Self::object_has_kind(o, KindOf::Aircraft),
            is_drone: Self::object_has_kind(o, KindOf::Drone),
            is_carbomb: o.explosives.is_carbomb,
            authors_carbomb_weapon_set: o.weapon.set.authors_carbomb_weapon_set,
            is_unmanned: o.disables.unmanned,
            is_mine: o.explosives.has_mine
                || Self::object_has_kind(o, KindOf::Mine)
                || Self::object_has_kind(o, KindOf::DemoTrap),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_system::{CommandType, ModifierKeys, MouseButton, MouseCommandContext};
    use crate::game_logic::{
        ContainAdmission, ContainModuleKind, ContainModuleMetadata, GameLogic, Object, Player,
        Team, ThingTemplate, Weapon,
    };
    use glam::{Vec2, Vec3};

    fn ensure_player(game_logic: &mut GameLogic, player_id: u32, team: Team) {
        if game_logic.get_player(player_id).is_some() {
            return;
        }
        let mut player = Player::new(player_id, team, "TestPlayer", true);
        player.resources.supplies = 100_000;
        game_logic.add_player(player);
    }

    #[test]
    fn physical_rmb_enter_uses_frozen_transport_capability_not_template_spelling() {
        use crate::command_system::{CommandResult, CommandSystem};
        use crate::game_logic::AIState;

        let mut game_logic = GameLogic::new();
        ensure_player(&mut game_logic, 0, Team::USA);

        let infantry_id = ObjectId(801);
        let humvee_id = ObjectId(802);

        let mut infantry_template = ThingTemplate::new("TestRanger");
        infantry_template
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        infantry_template.transport.transport_slot_count = Some(1);
        let mut infantry = Object::new(infantry_template, infantry_id, Team::USA);
        infantry.owner_player_id = Some(0);
        infantry.set_position(Vec3::ZERO);
        game_logic.add_object(infantry);

        // `AmericaVehicleHumvee` does not contain any of the former RMB
        // spelling probes (`transport`, `chinook`, `bunker`, `garrison`,
        // `overlord`).  The only valid source here is the frozen
        // TransportContain role and Slots=5 installed by host authority.
        let mut humvee_template = ThingTemplate::new("AmericaVehicleHumvee");
        humvee_template
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(300.0);
        let mut humvee = Object::new(humvee_template, humvee_id, Team::USA);
        humvee.owner_player_id = Some(0);
        humvee.install_humvee_transport();
        humvee.set_position(Vec3::new(40.0, 0.0, 0.0));
        game_logic.add_object(humvee);

        let frame = PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
        for (sold, masked) in [(true, false), (false, true)] {
            let mut hidden = frame.clone();
            let mut rows = hidden.objects.to_vec();
            let row = rows.iter_mut().find(|row| row.id == humvee_id).unwrap();
            row.construction.sold = sold;
            row.stealth.masked = masked;
            hidden.objects = rows.into();
            assert!(hidden.target_hint(humvee_id).is_none());
            assert!(hidden.selected_unit_hints(&[humvee_id]).is_empty());
        }
        let target = frame
            .target_hint(humvee_id)
            .expect("the live carrier must reach the frozen RMB target snapshot");
        assert!(target.can_be_entered, "open Humvee seat must be enterable");
        assert!(
            target.enter_requires_infantry,
            "Humvee TransportContain retains AllowInsideKindOf=INFANTRY"
        );

        let selected = frame.selected_unit_hints(&[infantry_id]);
        assert_eq!(selected.len(), 1, "selected infantry must cross the freeze");

        let context = MouseCommandContext {
            world_position: Vec3::new(40.0, 0.0, 0.0),
            target_object: Some(humvee_id),
            target_presentation: Some(target),
            selected_presentation: selected,
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: Vec2::ZERO,
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: MouseButton::Right,
            modifier_keys: ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };

        let mut commands = CommandSystem::new();
        // Deliberately provide no live GameLogic to classification: the
        // physical input branch must rely solely on frozen presentation data.
        let command = commands
            .process_mouse_input(&context, &[infantry_id], 0, None)
            .expect("right click must create a command");
        assert!(matches!(
            command.command_type,
            CommandType::Enter { target_id } if target_id == humvee_id
        ));

        assert_eq!(
            commands.execute_command(&command, &mut game_logic),
            CommandResult::Success,
            "the physical Enter command must reach live command authority"
        );
        let infantry_after = game_logic
            .host_object(infantry_id)
            .expect("infantry remains live while walking to carrier");
        assert_eq!(infantry_after.targeting.target, Some(humvee_id));
        assert_eq!(infantry_after.ai_state(), AIState::Entering);
    }

    #[test]
    fn physical_rmb_parsed_rider_change_replaces_live_rider_without_name_admission() {
        use crate::assets::IniParser;
        use crate::command_system::{CommandResult, CommandSystem};
        use crate::game_logic::{AIState, VeterancyLevel};

        let mut parser = IniParser::new();
        parser
            .parse_ini_content(
                r#"
Object ParsedRetailRiderHost
  Type = Vehicle
  Model = UVCombatBike
  KindOf = SELECTABLE VEHICLE
  Locomotor = SET_NORMAL CombatBikeGroundLocomotor CombatBikeCliffLocomotor
  Locomotor = SET_SLUGGISH CombatBikeTerroristGroundLocomotor CombatBikeTerroristCliffLocomotor
  Behavior = RiderChangeContain ModuleTag_Rider
    Slots = 1
    AllowInsideKindOf = INFANTRY
    Rider1 = GLAInfantryWorker RIDER1 WEAPON_RIDER1 STATUS_RIDER1 GLAVehicleCombatBikeDefaultCommandSet SET_NORMAL
    Rider2 = GLAInfantryRebel RIDER2 WEAPON_RIDER2 STATUS_RIDER2 GLAVehicleCombatBikeDefaultCommandSet SET_NORMAL
    Rider3 = GLAInfantryTunnelDefender RIDER3 WEAPON_RIDER3 STATUS_RIDER3 GLAVehicleCombatBikeDefaultCommandSet SET_NORMAL
    Rider4 = GLAInfantryJarmenKell RIDER4 WEAPON_RIDER4 STATUS_RIDER4 GLAVehicleCombatBikeJarmenKellCommandSet SET_NORMAL
    Rider5 = GLAInfantryTerrorist RIDER5 WEAPON_RIDER5 STATUS_RIDER5 GLAVehicleCombatBikeDefaultCommandSet SET_SLUGGISH
    Rider6 = GLAInfantryHijacker RIDER6 WEAPON_RIDER6 STATUS_RIDER6 GLAVehicleCombatBikeDefaultCommandSet SET_NORMAL
    Rider7 = GLAInfantrySaboteur RIDER7 WEAPON_RIDER7 STATUS_RIDER7 GLAVehicleCombatBikeDefaultCommandSet SET_NORMAL
    ScuttleDelay = 1500
    ScuttleStatus = TOPPLED
  End
End
"#,
                "parsed_retail_rider_change.ini",
            )
            .expect("retail-shaped RiderChange fixture must parse");
        let bike_template = GameLogic::build_template_from_object_definition(
            "ParsedRetailRiderHost",
            parser
                .get_definition("ParsedRetailRiderHost")
                .expect("parsed RiderChange definition"),
            None,
        );
        let rider_change = &bike_template.transport.contain_module;
        assert!(
            rider_change.has_supported_rider_change_roster(),
            "the complete parsed RiderChange roster, not a vehicle basename, enables it"
        );
        assert_eq!(rider_change.slots, Some(1));
        assert_eq!(rider_change.rider_change_scuttle_delay_frames, Some(45));
        assert_eq!(
            bike_template.locomotion.locomotor_name.as_deref(),
            Some("CombatBikeGroundLocomotor"),
            "RiderChange uses the authored SET_NORMAL primary, not the later sluggish row"
        );
        assert_eq!(
            rider_change
                .rider_change_riders
                .iter()
                .find(|rider| rider.slot == 5)
                .expect("retail Terrorist row retained")
                .locomotor_set,
            "SET_SLUGGISH"
        );
        assert!(
            rider_change
                .rider_change_riders
                .iter()
                .find(|rider| rider.slot == 5)
                .expect("retail Terrorist row retained")
                .physical_enter_supported,
            "SET_SLUGGISH Terrorist row is now a live RiderChange enter"
        );

        fn rider_template(name: &str) -> ThingTemplate {
            let mut template = ThingTemplate::new(name);
            template
                .add_kind_of(KindOf::Infantry)
                .add_kind_of(KindOf::Selectable)
                .set_health(100.0);
            template.transport.transport_slot_count = Some(1);
            template
        }

        let mut game_logic = GameLogic::new();
        ensure_player(&mut game_logic, 0, Team::GLA);

        let bike_id = ObjectId(805);
        let old_rider_id = ObjectId(806);
        let incoming_rider_id = ObjectId(807);
        let slow_rider_id = ObjectId(808);
        // Start inside the authoritative enter radius so the next public
        // gameplay tick is the actual arrival/replace boundary, not merely
        // one movement-path tick.
        let bike_position = Vec3::new(2.0, 0.0, 0.0);

        // Deliberately use a host identity that does not match the old
        // `is_combat_cycle_template` spelling residual.  Only the parsed
        // RiderChange module may expose physical normal Enter here.
        let mut bike = Object::new(bike_template, bike_id, Team::GLA);
        bike.owner_player_id = Some(0);
        bike.set_position(bike_position);
        bike.veterancy.experience.level = VeterancyLevel::Veteran;
        bike.transit.occupants.push(old_rider_id);
        bike.transit.passengers.initial_transport_payload_created = true;

        let mut old_rider =
            Object::new(rider_template("GLAInfantryWorker"), old_rider_id, Team::GLA);
        old_rider.owner_player_id = Some(0);
        old_rider.set_position(bike_position);
        old_rider.set_contained_by(Some(bike_id));
        old_rider.set_ai_state(
            AIState::Docked,
            game_logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );

        let mut variant = rider_template("FactionRebelVariant");
        variant.reskinned_from = Some("GLAInfantryRebel".into());
        game_logic.definitions.templates.insert(
            "GLAInfantryRebel".into(),
            rider_template("GLAInfantryRebel"),
        );
        let mut incoming_rider = Object::new(variant, incoming_rider_id, Team::GLA);
        incoming_rider.owner_player_id = Some(0);
        incoming_rider.set_position(Vec3::ZERO);
        incoming_rider.veterancy.experience.level = VeterancyLevel::Elite;
        incoming_rider.select();

        let mut slow_rider = Object::new(
            rider_template("GLAInfantryTerrorist"),
            slow_rider_id,
            Team::GLA,
        );
        slow_rider.owner_player_id = Some(0);
        slow_rider.set_position(Vec3::ZERO);

        game_logic.add_object(bike);
        game_logic.add_object(old_rider);
        game_logic.add_object(incoming_rider);
        game_logic.add_object(slow_rider);
        game_logic
            .get_player_mut(0)
            .expect("local player")
            .selected_objects
            .push(incoming_rider_id);

        // SET_SLUGGISH is representable: Terrorist can physically enter.
        assert!(
            game_logic.can_unit_enter_normal_target(slow_rider_id, bike_id),
            "SET_SLUGGISH Terrorist row must be physically enterable"
        );
        let frame = PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
        let target = frame
            .target_hint(bike_id)
            .expect("parsed RiderChange host crosses the frozen frame");
        assert!(target.enter_is_rider_change);
        assert!(target.can_be_entered);
        assert!(
            target
                .rider_change_allowed_templates
                .iter()
                .any(|template| template.eq_ignore_ascii_case("GLAInfantryRebel"))
        );
        assert!(
            target
                .rider_change_allowed_templates
                .iter()
                .any(|template| template == "FactionRebelVariant"),
            "the frozen RMB snapshot includes equivalent live rider templates"
        );
        assert_eq!(
            target
                .rider_change_allowed_templates
                .last()
                .map(String::as_str),
            Some("FactionRebelVariant"),
        );
        assert!(
            target
                .rider_change_allowed_templates
                .iter()
                .any(|template| template.eq_ignore_ascii_case("GLAInfantryTerrorist")),
            "presentation exposes the modeled SET_SLUGGISH Terrorist row"
        );

        let source_roster = game_logic
            .host_object(bike_id)
            .unwrap()
            .get_template()
            .clone();
        let peer_bike_id = ObjectId(809);
        game_logic.add_object(Object::new(source_roster.clone(), peer_bike_id, Team::GLA));
        let mut disabled_first = source_roster;
        let rows = &mut disabled_first.transport.contain_module.rider_change_riders;
        let mut rejected = rows.iter().find(|row| row.slot == 2).unwrap().clone();
        let mut alternate = rider_template("AlternateRebel");
        alternate.reskinned_from = Some("GLAInfantryRebel".into());
        rejected.template_name.clone_from(&alternate.name);
        rejected.physical_enter_supported = false;
        game_logic
            .definitions.templates
            .insert(alternate.name.clone(), alternate);
        rows.insert(0, rejected);
        let blocked_bike_id = ObjectId(810);
        game_logic.add_object(Object::new(disabled_first, blocked_bike_id, Team::GLA));
        let roster_frame = PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
        let peer_target = roster_frame.target_hint(peer_bike_id).unwrap();
        assert_eq!(
            peer_target.rider_change_allowed_templates,
            target.rider_change_allowed_templates,
        );
        let names = roster_frame
            .target_hint(blocked_bike_id)
            .unwrap()
            .rider_change_allowed_templates;
        assert!(names.iter().any(|name| name == "GLAInfantryRebel"));
        assert!(!names.iter().any(|name| name == "FactionRebelVariant"));

        let slow_selected = frame.selected_unit_hints(&[slow_rider_id]);
        let context = MouseCommandContext {
            world_position: bike_position,
            target_object: Some(bike_id),
            target_presentation: Some(target.clone()),
            selected_presentation: slow_selected,
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: Vec2::ZERO,
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: MouseButton::Right,
            modifier_keys: ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };
        let mut commands = CommandSystem::new();
        let slow_command = commands
            .process_mouse_input(&context, &[slow_rider_id], 0, None)
            .expect("SET_SLUGGISH Terrorist reaches frozen physical RMB Enter");
        assert!(
            matches!(slow_command.command_type, CommandType::Enter { target_id } if target_id == bike_id),
            "frozen physical RMB must admit the modeled SET_SLUGGISH row"
        );

        // Run a real RMB -> frozen command -> executor -> arrival sequence.
        // The target has an existing valid worker rider, so the final arrival
        // must be an atomic C++ RiderChange replacement rather than a generic
        // one-seat transport add.
        let selected = frame.selected_unit_hints(&[incoming_rider_id]);
        let mut context = context;
        context.selected_presentation = selected;
        let command = commands
            .process_mouse_input(&context, &[incoming_rider_id], 0, None)
            .expect("supported parsed rider reaches frozen physical RMB input");
        assert!(matches!(
            command.command_type,
            CommandType::Enter { target_id } if target_id == bike_id
        ));
        assert_eq!(
            commands.execute_command(&command, &mut game_logic),
            CommandResult::Success,
            "executor repeats parsed roster/controller authority"
        );
        assert_eq!(
            game_logic
                .host_object(incoming_rider_id)
                .expect("incoming rider remains live while approaching")
                .ai_state(),
            AIState::Entering
        );

        // Public gameplay tick reaches the same support-state arrival
        // authority used by an offline match; keep this regression outside
        // the private GameLogic AI helper.
        game_logic.update();

        let bike_after = game_logic
            .host_object(bike_id)
            .expect("bike after replacement");
        assert_eq!(bike_after.contained_units(), vec![incoming_rider_id]);
        assert_eq!(bike_after.rider_change.active_slot, Some(2));
        assert_eq!(
            bike_after.rider_change.weapon_set.as_deref(),
            Some("WEAPON_RIDER2")
        );
        assert_eq!(
            bike_after.rider_change.locomotor_set.as_deref(),
            Some("SET_NORMAL")
        );
        assert_eq!(
            bike_after.rider_change.locomotor_name.as_deref(),
            Some("CombatBikeGroundLocomotor"),
            "arrival binds the exact parsed normal primary rather than a name fallback"
        );
        assert_eq!(bike_after.movement.max_speed, 120.0);
        assert_eq!(
            bike_after.orders.command_set_override.as_deref(),
            Some("GLAVehicleCombatBikeDefaultCommandSet")
        );
        assert_eq!(bike_after.transit.passengers.combat_cycle_rider, 2);
        assert!(
            bike_after.armament.weapon.is_none(),
            "a RiderN without an authored WeaponSet does not invent a weapon"
        );
        assert_eq!(bike_after.veterancy.experience.level, VeterancyLevel::Elite);
        assert!(
            bike_after.status.selected,
            "selected incoming rider transfers selection to bike"
        );
        assert_eq!(
            game_logic.player_selected_objects(0),
            vec![bike_id],
            "RiderChange selection transfer preserves the player's selection roster too"
        );

        let old_after = game_logic
            .host_object(old_rider_id)
            .expect("ejected rider remains live");
        assert_eq!(old_after.transit.contained_by, None);
        assert_eq!(old_after.ai_state(), AIState::Idle);
        assert_eq!(old_after.veterancy.experience.level, VeterancyLevel::Veteran);
        let incoming_after = game_logic
            .host_object(incoming_rider_id)
            .expect("new rider remains contained");
        assert_eq!(incoming_after.transit.contained_by, Some(bike_id));
        assert_eq!(incoming_after.ai_state(), AIState::Docked);
        assert_eq!(incoming_after.veterancy.experience.level, VeterancyLevel::Rookie);
        assert!(!incoming_after.status.selected);

        // Generic host refresh is intentionally unable to replace the parsed
        // selected RiderN with a rider-name heuristic after the transaction.
        game_logic.refresh_combat_cycle_rider_weapon(bike_id);
        let bike_after_refresh = game_logic.host_object(bike_id).expect("bike after refresh");
        assert_eq!(bike_after_refresh.rider_change.active_slot, Some(2));
        assert_eq!(bike_after_refresh.transit.passengers.combat_cycle_rider, 2);
        assert_eq!(
            bike_after_refresh.rider_change.weapon_set.as_deref(),
            Some("WEAPON_RIDER2")
        );

        // C++ RiderChangeContain::onContaining chooseLocomotorSet(SET_SLUGGISH).
        assert!(game_logic.set_registered_object_position(slow_rider_id, bike_position));
        let frame = PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
        let target = frame
            .target_hint(bike_id)
            .expect("bike still a RiderChange target");
        context.target_presentation = Some(target);
        context.selected_presentation = frame.selected_unit_hints(&[slow_rider_id]);
        let terror_command = commands
            .process_mouse_input(&context, &[slow_rider_id], 0, None)
            .expect("Terrorist Enter after Rebel");

        assert!(matches!(
            terror_command.command_type,
            CommandType::Enter { target_id } if target_id == bike_id
        ));
        assert!(
            commands.execute_command(&terror_command, &mut game_logic) == CommandResult::Success
        );
        game_logic.update();
        let bike_sluggish = game_logic
            .host_object(bike_id)
            .expect("bike after SET_SLUGGISH enter");
        assert_eq!(bike_sluggish.contained_units(), vec![slow_rider_id]);
        assert_eq!(
            bike_sluggish.rider_change.locomotor_set.as_deref(),
            Some("SET_SLUGGISH")
        );
        assert_eq!(
            bike_sluggish.rider_change.locomotor_name.as_deref(),
            Some("CombatBikeTerroristGroundLocomotor")
        );
        // INIZH Locomotor.ini CombatBikeTerroristGroundLocomotor Speed=90
        // (";25% slower" than the 120 ground member bound by Rider2 above).
        assert!(
            (bike_sluggish.movement.max_speed - 90.0).abs() < 0.05,
            "SET_SLUGGISH must install the slow bike table, got {}",
            bike_sluggish.movement.max_speed
        );
    }

    #[test]
    fn physical_rmb_enters_empty_enemy_garrison_before_attack() {
        use crate::command_system::{CommandResult, CommandSystem};
        use crate::game_logic::AIState;

        let mut game_logic = GameLogic::new();
        ensure_player(&mut game_logic, 0, Team::USA);
        ensure_player(&mut game_logic, 1, Team::GLA);

        let infantry_id = ObjectId(811);
        let garrison_id = ObjectId(812);

        let mut infantry_template = ThingTemplate::new("TestRanger");
        infantry_template
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_health(100.0);
        infantry_template.transport.transport_slot_count = Some(1);
        let mut infantry = Object::new(infantry_template, infantry_id, Team::USA);
        infantry.owner_player_id = Some(0);
        // Make the alternate branch genuinely available: prior to this fix,
        // physical RMB classified this exact input as AttackObject before it
        // could reach Enter.
        infantry.armament.weapon = Some(Weapon::default());
        infantry.set_position(Vec3::ZERO);
        game_logic.add_object(infantry);

        let mut garrison_template = ThingTemplate::new("TestBunker");
        garrison_template
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_health(1_000.0);
        garrison_template.transport.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Garrison,
            slots: Some(5),
            admission: ContainAdmission::InfantryOnly,
            allow_allies_inside: true,
            allow_enemies_inside: true,
            allow_neutral_inside: true,
            ..ContainModuleMetadata::default()
        };
        let mut garrison = Object::new(garrison_template, garrison_id, Team::GLA);
        garrison.owner_player_id = Some(1);
        garrison.set_position(Vec3::new(40.0, 0.0, 0.0));
        game_logic.add_object(garrison);

        let frame = PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
        let target = frame
            .target_hint(garrison_id)
            .expect("the empty non-faction garrison must reach physical RMB input");
        assert!(
            target.is_enemy_of_local,
            "the garrison is controlled by player 1"
        );
        assert!(
            target.can_be_entered,
            "C++ permits entry into an empty enemy non-faction garrison"
        );
        let selected = frame.selected_unit_hints(&[infantry_id]);
        assert!(
            selected[0].can_attack,
            "the regression must distinguish Enter precedence from a move fallback"
        );

        let context = MouseCommandContext {
            world_position: Vec3::new(40.0, 0.0, 0.0),
            target_object: Some(garrison_id),
            target_presentation: Some(target),
            selected_presentation: selected,
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: Vec2::ZERO,
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: MouseButton::Right,
            modifier_keys: ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };

        let mut commands = CommandSystem::new();
        let command = commands
            .process_mouse_input(&context, &[infantry_id], 0, None)
            .expect("right click must create a command from frozen input");
        assert!(matches!(
            command.command_type,
            CommandType::Enter { target_id } if target_id == garrison_id
        ));
        assert_eq!(
            commands.execute_command(&command, &mut game_logic),
            CommandResult::Success,
            "the selected infantry must reach the same authority Enter path"
        );
        let infantry_after = game_logic
            .host_object(infantry_id)
            .expect("infantry remains live while approaching the garrison");
        assert_eq!(infantry_after.targeting.target, Some(garrison_id));
        assert_eq!(infantry_after.ai_state(), AIState::Entering);
    }

    #[test]
    fn physical_rmb_rejects_same_faction_other_player_transport() {
        use crate::command_system::CommandSystem;

        let mut game_logic = GameLogic::new();
        ensure_player(&mut game_logic, 0, Team::USA);
        ensure_player(&mut game_logic, 1, Team::USA);

        let rider_id = ObjectId(821);
        let transport_id = ObjectId(822);

        let mut rider_template = ThingTemplate::new("ExactOwnerRider");
        rider_template
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        rider_template.transport.transport_slot_count = Some(1);
        let mut rider = Object::new(rider_template, rider_id, Team::USA);
        rider.owner_player_id = Some(0);
        rider.set_position(Vec3::ZERO);
        game_logic.add_object(rider);

        let mut transport_template = ThingTemplate::new("ExactOwnerCarrier");
        transport_template
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(300.0);
        transport_template.transport.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Transport,
            slots: Some(3),
            admission: ContainAdmission::InfantryOnly,
            allow_allies_inside: true,
            allow_enemies_inside: true,
            allow_neutral_inside: true,
            ..ContainModuleMetadata::default()
        };
        let mut transport = Object::new(transport_template, transport_id, Team::USA);
        transport.owner_player_id = Some(1);
        transport.set_position(Vec3::new(40.0, 0.0, 0.0));
        game_logic.add_object(transport);

        assert!(
            !game_logic.can_unit_enter_normal_target(rider_id, transport_id),
            "two same-faction player slots must not share an ordinary transport"
        );

        let frame = PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
        let target = frame
            .target_hint(transport_id)
            .expect("transport reaches frozen RMB snapshot");
        assert!(
            !target.can_be_entered,
            "frozen input must reject the other player's empty transport too"
        );
        let selected = frame.selected_unit_hints(&[rider_id]);
        let context = MouseCommandContext {
            world_position: Vec3::new(40.0, 0.0, 0.0),
            target_object: Some(transport_id),
            target_presentation: Some(target),
            selected_presentation: selected,
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: Vec2::ZERO,
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: MouseButton::Right,
            modifier_keys: ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };
        let mut commands = CommandSystem::new();
        let command = commands
            .process_mouse_input(&context, &[rider_id], 0, None)
            .expect("RMB still yields an ordinary fallback command");
        assert!(
            !matches!(command.command_type, CommandType::Enter { .. }),
            "physical RMB must not emit Enter for another controller's transport"
        );
    }

    #[test]
    fn physical_rmb_rejects_rider_that_exceeds_remaining_transport_slots() {
        use crate::command_system::CommandSystem;

        let mut game_logic = GameLogic::new();
        ensure_player(&mut game_logic, 0, Team::USA);

        let existing_id = ObjectId(831);
        let heavy_rider_id = ObjectId(832);
        let transport_id = ObjectId(833);

        let mut heavy_template = ThingTemplate::new("WeightedRider");
        heavy_template
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(250.0);
        heavy_template.transport.transport_slot_count = Some(2);
        let mut existing = Object::new(heavy_template.clone(), existing_id, Team::USA);
        existing.owner_player_id = Some(0);
        game_logic.add_object(existing);
        let mut heavy_rider = Object::new(heavy_template, heavy_rider_id, Team::USA);
        heavy_rider.owner_player_id = Some(0);
        heavy_rider.set_position(Vec3::ZERO);
        game_logic.add_object(heavy_rider);

        let mut transport_template = ThingTemplate::new("WeightedCarrier");
        transport_template
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(300.0);
        transport_template.transport.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Transport,
            slots: Some(3),
            admission: ContainAdmission::AnyMobile,
            allow_allies_inside: true,
            allow_enemies_inside: true,
            allow_neutral_inside: true,
            ..ContainModuleMetadata::default()
        };
        let mut transport = Object::new(transport_template, transport_id, Team::USA);
        transport.owner_player_id = Some(0);
        transport.set_position(Vec3::new(40.0, 0.0, 0.0));
        assert!(transport.add_occupant(existing_id));
        game_logic.add_object(transport);

        assert!(
            !game_logic.can_unit_enter_normal_target(heavy_rider_id, transport_id),
            "two used slots plus a two-slot rider must not fit in Slots=3"
        );

        let frame = PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
        let target = frame
            .target_hint(transport_id)
            .expect("transport reaches frozen RMB snapshot");
        assert_eq!(target.enter_available_capacity, 1);
        assert!(target.enter_uses_transport_slots);
        let selected = frame.selected_unit_hints(&[heavy_rider_id]);
        let context = MouseCommandContext {
            world_position: Vec3::new(40.0, 0.0, 0.0),
            target_object: Some(transport_id),
            target_presentation: Some(target),
            selected_presentation: selected,
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: Vec2::ZERO,
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: MouseButton::Right,
            modifier_keys: ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };
        let mut commands = CommandSystem::new();
        let command = commands
            .process_mouse_input(&context, &[heavy_rider_id], 0, None)
            .expect("RMB still yields an ordinary fallback command");
        assert!(
            !matches!(command.command_type, CommandType::Enter { .. }),
            "frozen physical RMB must compare rider slot cost before emitting Enter"
        );
    }
}
