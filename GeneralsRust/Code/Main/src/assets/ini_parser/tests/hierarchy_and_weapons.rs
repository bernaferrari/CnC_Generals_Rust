use super::*;

#[test]
fn w3d_hlod_visibility_draw_states_retain_exact_animation_identity_and_inheritance() {
    let ini_content = r#"
Object DrawAnimationProbe
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = ProbePristine
      Animation = ProbeHier.ProbeIdle 0 2
      AnimationMode = LOOP
    End
    ConditionState = DAMAGED
      Model = ProbeDamaged
    End
    ConditionState = REALLYDAMAGED
      Model = ProbeReallyDamaged
      IdleAnimation = ProbeHier.ProbeIdleBackwards
      AnimationMode = ONCE_BACKWARDS
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "draw_animation_probe.ini")
        .expect("parse source Draw animation states");
    let definition = parser
        .get_definition("DrawAnimationProbe")
        .expect("parsed Draw animation probe");

    let pristine = definition
        .select_draw_models_for_conditions(0)
        .expect("select default draw state");
    assert_eq!(pristine.len(), 1);
    assert_eq!(pristine[0].animations.len(), 2);
    assert!(
        pristine[0]
            .animations
            .iter()
            .all(|animation| animation.name == "probehier.probeidle")
    );
    assert_eq!(pristine[0].animation_mode, AuthoredDrawAnimationMode::Loop);

    let damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("DAMAGED"))
        .expect("select inherited damaged draw state");
    assert_eq!(damaged[0].model_key, "ProbeDamaged");
    assert_eq!(
        damaged[0].animations, pristine[0].animations,
        "a ConditionState copies Default animations until it authors one"
    );
    assert_eq!(damaged[0].animation_mode, AuthoredDrawAnimationMode::Loop);

    let really_damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("REALLYDAMAGED"))
        .expect("select local IdleAnimation state");
    assert_eq!(really_damaged[0].animations.len(), 1);
    assert_eq!(
        really_damaged[0].animations[0],
        AuthoredDrawAnimation {
            name: "probehier.probeidlebackwards".to_string(),
            is_idle: true,
            distance_covered_token: None,
        },
        "first local IdleAnimation replaces Default's repeated entries"
    );
    assert_eq!(
        really_damaged[0].animation_mode,
        AuthoredDrawAnimationMode::OnceBackwards
    );
}

#[test]
fn w3d_hlod_visibility_hide_show_subobjects_inherit_overwrite_and_clear() {
    let ini_content = r#"
Object DrawSubobjectVisibilityProbe
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = VisibilityProbe
      HideSubObject = Hull Turret
      ShowSubObject = turret Door
    End
    ConditionState = WEAPONSET_PLAYER_UPGRADE
      ShowSubObject = Hull
    End
    ConditionState = DAMAGED
      HideSubObject = None IgnoredAfterClear
      HideSubObject = Rack Missile
      ShowSubObject = missile
    End
    TransitionState = TRANS_Standing TRANS_Moving
      HideSubObject = Door
    End
  End
End
"#;

    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "draw_subobject_visibility_probe.ini")
        .expect("parse source Draw subobject state table");
    let definition = parser
        .get_definition("DrawSubobjectVisibilityProbe")
        .expect("parsed Draw subobject visibility probe");

    let default = definition
        .select_draw_models_for_conditions(0)
        .expect("select DefaultConditionState");
    assert_eq!(
        default[0].subobject_visibility,
        vec![
            AuthoredDrawSubobjectVisibility {
                name: "hull".to_string(),
                hidden: true,
            },
            AuthoredDrawSubobjectVisibility {
                name: "turret".to_string(),
                hidden: false,
            },
            AuthoredDrawSubobjectVisibility {
                name: "door".to_string(),
                hidden: false,
            },
        ],
        "one line may contain several names and a duplicate must overwrite in place"
    );

    let upgraded = definition
        .select_draw_models_for_conditions(model_condition_bit("WEAPONSET_PLAYER_UPGRADE"))
        .expect("select inherited player-upgrade state");
    assert_eq!(
        upgraded[0].subobject_visibility,
        vec![
            AuthoredDrawSubobjectVisibility {
                name: "hull".to_string(),
                hidden: false,
            },
            AuthoredDrawSubobjectVisibility {
                name: "turret".to_string(),
                hidden: false,
            },
            AuthoredDrawSubobjectVisibility {
                name: "door".to_string(),
                hidden: false,
            },
        ],
        "normal ConditionState starts from Default then applies its local overwrite"
    );

    let damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("DAMAGED"))
        .expect("select None-cleared damage state");
    assert_eq!(
        damaged[0].subobject_visibility,
        vec![
            AuthoredDrawSubobjectVisibility {
                name: "rack".to_string(),
                hidden: true,
            },
            AuthoredDrawSubobjectVisibility {
                name: "missile".to_string(),
                hidden: false,
            },
        ],
        "None clears every inherited directive and ignores later tokens on its line"
    );

    let transition = definition.draw_modules[0]
        .condition_states
        .iter()
        .find(|state| state.is_transition)
        .expect("retained transition state");
    assert_eq!(
        transition.subobject_visibility,
        vec![
            AuthoredDrawSubobjectVisibility {
                name: "hull".to_string(),
                hidden: true,
            },
            AuthoredDrawSubobjectVisibility {
                name: "turret".to_string(),
                hidden: false,
            },
            AuthoredDrawSubobjectVisibility {
                name: "door".to_string(),
                hidden: true,
            },
        ],
        "TransitionState inherits Default too, then overwrites Door in place"
    );
}

