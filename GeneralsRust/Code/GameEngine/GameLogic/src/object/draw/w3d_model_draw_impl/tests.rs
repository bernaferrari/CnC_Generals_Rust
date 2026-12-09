#[cfg(test)]
#[path = "."]
mod tests {
    use super::*;

    #[test]
    fn show_sub_object_is_case_insensitive() {
        let mut draw = W3DModelDraw::new(W3DModelDrawModuleData::new());
        draw.show_sub_object("Gun_Barrel", true);
        draw.show_sub_object("gun_barrel", false);
        draw.update_sub_objects();

        assert_eq!(draw.sub_object_vec.len(), 1);
        assert_eq!(draw.sub_object_vec[0].sub_obj_name.as_str(), "gun_barrel");
        assert!(draw.sub_object_vec[0].hide);
    }

    #[test]
    fn update_sub_objects_deduplicates_by_normalized_name() {
        let mut draw = W3DModelDraw::new(W3DModelDrawModuleData::new());
        draw.sub_object_vec.push(HideShowSubObjInfo {
            sub_obj_name: AsciiString::from("Wheel_L"),
            hide: false,
        });
        draw.sub_object_vec.push(HideShowSubObjInfo {
            sub_obj_name: AsciiString::from("wheel_l"),
            hide: true,
        });
        draw.sub_objects_dirty = true;

        draw.update_sub_objects();

        assert_eq!(draw.sub_object_vec.len(), 1);
        assert_eq!(draw.sub_object_vec[0].sub_obj_name.as_str(), "wheel_l");
        assert!(draw.sub_object_vec[0].hide);
        assert!(!draw.sub_objects_dirty);
    }

    #[test]
    fn module_name_key_is_model_draw() {
        let draw = W3DModelDraw::new(W3DModelDrawModuleData::new());
        assert_eq!(
            draw.get_module_name_key(),
            NameKeyGenerator::name_to_key("W3DModelDraw")
        );
    }

    #[test]
    fn react_to_geometry_change_is_noop_like_cpp() {
        let mut draw = W3DModelDraw::new(W3DModelDrawModuleData::new());
        draw.need_recalc_bone_particle_systems = false;

        draw.react_to_geometry_change();

        assert!(!draw.need_recalc_bone_particle_systems);
    }

    #[test]
    fn state_change_stops_client_particle_trackers_immediately() {
        let mut data = W3DModelDrawModuleData::new();
        data.condition_states.push(ModelConditionInfo::new());
        data.condition_states.push(ModelConditionInfo::new());
        let mut draw = W3DModelDraw::new(data);
        draw.cur_state = Some(ActiveModelState::Condition(0));
        draw.particle_systems.push(ParticleSysTracker {
            id: 41,
            bone_index: 3,
            bone_name: AsciiString::from("FXBONE"),
            installed_row: None,
        });

        draw.set_model_state(1);

        assert!(draw.particle_systems.is_empty());
        assert!(draw.need_recalc_bone_particle_systems);
    }

    #[test]
    fn particle_bone_update_returns_true_like_cpp_even_without_owner() {
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.particle_sys_bones.push(ParticleSysBoneInfo {
            bone_name: AsciiString::from("FXBONE"),
            particle_system: AsciiString::from("Dust"),
        });
        data.condition_states.push(state);
        let mut draw = W3DModelDraw::new(data);
        draw.cur_state = Some(ActiveModelState::Condition(0));

        assert!(draw.update_bones_for_client_particle_systems());
    }

    #[test]
    fn particle_bone_matrix_helpers_use_cpp_translation_and_z_rotation() {
        let angle = 0.7_f32;
        let (sin_a, cos_a) = angle.sin_cos();
        let matrix = Matrix3D::from_cols_array(&[
            cos_a, sin_a, 0.0, 0.0, -sin_a, cos_a, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 9.0, 8.0, 7.0, 1.0,
        ]);

        assert_eq!(
            W3DModelDraw::matrix_translation(&matrix),
            Coord3D::new(9.0, 8.0, 7.0)
        );
        assert!((W3DModelDraw::matrix_z_rotation(&matrix) - angle).abs() < 0.0001);
    }

    #[test]
    fn model_condition_valid_stuff_preserves_cpp_bit_layout() {
        let mut state = ModelConditionInfo::new();
        state.pristine_bones.insert(
            1,
            PristineBoneInfo {
                transform: Matrix3D::IDENTITY,
                bone_index: 7,
            },
        );
        state.turrets.push(TurretInfo::new());
        state.weapon_projectile_launch_bone[0] = AsciiString::from("MUZZLE");
        state.weapon_barrels[0].push(WeaponBarrelInfo::new());
        state.public_bones.push(AsciiString::from("HEAD"));

        assert_eq!(
            model_condition_valid_stuff(&state),
            MODEL_CONDITION_PRISTINE_BONES_VALID
                | MODEL_CONDITION_TURRETS_VALID
                | MODEL_CONDITION_HAS_PROJECTILE_BONES
                | MODEL_CONDITION_BARRELS_VALID
                | MODEL_CONDITION_PUBLIC_BONES_VALID
        );
    }

    #[test]
    fn projectile_launch_bone_updates_stored_valid_stuff_bit() {
        let mut state = ModelConditionInfo::new();
        state.weapon_projectile_launch_bone[0] = AsciiString::from("muzzle");

        state.refresh_projectile_valid_bit();

        assert_eq!(
            state.valid_stuff & MODEL_CONDITION_HAS_PROJECTILE_BONES,
            MODEL_CONDITION_HAS_PROJECTILE_BONES
        );
    }

    #[test]
    fn runtime_validation_merges_extra_public_bones_once() {
        let mut state = ModelConditionInfo::new();
        let extra = [AsciiString::from("extra_bone")];

        state.validate_runtime_caches(&extra);
        state.validate_runtime_caches(&extra);

        assert_eq!(
            state.valid_stuff & MODEL_CONDITION_PUBLIC_BONES_VALID,
            MODEL_CONDITION_PUBLIC_BONES_VALID
        );
        assert_eq!(
            state
                .public_bones
                .iter()
                .filter(|bone| bone.as_str() == "extra_bone")
                .count(),
            1
        );
    }

