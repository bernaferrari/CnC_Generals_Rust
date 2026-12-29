use super::*;

fn owned_tint_world(disabled: bool) -> (crate::game_logic::GameLogic, crate::game_logic::ObjectId) {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic
        .definitions.templates
        .insert("TintOwner".into(), ThingTemplate::new("TintOwner"));
    let id = logic
        .create_object("TintOwner", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    logic
        .host_object_mut(id)
        .unwrap()
        .status
        .disabled.underpowered = disabled;
    (logic, id)
}

#[test]
fn owned_tint_same_id_worlds_do_not_share_envelope() {
    let (mut first, id) = owned_tint_world(true);
    let _ = PresentationFrame::try_build_from_logic(&mut first, 0)
        .unwrap()
        .unit_render_inputs();
    first.timing.frame = 30;
    let dark = PresentationFrame::try_build_from_logic(&mut first, 0)
        .unwrap()
        .unit_render_inputs();
    assert!(dark[0].status_tint[0] < -0.45);
    let (mut second, second_id) = owned_tint_world(false);
    assert_eq!(id, second_id, "exercise identical world-scoped object IDs");
    let clear = PresentationFrame::try_build_from_logic(&mut second, 0)
        .unwrap()
        .unit_render_inputs();
    assert_eq!(
        clear[0].status_tint, [0.0; 3],
        "a fresh world must not release another world's envelope"
    );
}

#[test]
fn owned_tint_frozen_frame_conversion_does_not_advance_envelope() {
    let (mut logic, _) = owned_tint_world(true);
    let _ = PresentationFrame::try_build_from_logic(&mut logic, 0)
        .unwrap()
        .unit_render_inputs();
    logic.timing.frame = 10;
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut first = frame.unit_render_inputs()[0].status_tint;
    let again = frame.unit_render_inputs()[0].status_tint;
    assert_eq!(
        first, again,
        "render queries must read the same frozen tint sample"
    );
}

#[test]
fn owned_tint_removed_objects_and_reset_do_not_retain_envelopes() {
    let (mut logic, id) = owned_tint_world(true);
    let _ = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(logic.view.draw_effects.drawable_tint_envelopes.capture(id.0).is_some());
    logic.objects.remove(&id);
    let _ = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(logic.view.draw_effects.drawable_tint_envelopes.capture(id.0).is_none());
    logic
        .view.draw_effects.drawable_tint_envelopes
        .sample(id.0, 30, true, false, false, false);
    logic.reset();
    assert!(logic.view.draw_effects.drawable_tint_envelopes.capture(id.0).is_none());
}

#[test]
fn owned_tint_samples_stay_frozen_through_peer_publication_and_retirement() {
    let (mut first, id) = owned_tint_world(true);
    let (mut peer, peer_id) = owned_tint_world(false);
    assert_eq!(id, peer_id);
    let _ = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
    first.timing.frame = 30;
    let dark = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
    let tint = dark.unit_render_inputs()[0].status_tint;
    assert!(tint[0] < -0.45);
    let clear = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
    assert_eq!(clear.unit_render_inputs()[0].status_tint, [0.0; 3]);
    first.destroy_object(id).unwrap();
    first.process_destroy_list();
    let retired = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
    assert!(retired.objects.is_empty());
    assert!(first.view.draw_effects.drawable_tint_envelopes.capture(id.0).is_none());
    assert_eq!(dark.unit_render_inputs()[0].status_tint, tint);
}

#[test]
fn projectile_clip_visibility_uses_cxx_slot_order_override_and_last_write_order() {
    let mut bindings = crate::assets::AuthoredDrawWeaponBoneBindings::default();
    std::sync::Arc::make_mut(&mut bindings.slots)[0].launch_bone_base =
        Some("unusedlaunch".to_string());
    std::sync::Arc::make_mut(&mut bindings.slots)[0].projectile_hide_show_bone =
        Some("missile".to_string());
    std::sync::Arc::make_mut(&mut bindings.slots)[1].launch_bone_base = Some("rack".to_string());
    let draw_model = crate::assets::AuthoredDrawModel {
        subobject_visibility: vec![crate::assets::AuthoredDrawSubobjectVisibility {
            name: "missile".to_string(),
            hidden: false,
        }],
        weapon_bone_bindings: bindings,
        projectile_bone_feedback: crate::assets::AuthoredDrawProjectileBoneFeedback {
            enabled_slots: 0b011,
            source_fields_valid: true,
        },
        ..Default::default()
    };
    let statuses = [
        Some(PresentationProjectileClipStatus {
            shots_remaining: 2,
            max_shots: 3,
        }),
        Some(PresentationProjectileClipStatus {
            shots_remaining: 2,
            max_shots: 3,
        }),
        None,
    ];

    let dynamic = authored_projectile_clip_subobject_visibility(&draw_model, &statuses);
    assert_eq!(
        dynamic,
        vec![
            crate::assets::AuthoredDrawSubobjectVisibility {
                name: "missile".to_string(),
                hidden: true,
            },
            crate::assets::AuthoredDrawSubobjectVisibility {
                name: "rack01".to_string(),
                hidden: true,
            },
            crate::assets::AuthoredDrawSubobjectVisibility {
                name: "rack02".to_string(),
                hidden: false,
            },
            crate::assets::AuthoredDrawSubobjectVisibility {
                name: "rack03".to_string(),
                hidden: false,
            },
        ],
        "C++ sends PRIMARY first, emits one direct HideShow override, then emits SECONDARY numbered children"
    );
    assert!(
        dynamic
            .iter()
            .all(|directive| directive.name != "missile01"),
        "WeaponHideShowBone is an exact C++ child name rather than a numbered launch base"
    );

    let mut combined = draw_model.subobject_visibility.clone();
    combined.extend(dynamic);
    assert_eq!(
        combined[0].hidden, false,
        "the selected condition state's static ShowSubObject remains first"
    );
    assert!(
        combined[1].hidden,
        "the later clip callback wins for the same exact HLOD child"
    );
}

#[test]
fn projectile_clip_visibility_handles_invalid_counts_and_exact_generated_names() {
    let mut bindings = crate::assets::AuthoredDrawWeaponBoneBindings::default();
    std::sync::Arc::make_mut(&mut bindings.slots)[0].launch_bone_base = Some("rack".to_string());
    let valid_draw = crate::assets::AuthoredDrawModel {
        weapon_bone_bindings: bindings.clone(),
        projectile_bone_feedback: crate::assets::AuthoredDrawProjectileBoneFeedback {
            enabled_slots: 1,
            source_fields_valid: true,
        },
        ..Default::default()
    };
    let malformed_count = [
        Some(PresentationProjectileClipStatus {
            shots_remaining: 3,
            max_shots: 2,
        }),
        None,
        None,
    ];
    assert!(
        authored_projectile_clip_subobject_visibility(&valid_draw, &malformed_count).is_empty(),
        "C++ rejects showCount above maxCount instead of selecting an arbitrary child"
    );
    let large_count = [
        Some(PresentationProjectileClipStatus {
            shots_remaining: 99,
            max_shots: 100,
        }),
        None,
        None,
    ];
    let large_directives = authored_projectile_clip_subobject_visibility(&valid_draw, &large_count);
    assert_eq!(large_directives.len(), 100);
    assert_eq!(large_directives[0].name, "rack01");
    assert!(large_directives[0].hidden);
    assert_eq!(large_directives[1].name, "rack02");
    assert!(!large_directives[1].hidden);
    assert_eq!(large_directives[99].name, "rack100");
    assert!(
        !large_directives[99].hidden,
        "C++ `%02d` has a minimum width, so clip feedback must retain a 100th exact child"
    );

    let empty_launch_directives = authored_projectile_clip_subobject_visibility(
        &crate::assets::AuthoredDrawModel {
            projectile_bone_feedback: crate::assets::AuthoredDrawProjectileBoneFeedback {
                enabled_slots: 1,
                source_fields_valid: true,
            },
            ..Default::default()
        },
        &[
            Some(PresentationProjectileClipStatus {
                shots_remaining: 1,
                max_shots: 2,
            }),
            None,
            None,
        ],
    );
    assert_eq!(
        empty_launch_directives,
        vec![
            crate::assets::AuthoredDrawSubobjectVisibility {
                name: "01".to_string(),
                hidden: true,
            },
            crate::assets::AuthoredDrawSubobjectVisibility {
                name: "02".to_string(),
                hidden: false,
            },
        ],
        "C++ formats an empty launch base rather than suppressing enabled feedback"
    );

    let direct_override = crate::assets::AuthoredDrawModel {
        weapon_bone_bindings: crate::assets::AuthoredDrawWeaponBoneBindings {
            slots: std::sync::Arc::new([
                crate::assets::AuthoredDrawWeaponBoneSlot {
                    projectile_hide_show_bone: Some("missile".to_string()),
                    ..Default::default()
                },
                crate::assets::AuthoredDrawWeaponBoneSlot::default(),
                crate::assets::AuthoredDrawWeaponBoneSlot::default(),
            ]),
            source_fields_valid: true,
        },
        projectile_bone_feedback: crate::assets::AuthoredDrawProjectileBoneFeedback {
            enabled_slots: 1,
            source_fields_valid: true,
        },
        ..Default::default()
    };
    assert_eq!(
        authored_projectile_clip_subobject_visibility(&direct_override, &large_count),
        vec![crate::assets::AuthoredDrawSubobjectVisibility {
            name: "missile".to_string(),
            hidden: true,
        }],
        "C++ WeaponHideShowBone emits its one exact child without numbered topology"
    );

    let invalid_draw = crate::assets::AuthoredDrawModel {
        weapon_bone_bindings: bindings,
        projectile_bone_feedback: crate::assets::AuthoredDrawProjectileBoneFeedback {
            enabled_slots: 1,
            source_fields_valid: false,
        },
        ..Default::default()
    };
    let otherwise_valid = [
        Some(PresentationProjectileClipStatus {
            shots_remaining: 1,
            max_shots: 2,
        }),
        None,
        None,
    ];
    assert!(
        authored_projectile_clip_subobject_visibility(&invalid_draw, &otherwise_valid).is_empty(),
        "an invalid retained module mask cannot author dynamic visibility"
    );
}

#[test]
fn projectile_clip_visibility_retail_scud_hides_first_exact_launch_children() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ini_path = [
        root.join("windows_game/extracted_big_files/INIZH/Data/INI/Object/FactionBuilding.ini"),
        root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/Object/FactionBuilding.ini"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file());
    let Some(ini_path) = ini_path else {
        eprintln!("skip: retail FactionBuilding.ini is not available on disk");
        return;
    };

    let source = std::fs::read_to_string(&ini_path)
        .unwrap_or_else(|error| panic!("read retail {}: {error}", ini_path.display()));
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&source, "FactionBuilding.ini")
        .expect("parse retail Scud Storm Draw state");
    let attacking_bit_index =
        crate::game_logic::host_enum_table_residual::model_condition_bit_name_index("ATTACKING")
            .expect("retail ATTACKING condition bit");
    let attacking_bits = 1u128
        .checked_shl(u32::try_from(attacking_bit_index).expect("ATTACKING condition bit fits u32"))
        .expect("ATTACKING condition bit fits retained bank");
    let scud = parser
        .get_definition("GLAScudStorm")
        .expect("retail Scud Storm definition")
        .select_draw_models_for_conditions(attacking_bits)
        .expect("retail attacking Scud Storm state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("UBScudStrm_A2"))
        .expect("retail attacking Scud Storm model");
    let directives = authored_projectile_clip_subobject_visibility(
        &scud,
        &[
            Some(PresentationProjectileClipStatus {
                shots_remaining: 6,
                max_shots: 9,
            }),
            None,
            None,
        ],
    );

    assert_eq!(directives.len(), 9);
    for (index, directive) in directives.iter().enumerate() {
        let ordinal = index + 1;
        assert_eq!(directive.name, format!("weapona{ordinal:02}"));
        assert_eq!(
            directive.hidden,
            ordinal <= 3,
            "C++ hides the first max-minus-remaining Scud missiles"
        );
    }
}

#[test]
fn carrying_bit_stamps_from_stored_supplies() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("AmericaVehicleChinook");
    template.set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleChinook".into(), template);
    let id = logic
        .create_object(
            "AmericaVehicleChinook",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 1.0),
        )
        .expect("chinook");
    logic
        .host_object_mut(id)
        .expect("chinook obj")
        .set_stored_supplies(300);
    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("chinook input");
    assert!(input.conditions.stored_supplies > 0);
    let carry = 1u128 << crate::game_logic::host_enum_table_residual::carrying_model_bit();
    assert_ne!(
        input.model_condition_bits_with_combat_flags() & carry,
        0,
        "C++ CARRYING while stored supplies > 0"
    );
}