#[test]
fn w3d_hlod_turret_draw_states_inherit_primary_bones_and_art_offsets() {
    let ini_content = r#"
Object DrawTurretProbe
  Draw = W3DTankDraw ModuleTag_01
    DefaultConditionState
      Model = TurretProbe
      Turret = HullYaw
      TurretArtAngle = 90
      TurretPitch = BarrelPitch
      TurretArtPitch = -30
      AltTurret = None
    End
    ConditionState = DAMAGED
      Turret = DamageYaw
      AltTurretPitch = AlternatePitch
    End
    ConditionState = REALLYDAMAGED
      Turret = None
      TurretPitch = NONE
    End
    TransitionState = TRANS_Standing TRANS_Moving
      TurretArtAngle = 45
    End
  End
End
"#;

    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "draw_turret_probe.ini")
        .expect("parse source Draw turret state table");
    let definition = parser
        .get_definition("DrawTurretProbe")
        .expect("parsed Draw turret probe");

    let default = definition
        .select_draw_models_for_conditions(0)
        .expect("select source DefaultConditionState");
    let default_turret = &default[0].primary_turret;
    assert_eq!(default_turret.yaw_bone.as_deref(), Some("hullyaw"));
    assert_eq!(default_turret.pitch_bone.as_deref(), Some("barrelpitch"));
    assert!(
        (default_turret.yaw_art_angle_radians() - std::f32::consts::FRAC_PI_2).abs() < 1.0e-6,
        "C++ INI::parseAngleReal converts source degrees to radians"
    );
    assert!(
        (default_turret.pitch_art_angle_radians() + std::f32::consts::FRAC_PI_6).abs() < 1.0e-6
    );
    assert!(default_turret.primary_fields_valid);
    assert!(!default_turret.has_alternate_turret());

    let damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("DAMAGED"))
        .expect("select inherited damaged Draw state");
    let damaged_turret = &damaged[0].primary_turret;
    assert_eq!(damaged_turret.yaw_bone.as_deref(), Some("damageyaw"));
    assert_eq!(damaged_turret.pitch_bone.as_deref(), Some("barrelpitch"));
    assert!(
        (damaged_turret.yaw_art_angle_radians() - default_turret.yaw_art_angle_radians()).abs()
            < 1.0e-6,
        "normal ConditionState inherits Default's primary art offset"
    );
    assert!(
        damaged_turret.has_alternate_turret(),
        "an active AltTurretPitch is retained as TURRET_ALT, not routed into primary"
    );

    let really_damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("REALLYDAMAGED"))
        .expect("select None-cleared turret state");
    assert!(
        !really_damaged[0].primary_turret.has_primary_bone(),
        "C++ parseBoneNameKey clears each explicit None primary binding"
    );

    let transition = definition.draw_modules[0]
        .condition_states
        .iter()
        .find(|state| state.is_transition)
        .expect("retained transition state");
    assert_eq!(
        transition.primary_turret.yaw_bone.as_deref(),
        Some("hullyaw"),
        "TransitionState starts as a DefaultConditionState copy"
    );
    assert!(
        (transition.primary_turret.yaw_art_angle_radians() - std::f32::consts::FRAC_PI_4).abs()
            < 1.0e-6,
        "TransitionState local art angle overwrites its inherited source value"
    );
}

