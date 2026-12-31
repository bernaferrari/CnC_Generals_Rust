//! Command facts for clients whose local selection can lead the next logic tick.
//! Capture these together under one match borrow. Displaying the same frame again
//! must not resample the player's balance, shared timers or upgrade catalog.

use super::{GameLogic, ObjectId, PresentationFrame, RenderableObject};
use crate::command_executor::CommandExecutor;
use crate::command_system::{ButtonPower, CommandType, PowerTarget};
use generals_sim::command::{SpecialPowerType, special_power_type_from_template_name};

use game_engine::common::ini::ini_command_button::CommandButton;
use generals_presentation::UnitCommandButton;
pub use generals_presentation::command::{
    CasterCommands, CommandAim, CommandOffer, PromotionOffer,
};
use generals_presentation::command::{CommandKind, CommandPanel, CommandStatus};

/// Bind the match's immutable command and upgrade catalogs before the native
/// bar resolves a frame or dispatches input. Neither catalog holds live units.
#[cfg(feature = "game_client")]
pub fn bind_control_bar_definitions(
    logic: &GameLogic,
    bar: &mut game_client::gui::control_bar::ControlBar,
) {
    bar.set_receiving_upgrade_definitions(
        &logic.definitions.map_definitions.upgrade_definitions,
        logic
            .definitions
            .object_content
            .receiving_module_content
            .as_ref()
            .map(|content| content.action_definitions_shared()),
    );
}

fn button_power(definition: &CommandButton) -> Option<ButtonPower> {
    ButtonPower::from_template(
        definition.special_power_template.as_deref()?,
        definition.options_bits,
    )
}

fn power_aim(power: &ButtonPower, authored: CommandAim) -> CommandAim {
    use generals_sim::command::{
        special_power_is_location_target_only, special_power_is_no_target,
    };
    match power {
        ButtonPower::PlantBoobyTrap => CommandAim::Object,
        ButtonPower::BattlePlan(_) => CommandAim::None,
        ButtonPower::Named(p) if is_superweapon(p) || special_power_is_location_target_only(p) => {
            CommandAim::Ground
        }
        ButtonPower::Named(p) if authored == CommandAim::None && !special_power_is_no_target(p) => {
            CommandAim::Object
        }
        _ => authored,
    }
}