#[test]
fn scalar_warehouse_stock_does_not_invent_drawable_bones() {
    use crate::game_logic::{DockKind, GameLogic, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::Neutral, "N", false));
    let mut warehouse = ThingTemplate::new("SupplyWarehouse");
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    warehouse.docking.dock_starting_boxes = Some(10);
    warehouse.set_health(1000.0);
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, glam::Vec3::ZERO)
        .expect("warehouse");
    logic
        .host_object_mut(id)
        .expect("wh")
        .set_warehouse_boxes(5);
    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("warehouse input");
    assert_eq!(input.drawable_supply_boxes, 5);
    assert_eq!(input.drawable_supply_max_boxes, 10);
    let draw_model = crate::assets::AuthoredDrawModel::default();
    let dirs = input.authored_subobject_visibility_for_draw_model(&draw_model);
    assert!(
        dirs.is_empty(),
        "only the installed W3DSupplyDraw writes visibility"
    );

    let child = crate::assets::AuthoredDrawSubobjectVisibility {
        name: "SUP19".into(),
        hidden: false,
    };
    input.sub_object_visibility.set_shown(&child.name, false);
    let directives = input.authored_subobject_visibility_with_installed_children(
        &draw_model,
        Some(std::slice::from_ref(&child)),
    );
    assert_eq!(directives.first(), Some(&child));
    assert_eq!(
        directives
            .last()
            .map(|write| (write.name.as_str(), write.hidden)),
        Some(("SUP19", true))
    );
}

