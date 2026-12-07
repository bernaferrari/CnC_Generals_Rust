//! Translator for building placement input.

use super::game_message::{Coord3D, GameMessage, GameMessageType, ICoord2D};
use super::message_stream::{GameMessageDisposition, GameMessageTranslator};
use crate::display::view::{IPoint2, with_tactical_view_ref};
use crate::helpers::PendingSpecialPower;
use game_engine::common::system::build_assistant::CanMakeType as BuildCanMakeType;
use gamelogic::helpers::{TheGameLogic, TheThingFactory};
use gamelogic::modules::{BehaviorModuleInterface, ProductionUpdateInterface};
use gamelogic::object::Object;
use gamelogic::object::production::construction::FoundationValidator;
use generals_sim::kind_of::classic::KindOf;
use glam::Vec3 as LogicCoord3D;

const PLACEMENT_DRAG_THRESHOLD_DIST: f32 = 5.0;

fn active_special_power_construction(
    builder_id: u32,
    template_name: &str,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> Option<PendingSpecialPower> {
    super::place_event_confirm::special_power_construction_for_builder(
        builder_id,
        template_name,
        ui,
    )
}

fn clear_completed_placement(ui: &mut crate::message_stream::ReceivingUi<'_>) {
    ui.place_build_available(None, None);
    ui.clear_pending_special_power();
}

fn can_make_unit(
    builder: &Object,
    template: &dyn gamelogic::common::ThingTemplate,
    special_power_pending: Option<&PendingSpecialPower>,
) -> BuildCanMakeType {
    super::place_event_confirm::can_make_unit_for_place(builder, template, special_power_pending)
}

fn screen_to_terrain(pos: &ICoord2D) -> Option<Coord3D> {
    let screen = IPoint2::new(pos.x, pos.y);
    with_tactical_view_ref(|view| {
        view.screen_to_terrain(&screen)
            .ok()
            .map(|point| Coord3D::new(point.x, point.y, point.z))
    })
}

#[derive(Default)]
pub struct PlaceEventTranslator {
    frame_of_up_button: i32,
}

fn exact_placement_port(
    ui: &crate::message_stream::ReceivingUi<'_>,
) -> Option<gamelogic::helpers::ClientPlacementPort> {
    ui.state
        .logic_world()
        .map(gamelogic::helpers::ClientVisualHandle::new)
        .map(|handle| handle.placement_port())
}

fn placement_builder(
    port: Option<&gamelogic::helpers::ClientPlacementPort>,
    builder_id: u32,
) -> Option<std::sync::Arc<std::sync::RwLock<Object>>> {
    if let Some(port) = port {
        port.find_object_by_id(builder_id)
    } else {
        TheGameLogic::find_object_by_id(builder_id)
    }
}

fn placement_template(
    port: Option<&gamelogic::helpers::ClientPlacementPort>,
    template_name: &str,
) -> Option<std::sync::Arc<dyn gamelogic::common::ThingTemplate>> {
    if let Some(port) = port {
        port.find_template(template_name)
    } else {
        TheThingFactory::find_template(template_name)
    }
}

fn placement_logic_frame(
    port: Option<&gamelogic::helpers::ClientPlacementPort>,
    ui: &crate::message_stream::ReceivingUi<'_>,
) -> u32 {
    if port.is_some() {
        ui.logic_frame
    } else {
        TheGameLogic::get_frame()
    }
}

impl PlaceEventTranslator {
    pub fn new() -> Self {
        Self::default()
    }

    fn handle_anchor_start(
        &mut self,
        position: &ICoord2D,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> GameMessageDisposition {
        let Some(template_name) = ui.get_pending_place_template() else {
            return GameMessageDisposition::KeepMessage;
        };

        if ui.is_placement_anchored() {
            return GameMessageDisposition::KeepMessage;
        }

        let Some(_world) = screen_to_terrain(position) else {
            return GameMessageDisposition::KeepMessage;
        };

        let builder_id = ui.get_pending_place_source_object_id();
        let placement_port = exact_placement_port(ui);
        let builder = placement_builder(placement_port.as_ref(), builder_id);
        let Some(builder_arc) = builder else {
            clear_completed_placement(ui);
            return GameMessageDisposition::KeepMessage;
        };

        if builder_arc.read().is_err() {
            clear_completed_placement(ui);
            return GameMessageDisposition::KeepMessage;
        }

        let template_exists =
            placement_template(placement_port.as_ref(), template_name.as_str()).is_some();
        if !template_exists {
            clear_completed_placement(ui);
            return GameMessageDisposition::KeepMessage;
        }

        ui.set_placement_start(Some(position.clone()));
        GameMessageDisposition::DestroyMessage
    }

    fn handle_anchor_end(
        &mut self,
        position: &ICoord2D,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> GameMessageDisposition {
        if !ui.is_placement_anchored() {
            return GameMessageDisposition::KeepMessage;
        }

        let Some((start, _end)) = ui.get_placement_points() else {
            return GameMessageDisposition::KeepMessage;
        };

        let dx = (position.x - start.x) as f32;
        let dy = (position.y - start.y) as f32;
        if (dx * dx + dy * dy).sqrt() < PLACEMENT_DRAG_THRESHOLD_DIST {
            return GameMessageDisposition::KeepMessage;
        }

        ui.set_placement_end(Some(position.clone()));
        GameMessageDisposition::DestroyMessage
    }

    fn handle_place_click(
        &mut self,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
        eva: Option<&mut dyn game_engine::common::message_stream::ReceivingEvaFeedback>,
    ) -> GameMessageDisposition {
        let Some(template_name) = ui.get_pending_place_template() else {
            return GameMessageDisposition::KeepMessage;
        };

        ui.set_radius_cursor_none();

        if !ui.is_placement_anchored() {
            return GameMessageDisposition::KeepMessage;
        }

        let placement_port = exact_placement_port(ui);
        let template = placement_template(placement_port.as_ref(), template_name.as_str());
        let Some(template) = template else {
            clear_completed_placement(ui);
            return GameMessageDisposition::KeepMessage;
        };

        let angle = ui.get_placement_angle();
        let (anchor_start, anchor_end) = match ui.get_placement_points() {
            Some(points) => points,
            None => return GameMessageDisposition::KeepMessage,
        };

        let Some(world) = screen_to_terrain(&anchor_start) else {
            return GameMessageDisposition::KeepMessage;
        };

        let builder_id = ui.get_pending_place_source_object_id();
        let builder = placement_builder(placement_port.as_ref(), builder_id);
        let Some(builder_arc) = builder else {
            clear_completed_placement(ui);
            return GameMessageDisposition::KeepMessage;
        };
        let builder_guard = match builder_arc.read() {
            Ok(guard) => guard,
            Err(_) => {
                clear_completed_placement(ui);
                return GameMessageDisposition::KeepMessage;
            }
        };

        let special_power =
            active_special_power_construction(builder_guard.get_id(), template_name.as_str(), ui);
        match can_make_unit(&builder_guard, template.as_ref(), special_power.as_ref()) {
            failure @ (BuildCanMakeType::NoMoney
            | BuildCanMakeType::QueueFull
            | BuildCanMakeType::ParkingPlacesFull
            | BuildCanMakeType::MaxedOutForPlayer) => {
                if let Some(eva) = eva {
                    super::place_event_confirm::play_can_make_failure_with_eva(failure, ui, eva);
                } else {
                    super::place_event_confirm::play_can_make_failure(failure, ui);
                }
                return GameMessageDisposition::KeepMessage;
            }
            BuildCanMakeType::FactoryIsDisabled | BuildCanMakeType::NoPrereq => {
                clear_completed_placement(ui);
                return GameMessageDisposition::KeepMessage;
            }
            BuildCanMakeType::Ok => {}
        }

        let player_id = builder_guard.get_controlling_player_id().unwrap_or(0);
        let logic_world = LogicCoord3D::new(world.x, world.y, world.z);
        let placement_builder_id = if builder_id != 0 { Some(builder_id) } else { None };
        let validation = if let Some(port) = placement_port.as_ref() {
            port.validate_placement(
                &logic_world,
                template_name.as_str(),
                angle,
                player_id,
                placement_builder_id,
            )
        } else {
            FoundationValidator::new_strict().validate_placement(
                &logic_world,
                template_name.as_str(),
                angle,
                player_id,
                placement_builder_id,
            )
        };
        if let Err(err) = validation {
            ui.display_cant_build_message(err.as_str());
            super::place_event_confirm::play_illegal_place_feedback(&builder_guard);
            ui.set_placement_start(None);
            return GameMessageDisposition::DestroyMessage;
        }

        if let Some(pending) = special_power {
            ui.emit(GameMessage::new(GameMessageType::DoSpecialPowerAtLocation(
                pending.power_id,
                world,
                angle,
                0,
                pending.options,
                pending.source_object_id,
            )));
            clear_completed_placement(ui);
            self.frame_of_up_button = placement_logic_frame(placement_port.as_ref(), ui) as i32;
            return GameMessageDisposition::DestroyMessage;
        }

        let build_id = template.get_id();
        let is_line_build = template.is_kind_of(KindOf::LineBuild);
        let angle = ui.get_placement_angle();

        if is_line_build {
            let Some(world_end) = screen_to_terrain(&anchor_end) else {
                return GameMessageDisposition::KeepMessage;
            };
            let msg = GameMessageType::DozerConstructLine(build_id, world, world_end, angle);
            crate::message_stream::translators::play_voice_for_command(
                std::iter::once(builder_id),
                &msg,
                ui,
            );
            ui.emit(GameMessage::new(msg));
        } else {
            let msg = GameMessageType::DozerConstruct(build_id, world, angle);
            crate::message_stream::translators::play_voice_for_command(
                std::iter::once(builder_id),
                &msg,
                ui,
            );
            ui.emit(GameMessage::new(msg));
        }

        clear_completed_placement(ui);
        self.frame_of_up_button = placement_logic_frame(placement_port.as_ref(), ui) as i32;
        GameMessageDisposition::DestroyMessage
    }
}

impl GameMessageTranslator for PlaceEventTranslator {
    fn requires_receiving_window_context(&self) -> bool {
        true
    }
    fn translate_game_message(&mut self, msg: &GameMessage) -> GameMessageDisposition {
        log::error!("GUI message translator requires receiving UI context");
        GameMessageDisposition::KeepMessage
    }

    fn translate_game_message_with_context(
        &mut self,
        msg: &GameMessage,
        client: game_engine::common::message_stream::TranslatorClientObservation,
        _dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,
        _emitted: &mut Vec<GameMessage>,
        pick_view: Option<&game_engine::common::message_stream::TranslatorPickObjectView>,
        client_ui: &mut dyn std::any::Any,
        drawable_owner: Option<&mut dyn std::any::Any>,
    ) -> GameMessageDisposition {
        let ui = &mut crate::message_stream::ReceivingUi::new_with_owner(
            client_ui,
            drawable_owner,
            pick_view,
            client.logic_frame,
            client.frame,
        )
        .with_emitter(_emitted);
        self.translate_receiving_ui(msg, ui, None)
    }

    fn translate_game_message_with_receiving_eva(
        &mut self,
        msg: &GameMessage,
        client: game_engine::common::message_stream::TranslatorClientObservation,
        _dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,
        _emitted: &mut Vec<GameMessage>,
        pick_view: Option<&game_engine::common::message_stream::TranslatorPickObjectView>,
        client_ui: &mut dyn std::any::Any,
        drawable_owner: Option<&mut dyn std::any::Any>,
        eva: Option<&mut dyn game_engine::common::message_stream::ReceivingEvaFeedback>,
    ) -> GameMessageDisposition {
        let ui = &mut crate::message_stream::ReceivingUi::new_with_owner(
            client_ui,
            drawable_owner,
            pick_view,
            client.logic_frame,
            client.frame,
        )
        .with_emitter(_emitted);
        self.translate_receiving_ui(msg, ui, eva)
    }
}
impl PlaceEventTranslator {
    fn translate_receiving_ui(
        &mut self,
        msg: &GameMessage,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
        eva: Option<&mut dyn game_engine::common::message_stream::ReceivingEvaFeedback>,
    ) -> GameMessageDisposition {
        match msg.get_type() {
            GameMessageType::RawMouseLeftButtonDown(position, _, _) => {
                self.handle_anchor_start(position, ui)
            }
            GameMessageType::RawMousePosition(position) => self.handle_anchor_end(position, ui),
            GameMessageType::MouseLeftClick(_, _) | GameMessageType::MouseLeftDoubleClick(_, _) => {
                let disp = self.handle_place_click(ui, eva);
                if disp == GameMessageDisposition::DestroyMessage {
                    ui.clear_attack_move_to_mode();
                }
                disp
            }
            _ => GameMessageDisposition::KeepMessage,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::with_receiving_ui;

    use super::*;
    use crate::message_stream::failure_message_for_can_make;

    #[test]
    fn special_power_routes_only_for_matching_source_and_template() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {
            ui.place_build_available(Some("TestStructure".to_string()), Some(42));
            ui.set_pending_special_power(7, 11, 42);

            assert!(active_special_power_construction(42, "TestStructure", ui).is_some());
            assert!(active_special_power_construction(7, "TestStructure", ui).is_none());
            assert!(active_special_power_construction(42, "OtherStructure", ui).is_none());

            ui.clear_pending_special_power();
            ui.place_build_available(None, None);
        });
    }

    #[test]
    fn can_make_failure_maps_to_expected_ui_messages() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            failure_message_for_can_make(BuildCanMakeType::NoMoney),
            Some("GUI:NotEnoughMoneyToBuild")
        );
        assert_eq!(
            failure_message_for_can_make(BuildCanMakeType::QueueFull),
            Some("GUI:ProductionQueueFull")
        );
        assert_eq!(
            failure_message_for_can_make(BuildCanMakeType::ParkingPlacesFull),
            Some("GUI:ParkingPlacesFull")
        );
        assert_eq!(
            failure_message_for_can_make(BuildCanMakeType::MaxedOutForPlayer),
            Some("GUI:UnitMaxedOut")
        );
        assert_eq!(
            failure_message_for_can_make(BuildCanMakeType::NoPrereq),
            None
        );
    }
}
