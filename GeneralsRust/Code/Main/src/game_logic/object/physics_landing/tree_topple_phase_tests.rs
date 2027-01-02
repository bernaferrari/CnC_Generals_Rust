//! Actual installed Object -> receiving terrain -> FX kernel -> trigger tail.
use crate::game_logic::TeamFactoryFixture as _;
use super::*;
use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
use game_engine::common::audio::{AudioEventRts, AudioSubmissionLocality};
use game_engine::common::ini::ini_fx_list::{FXList, FXNugget};
use std::sync::{Arc, Mutex};
struct Audio {
    trigger: Arc<Mutex<crate::game_logic::ScriptTriggerWorld>>,
    names: Vec<String>,
}
impl crate::game_logic::NativeAudioEffects for Audio {
    fn add_audio_event(&mut self, event: &AudioEventRts, _: &AudioSubmissionLocality) {
        assert!(
            self.trigger.lock().unwrap().capture().is_empty(),
            "tree FX observes original pre-trigger phase"
        );
        assert_eq!(
            event.get_position().map(|pos| (pos.x, pos.y, pos.z)),
            Some((3.0, 0.0, 0.0))
        );
        self.names.push(event.get_event_name().to_owned());
    }
}
fn world() -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("TreeContactVehicle");
    template.add_kind_of(KindOf::Vehicle);
    let mut object = Object::new(template, ObjectId(41), Team::USA);
    object.owner_player_id = Some(1);
    object.display.selection_radius = 8.0;
    object.motion.collision.crusher_level = 2;
    object.set_velocity_per_tick(glam::Vec3::new(4.0, 0.0, 0.0));
    world.objects.insert(object.id, object);
    world.timing.frame = 37;
    world
        .host_trigger_world
        .lock()
        .unwrap()
        .set_current_frame(37);
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .init_shroud_grid(100.0, 100.0);
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .reveal_map_for_player_permanently(1)
        .unwrap();
    let mut definition = FXList::new("OwnedTreeTopple".into());
    definition.add_nugget(FXNugget::Sound {
        name: "TreeToppleVoice".into(),
    });
    let mut catalog = game_engine::common::ini::ini_fx_list::FXListStore::new();
    catalog.add_fx_list(definition);
    world.admit_fx_catalog(catalog);
    world
}
fn terrain() -> game_client::terrain::terrain_visual::TerrainVisualImpl {
    tree_at(glam::Vec3::new(3.0, 0.0, 0.0))
}

fn tree_at(location: glam::Vec3) -> game_client::terrain::terrain_visual::TerrainVisualImpl {
    let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    visual
        .tree_buffer_mut()
        .set_bounds(game_client::terrain::TreeRegion2D::new(
            glam::Vec2::ZERO,
            glam::Vec2::splat(100.0),
        ));
    let mut data = game_client::terrain::TreeModuleData::default();
    data.model_name = "OwnedTree".into();
    data.do_topple = true;
    data.topple_fx = Some("OwnedTreeTopple".into());
    visual
        .tree_buffer_mut()
        .add_tree(
            701,
            location,
            1.0,
            0.0,
            1.0,
            data,
            game_client::terrain::TreeSphere {
                center: glam::Vec3::ZERO,
                radius: 5.0,
            },
        )
        .unwrap();
    visual
}
#[test]
fn installed_motion_topple_fx_precedes_trigger_update_and_is_consumed_once() {
    let mut world = world();
    let mut receiving = terrain();
    let mut peer = terrain();
    let mut audio = Audio {
        trigger: Arc::clone(&world.host_trigger_world),
        names: Vec::new(),
    };
    let mut effects = crate::game_logic::ScriptPresentationEffects {
        terrain: Some(&mut receiving),
        audio: Some(&mut audio),
        ..Default::default()
};
    assert!(
        world
            .drive_owned_contact_with_effects(
                ObjectId(41),
                MotionContact::Start(0.0),
                Object::step_motion_contact_with_effects,
                &mut effects
            )
            .unwrap()
            .is_some()
    );
    drop(effects);
    assert_eq!(audio.names, vec!["TreeToppleVoice"]);
    assert!(receiving.tree_buffer_mut().pending_fx_events().is_empty());
    assert!(peer.tree_buffer_mut().pending_fx_events().is_empty());
    assert_eq!(
        peer.tree_buffer_mut().trees()[0].topple_state,
        game_client::terrain::W3DToppleState::Upright
    );
    let flags = world.host_trigger_world.lock().unwrap().capture();
    assert_eq!(flags.len(), 1);
    assert_eq!((flags[0].i_x, flags[0].i_y), (4, 0));
    drop(peer);
    let mut effects = crate::game_logic::ScriptPresentationEffects {
        terrain: Some(&mut receiving),
        audio: Some(&mut audio),
        ..Default::default()
};
    assert!(
        world
            .drive_owned_contact_with_effects(
                ObjectId(41),
                MotionContact::Start(0.0),
                Object::step_motion_contact_with_effects,
                &mut effects
            )
            .unwrap()
            .is_some()
    );
    drop(effects);
    assert_eq!(
        audio.names,
        vec!["TreeToppleVoice"],
        "same already toppling tree does not replay FX on another movement callback"
    );
}