#[test]
fn status_tint_gate_skips_unmanned_and_tints_underpowered() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("AmericaTankCrusader");
    template.set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaTankCrusader".into(), template);
    let id = logic
        .create_object(
            "AmericaTankCrusader",
            Team::USA,
            glam::Vec3::new(2.0, 0.0, 2.0),
        )
        .expect("tank");

    {
        let o = logic.host_object_mut(id).expect("tank obj");
        o.status.disabled.unmanned = true;
    }
    let unmanned =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
            .unwrap()
            .unit_render_inputs()
            .into_iter()
            .find(|u| u.id == id)
            .expect("unmanned input");
    assert_eq!(unmanned.status_tint, [0.0, 0.0, 0.0]);

    logic.view.draw_effects.drawable_tint_envelopes.clear();
    {
        let o = logic.host_object_mut(id).expect("tank obj");
        o.status.disabled.unmanned = false;
        o.status.disabled.underpowered = true;
    }
    let underpowered =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
            .unwrap()
            .unit_render_inputs()
            .into_iter()
            .find(|u| u.id == id)
            .expect("underpowered input");
    assert!(underpowered.status_tint[0] < -0.01);
    assert!(underpowered.status_tint[0] > -0.5);

    logic.view.draw_effects.drawable_tint_envelopes.clear();
    {
        let o = logic.host_object_mut(id).expect("tank obj");
        o.status.disabled.underpowered = false;
        o.status.disabled.subdued = true;
    }
    let subdued = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
        .unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("subdued input");
    assert!(
        subdued.status_tint[0] < -0.01,
        "DISABLED_SUBDUED is dark gray"
    );
    assert!(subdued.status_tint[2] < 0.0);

    logic.view.draw_effects.drawable_tint_envelopes.clear();
    {
        let o = logic.host_object_mut(id).expect("tank obj");
        o.status.disabled.subdued = false;
        o.active_body_ledger.subdual_damage = 10.0;
    }
    let subdual = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
        .unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("subdual input");
    // C++ TintEnvelope::setAttackFrames: one update adds peak * reciprocal frames.
    assert_eq!(subdual.status_tint[2], 0.8 * (1.0 / 150.0));

    logic.view.draw_effects.drawable_tint_envelopes.clear();
    {
        let o = logic.host_object_mut(id).expect("tank obj");
        o.active_body_ledger.subdual_damage = 0.0;
        o.armament.bonuses.frenzy = true;
    }
    let frenzy = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
        .unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("frenzy input");
    assert!(frenzy.status_tint[0] > 0.0);
}