    #[test]
    fn matrix3d_user_xfer_uses_cpp_raw_3x4_row_layout() {
        use game_engine::common::system::xfer_save::XferSave;
        use std::io::Cursor;

        let mut matrix = Matrix3D::from_cols_array(&[
            1.0, 5.0, 9.0, 13.0, 2.0, 6.0, 10.0, 14.0, 3.0, 7.0, 11.0, 15.0, 4.0, 8.0, 12.0, 16.0,
        ]);

        let mut bytes = Vec::new();
        {
            let cursor = Cursor::new(&mut bytes);
            let mut save = XferSave::new(cursor, 1);
            save.open("w3d_model_draw_matrix3d_user").unwrap();
            xfer_matrix3d_values(&mut save, &mut matrix).unwrap();
            save.close().unwrap();
        }

        assert_eq!(bytes.len(), 12 * std::mem::size_of::<f32>());
        for (index, expected) in (1..=12).map(|value| value as f32).enumerate() {
            let start = index * std::mem::size_of::<f32>();
            assert_eq!(&bytes[start..start + 4], &expected.to_le_bytes());
        }
    }

    #[test]
    fn matrix3d_user_xfer_load_restores_glam_bottom_row() {
        use game_engine::common::system::xfer_load::XferLoad;
        use std::io::Cursor;

        let bytes = (1..=12)
            .flat_map(|value| (value as f32).to_le_bytes())
            .collect::<Vec<_>>();
        let mut matrix = Matrix3D::from_cols_array(&[99.0; 16]);
        let mut load = XferLoad::new(Cursor::new(bytes), 1);

        load.open("w3d_model_draw_matrix3d_user").unwrap();
        xfer_matrix3d_values(&mut load, &mut matrix).unwrap();
        load.close().unwrap();

        assert_eq!(
            matrix.to_cols_array(),
            [
                1.0, 5.0, 9.0, 0.0, 2.0, 6.0, 10.0, 0.0, 3.0, 7.0, 11.0, 0.0, 4.0, 8.0, 12.0, 1.0
            ]
        );
    }

    #[test]
    fn exposes_object_draw_interface_from_draw_module() {
        let mut draw = W3DModelDraw::new(W3DModelDrawModuleData::new());

        assert!(DrawModule::get_object_draw_interface(&draw).is_some());
        assert!(DrawModule::get_object_draw_interface_mut(&mut draw).is_some());
    }

    #[test]
    fn bound_model_draw_initializes_best_empty_condition_state() {
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.conditions_yes.push(ModelConditionFlags::empty());
        data.condition_states.push(state);
        let mut draw = W3DModelDraw::new(data);

        draw.on_drawable_bound_to_object();

        assert_eq!(draw.cur_state, Some(ActiveModelState::Condition(0)));
    }

    #[test]
    fn bone_overrides_use_cpp_pitch_and_recoil_signs() {
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.conditions_yes.push(ModelConditionFlags::empty());
        state.turrets.push(TurretInfo {
            turret_pitch_bone: 11,
            turret_art_pitch: 0.25,
            ..TurretInfo::new()
        });
        state.valid_stuff |= MODEL_CONDITION_TURRETS_VALID | MODEL_CONDITION_BARRELS_VALID;
        state.weapon_barrels[0].push(WeaponBarrelInfo {
            recoil_bone: 12,
            ..WeaponBarrelInfo::new()
        });
        data.condition_states.push(state);
        let mut draw = W3DModelDraw::new(data);
        draw.cur_state = Some(ActiveModelState::Condition(0));
        draw.weapon_recoil_info[0].push(WeaponRecoilInfo {
            phase: RecoilState::Recoil,
            shift: 0.5,
            recoil_rate: 0.0,
        });

        let overrides = draw.collect_bone_overrides();

        let pitch = overrides
            .iter()
            .find(|override_state| override_state.bone_index == 11)
            .expect("pitch override");
        let recoil = overrides
            .iter()
            .find(|override_state| override_state.bone_index == 12)
            .expect("recoil override");

        let pitch_cols = pitch.transform.to_cols_array();
        assert!(pitch_cols[8] < 0.0);
        assert_eq!(recoil.transform.w_axis.x, -0.5);
    }

    #[test]
    fn weapon_fire_fx_starts_recoil_but_does_not_fabricate_handled_fx() {
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.conditions_yes.push(ModelConditionFlags::empty());
        state.weapon_barrels[0].push(WeaponBarrelInfo {
            fx_bone: 7,
            recoil_bone: 12,
            muzzle_flash_bone: 13,
            ..WeaponBarrelInfo::new()
        });
        state.mark_barrels_validated();
        data.condition_states.push(state);
        data.initial_recoil = 1.75;

        let mut draw = W3DModelDraw::new(data);
        draw.cur_state = Some(ActiveModelState::Condition(0));
        draw.weapon_recoil_info[0].push(WeaponRecoilInfo::default());

        let handled = ObjectDrawInterface::handle_weapon_fire_fx(
            &mut draw,
            0,
            0,
            None,
            &Coord3D::new(1.0, 2.0, 3.0),
            0.0,
            0.0,
            None,
            None,
        );

        assert!(!handled);
        assert!(matches!(
            draw.weapon_recoil_info[0][0].phase,
            RecoilState::RecoilStart
        ));
        assert_eq!(draw.weapon_recoil_info[0][0].recoil_rate, 1.75);
    }