/// ControlBarCommand.cpp:993–1516. Bind the strip to its caster and the
/// frame's own catalog, then discard the INI definition from the client view.
fn capture_offer(
    logic: &GameLogic,
    frame: &PresentationFrame,
    caster: &RenderableObject,
    button: UnitCommandButton,
    shortcut: bool,
) -> Option<CommandOffer> {
    use CommandKind as Kind;
    use CommandStatus as Status;

    if button.command_name.is_empty() {
        return None;
    }
    let def = frame.command_button_definition(&button.command_name)?;
    let power = button_power(&def);
    let launcher = matches!(&power, Some(ButtonPower::Named(p)) if is_superweapon(p));
    if shortcut && !launcher {
        return None;
    }
    let mut offer =
        CommandOffer::from_button(button, def.name, CommandAim::from_options(def.options_bits))?;
    match def.command.to_ascii_uppercase().as_str() {
        "SPECIAL_POWER"
        | "SPECIAL_POWER_FROM_SHORTCUT"
        | "SPECIAL_POWER_CONSTRUCT"
        | "SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT" => {
            let template = def.special_power_template?;
            let power = power?;
            offer.kind = if launcher {
                Kind::Superweapon
            } else {
                Kind::Power
            };
            offer.target = power_aim(&power, offer.target);
            let module = caster
                .special_power
                .module_states
                .iter()
                .find(|s| s.template_name.eq_ignore_ascii_case(&template));
            offer.apply_power_state(
                module,
                def.options.contextual_animates,
                power.ready_for(logic, caster.id),
            );
            // Each strategy has a distinct button, but shares a single module.
            if !matches!(power, ButtonPower::BattlePlan(_)) {
                offer.label = template;
            }
        }
        "UNIT_BUILD" | "DOZER_CONSTRUCT" if !def.object.is_empty() => {
            offer.kind = if def.command.eq_ignore_ascii_case("UNIT_BUILD") {
                Kind::Train
            } else {
                offer.target = CommandAim::Ground;
                Kind::Build
            };
            offer.label = def.object;
            if let Some(cameo) = frame
                .commands
                .can_make_cameos
                .iter()
                .find(|c| c.template_name == offer.label)
            {
                if cameo.buildable_hidden {
                    return None;
                }
                offer.cost = cameo.build_cost;
                offer.enabled &= cameo.available;
                if !cameo.available && offer.status == Status::Ready {
                    offer.status = Status::Unavailable;
                }
            }
        }
        "PLAYER_UPGRADE" | "OBJECT_UPGRADE" if !def.upgrade.is_empty() => {
            offer.kind = Kind::Upgrade;
            offer.label = def.upgrade;
            let same = |name: &String| name.eq_ignore_ascii_case(&offer.label);
            let player = def.command.eq_ignore_ascii_case("PLAYER_UPGRADE");
            // The strip reports CantAfford for duplicates. Prefer the exact
            // completion and queue facts over a misleading price.
            if caster.applied_upgrades.iter().any(same)
                || (player && frame.local.completed_upgrades.iter().any(same))
            {
                offer.enabled = false;
                offer.status = Status::Researched;
            } else if caster
                .production
                .queue
                .iter()
                .any(|q| q.is_upgrade && same(&q.template_name))
                || (player && frame.local.queued_upgrades.iter().any(same))
            {
                offer.enabled = false;
                offer.status = Status::Queued;
            } else {
                let cost = CommandExecutor::upgrade_cost_supplies(logic, &offer.label);
                offer.cost = Some(cost);
                if cost > frame.local.supplies {
                    offer.enabled = false;
                    offer.status = Status::InsufficientFunds;
                } else if offer.status == Status::InsufficientFunds {
                    offer.status = Status::Unavailable;
                }
            }
        }
        "SET_RALLY_POINT" => offer.target = CommandAim::Ground,
        "FIRE_WEAPON" => offer.kind = Kind::Weapon,
        "DOZER_CONSTRUCT_CANCEL"
        | "SELL"
        | "EVACUATE"
        | "HACK_INTERNET"
        | "TOGGLE_OVERCHARGE"
        | "SWITCH_WEAPON"
        | "EXECUTE_RAILED_TRANSPORT" => {}
        _ => return None,
    }
    (!shortcut || offer.kind == Kind::Superweapon).then_some(offer)
}

/// ActionManager.cpp uses the caster’s current relationship, including
/// script and team overrides. A faction name cannot determine allegiance.
pub fn accepts_command_object(
    logic: &GameLogic,
    source: ObjectId,
    target: ObjectId,
    bits: u32,
) -> bool {
    use game_engine::common::game_common::Relationship;
    use generals_game_domain::command_options::SpecialPowerCommandOption as Options;
    let (Some(actor), Some(object)) = (logic.host_object(source), logic.host_object(target)) else {
        return false;
    };
    if !object.is_alive() || object.status.destroyed || object.status.sold {
        return false;
    }
    let allowed = Options::from_bits_retain(bits) & Options::OBJECT_RELATIONSHIPS;
    allowed.is_empty()
        || allowed.contains(match logic.object_relationship(actor, object) {
            Relationship::Enemies => Options::NEED_TARGET_ENEMY_OBJECT,
            Relationship::Neutral => Options::NEED_TARGET_NEUTRAL_OBJECT,
            Relationship::Allies => Options::NEED_TARGET_ALLY_OBJECT,
        })
}

mod resolve;

/// A query frame with the extra decisions needed for interactive command offers.
/// Only clients asking for these decisions pay for them. No save format changes.
pub struct CommandFrame {
    // Retaining a panel must not retain its match. IDs and queue numbers can
    // both repeat in a new skirmish, even at exactly the same logic tick.
    owner: std::sync::Weak<gamelogic::system::engine_stores::WorldServices>,
    frame: PresentationFrame,
    selection: Option<CasterCommands>,
    promotions: Vec<PromotionOffer>,
    shortcuts: Vec<CasterCommands>,
}

