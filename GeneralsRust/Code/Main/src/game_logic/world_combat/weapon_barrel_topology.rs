//! Cache-only host configuration of C++ `Drawable::getBarrelCount`.
//!
//! `Weapon::privateFireWeapon` asks the live Drawable for a slot's count just
//! before it chooses the barrel.  Main's renderer must never write GameLogic,
//! so the equivalent answer is built from the exact current Object INI Draw
//! state and a previously validated W3D topology at a map/startup boundary.
//! A combat tick only consults that immutable cache; it never opens an archive
//! or guesses from a template/model suffix.

use super::super::*;
use crate::assets::pristine_bones::PristineBoneAssets;
use generals_sim::weapon::{TurretType, WeaponSlotType};

impl GameLogic {
    /// Apply cache-resident C++ `Drawable::getBarrelCount` answers to one
    /// concrete host Object before an accepted WeaponSet discharge.
    ///
    /// `false` means the current exact Draw state is not yet known or cannot
    /// be represented by Main's supported rigid W3D topology. The Object
    /// deliberately retains its existing runtime topology in that case: an
    /// unavailable cache lookup is not evidence that C++ Drawable returned
    /// zero barrels.
    pub(in super::super) fn configure_cached_weapon_barrel_topology_for_object(
        &mut self,
        source: ObjectId,
    ) -> bool {
        let Some(object) = self.objects.get(&source) else {
            return false;
        };
        if object.identity.template_name.trim().is_empty() {
            return false;
        }
        let Some(manager_arc) = self.application_assets() else {
            return false;
        };
        // The model catalogue is shared with WGPU preparation. A fixed-step
        // combat path must not wait for it: map/start prewarming is the
        // authorized I/O boundary, and a busy cache leaves the prior topology
        // untouched (the first-use default is one barrel).
        let Ok(mut manager) = manager_arc.try_lock() else {
            return false;
        };
        let Some(counts) =
            manager.cached_weapon_barrel_counts_for_object_conditions(
                &object.identity.template_name,
                object.model_condition_bits,
            )
        else {
            return false;
        };
        drop(manager);

        let Some(object) = self.objects.get_mut(&source) else {
            return false;
        };
        for (slot, count) in [
            WeaponSlotType::Primary,
            WeaponSlotType::Secondary,
            WeaponSlotType::Tertiary,
        ]
        .into_iter()
        .zip(counts)
        {
            let slot = slot as u8;
            if object.armament.slot(slot).is_some() {
                // A successful cache lookup with no first nonzero Draw-module
                // answer is C++ `Drawable::getBarrelCount(slot) == 0`. Keep
                // that distinct from the outer unavailable-cache case above:
                // `Weapon::privateFireWeapon` resets its cursor/cadence before
                // every zero-topology shot.
                let _ = object.set_weapon_barrel_count_for_slot(slot, count.unwrap_or(0));
            }
        }
        true
    }