    #[test]
    fn hidden_weapon_fx_fallback_preserves_the_logic_source_pose() {
        // C++ W3DModelDraw.cpp:3712-3738 uses the logic Object's transform
        // for hidden shooters, including units firing from a transport.
        let _lock = crate::test_sync::lock();
        let id = 93_573;
        let object = std::sync::Arc::new(std::sync::RwLock::new(crate::object::Object::new_test(
            id, 100.0,
        )));
        let registered = std::sync::Arc::new(std::sync::RwLock::new(
            crate::object::Object::new_test(id, 100.0),
        ));
        crate::object::registry::OBJECT_REGISTRY.register_object(id, &registered);
        struct Registration(ObjectID);
        impl Drop for Registration {
            fn drop(&mut self) {
                crate::object::registry::OBJECT_REGISTRY.unregister_object(self.0);
            }
        }
        let _registration = Registration(id);
        // Both allocations remain exclusively borrowed: selecting the live
        // pose cannot discover either of them through the registry.
        let _registered_guard = registered.write().unwrap();
        let mut source = object.write().unwrap();
        source
            .set_position(&Coord3D::new(81.0, -17.0, 9.0))
            .unwrap();
        source.set_orientation(0.7).unwrap();
        let pose = WeaponFireFxSource {
            position: *source.get_position(),
            transform: source.get_transform_matrix(),
        };
        let mut draw = W3DModelDraw::new(W3DModelDrawModuleData::new());
        draw.owner_id = Some(id);
        draw.hidden = true;
        let live_bone = Matrix3D::from_translation(Coord3D::new(-100.0, 12.0, 3.0));
        assert_eq!(
            draw.weapon_fire_fx_pose(Some(&pose), Some(&live_bone), 0, 0, 7),
            Some((pose.position, pose.transform)),
        );
        // Hidden drawables with no logic object must use their live bone.
        assert_eq!(
            draw.weapon_fire_fx_pose(None, Some(&live_bone), 0, 0, 7),
            Some((Coord3D::new(-100.0, 12.0, 3.0), live_bone)),
        );
        assert_eq!(draw.weapon_fire_fx_pose(None, None, 0, 0, 7), None);
        assert_eq!(draw.weapon_fire_fx_pose(Some(&pose), None, 0, 0, 0), None);
        draw.hidden = false;
        assert_eq!(
            draw.weapon_fire_fx_pose(Some(&pose), Some(&live_bone), 0, 0, 7),
            Some((Coord3D::new(-100.0, 12.0, 3.0), live_bone)),
        );
    }

    #[test]
    fn pristine_weapon_fx_pose_applies_source_rotation_and_translation() {
        let pose = WeaponFireFxSource {
            position: Coord3D::new(81.0, -17.0, 9.0),
            transform: Matrix3D::from_translation(Coord3D::new(81.0, -17.0, 9.0))
                * Matrix3D::from_rotation_z(std::f32::consts::FRAC_PI_2),
        };
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.weapon_fire_fx_bone[0] = AsciiString::from("Muzzle");
        let local = Matrix3D::from_translation(Coord3D::new(4.0, 0.0, 2.0));
        state.pristine_bones.insert(
            NameKeyGenerator::name_to_key("Muzzle01"),
            PristineBoneInfo {
                transform: local,
                bone_index: 7,
            },
        );
        data.condition_states.push(state);
        let mut draw = W3DModelDraw::new(data);
        draw.cur_state = Some(ActiveModelState::Condition(0));
        let (position, matrix) = draw
            .weapon_fire_fx_pose(Some(&pose), None, 0, 0, 7)
            .unwrap();
        assert!((position - Coord3D::new(81.0, -13.0, 11.0)).length() < 1.0e-5);
        assert_eq!(matrix, pose.transform * local);
        assert_eq!(draw.weapon_fire_fx_pose(None, None, 0, 0, 7), None);
    }

    #[test]
    fn held_shooter_fires_through_installed_hidden_model_draw_without_relocking() {
        use crate::object::drawable::{Drawable, DrawableExt, DrawableType};
        use crate::weapon::{Weapon, WeaponBonus, WeaponSlotType, WeaponTemplate};
        use std::sync::{Arc, RwLock};

        let _lock = crate::test_sync::lock();
        let id = 93_574;
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.weapon_barrels[0].push(WeaponBarrelInfo {
            fx_bone: 7,
            recoil_bone: 12,
            ..WeaponBarrelInfo::new()
        });
        state.mark_barrels_validated();
        data.condition_states.push(state);
        data.initial_recoil = 1.75;
        let data = ModuleDataHandle::new(data);
        let mut model = W3DModelDraw::new_with_module_data(data.clone());
        model.cur_state = Some(ActiveModelState::Condition(0));
        model.weapon_recoil_info[0].push(WeaponRecoilInfo::default());
        model.owner_id = Some(id);
        model.hidden = true;
        let mut drawable = Drawable::new(id, id, "HeldHiddenShooter".into(), DrawableType::Static);
        let installed = drawable.add_module(
            ModuleInterfaceType::DRAW,
            "W3DModelDraw".into(),
            "HeldHiddenShooterDraw".into(),
            data,
            Box::new(model),
        );
        let drawable = Arc::new(RwLock::new(drawable));
        let mut source = crate::object::Object::new_test(id, 100.0);
        source
            .set_position(&Coord3D::new(81.0, -17.0, 9.0))
            .unwrap();
        source.set_drawable(Some(drawable));
        let source = Arc::new(RwLock::new(source));
        crate::object::registry::OBJECT_REGISTRY.register_object(id, &source);
        struct Registration(ObjectID);
        impl Drop for Registration {
            fn drop(&mut self) {
                crate::object::registry::OBJECT_REGISTRY.unregister_object(self.0);
            }
        }
        let _registration = Registration(id);
        let source = source.write().unwrap();
        let weapon = Weapon::new(
            Arc::new(WeaponTemplate::new("HeldHiddenShooter".into())),
            WeaponSlotType::Primary,
        );
        weapon
            .fire_weapon_effects(
                id,
                source.get_position(),
                &Coord3D::new(140.0, 22.0, 0.0),
                false,
                &WeaponBonus::new(),
                Some(&source),
            )
            .unwrap();
        // Inspect the same installed module through its real entry, not a
        // second model state. Null FX still activates C++ barrel recoil.
        installed.with_module(|module| {
            let model = (module as &mut dyn std::any::Any)
                .downcast_mut::<W3DModelDraw>()
                .unwrap();
            assert!(matches!(
                model.weapon_recoil_info[0][0].phase,
                RecoilState::RecoilStart
            ));
            assert_eq!(model.weapon_recoil_info[0][0].recoil_rate, 1.75);
        });
    }

