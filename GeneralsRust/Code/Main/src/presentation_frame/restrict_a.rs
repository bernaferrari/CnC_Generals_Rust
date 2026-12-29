//! C++ ControlBarCommand.cpp:1375-1444, 1488-1503 live-host residual.
//!
//! Strategy Center Stop OPTION_ONE, ExecuteRailedTransport dock, special-power
//! in-use, BattlePlan Active, Overcharge Active.

use super::*;
use crate::game_logic::host_strategy_center::{
    HostBattlePlan, HostBattlePlanTransition, is_strategy_center_template,
};
use crate::game_logic::{GameLogic, KindOf};
use crate::ui::UnitCommandButton;

/// Frozen Strategy Center, transport dock, and mine-clearance availability.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PresentationRestrictA {
    pub has_battle_plan_update: bool,
    pub active_bombardment: bool,
    pub desired_bombardment: bool,
    pub desired_hold_the_line: bool,
    pub desired_search_and_destroy: bool,
    pub dock_open: bool,
    #[serde(default)]
    pub mine_clearing_weapon_set: bool,
}

impl PresentationRestrictA {
    fn from_logic_object<'a>(
        logic: &GameLogic,
        id: crate::game_logic::ObjectId,
        template_name: &str,
        kinds: impl Iterator<Item = &'a KindOf>,
    ) -> Self {
        let is_center = is_strategy_center_template(template_name)
            || kinds.copied().any(|k| k == KindOf::FSStrategyCenter);
        let door = logic.battle_plans().door_state_for_center(id);
        let active = door
            .filter(|s| s.status == HostBattlePlanTransition::Active)
            .and_then(|s| s.door_plan);
        let desired = door.and_then(|s| s.desired_plan.or(s.door_plan));
        let object = logic.host_object(id);
        let dock_open = object
            .map(|obj| obj.is_railed_transport() && !obj.transit.railed_transit.in_transit)
            .unwrap_or(false);
        Self {
            has_battle_plan_update: is_center,
            active_bombardment: active == Some(HostBattlePlan::Bombardment),
            desired_bombardment: desired == Some(HostBattlePlan::Bombardment),
            desired_hold_the_line: desired == Some(HostBattlePlan::HoldTheLine),
            desired_search_and_destroy: desired == Some(HostBattlePlan::SearchAndDestroy),
            dock_open,
            mine_clearing_weapon_set: object.is_some_and(|object| object.test_weapon_condition(8)),
        }
    }
}

impl PresentationFrame {
    pub(crate) fn stamp_restrict_a(&mut self, logic: &GameLogic) {
        let selected = self.command_strip_selected_objects();
        let facts = |object: &RenderableObject| {
            PresentationRestrictA::from_logic_object(
                logic,
                object.id,
                &object.template_name,
                object.kind_of.iter(),
            )
        };
        let primary = selected
            .first()
            .map_or_else(PresentationRestrictA::default, |o| facts(o));
        let others = selected
            .into_iter()
            .skip(1)
            .map(|object| (object.id, facts(object)))
            .collect();
        self.commands.restrict_a = primary;
        self.commands.selected_restrict_a = others;
    }

    /// C++ getCommandAvailability restrict-A residual on the live command strip.
    pub fn apply_host_restrict_a_command_strip(
        &self,
        cmds: &mut [UnitCommandButton],
        ro: &RenderableObject,
    ) {
        for cmd in cmds.iter_mut() {
            match host_restrict_a_command_state(&cmd.command_name, &self.commands.restrict_a, ro) {
                HostRestrictAState::Restricted => cmd.enabled = false,
                HostRestrictAState::Available | HostRestrictAState::Active => {}
            }
        }
    }