#[test]
fn detected_stealth_drops_blob_shadow() {
    use crate::game_logic::host_upgrades::HostCamoStealthLook;
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("GLAInfantryJarmenKell");
    template.set_health(100.0);
    logic
        .definitions.templates
        .insert("GLAInfantryJarmenKell".into(), template);
    let id = logic
        .create_object(
            "GLAInfantryJarmenKell",
            Team::GLA,
            glam::Vec3::new(4.0, 0.0, 4.0),
        )
        .expect("kell");
    {
        let o = logic.host_object_mut(id).expect("kell obj");
        o.status.stealthed = true;
        o.status.detected = true;
        o.queue_second_material_pass(1.0);
        o.display.appearance.camo_stealth_look = HostCamoStealthLook::VisibleDetected as u8;
    }
    let input = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
        .unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("detected input");
    assert!(!input.shadows_enabled);
    assert_eq!(
        input.second_material_pass_opacity, 0.0,
        "raw frozen inputs await canonical native material completion"
    );
    assert_eq!(
        logic
            .host_object(id)
            .unwrap()
            .pending_second_material_pass(),
        Some(1.0),
        "building render inputs must not consume the direct material command"
    );
}

#[test]
fn own_mines_freeze_zero_friendly_opacity() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("ChinaStandardMine");
    template.set_health(10.0);
    template.add_kind_of(KindOf::Mine);
    logic.definitions.templates.insert("ChinaStandardMine".into(), template);
    let id = logic
        .create_object(
            "ChinaStandardMine",
            Team::USA,
            glam::Vec3::new(6.0, 0.0, 6.0),
        )
        .expect("mine");
    {
        let o = logic.host_object_mut(id).expect("mine obj");
        o.effects.mine_data = Some(Box::new(
            crate::game_logic::host_mines::HostMineData::land_mine(),
        ));
        o.apply_mine_innate_stealth();
    }
    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let object = frame
        .objects
        .iter()
        .find(|o| o.id == id)
        .expect("mine object");
    assert!(object.stealth.friendly_stealth_opacity.abs() < 1e-5);
    let input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("mine input");
    assert!(input.presentation_opacity.abs() < 1e-5);
}