    #[test]
    fn state_activation_populates_turret_bones_from_pristine_bones() {
        let turret_key = name_key_generate("turret");
        let pitch_key = name_key_generate("pitch");

        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.conditions_yes.push(ModelConditionFlags::empty());
        state.turrets.push(TurretInfo {
            turret_angle_name_key: turret_key,
            turret_pitch_name_key: pitch_key,
            ..TurretInfo::new()
        });
        state.pristine_bones.insert(
            turret_key,
            PristineBoneInfo {
                transform: Matrix3D::IDENTITY,
                bone_index: 21,
            },
        );
        state.pristine_bones.insert(
            pitch_key,
            PristineBoneInfo {
                transform: Matrix3D::IDENTITY,
                bone_index: 22,
            },
        );
        data.condition_states.push(state);

        let mut draw = W3DModelDraw::new(data);
        draw.set_model_state(0);

        let state = draw.current_state().expect("active state");
        assert_eq!(state.turrets[0].turret_angle_bone, 21);
        assert_eq!(state.turrets[0].turret_pitch_bone, 22);
    }

    #[test]
    fn state_activation_populates_numbered_weapon_barrels_like_cpp() {
        let fx01_key = name_key_generate("fx01");
        let recoil01_key = name_key_generate("recoil01");
        let muzzle01_key = name_key_generate("muzzle01");
        let muzzle02_key = name_key_generate("muzzle02");
        let projectile01_key = name_key_generate("projectile01");
        let projectile02_key = name_key_generate("projectile02");
        let projectile01 = Matrix3D::from_translation(glam::Vec3::new(1.0, 0.0, 0.0));
        let projectile02 = Matrix3D::from_translation(glam::Vec3::new(2.0, 0.0, 0.0));

        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.conditions_yes.push(ModelConditionFlags::empty());
        state.weapon_fire_fx_bone[0] = AsciiString::from("fx");
        state.weapon_recoil_bone[0] = AsciiString::from("recoil");
        state.weapon_muzzle_flash[0] = AsciiString::from("muzzle");
        state.weapon_projectile_launch_bone[0] = AsciiString::from("projectile");
        state.pristine_bones.insert(
            fx01_key,
            PristineBoneInfo {
                transform: Matrix3D::IDENTITY,
                bone_index: 31,
            },
        );
        state.pristine_bones.insert(
            recoil01_key,
            PristineBoneInfo {
                transform: Matrix3D::IDENTITY,
                bone_index: 32,
            },
        );
        state.pristine_bones.insert(
            muzzle01_key,
            PristineBoneInfo {
                transform: Matrix3D::IDENTITY,
                bone_index: 33,
            },
        );
        state.pristine_bones.insert(
            muzzle02_key,
            PristineBoneInfo {
                transform: Matrix3D::IDENTITY,
                bone_index: 34,
            },
        );
        state.pristine_bones.insert(
            projectile01_key,
            PristineBoneInfo {
                transform: projectile01,
                bone_index: 35,
            },
        );
        state.pristine_bones.insert(
            projectile02_key,
            PristineBoneInfo {
                transform: projectile02,
                bone_index: 36,
            },
        );
        data.condition_states.push(state);

        let mut draw = W3DModelDraw::new(data);
        draw.set_model_state(0);

        let barrels = &draw.current_state().expect("active state").weapon_barrels[0];
        assert_eq!(barrels.len(), 2);
        assert_eq!(barrels[0].fx_bone, 31);
        assert_eq!(barrels[0].recoil_bone, 32);
        assert_eq!(barrels[0].muzzle_flash_bone, 33);
        assert_eq!(barrels[0].projectile_offset_mtx.w_axis.x, 1.0);
        assert_eq!(barrels[1].fx_bone, 31);
        assert_eq!(barrels[1].muzzle_flash_bone, 34);
        assert_eq!(barrels[1].projectile_offset_mtx.w_axis.x, 2.0);
    }

    #[test]
    fn state_activation_uses_unadorned_weapon_bone_fallback() {
        let fx_key = name_key_generate("fx");
        let projectile_key = name_key_generate("projectile");
        let projectile = Matrix3D::from_translation(glam::Vec3::new(3.0, 0.0, 0.0));

        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.conditions_yes.push(ModelConditionFlags::empty());
        state.weapon_fire_fx_bone[0] = AsciiString::from("fx");
        state.weapon_projectile_launch_bone[0] = AsciiString::from("projectile");
        state.pristine_bones.insert(
            fx_key,
            PristineBoneInfo {
                transform: Matrix3D::IDENTITY,
                bone_index: 41,
            },
        );
        state.pristine_bones.insert(
            projectile_key,
            PristineBoneInfo {
                transform: projectile,
                bone_index: 42,
            },
        );
        data.condition_states.push(state);

        let mut draw = W3DModelDraw::new(data);
        draw.set_model_state(0);

        let barrels = &draw.current_state().expect("active state").weapon_barrels[0];
        assert_eq!(barrels.len(), 1);
        assert_eq!(barrels[0].fx_bone, 41);
        assert_eq!(barrels[0].projectile_offset_mtx.w_axis.x, 3.0);
    }

    #[test]
    fn construction_percent_z_delta_matches_cpp_translate_z() {
        assert_eq!(
            W3DModelDraw::construction_percent_z_delta(0.0, 40.0),
            Some(-40.0)
        );
        assert_eq!(
            W3DModelDraw::construction_percent_z_delta(25.0, 40.0),
            Some(-30.0)
        );
        assert_eq!(
            W3DModelDraw::construction_percent_z_delta(50.0, 40.0),
            Some(-20.0)
        );
        assert_eq!(
            W3DModelDraw::construction_percent_z_delta(100.0, 40.0),
            Some(0.0)
        );
        assert_eq!(
            W3DModelDraw::construction_percent_z_delta(-1.0, 40.0),
            None,
            "C++ CONSTRUCTION_COMPLETE = -1 skips the sink"
        );
    }