impl CommandFrame {
    /// Check an action without consuming the next publication's events or audio.
    pub fn preview(
        logic: &mut GameLogic,
        player: u32,
        selected: Vec<ObjectId>,
    ) -> Result<Self, String> {
        Self::build(logic, player, selected, super::build::EventCapture::Preview)
    }

    /// Publish this local selection and consume pending presentation receipts.
    pub fn capture(
        logic: &mut GameLogic,
        player: u32,
        selected: Vec<ObjectId>,
    ) -> Result<Self, String> {
        Self::build(logic, player, selected, super::build::EventCapture::Deliver(Vec::new()))
    }

    fn build(
        logic: &mut GameLogic,
        player: u32,
        selected: Vec<ObjectId>,
        capture: super::build::EventCapture,
    ) -> Result<Self, String> {
        logic.with_own_services_mut(|logic| {
            let owner = std::sync::Arc::downgrade(&logic.services.world_services);
            let frame = PresentationFrame::try_build_for_selection(logic, player, Some(selected), capture)?;
            if !frame.local.is_alive || frame.match_info.match_over {
                return Ok(Self {
                    owner,
                    frame,
                    selection: None,
                    promotions: vec![],
                    shortcuts: vec![],
                });
            }
            let promotions = frame
                .purchase_science_buttons()
                .filter_map(|button| {
                    let def = frame.command_button_definition(&button.command_name)?;
                    let science = def.science_required.into_iter().next()?;
                    Some(PromotionOffer {
                        command_name: button.command_name.clone(),
                        enabled: button.is_enabled
                            && logic.player_can_purchase_science(player, &science),
                        purchased: button.is_purchased,
                        science,
                    })
                })
                .collect();

            let capture =
                |caster: &RenderableObject, buttons: Vec<UnitCommandButton>, shortcut: bool| {
                    let mut offers: Vec<_> = buttons
                        .into_iter()
                        .filter_map(|button| capture_offer(logic, &frame, caster, button, shortcut))
                        .collect();
                    if !shortcut {
                        offers.extend(caster.production.queue.iter().enumerate().map(
                            |(index, item)| CommandOffer {
                                name: format!("queue/{index}/{}", item.template_name),
                                label: item.template_name.clone(),
                                kind: CommandKind::Cancel {
                                    queue_index: index as u32,
                                },
                                target: CommandAim::None,
                                enabled: true,
                                status: CommandStatus::Cancel,
                                progress: Some(item.progress_ratio.clamp(0., 1.)),
                                cost: None,
                            },
                        ));
                    }
                    CasterCommands {
                        id: caster.id,
                        offers,
                    }
                };
            let visible = |o: &RenderableObject| {
                frame.is_owned_by_local(o)
                    && !o.stealth.masked
                    && !o.destroyed
                    && !o.construction.sold
                    && !o.selection.unselectable
            };
            let selection = if frame.selected.is_empty() {
                None
            } else {
                frame
                    .control_bar_selection_panel()
                    .primary_object_id
                    .and_then(|id| frame.objects.iter().find(|o| o.id == id && visible(o)))
                    .map(|o| capture(o, frame.unit_command_buttons(), false))
            };
            let selected_launcher = selection
                .as_ref()
                .filter(|row| {
                    row.offers
                        .iter()
                        .any(|o| o.kind == CommandKind::Superweapon)
                })
                .map(|row| row.id);
            // A global launcher uses the same authored CommandSet as the selected
            // object. Module progress alone omits science and shared timers.
            let shortcuts = frame
                .objects
                .iter()
                .filter(|o| {
                    o.is_structure
                        && Some(o.id) != selected_launcher
                        && visible(o)
                        && !o.construction.under_construction
                        && o.special_power.module_states.iter().any(|m| {
                            special_power_type_from_template_name(&m.template_name)
                                .as_ref()
                                .is_some_and(is_superweapon)
                        })
                })
                .map(|o| capture(o, frame.shortcut_strip(o), true))
                .collect();
            Ok(Self {
                owner,
                frame,
                selection,
                promotions,
                shortcuts,
            })
        })
    }