#[test]
fn w3d_hlod_weapon_bones_inherit_clear_exact_slots_and_freeze_state_identity() {
    let ini_content = r#"
Object DrawWeaponBoneProbe
  Draw = W3DTankDraw ModuleTag_01
    DefaultConditionState
      Model = ProbePristine
      WeaponFireFXBone = PRIMARY "Fx Bone"
      WeaponRecoilBone = PRIMARY Recoil
      WeaponMuzzleFlash = PRIMARY MuzzleFX
      WeaponLaunchBone = PRIMARY Launch
      WeaponFireFXBone = SECONDARY SecondaryFx
      WeaponLaunchBone = TERTIARY ThirdLaunch
    End
    ConditionState = DAMAGED
      Model = ProbeDamaged
      WeaponRecoilBone = PRIMARY DamageRecoil
      WeaponFireFXBone = SECONDARY None
      WeaponMuzzleFlash = TERTIARY "Third Muzzle FX"
    End
    ConditionState = REALLYDAMAGED
      Model = ProbeReallyDamaged
      WeaponFireFXBone = PRIMARY NONE
      WeaponRecoilBone = PRIMARY NONE
      WeaponMuzzleFlash = PRIMARY NONE
      WeaponLaunchBone = PRIMARY NONE
    End
  End
End
"#;

    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "draw_weapon_bone_probe.ini")
        .expect("parse source Draw weapon-bone states");
    let definition = parser
        .get_definition("DrawWeaponBoneProbe")
        .expect("parsed weapon-bone probe");

    let default = definition
        .select_draw_models_for_conditions(0)
        .expect("select pristine state");
    assert_eq!(default.len(), 1);
    assert_eq!(default[0].selected_condition_state_index, 0);
    let primary = default[0]
        .weapon_bone_bindings
        .slot(0)
        .expect("primary slot");
    assert_eq!(primary.fire_fx_bone_base.as_deref(), Some("fx bone"));
    assert_eq!(primary.recoil_bone_base.as_deref(), Some("recoil"));
    assert_eq!(primary.muzzle_flash_bone_base.as_deref(), Some("muzzlefx"));
    assert_eq!(primary.launch_bone_base.as_deref(), Some("launch"));
    assert_eq!(
        default[0]
            .weapon_bone_bindings
            .slot(1)
            .and_then(|slot| slot.fire_fx_bone_base.as_deref()),
        Some("secondaryfx")
    );
    assert_eq!(
        default[0]
            .weapon_bone_bindings
            .slot(2)
            .and_then(|slot| slot.launch_bone_base.as_deref()),
        Some("thirdlaunch")
    );

    let damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("DAMAGED"))
        .expect("select damaged state");
    assert_eq!(damaged.len(), 1);
    assert_eq!(damaged[0].selected_condition_state_index, 1);
    let damaged_primary = damaged[0]
        .weapon_bone_bindings
        .slot(0)
        .expect("inherited primary slot");
    assert_eq!(
        damaged_primary.fire_fx_bone_base.as_deref(),
        Some("fx bone")
    );
    assert_eq!(
        damaged_primary.recoil_bone_base.as_deref(),
        Some("damagerecoil"),
        "a local field overwrites just its own inherited C++ slot base"
    );
    assert_eq!(
        damaged[0]
            .weapon_bone_bindings
            .slot(1)
            .and_then(|slot| slot.fire_fx_bone_base.as_deref()),
        None,
        "None clears only the exact declared SECONDARY source field"
    );
    assert_eq!(
        damaged[0]
            .weapon_bone_bindings
            .slot(2)
            .and_then(|slot| slot.launch_bone_base.as_deref()),
        Some("thirdlaunch"),
        "unrelated slots remain inherited"
    );
    assert_eq!(
        damaged[0]
            .weapon_bone_bindings
            .slot(2)
            .and_then(|slot| slot.muzzle_flash_bone_base.as_deref()),
        Some("third muzzle fx"),
        "quoted C++ AsciiString bone names retain their full lowercased identity"
    );

    let really_damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("REALLYDAMAGED"))
        .expect("select really damaged state");
    assert_eq!(really_damaged[0].selected_condition_state_index, 2);
    assert!(
        really_damaged[0]
            .weapon_bone_bindings
            .slot(0)
            .is_some_and(|slot| {
                slot.fire_fx_bone_base.is_none()
                    && slot.recoil_bone_base.is_none()
                    && slot.muzzle_flash_bone_base.is_none()
                    && slot.launch_bone_base.is_none()
            })
    );
    assert!(really_damaged[0].weapon_bone_bindings.source_fields_valid);
}