#[test]
fn no_tree_motion_contact_marks_team_through_receiving_world_after_object_loan() {
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;

    let mut world = world();
    let team_id = {
        let mut factory = world.team_factory.lock().unwrap();
        factory
            .init_team("NoTreeContactTeam".into(), "".into(), false, None)
            .expect("team prototype");
        factory
            .create_inactive_team("NoTreeContactTeam")
            .and_then(|team| team.read().ok().map(|team| team.get_id()))
            .expect("team instance")
    };
    {
        let mut object = world.objects.get_mut(&ObjectId(41)).unwrap();
        object.identity.team_instance_name = "NoTreeContactTeam".into();
        object.identity.team_instance_id = Some(team_id);
    }
    world
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[PolygonTrigger::new(
            704,
            AsciiString::from("NoTreeContactArea"),
            vec![
                ICoord3D::new(3, -1, 0),
                ICoord3D::new(5, -1, 0),
                ICoord3D::new(5, 1, 0),
                ICoord3D::new(3, 1, 0),
            ],
        )]);

    let result = world
        .drive_owned_contact_with_effects(
            ObjectId(41),
            MotionContact::Start(0.0),
            Object::step_motion_contact_with_effects,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    assert!(result.is_some());
    assert_eq!(
        world.team_factory.read(|factory| factory.instances().find_by_id(team_id).map(|team| team.read().unwrap().did_enter_or_exit())),
        Some(true),
        "a no-tree contact edge is marked synchronously by the receiving factory"
    );
    let flags = world.host_trigger_world.lock().unwrap().capture();
    assert_eq!(flags.len(), 1);
    assert_eq!((flags[0].i_x, flags[0].i_y), (4, 0));
}

#[test]
fn owned_position_callback_releases_actor_before_fx_then_resumes_trigger() {
    let mut world = world();
    let mut receiving = terrain();
    let mut audio = Audio {
        trigger: Arc::clone(&world.host_trigger_world),
        names: Vec::new(),
    };
    let mut effects = crate::game_logic::ScriptPresentationEffects {
        terrain: Some(&mut receiving),
        audio: Some(&mut audio),
        ..Default::default()
};
    let reaction = {
        let (object, partition) = world.host_object_and_partition_mut(ObjectId(41)).unwrap();
        object.prepare_position_tree_reaction(
            glam::Vec3::new(4.0, 0.0, 0.0),
            37,
            &mut effects.reborrow_for_object(partition),
        )
    };
    assert!(reaction.has_tree_fx());
    assert!(
        world
            .host_trigger_world
            .lock()
            .unwrap()
            .capture()
            .is_empty()
    );
    assert!(world.complete_owned_position_reaction(ObjectId(41), reaction, &mut effects));
    drop(effects);
    assert_eq!(audio.names, vec!["TreeToppleVoice"]);
    let flags = world.host_trigger_world.lock().unwrap().capture();
    assert_eq!((flags[0].i_x, flags[0].i_y), (4, 0));
}

#[test]
fn fast_travel_topples_midpoint_trees_only_in_the_travel_corridor() {
    use game_client::terrain::W3DToppleState;
    for (start, end, lateral, height, hit) in [
        (5., 95., 0., 0., true),
        (95., 5., 0., 0., true),
        (5., 95., 20., 0., false),
        (5., 95., 0., 40., false),
    ] {
        let mut w = world();
        let id = ObjectId(41);
        let vehicle = w.objects.get_mut(&id).unwrap();
        vehicle.set_position(glam::Vec3::new(start, height, 50.));
        vehicle.set_velocity_per_tick(glam::Vec3::X * (end - start));
        let mut visual = tree_at(glam::Vec3::new(50., 50. + lateral, 0.));
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            terrain: Some(&mut visual),
            ..Default::default()
        };
        w.drive_owned_contact_with_effects(
            id, MotionContact::Start(0.), Object::step_motion_contact_with_effects, &mut effects,
        ).unwrap();
        let tree = &visual.tree_buffer_mut().trees()[0];
        assert_eq!(tree.topple_state == W3DToppleState::Falling, hit);
        if hit {
            assert!(tree.topple_direction.x * (end - start) > 0.);
        }
    }
}

#[test]
fn pose_placement_does_not_sweep_trees_across_the_map() {
    let mut w = world();
    let mut visual = tree_at(glam::Vec3::new(50., 50., 0.));
    let mut effects = crate::game_logic::ScriptPresentationEffects {
        terrain: Some(&mut visual),
        ..Default::default()
    };
    assert!(w.set_owned_object_position_with_effects(
        ObjectId(41), glam::Vec3::new(95., 0., 95.), w.timing.frame, &mut effects,
    ));
    assert_eq!(visual.tree_buffer_mut().trees()[0].topple_state, game_client::terrain::W3DToppleState::Upright);
}