    /// C++ `Drawable::handleWeaponFireFX` (`W3DModelDraw.cpp:3672-3727`):
    /// the fired barrel's FireFX plays at that barrel's FX-bone world matrix.
    ///
    /// Host equivalent resolved from the same cache boundary as
    /// [`GameLogic::configure_cached_weapon_barrel_topology_for_object`]:
    /// the cached per-condition barrel counts prove the barrel topology
    /// exists, the selected Draw models supply the authored FX-bone base,
    /// and this world's bound asset owner supplies the selected Draw bone
    /// offset. Returns the complete host Y-up world matrix, matching
    /// W3DModelDraw.cpp:3703-3708. `None` means no cached
    /// topology or no FX bone: callers must fall back to the source position.
    pub(in super::super) fn weapon_fire_fx_bone_world(
        &self,
        source: ObjectId,
        weapon_slot: WeaponSlotType,
        fired_barrel: u8,
    ) -> Option<glam::Mat4> {
        let object = self.objects.get(&source)?;
        if object.identity.template_name.trim().is_empty()
            || object
                .get_template()
                .authored_draw_models_for_conditions(object.model_condition_bits)
                .is_some_and(|models| models.is_empty())
        {
            return None;
        }

        let manager_arc = self.application_assets()?;
        // The model catalogue is shared with WGPU preparation. A fixed-step
        // combat path must not wait for it: a busy cache is a fallback to the
        // source position, never evidence about barrels.
        let mut manager = manager_arc.try_lock().ok()?;
        let barrel_count = manager
            .cached_weapon_barrel_counts_for_object_conditions(
                &object.identity.template_name,
                object.model_condition_bits,
            )?
            .get(weapon_slot as usize)
            .copied()
            .flatten()?;
        let (fx_base, fx_draw) = manager
            .select_draw_models_for_object_conditions(
                &object.identity.template_name,
                object.model_condition_bits,
            )?
            .into_iter()
            .find_map(|model| {
                if !model.weapon_bone_bindings.source_fields_valid {
                    return None;
                }
                model
                    .weapon_bone_bindings
                    .slot(weapon_slot as u8)
                    .and_then(|slot| slot.fire_fx_bone_base.clone())
                    .filter(|base| !base.trim().is_empty())
                    .map(|base| (base, model.clone()))
            })?;

        if barrel_count == 0 || u32::from(fired_barrel) >= u32::from(barrel_count) {
            return None;
        }

        // C++ `validateWeaponBarrelInfo` names barrels `{base}01`.. and a
        // numbered FireFX record reuses the previous numbered FX pivot when
        // its own pivot is missing (retail multi-flash exception); the
        // unadorned base is the single-barrel name. The selected Draw module
        // owns the exact model: never ask the process-active client hook to
        // reinterpret the Object template's composite model name.
        let scale = object.thing().template.asset_scale;
        let pristine_pose = |bone_name: &str| {
            let bones = manager
                .pristine_bones_for_selected_draw(&fx_draw, scale, bone_name, 0, 1)
                .ok()?;
            bones.first().copied()
        };
        let mut pose = None;
        for index in (1..=u32::from(fired_barrel) + 1).rev() {
            let numbered = format!("{fx_base}{index:02}");
            if let Some(found) = pristine_pose(&numbered) {
                pose = Some(found);
                break;
            }
        }
        let mut bone_local = pose.or_else(|| pristine_pose(&fx_base))?;
        // The pristine pose points along the hull. C++ reads the live bone,
        // which has already turned and pitched with its turret.
        let info = &fx_draw.primary_turret;
        let aim = match object.which_turret_for_weapon_slot(weapon_slot as u8) {
            TurretType::Primary if info.primary_fields_valid => Some((
                info.yaw_bone.as_deref(),
                info.pitch_bone.as_deref(),
                object.turrets.turret_ai.turret_angle_deg.to_radians() + info.yaw_art_angle_radians(),
                object.turrets.turret_ai.turret_pitch_deg.to_radians() + info.pitch_art_angle_radians(),
            )),
            TurretType::Secondary if info.alternate_fields_valid => object.turrets.alt_turret_ai.as_ref().map(|ai| (
                info.alternate_yaw_bone.as_deref(),
                info.alternate_pitch_bone.as_deref(),
                ai.turret_angle_deg.to_radians() + info.alternate_yaw_art_angle_radians(),
                ai.turret_pitch_deg.to_radians() + info.alternate_pitch_art_angle_radians(),
            )),
            _ => None,
        };
        if let Some((yaw_bone, pitch_bone, yaw, pitch)) = aim {
            let about = |name: Option<&str>, turn: glam::Mat4| {
                name.and_then(&pristine_pose).map_or(glam::Mat4::IDENTITY, |pivot| pivot * turn * pivot.inverse())
            };
            bone_local = about(yaw_bone, glam::Mat4::from_rotation_z(yaw))
                * about(pitch_bone, glam::Mat4::from_rotation_y(-pitch))
                * bone_local;
        }
        drop(manager);

        // Convert W3D local coordinates to host Y-up once. Use the same
        // object transform as the model. Positive host yaw turns +X toward
        // -Z, and swapping Y/Z reverses the local rotation's handedness.
        let local = generals_sim::combat::projectile_flight::swap_transform_yz(bone_local);
        Some(object.get_transform_matrix() * local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{W3dHierarchy, W3dHlod, W3dHlodLod, W3dPivot};

    fn fire_fx_test_model(model_key: &str, first_bone_translation: [f32; 3]) -> crate::assets::W3DModel {
        let pivot = |name: &str, parent_idx, translation| W3dPivot {
            name: name.into(),
            parent_idx,
            translation,
            euler_angles: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        };
        let mut model = crate::assets::W3DModel::new(model_key.into());
        model.hierarchy = Some(W3dHierarchy {
            name: format!("{model_key}Rig"),
            pivots: vec![
                pivot("ROOT", u32::MAX, [0.0; 3]),
                pivot("WEAPONA01", 0, first_bone_translation),
                pivot("WEAPONA02", 1, [1.0, 2.0, 3.0]),
            ],
            pivot_fixups: Vec::new(),
        });
        model.hlods = vec![W3dHlod {
            version: 0,
            name: model_key.into(),
            hierarchy_name: format!("{model_key}Rig"),
            lods: vec![W3dHlodLod { max_screen_size: 1.0, subobjects: Vec::new() }],
            aggregates: None,
            proxies: None,
            has_unrendered_aggregates: false,
            has_invalid_trailing_records: false,
        }];
        model
    }

    fn fire_fx_test_definition(model_key: &str) -> crate::assets::ObjectDefinition {
        let source = format!(
            r#"Object SameBarrelTemplate
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = {model_key}
      WeaponFireFXBone = PRIMARY WeaponA
    End
  End
End
"#
        );
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(&source, "fire_fx_owner_test.ini")
            .expect("test Object INI");
        parser
            .get_definition("SameBarrelTemplate")
            .expect("parsed test Object")
            .clone()
    }

    fn fire_fx_world(
        model_key: &str,
        first_bone_translation: [f32; 3],
    ) -> (GameLogic, ObjectId) {
        const TEMPLATE: &str = "SameBarrelTemplate";
        let mut world = GameLogic::new();
        world
            .definitions.templates
            .insert(TEMPLATE.into(), ThingTemplate::new(TEMPLATE));
        let id = world.create_object(TEMPLATE, Team::USA, Vec3::ZERO).unwrap();
        let condition_bits = world.host_object(id).unwrap().model_condition_bits;
        let mut assets = crate::assets::AssetManager::new().unwrap();
        assets.admit_test_object_definition(fire_fx_test_definition(model_key));
        assets.admit_test_w3d_source(model_key, fire_fx_test_model(model_key, first_bone_translation));
        assets.seed_weapon_barrel_counts_for_test(
            TEMPLATE,
            condition_bits,
            [Some(2), None, None],
        );
        world.bind_application_assets(std::sync::Arc::new(std::sync::Mutex::new(assets)));
        (world, id)
    }

    #[test]
    fn weapon_fire_fx_bone_follows_rotated_model_in_host_space() {
        let (mut world, id) = fire_fx_world("RotatedModel", [10.0, 2.0, 3.0]);
        let pose = glam::Mat4::from_translation(Vec3::new(20.0, 10.0, 40.0))
            * glam::Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2);
        assert!(world.set_registered_object_transform(id, pose));
        let visual = world
            .weapon_fire_fx_bone_world(id, WeaponSlotType::Primary, 0)
            .unwrap();
        assert!(visual.w_axis.truncate().abs_diff_eq(Vec3::new(22.0, 13.0, 30.0), 1e-5));
        assert!(visual.x_axis.abs_diff_eq(pose.x_axis, 1e-5));
    }

    #[test]
    fn weapon_fire_fx_bone_uses_the_bound_world_assets_with_a_published_peer() {
        let (owner, owner_id) = fire_fx_world("OwnerGunHlod", [10.0, 20.0, 30.0]);
        let (mut foreign, foreign_id) = fire_fx_world("ForeignGunHlod", [40.0, 50.0, 60.0]);
        assert_eq!(owner_id, foreign_id);

        let owner_pose = foreign.with_own_services(|| {
            owner.weapon_fire_fx_bone_world(owner_id, WeaponSlotType::Primary, 0)
        });
        assert_eq!(
            owner_pose.map(|matrix| matrix.w_axis.truncate()),
            Some(Vec3::new(10.0, 30.0, 20.0)),
            "foreign-active publication must not replace the owner world's decoded W3D"
        );

        let mut owner = owner;
        let foreign_pose = owner.with_own_services(|| {
            foreign.weapon_fire_fx_bone_world(foreign_id, WeaponSlotType::Primary, 0)
        });
        assert_eq!(
            foreign_pose.map(|matrix| matrix.w_axis.truncate()),
            Some(Vec3::new(40.0, 60.0, 50.0)),
            "the peer world's own bound assets must win in the opposite direction"
        );
    }

    #[test]
    fn cached_barrel_topology_uses_the_receiving_world_with_a_published_peer() {
        const TEMPLATE: &str = "SameBarrelTemplate";
        let primary = WeaponSlotType::Primary as u8;
        let world_with_barrels = |count| {
            let mut world = GameLogic::new();
            world
                .definitions.templates
                .insert(TEMPLATE.into(), ThingTemplate::new(TEMPLATE));
            let id = world.create_object(TEMPLATE, Team::USA, Vec3::ZERO).unwrap();
            let object = world.host_object_mut(id).unwrap();
            object.armament.weapon = Some(Weapon {
                damage: 1.0,
                range: 100.0,
                ..Weapon::default()
            });
            let mut assets = crate::assets::AssetManager::new().unwrap();
            assets.seed_weapon_barrel_counts_for_test(
                TEMPLATE,
                object.model_condition_bits,
                [Some(count), None, None],
            );
            world.bind_application_assets(std::sync::Arc::new(std::sync::Mutex::new(assets)));
            (world, id)
        };
        let (mut first, first_id) = world_with_barrels(2);
        let (mut second, second_id) = world_with_barrels(3);
        assert_eq!(first_id, second_id);

        second.with_own_services(|| {
            assert!(first.configure_cached_weapon_barrel_topology_for_object(first_id));
        });
        first.with_own_services(|| {
            assert!(second.configure_cached_weapon_barrel_topology_for_object(second_id));
        });
        for (world, id, expected) in [(&first, first_id, 2), (&second, second_id, 3)] {
            let state = world
                .host_object(id)
                .unwrap()
                .weapon_barrel_state_for_slot(primary)
                .unwrap();
            assert_eq!(state.barrel_count, expected);
        }
    }

    #[test]
    fn known_zero_barrel_topology_resets_cxx_prefire_cadence_on_every_shot() {
        let mut object = Object::new(
            ThingTemplate::new("KnownZeroTopology"),
            ObjectId(114),
            Team::USA,
        );
        object.armament.weapon = Some(Weapon {
            damage: 1.0,
            range: 100.0,
            ..Weapon::default()
        });
        object.armament.firing.weapon_instances[0] =
            crate::game_logic::object::WeaponInstanceState::new(3, 4, None);
        object.armament.firing.weapon_instances[0].current_barrel = 3;
        object.armament.firing.weapon_instances[0].shots_left_on_barrel = 1;

        // This is the exact conversion after a valid Draw sequence proves
        // `Drawable::getBarrelCount(slot) == 0`, not a cache miss.
        assert!(object.set_weapon_barrel_count_for_slot(0, 0));
        let state = object
            .weapon_barrel_state_for_slot(0)
            .expect("attached PRIMARY has a cursor");
        assert_eq!(state.barrel_count, 0);
        // C++ retains a post-last-shot overflow cursor until the next actual
        // `Weapon::privateFireWeapon` compares it with Drawable's current
        // count. Configuring a Draw state is not itself a fire operation.
        assert_eq!(state.current_barrel, 3);

        for _ in 0..2 {
            assert_eq!(object.fired_barrel_for_slot(0), Some(0));
            object.advance_weapon_barrel_after_shot(0);
            let state = object
                .weapon_barrel_state_for_slot(0)
                .expect("attached PRIMARY has a cursor");
            assert_eq!(
                (state.current_barrel, state.shots_left_on_barrel),
                (0, 2),
                "every zero-topology pre-fire resets a three-shot cadence before the shot"
            );
        }

        // When a later condition state exposes two barrels, C++ carries the
        // state left by the immediately preceding zero-topology shot. It does
        // not fabricate a one-barrel cadence or reset merely on state change.
        assert!(object.set_weapon_barrel_count_for_slot(0, 2));
        assert_eq!(object.fired_barrel_for_slot(0), Some(0));
        let state = object
            .weapon_barrel_state_for_slot(0)
            .expect("attached PRIMARY has a cursor");
        assert_eq!((state.current_barrel, state.shots_left_on_barrel), (0, 2));
        object.advance_weapon_barrel_after_shot(0);
        assert_eq!(
            object
                .weapon_barrel_state_for_slot(0)
                .expect("attached PRIMARY has a cursor")
                .shots_left_on_barrel,
            1
        );
    }
}
