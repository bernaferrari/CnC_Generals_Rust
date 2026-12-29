//! Contextual commands are resolved twice, first for display and again when
//! issuing the order. Never accept weapon slots, upgrade IDs or cooldowns
//! supplied by a client.
use anyhow::{Result, bail, ensure};
use generals_main::command_executor::CommandExecutor;
use generals_main::game_logic::{GameLogic, ObjectId};
use generals_main::presentation_frame::PresentationFrame;
use generals_main::ui::UnitCommandAvailability;
use generals_sim::command::{
    CommandType, PowerTarget, SpecialPowerType, WeaponSlot, WeaponTarget,
    special_power_is_location_target_only, special_power_is_no_target,
    special_power_type_from_template_name,
};
use glam::Vec3;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Aim {
    None,
    Ground,
    Object,
    Either,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub source_id: u32,
    pub name: String,
    pub label: String,
    pub kind: &'static str,
    pub target: Aim,
    pub enabled: bool,
    pub status: &'static str,
    pub progress: Option<f32>,
    pub cost: Option<u32>,
}

fn aim(bits: u32) -> Aim {
    match (bits & 15 != 0, bits & 32 != 0) {
        (true, true) => Aim::Either,
        (true, false) => Aim::Object,
        (false, true) => Aim::Ground,
        _ => Aim::None,
    }
}

fn superweapon(p: &SpecialPowerType) -> bool {
    use SpecialPowerType::*;
    matches!(
        p,
        NuclearMissile
            | NukeNeutronMissile
            | SuperweaponNeutronMissile
            | ParticleCannon
            | SuperweaponParticleCannon
            | LaserCannon
            | ScudStorm
    )
}

fn strip(pf: &PresentationFrame, world: &GameLogic, out: &mut Vec<Action>, global_only: bool) {
    let Some(id) = pf.control_bar_selection_panel().primary_object_id else {
        return;
    };
    let Some(o) = pf.objects.iter().find(|o| {
        o.id == id
            && pf.is_owned_by_local(o)
            && !o.stealth.masked
            && !o.destroyed
            && !o.construction.sold
            && !o.selection.unselectable
    }) else {
        return;
    };
    for button in pf.unit_command_buttons() {
        use UnitCommandAvailability::*;
        let status = match button.availability {
            Hidden => continue,
            Restricted => "Restricted",
            NotReady => "Charging",
            CantAfford => "Insufficient funds",
            Active => "Active",
            Available if !button.enabled => "Unavailable",
            Available => "",
        };
        let Some(def) = pf.command_button_definition(&button.command_name) else {
            continue;
        };
        let mut a = Action {
            source_id: id.0,
            name: button.command_name,
            label: def.name,
            kind: "order",
            target: aim(def.options_bits),
            enabled: button.enabled,
            progress: None,
            status,
            cost: None,
        };
        match def.command.to_ascii_uppercase().as_str() {
            "SPECIAL_POWER"
            | "SPECIAL_POWER_FROM_SHORTCUT"
            | "SPECIAL_POWER_CONSTRUCT"
            | "SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT" => {
                let Some(template) = def.special_power_template else {
                    continue;
                };
                let Some(power) = special_power_type_from_template_name(&template) else {
                    continue;
                };
                a.kind = if superweapon(&power) {
                    "superweapon"
                } else {
                    "power"
                };
                if special_power_is_location_target_only(&power) || a.kind == "superweapon" {
                    a.target = Aim::Ground;
                } else if a.target == Aim::None && !special_power_is_no_target(&power) {
                    a.target = Aim::Object;
                }
                if let Some(state) = o
                    .special_power.module_states
                    .iter()
                    .find(|s| s.template_name.eq_ignore_ascii_case(&template))
                {
                    a.progress = Some(state.percent_ready.clamp(0., 1.));
                    if !state.ready || state.in_use || state.detonate_without_charges {
                        a.enabled = false;
                        a.status = if state.in_use {
                            "In use"
                        } else if state.detonate_without_charges {
                            "No charges"
                        } else {
                            "Charging"
                        };
                    }
                }
                // A full module timer alone does not imply the controlling
                // player has the required science or shared timer.
                if a.enabled && !world.is_special_power_ready_for(id, &power) {
                    a.enabled = false;
                    a.status = "Restricted";
                }
                a.label = template;
            }
            "UNIT_BUILD" | "DOZER_CONSTRUCT" if !def.object.is_empty() => {
                a.kind = if def.command.eq_ignore_ascii_case("UNIT_BUILD") {
                    "train"
                } else {
                    "build"
                };
                a.label = def.object;
                if let Some(c) = pf
                    .commands.can_make_cameos
                    .iter()
                    .find(|c| c.template_name == a.label)
                {
                    if c.buildable_hidden {
                        continue;
                    }
                    a.cost = c.build_cost;
                    a.enabled &= c.available;
                    if !c.available && a.status.is_empty() {
                        a.status = "Unavailable";
                    }
                }
            }
            "PLAYER_UPGRADE" | "OBJECT_UPGRADE" if !def.upgrade.is_empty() => {
                a.kind = "upgrade";
                a.label = def.upgrade;
                let cost = CommandExecutor::upgrade_cost_supplies(world, &a.label);
                a.cost = Some(cost);
                let same = |name: &String| name.eq_ignore_ascii_case(&a.label);
                let player_upgrade = def.command.eq_ignore_ascii_case("PLAYER_UPGRADE");
                // The strip can report CantAfford for a duplicate. Prefer
                // the explicit completion and queue facts when present.
                if o.applied_upgrades.iter().any(same)
                    || (player_upgrade && pf.local.completed_upgrades.iter().any(same))
                {
                    a.enabled = false;
                    a.status = "Researched";
                    a.cost = None;
                } else if o
                    .production.queue
                    .iter()
                    .any(|q| q.is_upgrade && same(&q.template_name))
                    || (player_upgrade && pf.local.queued_upgrades.iter().any(same))
                {
                    a.enabled = false;
                    a.status = "Queued";
                    a.cost = None;
                } else if cost > pf.local.supplies {
                    a.enabled = false;
                    a.status = "Insufficient funds";
                } else if button.availability == CantAfford {
                    a.status = "Unavailable";
                }
            }
            "SET_RALLY_POINT" => a.target = Aim::Ground,
            "FIRE_WEAPON" => a.kind = "weapon",
            "DOZER_CONSTRUCT_CANCEL"
            | "SELL"
            | "EVACUATE"
            | "HACK_INTERNET"
            | "TOGGLE_OVERCHARGE"
            | "SWITCH_WEAPON"
            | "EXECUTE_RAILED_TRANSPORT" => {}
            _ => continue,
        }
        if !global_only || a.kind == "superweapon" {
            out.push(a);
        }
    }
    if !global_only {
        for (index, item) in o.production.queue.iter().enumerate() {
            out.push(Action {
                source_id: id.0,
                name: format!("queue/{index}/{}", item.template_name),
                label: item.template_name.clone(),
                target: Aim::None,
                kind: "cancel",
                enabled: true,
                status: "Cancel",
                progress: Some(item.progress_ratio.clamp(0., 1.)),
                cost: None,
            });
        }
    }
}

