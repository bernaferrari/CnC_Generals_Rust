//! Weapon.cpp:2388, ProjectileStreamUpdate::getAllPoints and
//! W3DProjectileStreamDraw::doDrawModule. Exercise the actual Core factory,
//! two accepted missile shots and the snapshots consumed by the renderer.

use super::*;
use game_engine::common::name_key_generator::NameKeyNamespace;
use game_engine::common::thing::{module_factory::ModuleFactory, thing_factory::ThingFactory};
use gamelogic::common::{Coord3D, DefaultThingTemplate};
use gamelogic::object::object_factory::{ObjectCreationFlags, ObjectFactory};
use gamelogic::weapon::{WeaponSlotType, WeaponStore, WeaponTemplate, WeaponTemplateSet};
use generals_sim::world_rules::MotionRules;
use std::sync::Arc;

fn volley() -> GameLogic {
    let world = GameLogic::new();
    let services = &world.services.world_services;
    world.with_own_services(|| {
        let mut catalog = ModuleFactory::new_receiving(NameKeyNamespace::new());
        gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut catalog)
            .unwrap();
        let mut templates = ThingFactory::new();
        let ini = "Object PatriotMissile
            Draw = W3DModelDraw ModuleTag_Mesh
                DefaultConditionState
                    Model = PMVolley
                End
            End
            Behavior = MissileAIUpdate ModuleTag_Flight
                KillSelfDelay = 100
            End
        End
        Object VolleyStream
            Draw = W3DProjectileStreamDraw ModuleTag_Draw
                Texture = Volley.tga
                Width = 4
                MaxSegments = 5
            End
            Behavior = ProjectileStreamUpdate ModuleTag_Stream
            End
        End";
        assert_eq!(
            templates.load_ini_text_with_module_factory(ini, &mut catalog),
            2
        );
        *services.common().thing_factory.lock() = Some(templates);
        gamelogic::initialize_weapon_store().unwrap();

        let logic = gamelogic::get_game_logic();
        let mut factory = ObjectFactory::new();
        let id = factory
            .prepare_object(
                &mut logic.lock().unwrap(),
                Arc::new(DefaultThingTemplate::new("VolleyLauncher".into())),
                Coord3D::new(0., 7., 4.),
                None,
                ObjectCreationFlags::NO_AI,
            )
            .unwrap();
        let source = factory.get_object(id).unwrap().get_base_object().unwrap();
        gamelogic::object::registry::OBJECT_REGISTRY.register_object(id, &source);
        let mut rule = WeaponTemplate::new("VolleyWeapon".into());
        rule.attack_range = 200.;
        rule.projectile_name = "PatriotMissile".into();
        rule.projectile_stream_name = "VolleyStream".into();
        rule.weapon_speed = 10.;
        rule.primary_damage = 25.;
        rule.clip_size = 4;
        rule.min_delay_between_shots = 3;
        rule.max_delay_between_shots = 3;
        let mut set = WeaponTemplateSet::new();
        set.weapon_templates[WeaponSlotType::Primary as usize] = Some(Arc::new(rule));
        {
            let mut shooter = source.write().unwrap();
            shooter.weapon_set.add_weapon_template_set(set);
            shooter.refresh_weapon_set().unwrap();
        }
        for frame in [10, 13] {
            logic.lock().unwrap().set_current_frame(frame);
            WeaponStore::resolve_due(services, frame as u32).unwrap();
            source
                .write()
                .unwrap()
                .fire_current_weapon_at_position(&Coord3D::new(100., 7., 4.))
                .unwrap();
        }
        WeaponStore::resolve_due(services, 14).unwrap();
    });
    world
}