    #[test]
    fn partial_construction_lowers_local_z() {
        let mut mtx = Matrix3D::from_translation(Coord3D::new(10.0, 20.0, 50.0));
        let dz = W3DModelDraw::construction_percent_z_delta(25.0, 40.0).expect("partial");
        W3DModelDraw::translate_z(&mut mtx, dz);
        assert!((mtx.w_axis.x - 10.0).abs() < 1e-5);
        assert!((mtx.w_axis.y - 20.0).abs() < 1e-5);
        assert!(
            (mtx.w_axis.z - 20.0).abs() < 1e-5,
            "25% of height 40 sinks Z by 30 (50 -> 20), got {}",
            mtx.w_axis.z
        );
    }

    #[test]
    fn attach_to_drawable_bone_adds_rotated_pristine_offset() {
        let mut data = W3DModelDrawModuleData::new();
        data.attach_to_drawable_bone = AsciiString::from("turret");
        data.attach_to_drawable_bone_offset = Coord3D::new(4.0, 0.0, 2.0);

        let mut state = ModelConditionInfo::new();
        state.flags = 1u32 << ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT;
        data.condition_states.push(state);

        let mut draw = W3DModelDraw::new(data);
        draw.set_model_state(0);

        let yaw = std::f32::consts::FRAC_PI_2;
        let mtx = Matrix3D::from_rotation_z(yaw)
            * Matrix3D::from_translation(Coord3D::new(10.0, 20.0, 30.0));
        let out = draw.adjust_transform_mtx(&mtx);

        // No drawable yet: cache stays unset. Rotate_Vector((4,0,2)) about +Z 90°.
        let expected = mtx.transform_vector3(Coord3D::new(4.0, 0.0, 2.0));
        assert!((out.w_axis.x - (mtx.w_axis.x + expected.x)).abs() < 1e-4);
        assert!((out.w_axis.y - (mtx.w_axis.y + expected.y)).abs() < 1e-4);
        assert!((out.w_axis.z - (mtx.w_axis.z + expected.z)).abs() < 1e-4);
    }

    #[test]
    fn construction_sink_without_owner_leaves_transform() {
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.flags = 1u32 << ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT;
        data.condition_states.push(state);
        let mut draw = W3DModelDraw::new(data);
        draw.set_model_state(0);

        let mtx = Matrix3D::from_translation(Coord3D::new(1.0, 2.0, 3.0));
        let out = draw.adjust_transform_mtx(&mtx);
        assert_eq!(out, mtx);
    }

    #[test]
    fn loop_pingpong_reverses_at_clip_end() {
        // C++ `Animatable3DObjClass::Compute_Current_Frame` ANIM_MODE_LOOP_PINGPONG
        // (animobj.cpp:941-963): reflect overflow and flip direction.
        let last = 4;
        let (frame, _, direction) = advance_anim_mode(AnimMode::LoopPingPong, last - 1, 5, 1, 1);
        assert_eq!(frame, last);
        assert_eq!(direction, -1);
        let (frame, _, direction) =
            advance_anim_mode(AnimMode::LoopPingPong, frame, 5, 1, direction);
        assert_eq!(frame, last - 1);
        assert_eq!(direction, -1);
        // C++ ANIM_MODE_LOOP wraps with period N-1: stepping onto the final
        // frame (index N-1) subtracts N-1, landing back on frame 0.
        let (wrapped, _, _) = advance_anim_mode(AnimMode::Loop, last - 1, 5, 1, 1);
        assert_eq!(wrapped, 0);
    }