pub fn actions(pf: &PresentationFrame, world: &GameLogic) -> Vec<Action> {
    if !pf.local.is_alive || pf.match_info.match_over {
        return vec![];
    }
    let mut out = Vec::new();
    if !pf.selected.is_empty() {
        strip(pf, world, &mut out, false);
    }
    for button in pf.purchase_science_buttons() {
        let Some(def) = pf.command_button_definition(&button.command_name) else {
            continue;
        };
        let Some(science) = def.science_required.first() else {
            continue;
        };
        let enabled =
            button.is_enabled && world.player_can_purchase_science(pf.local.player_id, science);
        out.push(Action {
            source_id: 0, // Player command. No actor is selected or issued an order.
            name: button.command_name.clone(),
            kind: "promotion",
            label: science.clone(),
            target: Aim::None,
            enabled,
            status: if button.is_purchased {
                "Acquired"
            } else if enabled {
                "Unlock"
            } else {
                "Locked"
            },
            progress: None,
            cost: None,
        });
    }
    // A shortcut is the caster's actual CommandSet button. Reuse the same
    // science, disabled-state, map override and power checks as selection.
    let mut single = None;
    for o in pf.objects.iter().filter(|o| {
        o.is_structure
            && pf.is_owned_by_local(o)
            && !o.destroyed
            && !o.construction.sold
            && !o.construction.under_construction
            && !o.stealth.masked
    }) {
        if !o.special_power.module_states.iter().any(|s| {
            special_power_type_from_template_name(&s.template_name)
                .as_ref()
                .is_some_and(superweapon)
        }) || out
            .iter()
            .any(|a| a.source_id == o.id.0 && a.kind == "superweapon")
        {
            continue;
        }
        let f = single.get_or_insert_with(|| pf.clone());
        f.selected.clear();
        f.selected.push(o.id);
        strip(f, world, &mut out, true);
    }
    out
}