    fn belongs_to(&self, logic: &GameLogic) -> bool {
        self.owner.as_ptr() == std::sync::Arc::as_ptr(&logic.services.world_services)
    }

    pub fn panel(&self) -> CommandPanel<'_> {
        CommandPanel {
            selection: self.selection.as_ref(),
            promotions: &self.promotions,
            shortcuts: &self.shortcuts,
        }
    }

    /// The queued node can finish or be replaced while an old panel is visible.
    /// Its instance-local identity stays on the match side of the contract.
    fn cancel_order(&self, logic: &GameLogic, id: ObjectId, name: &str) -> Option<CommandType> {
        if !self.belongs_to(logic) {
            return None;
        }
        let offer = self.panel().command(id, name)?;
        let CommandKind::Cancel { queue_index } = offer.kind else {
            return None;
        };
        let actor = logic.host_object(id)?;
        if !offer.enabled
            || !actor.is_alive()
            || actor.status.sold
            || actor.owner_player_id != Some(self.frame.local.player_id)
        {
            return None;
        }
        let index = queue_index as usize;
        let old = self.frame.objects.by_id(id)?.production.queue.get(index)?;
        let current = actor
            .work
            .building_data
            .as_ref()?
            .production_queue
            .get(index)?;
        (old.runtime_entry_identity == current.runtime_entry_identity
            && old.template_name == current.template_name
            && old.is_upgrade == current.is_upgrade())
        .then_some(CommandType::CancelProductionAtIndex { queue_index })
    }

    /// An object must have been visible when offered and must still satisfy
    /// the live caster relationship and target life checks on submission.
    fn accepts_object(
        &self,
        logic: &GameLogic,
        source: ObjectId,
        target: ObjectId,
        options: u32,
    ) -> bool {
        let frame = &self.frame;
        frame.objects.by_id(target).is_some_and(|o| {
            !o.destroyed
                && !o.construction.sold
                && !o.stealth.masked
                && !frame.local_viewer_hides_stealthed(o)
                && (frame.fow_shell_bypass
                    || frame.is_owned_by_local(o)
                    || frame
                        .visibility
                        .fow_grid
                        .state_at_world_xy(o.position.x, o.position.z)
                        == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE)
        }) && accepts_command_object(logic, source, target, options)
    }

    /// Resolve the exact offered command, including the choice on buttons
    /// which share a power template. Never infer a command from the UI label.
    pub fn power_order(
        &self,
        logic: &GameLogic,
        id: ObjectId,
        name: &str,
        target: PowerTarget,
    ) -> Option<CommandType> {
        if !self.belongs_to(logic) {
            return None;
        }
        let offer = self.panel().command(id, name)?;
        if !offer.enabled
            || !matches!(offer.kind, CommandKind::Power | CommandKind::Superweapon)
            || logic.host_object(id)?.owner_player_id != Some(self.frame.local.player_id)
        {
            return None;
        }
        let definition = self.frame.command_button_definition(name)?;
        let aim = offer.aim();
        let valid = match &target {
            PowerTarget::None => aim.accepts(false, false),
            PowerTarget::Object(other) => {
                aim.accepts(false, true)
                    && self.accepts_object(logic, id, *other, definition.options_bits)
            }
            PowerTarget::Location(pos) => aim.accepts(true, false) && pos.is_finite(),
            PowerTarget::LocationFacing { pos, angle } => {
                aim.accepts(true, false) && pos.is_finite() && angle.is_finite()
            }
        };
        if !valid {
            return None;
        }
        button_power(&definition)?.order(logic, id, &definition, target)
    }

    /// The immutable frame sampled alongside these decisions.
    pub fn frame(&self) -> &PresentationFrame {
        &self.frame
    }
}

/// The structure power families exposed as global launch shortcuts.
pub fn is_superweapon(power: &SpecialPowerType) -> bool {
    use SpecialPowerType::*;
    matches!(
        power,
        NuclearMissile
            | NukeNeutronMissile
            | SuperweaponNeutronMissile
            | ParticleCannon
            | SuperweaponParticleCannon
            | LaserCannon
            | ScudStorm
    )
}