    #[cfg(feature = "game_client")]
    pub fn stamp_host_restrict_a_availability(
        &self,
        residual: &mut game_client::gui::control_bar::PresentationAvailabilityResidual,
        primary: Option<&RenderableObject>,
    ) {
        residual.dock_open = self.commands.restrict_a.dock_open;
        residual.has_battle_plan_update = self.commands.restrict_a.has_battle_plan_update;
        residual.active_battle_plan_bombardment = self.commands.restrict_a.active_bombardment;
        residual.battle_plan_bombardment = self.commands.restrict_a.desired_bombardment;
        residual.battle_plan_hold_the_line = self.commands.restrict_a.desired_hold_the_line;
        residual.battle_plan_search_and_destroy = self.commands.restrict_a.desired_search_and_destroy;
        if let Some(ro) = primary {
            residual.overcharge_active = ro.power.overcharge_enabled;
            residual.special_power_in_use =
                ro.orders.using_ability && !self.commands.restrict_a.has_battle_plan_update;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostRestrictAState {
    Available,
    Restricted,
    Active,
}

fn host_restrict_a_command_state(
    command_name: &str,
    restrict: &PresentationRestrictA,
    ro: &RenderableObject,
) -> HostRestrictAState {
    let n = command_name.to_ascii_lowercase();
    if n.contains("executerailedtransport") || n.ends_with("railedtransport") {
        return if restrict.dock_open {
            HostRestrictAState::Available
        } else {
            HostRestrictAState::Restricted
        };
    }
    if n.contains("toggleovercharge") {
        return if ro.power.overcharge_enabled {
            HostRestrictAState::Active
        } else {
            HostRestrictAState::Available
        };
    }
    if n.contains("initiatebattleplanbombardment") || n.contains("battleplanbombardment") {
        return if restrict.desired_bombardment {
            HostRestrictAState::Active
        } else {
            HostRestrictAState::Available
        };
    }
    if n.contains("initiatebattleplanholdtheline") || n.contains("battleplanholdtheline") {
        return if restrict.desired_hold_the_line {
            HostRestrictAState::Active
        } else {
            HostRestrictAState::Available
        };
    }
    if n.contains("initiatebattleplansearchanddestroy") || n.contains("battleplansearchanddestroy")
    {
        return if restrict.desired_search_and_destroy {
            HostRestrictAState::Active
        } else {
            HostRestrictAState::Available
        };
    }
    if restrict.has_battle_plan_update && n.contains("stop") {
        // C++ STOP OPTION_ONE: Restricted unless PLANSTATUS_BOMBARDMENT.
        return if restrict.active_bombardment {
            HostRestrictAState::Available
        } else {
            HostRestrictAState::Restricted
        };
    }
    if ro.orders.using_ability && host_restrict_a_is_special_command(&n) {
        return HostRestrictAState::Restricted;
    }
    HostRestrictAState::Available
}

fn host_restrict_a_is_special_command(n: &str) -> bool {
    n.contains("specialpower")
        || n.contains("capturebuilding")
        || n.contains("stealcash")
        || n.contains("disablevehicle")
        || n.contains("hackerdisable")
        || n.contains("snipe")
        || n.contains("planttimed")
        || n.contains("plantremote")
        || n.contains("detonateremote")
        || n.contains("boobytrap")
        || n.contains("hijack")
        || n.contains("sabotage")
}

#[cfg(test)]
mod restrict_a_tests {
    use super::*;
    use crate::game_logic::{Team, ThingTemplate};

    fn button(name: &str, enabled: bool) -> UnitCommandButton {
        UnitCommandButton {
            command_name: name.into(),
            enabled,
            ..Default::default()
        }
    }

    #[test]
    fn strategy_center_stop_restricted_unless_bombardment() {
        let mut ro = sample_ro("AmericaStrategyCenter");
        ro.is_structure = true;
        let mut restrict = PresentationRestrictA {
            has_battle_plan_update: true,
            ..PresentationRestrictA::default()
        };
        let mut cmds = vec![
            button("Command_Stop", true),
            button("Command_InitiateBattlePlanHoldTheLine", true),
        ];
        apply_strip(&restrict, &ro, &mut cmds);
        assert!(!cmds[0].enabled);
        restrict.active_bombardment = true;
        cmds[0].enabled = true;
        apply_strip(&restrict, &ro, &mut cmds);
        assert!(cmds[0].enabled);
    }

    #[test]
    fn railed_transport_restricted_when_dock_closed() {
        let ro = sample_ro("AmericaRailedTransport");
        let mut restrict = PresentationRestrictA::default();
        let mut cmds = vec![button("Command_ExecuteRailedTransport", true)];
        apply_strip(&restrict, &ro, &mut cmds);
        assert!(!cmds[0].enabled);
        restrict.dock_open = true;
        cmds[0].enabled = true;
        apply_strip(&restrict, &ro, &mut cmds);
        assert!(cmds[0].enabled);
    }

    #[test]
    fn special_in_use_and_overcharge_active() {
        let mut ro = sample_ro("AmericaInfantryColonelBurton");
        ro.orders.using_ability = true;
        let restrict = PresentationRestrictA::default();
        let mut cmds = vec![
            button("Command_PlantTimedDemoCharge", true),
            button("Command_ToggleOvercharge", true),
        ];
        apply_strip(&restrict, &ro, &mut cmds);
        assert!(!cmds[0].enabled);
        assert!(cmds[1].enabled);

        ro.orders.using_ability = false;
        ro.power.overcharge_enabled = true;
        cmds[0].enabled = true;
        apply_strip(&restrict, &ro, &mut cmds);
        assert!(cmds[0].enabled);
        assert_eq!(
            host_restrict_a_command_state("Command_ToggleOvercharge", &restrict, &ro),
            HostRestrictAState::Active
        );
        assert_eq!(
            host_restrict_a_command_state(
                "Command_InitiateBattlePlanBombardment",
                &PresentationRestrictA {
                    desired_bombardment: true,
                    ..PresentationRestrictA::default()
                },
                &ro
            ),
            HostRestrictAState::Active
        );
    }

    #[test]
    fn from_logic_stamps_strategy_center_and_dock() {
        let mut logic = GameLogic::new();
        let mut center = ThingTemplate::new("AmericaStrategyCenter");
        center.add_kind_of(KindOf::Structure);
        center.add_kind_of(KindOf::FSStrategyCenter);
        center.add_kind_of(KindOf::Selectable);
        center.set_health(1500.0);
        logic
            .definitions.templates
            .insert("AmericaStrategyCenter".into(), center);
        let mut ferry = ThingTemplate::new("AmericaRailedTransport");
        ferry.add_kind_of(KindOf::Vehicle);
        ferry.add_kind_of(KindOf::Selectable);
        ferry.docking.dock_kind = crate::game_logic::DockKind::RailedTransport;
        ferry.set_health(200.0);
        logic
            .definitions.templates
            .insert("AmericaRailedTransport".into(), ferry);

        let cid = logic
            .create_object("AmericaStrategyCenter", Team::USA, glam::Vec3::ZERO)
            .expect("center");
        let fid = logic
            .create_object(
                "AmericaRailedTransport",
                Team::USA,
                glam::Vec3::new(10.0, 0.0, 0.0),
            )
            .expect("ferry");
        if let Some(o) = logic.host_object_mut(cid) {
            o.status.selected = true;
        }
        if let Some(p) = logic.get_player_mut(0) {
            p.selected_objects = vec![cid];
        }
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert!(frame.commands.restrict_a.has_battle_plan_update);
        assert!(!frame.commands.restrict_a.active_bombardment);
        assert!(!frame.commands.restrict_a.dock_open);

        if let Some(o) = logic.host_object_mut(cid) {
            o.status.selected = false;
        }
        if let Some(o) = logic.host_object_mut(fid) {
            o.status.selected = true;
            o.transit.railed_transit.in_transit = false;
        }
        if let Some(p) = logic.get_player_mut(0) {
            p.selected_objects = vec![fid];
        }
        let ferry_frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert!(ferry_frame.commands.restrict_a.dock_open);
        if let Some(o) = logic.host_object_mut(fid) {
            o.transit.railed_transit.in_transit = true;
        }
        let closed = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert!(!closed.commands.restrict_a.dock_open);
    }

    fn sample_ro(name: &str) -> RenderableObject {
        let frame = PresentationFrame::try_build_from_logic(&mut GameLogic::new(), 0).unwrap();
        let mut ro = frame
            .objects
            .first()
            .cloned()
            .unwrap_or_else(|| panic_empty_ro());
        ro.template_name = name.into();
        ro.orders.using_ability = false;
        ro.power.overcharge_enabled = false;
        ro
    }

    fn panic_empty_ro() -> RenderableObject {
        // Empty world still builds a default-shaped frame; fall back via a dummy unit.
        let mut logic = GameLogic::new();
        let mut t = ThingTemplate::new("RestrictADummy");
        t.add_kind_of(KindOf::Infantry);
        t.add_kind_of(KindOf::Selectable);
        t.set_health(10.0);
        logic.definitions.templates.insert("RestrictADummy".into(), t);
        let id = logic
            .create_object("RestrictADummy", Team::USA, glam::Vec3::ZERO)
            .expect("dummy");
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        frame
            .objects
            .into_iter()
            .find(|o| o.id == id)
            .expect("dummy ro")
    }

    fn apply_strip(
        restrict: &PresentationRestrictA,
        ro: &RenderableObject,
        cmds: &mut [UnitCommandButton],
    ) {
        for cmd in cmds.iter_mut() {
            if host_restrict_a_command_state(&cmd.command_name, restrict, ro)
                == HostRestrictAState::Restricted
            {
                cmd.enabled = false;
            }
        }
    }
}