#[test]
fn w3d_projectile_bone_feedback_keeps_module_mask_and_state_override_identity() {
    let ini_content = r#"
Object DrawProjectileFeedbackProbe
  Draw = W3DModelDraw ModuleTag_01
    ProjectileBoneFeedbackEnabledSlots = PRIMARY SECONDARY
    ProjectileBoneFeedbackEnabledSlots = +TERTIARY -SECONDARY
    DefaultConditionState
      Model = ProbePristine
      WeaponLaunchBone = PRIMARY Rack
      WeaponHideShowBone = PRIMARY "Missile Bay"
      WeaponLaunchBone = TERTIARY ThirdRack
    End
    ConditionState = DAMAGED
      Model = ProbeDamaged
      WeaponHideShowBone = PRIMARY None
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "draw_projectile_feedback_probe.ini")
        .expect("parse source projectile feedback records");
    let definition = parser
        .get_definition("DrawProjectileFeedbackProbe")
        .expect("parsed projectile feedback probe");

    let pristine = definition
        .select_draw_models_for_conditions(0)
        .expect("select pristine draw state")
        .pop()
        .expect("one source Draw module");
    assert_eq!(pristine.projectile_bone_feedback.enabled_slots, 0b101);
    assert!(pristine.projectile_bone_feedback.source_fields_valid);
    assert!(pristine.projectile_bone_feedback.is_enabled_for_slot(0));
    assert!(!pristine.projectile_bone_feedback.is_enabled_for_slot(1));
    assert!(pristine.projectile_bone_feedback.is_enabled_for_slot(2));
    assert_eq!(
        pristine
            .weapon_bone_bindings
            .slot(0)
            .and_then(|slot| slot.projectile_hide_show_bone.as_deref()),
        Some("missile bay"),
        "C++ parseWeaponBoneName preserves one lowercased exact override name"
    );

    let damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("DAMAGED"))
        .expect("select damaged draw state")
        .pop()
        .expect("one source Draw module");
    assert_eq!(
        damaged.projectile_bone_feedback,
        pristine.projectile_bone_feedback
    );
    assert_eq!(
        damaged
            .weapon_bone_bindings
            .slot(0)
            .and_then(|slot| slot.launch_bone_base.as_deref()),
        Some("rack"),
        "ConditionState inherits Default's unrelated launch bone"
    );
    assert_eq!(
        damaged
            .weapon_bone_bindings
            .slot(0)
            .and_then(|slot| slot.projectile_hide_show_bone.as_deref()),
        None,
        "an explicit C++ None clears only the selected state's override bone"
    );
}

#[test]
fn w3d_projectile_bone_feedback_fails_closed_for_malformed_module_input() {
    let ini_content = r#"
Object MalformedProjectileFeedbackProbe
  Draw = W3DModelDraw ModuleTag_01
    ProjectileBoneFeedbackEnabledSlots = PRIMARY SECONDARY
    DefaultConditionState
      Model = Probe
      ProjectileBoneFeedbackEnabledSlots = TERTIARY
      WeaponLaunchBone = PRIMARY Rack
    End
  End
End

Object MixedProjectileFeedbackProbe
  Draw = W3DModelDraw ModuleTag_01
    ProjectileBoneFeedbackEnabledSlots = PRIMARY +SECONDARY
    DefaultConditionState
      Model = Probe
      WeaponLaunchBone = PRIMARY Rack
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "malformed_projectile_feedback_probe.ini")
        .expect("retain malformed source records for fail-closed selection");

    for object_name in [
        "MalformedProjectileFeedbackProbe",
        "MixedProjectileFeedbackProbe",
    ] {
        let draw = parser
            .get_definition(object_name)
            .expect("parsed malformed projectile feedback probe")
            .select_draw_models_for_conditions(0)
            .expect("source still selects its model")
            .pop()
            .expect("one Draw module");
        assert!(
            !draw.projectile_bone_feedback.source_fields_valid,
            "{object_name} must not turn malformed module input into enabled visual feedback"
        );
    }
}