#[test]
fn legacy_missile_mesh_and_ribbon_freeze_the_same_flight() {
    let mut world = volley();
    for mode in [MotionRules::Classic, MotionRules::Enhanced] {
        world.rules.motion_rules = mode;
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let [older, newer] = frame.effects.projectiles.as_slice() else {
            panic!("volley missing")
        };
        assert_ne!(older.id, newer.id);
        assert!(older.position.abs_diff_eq(Vec3::new(40., 4., 7.), 1e-4));
        assert!(newer.position.abs_diff_eq(Vec3::new(10., 4., 7.), 1e-4));
        let mesh = ProjectileRenderInput::from_presentation(older).unwrap();
        assert!(mesh.model_key.eq_ignore_ascii_case("pmvolley"));
        assert_eq!(
            mesh.world_matrix().transform_point3(Vec3::ZERO),
            older.position
        );
        let [ribbon] = frame.effects.projectile_streams.as_slice() else {
            panic!("ribbon missing")
        };
        assert_eq!(ribbon.shooter_id, older.shooter_id);
        let points: [(f32, f32, f32); 2] = [older.position.into(), newer.position.into()];
        assert_eq!(ribbon.points, points);
        assert_eq!(ribbon.width, Some(4.));
    }
    WeaponStore::resolve_due(&world.services.world_services, 40).unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert!(frame.effects.projectiles.is_empty());
    assert!(frame.effects.projectile_streams.is_empty());
}

#[cfg(feature = "renderer")]
#[test]
#[ignore = "requires a native GPU adapter"]
fn legacy_missile_ribbon_reaches_the_framebuffer() {
    use crate::graphics::{LaserSegmentUpload, laser_draw::tests::draw_ribbons};
    let frame = PresentationFrame::try_build_from_logic(&mut volley(), 0).unwrap();
    let upload = LaserSegmentUpload::pack_from_presentation(&frame);
    assert_eq!(upload.vertex_count(), 2);
    // The 64x64 orthographic view maps one world unit to one pixel.
    let view = glam::Mat4::orthographic_rh(0., 64., -28., 36., -32., 32.);
    let pixels = draw_ribbons(upload, view, "Volley.tga");
    let green = |x: usize, y: usize| pixels[y * 256 + 4 * x + 1];
    assert_eq!((0..64).filter(|&x| green(x, 32) > 0).count(), 30);
    assert_eq!((0..64).filter(|&y| green(20, y) > 0).count(), 4);
    assert_eq!(pixels[32 * 256 + 4 * 20], 0, "authored texture masks red");
}

#[cfg(feature = "game_client")]
#[test]
fn legacy_missile_interpolation_uses_live_poses_and_hides_detonated_meshes() {
    use crate::presentation_frame::render_worker::{InterpKey, WorldStep};
    let mut world = volley();
    let base = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let key = InterpKey::LegacyProjectile(base.effects.projectiles[0].id);
    WeaponStore::resolve_due(&world.services.world_services, 15).unwrap();
    let moved = WorldStep::capture(&world, &base, Vec::new());
    let (_, delta) = moved.changes.iter().find(|(id, _)| *id == key).unwrap();
    assert!(delta.w_axis.truncate().abs_diff_eq(Vec3::X * 10.0, 1e-4));
    assert!(!moved.effects.hidden.contains(&key));
    WeaponStore::resolve_due(&world.services.world_services, 20).unwrap();
    let hit = WorldStep::capture(&world, &base, Vec::new());
    assert!(hit.effects.hidden.contains(&key));
    let held = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(held.effects.projectiles.len(), 1);
    assert_eq!(
        held.effects.projectile_streams.len(),
        1,
        "KillSelfDelay retains the trail"
    );
}

#[test]
#[cfg(feature = "game_client")]
#[ignore = "requires a native GPU adapter"]
fn legacy_missile_mesh_moves_across_the_framebuffer() {
    use crate::graphics::render_pipeline::locked_filter_gpu_tests::rocket_centers;
    let mut world = volley();
    let mut first_missile = |tick| {
        WeaponStore::resolve_due(&world.services.world_services, tick).unwrap();
        PresentationFrame::try_build_from_logic(&mut world, 0)
            .unwrap()
            .standalone_projectile_render_inputs()
            .remove(0)
    };
    let previous = first_missile(14);
    let next = first_missile(15);
    assert_eq!(previous.id, next.id);
    let [x, y] = rocket_centers([&previous, &next]);
    assert!(
        (y - x - 10.).abs() < 1.0,
        "expected ten pixels of travel, got {x} to {y}"
    );
}