#[test]
fn debris_instance_model_overrides_w3d_debris_draw() {
    let source = r#"Object GenericDebris
  KindOf = PROJECTILE
  Body = ActiveBody Body
    MaxHealth = 10
    InitialHealth = 10
  End
  Draw = W3DDebrisDraw ModuleTag_DebrisDraw
  End
End
"#;
    let mut world = crate::game_logic::GameLogic::new();
    world
        .admit_object_ini_sources([("debris-visual.ini".to_string(), source.to_string())])
        .expect("debris object fixture admitted");
    let id = world
        .create_object(
            "GenericDebris",
            crate::game_logic::Team::Neutral,
            glam::Vec3::new(10.0, 0.0, 20.0),
        )
        .expect("create debris");
    world.host_object_mut(id).unwrap().display.appearance.debris_draw = Some(
        crate::game_logic::object::visual::DebrisDrawState {
            model_name: "CVGeneric_X01".to_string(),
            anim_initial: String::new(),
            anim_flying: String::new(),
            anim_final: String::new(),
            fx_final: None,
            allow_model_color_change: false,
            shadow_type: 0,
        }
        .into(),
    );

    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|input| input.id == id)
        .expect("debris render input");
    assert_eq!(input.model_key, "CVGeneric_X01");
    assert!(
        input
            .draw_models
            .iter()
            .any(|draw| draw.model_key == "CVGeneric_X01"),
        "the instance model must be attached to the W3DDebrisDraw module"
    );
}

