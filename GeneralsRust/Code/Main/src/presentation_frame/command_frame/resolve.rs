//! Translate an offered button to a match command. No wire or renderer types
//! cross this boundary. The executor remains responsible for applying orders.
use super::{
    CommandAim as Aim, CommandExecutor, CommandFrame, CommandKind, CommandType, GameLogic,
    ObjectId, PowerTarget,
};
use anyhow::{Result, bail, ensure};
use generals_sim::command::{WeaponSlot, WeaponTarget};
use glam::Vec3;

impl CommandFrame {
    /// ControlBarCommandProcessing.cpp resolves the authored command at
    /// dispatch, including the original caster and the current target.
    pub(crate) fn resolve(
        &self,
        world: &GameLogic,
        object_id: ObjectId,
        name: &str,
        pos: Option<Vec3>,
        target_id: Option<ObjectId>,
    ) -> Result<CommandType> {
        ensure!(self.belongs_to(world), "Command belongs to another match");
        let pf = self.frame();
        let panel = self.panel();

        ensure!(pos.is_none_or(|p| p.is_finite()), "Invalid position");
        if object_id.0 == 0
            && let Some(button) = panel.promotions.iter().find(|b| b.command_name == name)
        {
            ensure!(
                Aim::None.accepts(pos.is_some(), target_id.is_some()),
                "Choose a valid target"
            );
            ensure!(
                button.enabled
                    && world.player_can_purchase_science(pf.local.player_id, &button.science),
                "Promotion no longer available"
            );
            return Ok(CommandType::PurchaseScience {
                science_name: button.science.clone(),
            });
        }

        let Some(offer) = panel.command(object_id, name) else {
            bail!("Command no longer available")
        };
        ensure!(
            offer.enabled,
            "Command unavailable ({})",
            offer.status.label()
        );
        ensure!(
            offer.aim().accepts(pos.is_some(), target_id.is_some()),
            "Choose a valid target"
        );
        ensure!(
            world
                .host_object(object_id)
                .is_some_and(|actor| actor.is_alive()
                    && !actor.status.sold
                    && actor.owner_player_id == Some(pf.local.player_id)),
            "Caster no longer available"
        );
        if matches!(offer.kind, CommandKind::Cancel { .. }) {
            return self
                .cancel_order(world, object_id, name)
                .ok_or_else(|| anyhow::anyhow!("Queue entry no longer available"));
        }
        let target = if let Some(id) = target_id {
            PowerTarget::Object(id)
        } else if let Some(p) = pos {
            PowerTarget::Location(p)
        } else {
            PowerTarget::None
        };
        if matches!(offer.kind, CommandKind::Power | CommandKind::Superweapon) {
            return self
                .power_order(world, object_id, name, target)
                .ok_or_else(|| anyhow::anyhow!("Power or target no longer available"));
        }
        let Some(def) = pf.command_button_definition(name) else {
            bail!("Missing command definition")
        };
        if let PowerTarget::Object(id) = &target {
            ensure!(
                self.accepts_object(world, object_id, *id, def.options_bits),
                "Target no longer available"
            );
        }
        let order = match def.command.to_ascii_uppercase().as_str() {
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
            "DOZER_CONSTRUCT" => {
                // PlaceEventTranslator.cpp:160–164 keeps the armed builder. Check
                // its current production rules before testing the ground location.
                use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
                use game_engine::common::system::build_assistant::CanMakeType;
                let location = pos.ok_or_else(|| anyhow::anyhow!("Missing build site"))?;
                ensure!(
                    world.can_make_unit_for_place(object_id, &def.object) == CanMakeType::Ok,
                    "Builder cannot construct this structure"
                );
                ensure!(
                    world.legal_build_code_at_for_builder(
                        pf.local_team(),
                        location,
                        &def.object,
                        Some(object_id),
                    ) == LBC_OK,
                    "Invalid build site"
                );
                CommandType::DozerConstruct {
                    orientation: world.placement_preview_facts(&def.object).0,
                    template_name: def.object,
                    location,
                }
            }
            "UNIT_BUILD" => {
                // ControlBarCommandProcessing.cpp:370–413 checks the live
                // factory again before appending MSG_QUEUE_UNIT_CREATE.
                ensure!(
                    world.can_make_unit_ok(object_id, &def.object),
                    "Factory cannot train this unit"
                );
                CommandType::QueueUnitCreate {
                    template_name: def.object,
                    quantity: 1,
                }
            }
            "PLAYER_UPGRADE" | "OBJECT_UPGRADE" => {
                ensure!(
                    CommandExecutor::can_queue_upgrade(
                        world,
                        object_id,
                        pf.local.player_id,
                        &def.upgrade,
                    ),
                    "Upgrade no longer available"
                );
                CommandType::QueueUpgrade {
                    upgrade_name: def.upgrade,
                }
            }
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
}