#[test]
fn w3d_projectile_bone_feedback_retail_tomahawk_scorpion_and_scud_keep_exact_slots() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ini_root = [
        root.join("windows_game/extracted_big_files/INIZH/Data/INI/Object"),
        root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/Object"),
    ]
    .into_iter()
    .find(|candidate| {
        candidate.join("AmericaVehicle.ini").is_file()
            && candidate.join("GLAVehicle.ini").is_file()
            && candidate.join("FactionBuilding.ini").is_file()
    });
    let Some(ini_root) = ini_root else {
        eprintln!(
            "skip: retail AmericaVehicle.ini/GLAVehicle.ini/FactionBuilding.ini are not available on disk"
        );
        return;
    };

    let mut parser = IniParser::new();
    for filename in [
        "AmericaVehicle.ini",
        "GLAVehicle.ini",
        "FactionBuilding.ini",
    ] {
        let path = ini_root.join(filename);
        let content = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read retail {}: {error}", path.display()));
        parser
            .parse_ini_content(&content, filename)
            .unwrap_or_else(|error| panic!("parse retail {filename}: {error}"));
    }

    let tomahawk = parser
        .get_definition("AmericaVehicleTomahawk")
        .expect("retail Tomahawk definition")
        .select_draw_models_for_conditions(0)
        .expect("retail Tomahawk default state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("AVTomahawk"))
        .expect("retail Tomahawk model");
    assert_eq!(tomahawk.projectile_bone_feedback.enabled_slots, 0b001);
    assert_eq!(
        tomahawk
            .weapon_bone_bindings
            .slot(0)
            .and_then(|slot| slot.projectile_hide_show_bone.as_deref()),
        Some("missile"),
        "retail Tomahawk uses one direct MISSILE child, not missile01"
    );
    let tomahawk_damaged = parser
        .get_definition("AmericaVehicleTomahawk")
        .expect("retail Tomahawk definition")
        .select_draw_models_for_conditions(model_condition_bit("REALLYDAMAGED"))
        .expect("retail damaged Tomahawk state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("AVTomahawk_D"))
        .expect("retail damaged Tomahawk model");
    assert_eq!(
        tomahawk_damaged
            .weapon_bone_bindings
            .slot(0)
            .and_then(|slot| slot.projectile_hide_show_bone.as_deref()),
        Some("missile"),
        "C++ normal ConditionState begins as a DefaultConditionState copy"
    );

    let scorpion = parser
        .get_definition("GLATankScorpion")
        .expect("retail Scorpion definition")
        .select_draw_models_for_conditions(model_condition_bit("WEAPONSET_PLAYER_UPGRADE"))
        .expect("retail upgraded Scorpion state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("UVLiteTank"))
        .expect("retail upgraded Scorpion model");
    assert_eq!(scorpion.projectile_bone_feedback.enabled_slots, 0b010);
    assert_eq!(
        scorpion
            .weapon_bone_bindings
            .slot(1)
            .and_then(|slot| slot.launch_bone_base.as_deref()),
        Some("weapona"),
        "retail Scorpion feedback belongs to its SECONDARY missile slot"
    );
    assert!(
        scorpion
            .weapon_bone_bindings
            .slot(1)
            .and_then(|slot| slot.projectile_hide_show_bone.as_deref())
            .is_none(),
        "without a C++ override the renderer must use numbered WeaponA01..NN children"
    );

    let scud = parser
        .get_definition("GLAScudStorm")
        .expect("retail Scud Storm definition")
        .select_draw_models_for_conditions(model_condition_bit("ATTACKING"))
        .expect("retail attacking Scud Storm state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("UBScudStrm_A2"))
        .expect("retail attacking Scud Storm model");
    assert_eq!(scud.projectile_bone_feedback.enabled_slots, 0b001);
    assert_eq!(
        scud.weapon_bone_bindings
            .slot(0)
            .and_then(|slot| slot.launch_bone_base.as_deref()),
        Some("weapona"),
        "retail Scud Storm feedback keeps its PRIMARY WeaponA launch base"
    );
    assert!(
        scud.weapon_bone_bindings
            .slot(0)
            .and_then(|slot| slot.projectile_hide_show_bone.as_deref())
            .is_none(),
        "retail Scud Storm relies on exact WeaponA01 through WeaponA09 children"
    );
}

#[test]
fn w3d_hlod_weapon_bones_fail_closed_for_unknown_slot_token() {
    let ini_content = r#"
Object MalformedWeaponBoneProbe
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = Probe
      WeaponFireFXBone = QUATERNARY InventedBone
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "malformed_weapon_bone_probe.ini")
        .expect("retain malformed source record for fail-closed selection");
    let draw = parser
        .get_definition("MalformedWeaponBoneProbe")
        .expect("parsed malformed weapon-bone probe")
        .select_draw_models_for_conditions(0)
        .expect("source still has a selected model")
        .pop()
        .expect("one Draw module");
    assert!(
        !draw.weapon_bone_bindings.source_fields_valid,
        "an unsupported WeaponSlotType must disable later recoil/topology use rather than alias PRIMARY"
    );
}

#[test]
fn w3d_hlod_weapon_bones_retail_scorpion_preserves_distinct_default_and_upgrade_slots() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ini_path = [
        root.join("windows_game/extracted_big_files/INIZH/Data/INI/Object/GLAVehicle.ini"),
        root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/Object/GLAVehicle.ini"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file());
    let Some(ini_path) = ini_path else {
        eprintln!("skip: retail GLAVehicle.ini is not available on disk");
        return;
    };
    let ini_content =
        std::fs::read_to_string(&ini_path).expect("read retail GLAVehicle source Object INI");
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(&ini_content, "GLAVehicle.ini")
        .expect("parse retail Scorpion Draw states");
    let scorpion = parser
        .get_definition("GLATankScorpion")
        .expect("retail Scorpion definition");
    let pristine = scorpion
        .select_draw_models_for_conditions(0)
        .expect("retail pristine Scorpion Draw state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("UVLiteTank"))
        .expect("retail pristine Scorpion uses UVLiteTank");
    let upgrade_bits = model_condition_bit("WEAPONSET_PLAYER_UPGRADE");
    let upgraded = scorpion
        .select_draw_models_for_conditions(upgrade_bits)
        .expect("retail upgrade Scorpion Draw state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("UVLiteTank"))
        .expect("retail upgrade Scorpion keeps UVLiteTank");

    assert_ne!(
        pristine.selected_condition_state_index, upgraded.selected_condition_state_index,
        "same retail mesh is used by distinct selected source states and cannot identify recoil topology by basename"
    );
    let pristine_primary = pristine
        .weapon_bone_bindings
        .slot(0)
        .expect("retail pristine PRIMARY");
    assert_eq!(
        pristine_primary.fire_fx_bone_base.as_deref(),
        Some("muzzle")
    );
    assert_eq!(pristine_primary.recoil_bone_base.as_deref(), Some("barrel"));
    assert_eq!(
        pristine_primary.muzzle_flash_bone_base.as_deref(),
        Some("muzzlefx")
    );
    assert_eq!(pristine_primary.launch_bone_base.as_deref(), Some("muzzle"));
    let upgraded_secondary = upgraded
        .weapon_bone_bindings
        .slot(1)
        .expect("retail upgraded SECONDARY");
    assert_eq!(
        upgraded_secondary.fire_fx_bone_base.as_deref(),
        Some("weapona")
    );
    assert_eq!(
        upgraded_secondary.launch_bone_base.as_deref(),
        Some("weapona")
    );
    assert_eq!(upgraded_secondary.recoil_bone_base, None);
    assert_eq!(upgraded_secondary.muzzle_flash_bone_base, None);
    assert_eq!(
        upgraded
            .weapon_bone_bindings
            .slot(0)
            .and_then(|slot| slot.recoil_bone_base.as_deref()),
        Some("barrel"),
        "the upgrade state preserves DefaultConditionState PRIMARY topology while adding exact SECONDARY launch data"
    );
}

#[test]
fn w3d_hlod_recoil_kinematics_freeze_module_defaults_and_velocity_overrides() {
    let ini_content = r#"
Object DrawRecoilProbe
  Draw = W3DModelDraw ModuleTag_01
    InitialRecoilSpeed = 120
    MaxRecoilDistance = 8
    RecoilDamping = .25
    RecoilSettleSpeed = 6
    DefaultConditionState
      Model = ProbePristine
    End
    ConditionState = DAMAGED
      Model = ProbeDamaged
    End
  End
  Draw = W3DModelDraw ModuleTag_02
    DefaultConditionState
      Model = CppDefaultProbe
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "draw_recoil_probe.ini")
        .expect("parse source Draw recoil module data");
    let definition = parser
        .get_definition("DrawRecoilProbe")
        .expect("parsed recoil definition");

    let pristine = definition
        .select_draw_models_for_conditions(0)
        .expect("select pristine Draw modules");
    let damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("DAMAGED"))
        .expect("select damaged Draw modules");
    let pristine_recoil = &pristine[0].recoil_kinematics;
    let damaged_recoil = &damaged[0].recoil_kinematics;
    assert!(pristine_recoil.is_visual_usable());
    assert_eq!(pristine_recoil, damaged_recoil);
    assert_eq!(
        pristine_recoil.initial_recoil_per_logic_frame().to_bits(),
        (120.0 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL).to_bits(),
        "C++ INI::parseVelocityReal divides authored recoil speed by logic FPS"
    );
    assert_eq!(pristine_recoil.max_recoil_distance(), 8.0);
    assert_eq!(pristine_recoil.recoil_damping(), 0.25);
    assert_eq!(
        pristine_recoil.recoil_settle_per_logic_frame().to_bits(),
        (6.0 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL).to_bits(),
        "C++ parses settle speed through the same velocity conversion"
    );

    let cpp_defaults = &pristine[1].recoil_kinematics;
    assert!(cpp_defaults.is_visual_usable());
    assert_eq!(cpp_defaults.initial_recoil_per_logic_frame(), 2.0);
    assert_eq!(cpp_defaults.max_recoil_distance(), 3.0);
    assert_eq!(cpp_defaults.recoil_damping(), 0.4);
    assert_eq!(cpp_defaults.recoil_settle_per_logic_frame(), 0.065);
    assert_ne!(
        cpp_defaults.initial_recoil_per_logic_frame().to_bits(),
        (2.0 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL).to_bits(),
        "constructor defaults are already stored values, not source velocity overrides"
    );
}

#[test]
fn w3d_hlod_recoil_kinematics_fail_closed_for_bad_or_nested_source() {
    let ini_content = r#"
Object BadDrawRecoilProbe
  Draw = W3DModelDraw ModuleTag_01
    InitialRecoilSpeed = not_a_number
    DefaultConditionState
      Model = Probe
      MaxRecoilDistance = 9
    End
  End
End

Object NonFiniteDrawRecoilProbe
  Draw = W3DModelDraw ModuleTag_01
    InitialRecoilSpeed = NaN
    DefaultConditionState
      Model = Probe
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "bad_draw_recoil_probe.ini")
        .expect("retain bad source data for a fail-closed presentation decision");

    let bad = parser
        .get_definition("BadDrawRecoilProbe")
        .expect("bad recoil definition")
        .select_draw_models_for_conditions(0)
        .expect("select bad recoil Draw state")
        .pop()
        .expect("one bad recoil Draw module");
    assert!(
        !bad.recoil_kinematics.source_fields_valid && !bad.recoil_kinematics.is_visual_usable(),
        "unknown numeric and nested module-only source fields must not silently use C++ defaults"
    );

    let nonfinite = parser
        .get_definition("NonFiniteDrawRecoilProbe")
        .expect("non-finite recoil definition")
        .select_draw_models_for_conditions(0)
        .expect("select non-finite recoil Draw state")
        .pop()
        .expect("one non-finite recoil Draw module");
    assert!(nonfinite.recoil_kinematics.source_fields_valid);
    assert!(
        !nonfinite.recoil_kinematics.is_visual_usable(),
        "a parsed NaN remains retained but cannot authorize visual recoil"
    );
}

#[test]
fn w3d_hlod_recoil_kinematics_retail_nuke_and_sentry_keep_distinct_overrides() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ini_root = [
        root.join("windows_game/extracted_big_files/INIZH/Data/INI/Object"),
        root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/Object"),
    ]
    .into_iter()
    .find(|candidate| {
        candidate.join("ChinaVehicle.ini").is_file()
            && candidate.join("AmericaVehicle.ini").is_file()
    });
    let Some(ini_root) = ini_root else {
        eprintln!("skip: retail ChinaVehicle.ini/AmericaVehicle.ini are not available on disk");
        return;
    };

    let mut parser = IniParser::new();
    for filename in ["ChinaVehicle.ini", "AmericaVehicle.ini"] {
        let path = ini_root.join(filename);
        let content = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read retail {}: {error}", path.display()));
        parser
            .parse_ini_content(&content, filename)
            .unwrap_or_else(|error| panic!("parse retail {filename}: {error}"));
    }

    let nuke = parser
        .get_definition("ChinaVehicleNukeLauncher")
        .expect("retail China Nuke Cannon")
        .select_draw_models_for_conditions(0)
        .expect("select retail Nuke Cannon Draw state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("NVNukeCn"))
        .expect("retail Nuke Cannon W3D module");
    let sentry = parser
        .get_definition("AmericaVehicleSentryDrone")
        .expect("retail Sentry Drone")
        .select_draw_models_for_conditions(0)
        .expect("select retail Sentry Drone Draw state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("AVSENTRY"))
        .expect("retail Sentry Drone W3D module");

    assert!(nuke.recoil_kinematics.is_visual_usable());
    assert!(sentry.recoil_kinematics.is_visual_usable());
    assert_eq!(
        nuke.recoil_kinematics
            .initial_recoil_per_logic_frame()
            .to_bits(),
        (120.0 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL).to_bits()
    );
    assert_eq!(nuke.recoil_kinematics.max_recoil_distance(), 8.0);
    assert_eq!(
        nuke.recoil_kinematics
            .recoil_settle_per_logic_frame()
            .to_bits(),
        (6.0 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL).to_bits()
    );
    assert_eq!(nuke.recoil_kinematics.recoil_damping(), 0.4);

    assert_eq!(
        sentry
            .recoil_kinematics
            .initial_recoil_per_logic_frame()
            .to_bits(),
        (10.0 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL).to_bits()
    );
    assert_eq!(sentry.recoil_kinematics.max_recoil_distance(), 1.5);
    assert_eq!(
        sentry
            .recoil_kinematics
            .recoil_settle_per_logic_frame()
            .to_bits(),
        (3.0 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL).to_bits()
    );
    assert_ne!(
        nuke.recoil_kinematics, sentry.recoil_kinematics,
        "retail source values must remain module identity, not a fixed recoil preset"
    );
}

#[test]
fn w3d_alt_turret_draw_retains_bone_names_and_art_angles_like_cpp_m_turrets_1() {
    // C++ ModelConditionInfo::m_turrets[1] keeps AltTurret/AltTurretPitch
    // bone NameKeys plus parseAngleReal AltTurretArtAngle/ArtPitch offsets.
    let ini_content = r#"
Object DrawAltTurretProbe
  Draw = W3DTankDraw ModuleTag_01
    DefaultConditionState
      Model = AltTurretProbe
      Turret = HullYaw
      AltTurret = AltYaw
      AltTurretPitch = AltPitch
      AltTurretArtAngle = 90
      AltTurretArtPitch = -30
    End
    ConditionState = DAMAGED
      AltTurret = None
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "draw_alt_turret_probe.ini")
        .expect("parse alt turret draw");
    let definition = parser
        .get_definition("DrawAltTurretProbe")
        .expect("parsed alt turret probe");
    let default = definition
        .select_draw_models_for_conditions(0)
        .expect("default state");
    let turret = &default[0].primary_turret;
    assert_eq!(turret.alternate_yaw_bone.as_deref(), Some("altyaw"));
    assert_eq!(turret.alternate_pitch_bone.as_deref(), Some("altpitch"));
    assert!(
        (turret.alternate_yaw_art_angle_radians() - std::f32::consts::FRAC_PI_2).abs() < 1.0e-6
    );
    assert!(
        (turret.alternate_pitch_art_angle_radians() + std::f32::consts::FRAC_PI_6).abs() < 1.0e-6
    );
    assert!(turret.alternate_fields_valid);
    // Primary art offsets are untouched by Alt* fields.
    assert_eq!(turret.yaw_art_angle_radians(), 0.0);
    assert_eq!(turret.pitch_art_angle_radians(), 0.0);
    // TURRET_ALT is drawn, not gated off.
    assert!(turret.has_alternate_turret());
    assert!(turret.turret_fields_valid());

    let damaged = definition
        .select_draw_models_for_conditions(model_condition_bit("DAMAGED"))
        .expect("damaged state");
    let damaged_turret = &damaged[0].primary_turret;
    assert_eq!(damaged_turret.alternate_yaw_bone, None, "None clears AltTurret");
    assert_eq!(damaged_turret.alternate_pitch_bone.as_deref(), Some("altpitch"));
    assert!(
        (damaged_turret.alternate_yaw_art_angle_radians() - std::f32::consts::FRAC_PI_2).abs()
            < 1.0e-6,
        "ConditionState inherits Default alt art offsets"
    );
}
