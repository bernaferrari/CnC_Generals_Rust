//! Behavior suite extracted from `network_and_scripts`.
use super::*;

fn ensure_slice78_hijacker_template(game_logic: &mut GameLogic) {
    if game_logic
        .definitions.templates
        .get("Slice78Hijacker")
        .is_some_and(|template| {
            template.authors_behavior_module("ConvertToHijackedVehicleCrateCollide")
        })
    {
        return;
    }
    game_logic.admit_default_locomotors_if_unadmitted();
    let source = r#"
Object Slice78Hijacker
 KindOf = INFANTRY SELECTABLE
 Locomotor = SET_NORMAL BasicHumanLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = ConvertToHijackedVehicleCrateCollide ModuleTag_HijackCollide
 End
End
Object TestTank
 KindOf = VEHICLE SELECTABLE
 Locomotor = SET_NORMAL CrusaderLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 250
  InitialHealth = 250
 End
End
Object Slice78OccupiedCargoVehicle
 KindOf = VEHICLE SELECTABLE
 Locomotor = SET_NORMAL CrusaderLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 200
  InitialHealth = 200
 End
End
Object Slice78OccupiedTransportVehicle
 KindOf = VEHICLE TRANSPORT SELECTABLE
 Locomotor = SET_NORMAL CrusaderLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 200
  InitialHealth = 200
 End
End
"#;
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "slice78-hijack-contact.ini".into(),
        source.to_owned(),
    )])
    .expect("slice78 hijack contact fixture parses");
    game_logic
        .admit_receiving_module_content(content)
        .expect("slice78 hijack contact fixture admitted");
}

mod infiltration;
mod capture_and_building_repair;
mod healing_auras;
mod service_orders;
mod construction_orders;
mod live_script_orders;