    #[test]
    fn hidden_do_draw_still_ticks_animation() {
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.anim_mode = AnimMode::Once;
        state
            .animations
            .push(W3DAnimationInfo::new(AsciiString::from("idle"), false, 0.0));
        data.condition_states.push(state);
        let mut draw = W3DModelDraw::new(data);
        draw.set_model_state(0);
        draw.current_anim_num_frames = 4;
        draw.current_anim_frame = 0;
        draw.pause_animation = false;
        draw.hidden = true;
        draw.fully_obscured_by_shroud = true;
        draw.current_anim_speed_factor = 1.0;
        draw.anim_frame_accumulator = 0.0;
        DrawModule::do_draw_module(
            &mut draw,
            &Matrix3D::IDENTITY,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        assert_eq!(draw.current_anim_frame, 1);
    }

    #[test]
    fn attach_offset_goes_to_turret_pivots_not_launch() {
        // C++ `W3DModelDraw::getProjectileLaunchOffset` CACHE_ATTACH_BONE
        // (W3DModelDraw.cpp:3282-3372): offset is added to turret rot/pitch only.
        let mut data = W3DModelDrawModuleData::new();
        data.attach_to_drawable_bone = AsciiString::from("attach");
        data.attach_to_drawable_bone_offset = Coord3D::new(5.0, 6.0, 7.0);
        let mut state = ModelConditionInfo::new();
        let turret_key = name_key_generate("turret");
        state.turrets.push(TurretInfo {
            turret_angle_name_key: turret_key,
            ..TurretInfo::new()
        });
        state.pristine_bones.insert(
            turret_key,
            PristineBoneInfo {
                transform: Matrix3D::from_translation(Coord3D::new(1.0, 2.0, 3.0)),
                bone_index: 9,
            },
        );
        let launch = Matrix3D::from_translation(Coord3D::new(10.0, 0.0, 0.0));
        state.weapon_barrels[0].push(WeaponBarrelInfo {
            projectile_offset_mtx: launch,
            ..WeaponBarrelInfo::new()
        });
        data.condition_states.push(state);
        let draw = W3DModelDraw::new(data);
        let mut launch_pos = Matrix3D::IDENTITY;
        let mut rot = Coord3D::origin();
        let mut pitch = Coord3D::origin();
        assert!(ObjectDrawInterface::get_projectile_launch_offset(
            &draw,
            &ModelConditionFlags::empty(),
            0,
            0,
            &mut launch_pos,
            TurretType::Primary,
            &mut rot,
            &mut pitch,
        ));
        assert!((launch_pos.w_axis.x - 10.0).abs() < 1e-4);
        assert!((rot.x - 6.0).abs() < 1e-4);
        assert!((rot.y - 8.0).abs() < 1e-4);
        assert!((rot.z - 10.0).abs() < 1e-4);
    }

    #[test]
    fn replace_indicator_color_rebuilds_when_ok() {
        // C++ `W3DModelDraw::replaceIndicatorColor` (W3DModelDraw.cpp:3188-3207).
        let mut data = W3DModelDrawModuleData::new();
        data.ok_to_change_model_color = true;
        data.condition_states.push(ModelConditionInfo::new());
        let mut draw = W3DModelDraw::new(data);
        draw.set_model_state(0);
        ObjectDrawInterface::replace_indicator_color(&mut draw, 0x00AA_1122);
        assert_eq!(draw.hex_color() & 0x00FF_FFFF, 0x00AA_1122);
        assert_ne!(draw.hex_color() & 0xFF00_0000u32 as i32, 0);
    }

    #[test]
    fn validate_cached_bones_fills_from_hook() {
        let _serial = crate::test_sync::lock();
        // C++ `ModelConditionInfo::validateCachedBones` (W3DModelDraw.cpp:566-689)
        // + `doSingleBoneName` for public bones.
        register_pristine_bone_lookup_hook(Some(std::sync::Arc::new(
            |model, _scale, _frame, bone| {
                if model == "unit" && bone == "turret" {
                    Some((4, Matrix3D::from_translation(Coord3D::new(1.0, 0.0, 0.0))))
                } else {
                    None
                }
            },
        )));
        let mut state = ModelConditionInfo::new();
        state.model_name = AsciiString::from("unit");
        state.public_bones.push(AsciiString::from("turret"));
        state.validate_runtime_caches(&[]);
        let key = name_key_generate("turret");
        let bone = state.pristine_bones.get(&key).expect("cached");
        assert_eq!(bone.bone_index, 4);
        assert_eq!(
            state.valid_stuff & MODEL_CONDITION_PRISTINE_BONES_VALID,
            MODEL_CONDITION_PRISTINE_BONES_VALID
        );
        register_pristine_bone_lookup_hook(None);
    }

    #[test]
    fn get_current_bone_positions_uses_w3d_hook_not_empty_skeleton() {
        let _serial = crate::test_sync::lock();
        // C++ W3DModelDraw.cpp:3545-3621 queries the live HTree, not Drawable.skeleton.
        register_pristine_bone_lookup_hook(Some(std::sync::Arc::new(
            |model, _scale, _frame, bone| {
                if model == "unit" && bone.eq_ignore_ascii_case("WeaponFireFXBone") {
                    Some((7, Matrix3D::from_translation(Coord3D::new(3.0, 4.0, 5.0))))
                } else if model == "unit" && bone.eq_ignore_ascii_case("WeaponFireFXBone01") {
                    Some((8, Matrix3D::from_translation(Coord3D::new(6.0, 7.0, 8.0))))
                } else {
                    None
                }
            },
        )));
        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.model_name = AsciiString::from("unit");
        data.condition_states.push(state);
        let mut draw = W3DModelDraw::new(data);
        draw.set_model_state(0);

        let mut positions = [Coord3D::ZERO; 4];
        let mut transforms = [Matrix3D::IDENTITY; 4];
        let count = ObjectDrawInterface::get_current_bone_positions(
            &draw,
            "WeaponFireFXBone",
            0,
            &mut positions,
            &mut transforms,
            4,
        );
        assert_eq!(count, 1);
        assert!((positions[0] - Coord3D::new(3.0, 4.0, 5.0)).length() < 1e-4);

        let count = ObjectDrawInterface::get_current_bone_positions(
            &draw,
            "WeaponFireFXBone",
            1,
            &mut positions,
            &mut transforms,
            4,
        );
        assert_eq!(count, 1);
        assert!((positions[0] - Coord3D::new(6.0, 7.0, 8.0)).length() < 1e-4);

        register_pristine_bone_lookup_hook(None);
    }

    #[path = "projectile_plan_tests.rs"]
    mod projectile_plan_tests;

    #[path = "attachment_query_tests.rs"]
    mod attachment_query_tests;

    #[path = "cache_transfer_contract_tests.rs"]
    mod cache_transfer_contract_tests;

    struct CaptureVisualHooks {
        events: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl CaptureVisualHooks {
        fn new() -> Self {
            Self {
                events: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            }
        }

        fn events(&self) -> Vec<String> {
            self.events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        fn record(&self, event: String) {
            self.events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(event);
        }
    }

    impl generals_presentation::draw::TerrainDecalClient for CaptureVisualHooks {
        fn set_decal(&self, desc: &TerrainDecalDesc) {
            self.record(format!("decal:{}", desc.object_id));
        }
        fn set_size(&self, object_id: ObjectID, x: Real, y: Real) {
            self.record(format!("size:{object_id}:{x}:{y}"));
        }
        fn set_opacity(&self, object_id: ObjectID, opacity: Real) {
            self.record(format!("opacity:{object_id}:{opacity}"));
        }
        fn set_pose(&self, object_id: ObjectID, _position: Coord3D, angle: Real) {
            self.record(format!("pose:{object_id}:{angle}"));
        }
        fn set_shrouded(&self, object_id: ObjectID, shrouded: bool) {
            self.record(format!("shrouded:{object_id}:{shrouded}"));
        }
        fn set_shadow_enabled(&self, object_id: ObjectID, enabled: bool) {
            self.record(format!("shadow:{object_id}:{enabled}"));
        }
        fn release(&self, object_id: ObjectID) {
            self.record(format!("release:{object_id}"));
        }
    }

    impl generals_presentation::draw::TerrainTrackClient for CaptureVisualHooks {
        fn bind_track(&self, object_id: ObjectID, _width: Real, _texture: &str) -> Option<u32> {
            self.record(format!("bind:{object_id}"));
            Some(42)
        }
        fn unbind_track(&self, handle: u32) {
            self.record(format!("unbind:{handle}"));
        }
        fn add_edge(&self, handle: u32, _x: Real, _y: Real, _sync_time: u32) {
            self.record(format!("edge:{handle}"));
        }
        fn add_cap(&self, handle: u32, _x: Real, _y: Real, _sync_time: u32) {
            self.record(format!("cap:{handle}"));
        }
        fn set_airborne(&self, handle: u32) {
            self.record(format!("airborne:{handle}"));
        }
    }

    #[test]
    fn owner_aware_model_draw_uses_bound_world_visual_hooks_while_foreign_active() {
        let _serial = crate::test_sync::lock();
        let foreign_engine = crate::system::engine_stores::new_for_world();
        let foreign_hooks = std::sync::Arc::new(CaptureVisualHooks::new());
        crate::object::draw::client_visual::register_terrain_decal_client_in(
            foreign_engine.services(),
            foreign_hooks.clone(),
        );
        crate::object::draw::client_visual::register_terrain_track_client_in(
            foreign_engine.services(),
            foreign_hooks.clone(),
        );
        crate::system::engine_stores::install_active(foreign_engine);

        let owner_world = crate::system::engine_stores::new_world_services();
        let owner_hooks = std::sync::Arc::new(CaptureVisualHooks::new());
        crate::object::draw::client_visual::register_terrain_decal_client_in(
            &owner_world,
            owner_hooks.clone(),
        );
        crate::object::draw::client_visual::register_terrain_track_client_in(
            &owner_world,
            owner_hooks.clone(),
        );

        let mut draw = W3DModelDraw::new(W3DModelDrawModuleData::new());
        let visual_owner =
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world)).downgrade();
        let binding = DrawModuleBindingContext {
            owner_id: 4242,
            indicator_color: Color::white(),
            visual_owner: Some(visual_owner),
        };
        let facts = ModelDrawContext {
            instance_scale: 1.0,
            state_particles: true,
        };
        draw.on_bound_with_context(&binding, &facts);

        draw.terrain_decal = TerrainDecalType::Horde;
        draw.set_terrain_decal_size(20.0, 30.0);
        draw.set_terrain_decal_opacity(0.5);
        draw.track_handle = Some(ModelTerrainTrack::Standalone(42));
        draw.unbind_terrain_track();

        assert_eq!(
            owner_hooks.events(),
            vec![
                "size:4242:20:30".to_string(),
                "opacity:4242:0.5".to_string(),
                "unbind:42".to_string(),
            ]
        );
        assert!(foreign_hooks.events().is_empty());
    }

    #[test]
    fn owner_aware_dynamic_light_state_uses_bound_world_while_foreign_active() {
        let _serial = crate::test_sync::lock();
        let owner_world = crate::system::engine_stores::new_world_services();
        let foreign_world = crate::system::engine_stores::new_world_services();
        let object_id = 4244;

        let mut data = W3DModelDrawModuleData::new();
        data.receives_dynamic_lights = false;
        let mut draw = W3DModelDraw::new(data);
        let visual_owner =
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world)).downgrade();
        let binding = DrawModuleBindingContext {
            owner_id: object_id,
            indicator_color: Color::white(),
            visual_owner: Some(visual_owner),
        };
        let facts = ModelDrawContext {
            instance_scale: 1.0,
            state_particles: true,
        };