#[test]
fn sticky_and_carbomb_overlay_follow_cpp_gates() {
    use crate::game_logic::host_mines::HostMineData;
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::GLA, "Enemy", false));
    let mut car = ThingTemplate::new("CivilianCar");
    car.set_health(100.0);
    logic.definitions.templates.insert("CivilianCar".into(), car);
    let mut charge = ThingTemplate::new("TNTStickyBomb");
    charge.set_health(10.0);
    logic.definitions.templates.insert("TNTStickyBomb".into(), charge);

    let local_car = logic
        .create_object("CivilianCar", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("local car");
    {
        let o = logic.host_object_mut(local_car).expect("local car obj");
        o.owner_player_id = Some(0);
        o.set_weapon_condition_at_frame(7, true, 0);
        o.status.is_carbomb = true;
    }
    let enemy_car = logic
        .create_object("CivilianCar", Team::GLA, glam::Vec3::new(2.0, 0.0, 2.0))
        .expect("enemy car");
    {
        let o = logic.host_object_mut(enemy_car).expect("enemy car obj");
        o.owner_player_id = Some(1);
        o.set_weapon_condition_at_frame(7, true, 0);
        o.status.is_carbomb = true;
    }
    let target = logic
        .create_object("CivilianCar", Team::GLA, glam::Vec3::new(3.0, 0.0, 3.0))
        .expect("target");
    let timed = logic
        .create_object("TNTStickyBomb", Team::USA, glam::Vec3::new(3.0, 0.0, 3.0))
        .expect("timed");
    {
        let o = logic.host_object_mut(timed).expect("timed obj");
        o.effects.mine_data = Some(Box::new(
            HostMineData::timed_demo_charge(0).with_attach(target),
        ));
    }
    let remote = logic
        .create_object("TNTStickyBomb", Team::USA, glam::Vec3::new(4.0, 0.0, 4.0))
        .expect("remote");
    {
        let o = logic.host_object_mut(remote).expect("remote obj");
        o.effects.mine_data = Some(Box::new(
            HostMineData::remote_demo_charge().with_attach(target),
        ));
    }

    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let local = frame.objects.iter().find(|o| o.id == local_car).unwrap();
    let enemy = frame.objects.iter().find(|o| o.id == enemy_car).unwrap();
    let timed_o = frame.objects.iter().find(|o| o.id == timed).unwrap();
    let remote_o = frame.objects.iter().find(|o| o.id == remote).unwrap();
    assert!(local.weapon.set.carbomb);
    assert!(enemy.weapon.set.carbomb);
    assert_eq!(timed_o.explosives.bomb_type, 1);
    assert!(timed_o.explosives.bomb_timer_seconds > 0);
    assert_eq!(remote_o.explosives.bomb_type, 2);
    assert_eq!(remote_o.explosives.bomb_timer_seconds, 0);
}