pub fn resolve(
    pf: &PresentationFrame,
    world: &GameLogic,
    source: u32,
    name: &str,
    location: Option<[f32; 3]>,
    target_id: Option<u32>,
) -> Result<CommandType> {
    let Some(a) = actions(pf, world)
        .into_iter()
        .find(|a| a.source_id == source && a.name == name)
    else {
        bail!("Command no longer available")
    };
    ensure!(a.enabled, "Command unavailable ({})", a.status);
    let pos = location.map(Vec3::from_array);
    ensure!(pos.is_none_or(|p| p.is_finite()), "Invalid position");
    ensure!(
        match a.target {
            Aim::None => pos.is_none() && target_id.is_none(),
            Aim::Ground => pos.is_some() && target_id.is_none(),
            Aim::Object => pos.is_none() && target_id.is_some(),
            Aim::Either => pos.is_some() != target_id.is_some(),
        },
        "Choose a valid target"
    );
    if a.kind == "promotion" {
        return Ok(CommandType::PurchaseScience {
            science_name: a.label,
        });
    }
    if a.kind == "cancel" {
        let queue_index = name
            .split('/')
            .nth(1)
            .ok_or_else(|| anyhow::anyhow!("Missing queue index"))?
            .parse()?;
        return Ok(CommandType::CancelProductionAtIndex { queue_index });
    }
    let Some(def) = pf.command_button_definition(name) else {
        bail!("Missing command definition")
    };
    let target = if let Some(id) = target_id {
        let Some(o) = pf.objects.iter().find(|o| {
            o.id.0 == id
                && !o.destroyed
                && !o.construction.sold
                && !o.stealth.masked
                && !pf.local_viewer_hides_stealthed(o)
        }) else {
            bail!("Target unavailable")
        };
        ensure!(
            pf.fow_shell_bypass
                || pf.is_owned_by_local(o)
                || pf.visibility.fow_grid.state_at_world_xy(o.position.x, o.position.z)
                    == generals_main::fow_rendering::PresentationFowGrid::CELL_VISIBLE,
            "Target obscured"
        );
        let mask = def.options_bits & 7;
        let relation = if pf.is_allied_with_local(o) {
            4
        } else if o.team == generals_main::game_logic::Team::Neutral {
            2
        } else {
            1
        };
        ensure!(
            mask == 0 || mask & relation != 0,
            "Invalid target allegiance"
        );
        PowerTarget::Object(o.id)
    } else if let Some(p) = pos {
        PowerTarget::Location(p)
    } else {
        PowerTarget::None
    };
    let object_id = ObjectId(source);
    let order = match def.command.to_ascii_uppercase().as_str() {
        "SPECIAL_POWER"
        | "SPECIAL_POWER_FROM_SHORTCUT"
        | "SPECIAL_POWER_CONSTRUCT"
        | "SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT" => CommandType::DoSpecialPowerWithMetadata {
            power_type: special_power_type_from_template_name(&a.label)
                .ok_or_else(|| anyhow::anyhow!("Unsupported power"))?,
            special_power_name: a.label,
            command_button_name: a.name,
            options_bits: def.options_bits,
            source_object_id: source,
            target,
        },
        "FIRE_WEAPON" => CommandType::DoWeapon {
            weapon_slot: match def.weapon_slot as u8 {
                1 => WeaponSlot::Secondary,
                2 => WeaponSlot::Tertiary,
                _ => WeaponSlot::Primary,
            },
            max_shots_to_fire: def.max_shots_to_fire,
            target: match target {
                PowerTarget::Object(id) => WeaponTarget::Object(id),
                PowerTarget::Location(p) => WeaponTarget::Location(p),
                _ => WeaponTarget::None,
            },
        },
        "SET_RALLY_POINT" => CommandType::SetRallyPoint {
            location: pos.ok_or_else(|| anyhow::anyhow!("Missing rally point"))?,
        },
        "UNIT_BUILD" => CommandType::QueueUnitCreate {
            template_name: def.object,
            quantity: 1,
        },
        "PLAYER_UPGRADE" | "OBJECT_UPGRADE" => CommandType::QueueUpgrade {
            upgrade_name: def.upgrade,
        },
        "SELL" => CommandType::Sell { object_id },
        "DOZER_CONSTRUCT_CANCEL" => CommandType::DozerCancelConstruct { object_id },
        "EVACUATE" => CommandType::Evacuate,
        "HACK_INTERNET" => CommandType::HackInternet,
        "TOGGLE_OVERCHARGE" => CommandType::ToggleOvercharge,
        "SWITCH_WEAPON" => CommandType::SwitchWeapons {
            slot: def.weapon_slot as u8,
        },
        "EXECUTE_RAILED_TRANSPORT" => CommandType::ExecuteRailedTransport,
        _ => bail!("Unsupported command"),
    };
    Ok(order)
}

#[cfg(test)]
mod tests;