        crate::system::engine_stores::with_world_services(&foreign_world, || {
            draw.on_bound_with_context(&binding, &facts);
        });

        assert_eq!(
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world))
                .snapshot_receives_dynamic_light_states(),
            vec![(object_id, false)]
        );
        assert!(
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&foreign_world))
                .snapshot_receives_dynamic_light_states()
                .is_empty()
        );
    }

    #[test]
    fn owner_aware_dynamic_light_state_does_not_fall_back_after_owner_expiry() {
        let _serial = crate::test_sync::lock();
        let foreign_world = crate::system::engine_stores::new_world_services();
        let object_id = 4245;
        let visual_owner = {
            let owner_world = crate::system::engine_stores::new_world_services();
            crate::helpers::ClientVisualHandle::new(owner_world).downgrade()
        };
        assert!(visual_owner.world_services().is_none());

        let mut data = W3DModelDrawModuleData::new();
        data.receives_dynamic_lights = false;
        let mut draw = W3DModelDraw::new(data);
        let binding = DrawModuleBindingContext {
            owner_id: object_id,
            indicator_color: Color::white(),
            visual_owner: Some(visual_owner),
        };
        let facts = ModelDrawContext {
            instance_scale: 1.0,
            state_particles: true,
        };

        crate::system::engine_stores::with_world_services(&foreign_world, || {
            draw.on_bound_with_context(&binding, &facts);
        });

        assert!(
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&foreign_world))
                .snapshot_receives_dynamic_light_states()
                .is_empty(),
            "an expired owner must not fall back to whichever world is active"
        );
    }

    #[test]
    fn receives_dynamic_light_state_is_scoped_to_world_reset() {
        let _serial = crate::test_sync::lock();
        let owner_world = crate::system::engine_stores::new_world_services();
        let owner = crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world));
        owner
            .visual_hook_port()
            .set_receives_dynamic_lights(4246, false);
        assert_eq!(
            owner.snapshot_receives_dynamic_light_states(),
            vec![(4246, false)]
        );

        owner.clear_visual_state_for_reset();

        assert!(owner.snapshot_receives_dynamic_light_states().is_empty());
    }

    #[test]
    fn owner_aware_hlod_capture_uses_bound_world_while_foreign_active() {
        let _serial = crate::test_sync::lock();
        let owner_world = crate::system::engine_stores::new_world_services();
        let foreign_world = crate::system::engine_stores::new_world_services();
        let object_id = 4243;
        let owner_state = HlodLiveChildState {
            name: "OwnerModel.TREADSL".to_string(),
            hidden: false,
            local_transform: Matrix3D::IDENTITY,
            uv_animations_disabled: true,
        };
        let foreign_state = HlodLiveChildState {
            name: "ForeignModel.TREADSR".to_string(),
            hidden: false,
            local_transform: Matrix3D::IDENTITY,
            uv_animations_disabled: true,
        };
        let owner_hook: HlodLiveChildCaptureHook = std::sync::Arc::new({
            let owner_state = owner_state.clone();
            move |_| Some(vec![owner_state.clone()])
        });
        let foreign_hook: HlodLiveChildCaptureHook = std::sync::Arc::new({
            let foreign_state = foreign_state.clone();
            move |_| Some(vec![foreign_state.clone()])
        });
        register_hlod_live_child_capture_hook_in(&owner_world, Some(owner_hook));
        register_hlod_live_child_capture_hook_in(&foreign_world, Some(foreign_hook));

        let mut draw = W3DModelDraw::new(W3DModelDrawModuleData::new());
        let visual_owner =
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world)).downgrade();
        let binding = DrawModuleBindingContext {
            owner_id: object_id,
            indicator_color: Color::white(),
            visual_owner: Some(visual_owner),
        };
        let facts = ModelDrawContext {
            instance_scale: 1.0,
            state_particles: true,
        };
        draw.on_bound_with_context(&binding, &facts);

        crate::system::engine_stores::with_world_services(&foreign_world, || {
            let bone_overrides = Vec::new();
            let sub_object_visibility = Vec::new();
            draw.capture_and_publish_hlod_live_child_states(&HlodLiveChildCaptureRequest {
                object_id,
                model_name: "OwnerModel",
                bone_overrides: &bone_overrides,
                sub_object_visibility: &sub_object_visibility,
                animation_name: None,
                animation_time: 0.0,
            });
        });

        assert_eq!(
            peek_hlod_live_child_states_in(&owner_world, object_id),
            Some(vec![owner_state])
        );
        assert_eq!(peek_hlod_live_child_states_in(&foreign_world, object_id), None);
        let _ = take_hlod_live_child_states_in(&owner_world, object_id);
    }

    #[test]
    fn projected_decal_size_falls_back_to_render_bounds_and_geometry_like_cpp() {
        let _serial = crate::test_sync::lock();
        let owner_world = crate::system::engine_stores::new_world_services();
        let model_bounds: ModelBoundsHook =
            std::sync::Arc::new(|model| (model == "AVTank").then_some(([0.0; 3], [6.0, 4.0, 5.0])));
        register_model_bounds_hook_in(&owner_world, Some(model_bounds));

        let mut data = W3DModelDrawModuleData::new();
        let mut state = ModelConditionInfo::new();
        state.model_name = AsciiString::from("AVTank");
        data.condition_states.push(state);
        let mut draw = W3DModelDraw::new(data);
        let visual_owner =
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world)).downgrade();
        draw.on_bound_with_context(
            &DrawModuleBindingContext {
                owner_id: 9001,
                indicator_color: Color::white(),
                visual_owner: Some(visual_owner),
            },
            &ModelDrawContext {
                instance_scale: 1.0,
                state_particles: false,
            },
        );
        let mut geometry = crate::common::types::GeometryInfo::default();
        geometry.shape.set(
            game_engine::common::system::GeometryType::Box,
            false,
            10.0,
            9.0,
            7.0,
        );

        // Explicit template size stays intact for SHADOW_DECAL.
        assert_eq!(
            draw.resolve_projected_decal_size(
                crate::common::types::SHADOW_DECAL,
                30.0,
                20.0,
                &geometry,
            ),
            (30.0, 20.0)
        );
        // Zero template size falls back to render-object bounding box (Extent * 2).
        assert_eq!(
            draw.resolve_projected_decal_size(
                crate::common::types::SHADOW_DECAL,
                0.0,
                0.0,
                &geometry,
            ),
            (12.0, 8.0)
        );
        // SHADOW_PROJECTION derives its footprint from the render-object bounding box.
        assert_eq!(
            draw.resolve_projected_decal_size(
                crate::common::types::SHADOW_PROJECTION,
                0.0,
                0.0,
                &geometry,
            ),
            (12.0, 8.0)
        );
        // When render bounds are unavailable, fall back to GeometryInfo extents * 2.
        register_model_bounds_hook_in(&owner_world, None);
        assert_eq!(
            draw.resolve_projected_decal_size(
                crate::common::types::SHADOW_DECAL,
                0.0,
                0.0,
                &geometry,
            ),
            (18.0, 14.0)
        );
    }

    #[test]
    fn projected_decal_layer_height_uses_bridge_offset_when_not_on_ground() {
        let _serial = crate::test_sync::lock();
        let owner_world = crate::system::engine_stores::new_world_services();
        {
            let mut terrain = owner_world.terrain().write().unwrap();
            let bridge_info = crate::terrain::BridgeInfo::from_landmark(
                Coord3D::new(5.0, 5.0, 20.0),
                0.0,
                5.0,
                5.0,
                crate::object::INVALID_ID,
            );
            terrain.prepend_bridge_on_layer(
                bridge_info,
                AsciiString::from("TestBridge"),
                crate::path::PathfindLayerEnum::Bridge1,
            );
        }
        let hooks =
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world))
                .visual_hook_port();

        assert_eq!(
            hooks.projected_decal_layer_height(
                5.0,
                5.0,
                crate::common::PathfindLayerEnum::Ground,
            ),
            None
        );
        let bridge_height = hooks
            .projected_decal_layer_height(5.0, 5.0, crate::common::PathfindLayerEnum::Bridge1)
            .expect("bridge layer height");
        assert!(
            (bridge_height - 21.5).abs() < 1e-4,
            "expected BRIDGE_OFFSET_FACTOR (1.5) + bridge height (20.0) = 21.5, got {bridge_height}"
        );
    }
}

// Actual canonical runtime inspection/production callback, test build only.
#[cfg(test)]
impl W3DModelDraw {
    pub(crate) fn owner_context_probe(&self) -> (String, bool) {
        (
            self.current_state()
                .map(|state| state.model_name.as_str().to_owned())
                .unwrap_or_default(),
            self.need_recalc_bone_particle_systems,
        )
    }

    pub(crate) fn finish_owner_context_particle_recalc(&mut self) {
        self.recalc_bones_for_client_particle_systems();
    }

}
