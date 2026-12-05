use super::*;
use crate::system::engine_stores::{EngineStores, with_active_stores};
use game_engine::common::thing::thing_factory::load_templates_from_ini_text;
use game_engine::{Xfer, XferLoad, XferSave};

const TEAM: u32 = 92_201;
const OTHER_TEAM: u32 = 92_202;
const MEMBER: u32 = 92_101;

type TeamHandle = Arc<RwLock<crate::team::Team>>;

fn fixture_teams(world: &EngineStores) -> (TeamHandle, TeamHandle) {
    let mut factory = world.services().team_factory().lock().unwrap();
    let mut instantiate = |name: &str, id| {
        let prototype = factory
            .init_team_owned(name.into(), "".into(), false, None, None)
            .unwrap();
        factory
            .create_team_on_prototype_with_id(&prototype, id)
            .unwrap()
    };
    let team = instantiate("CoreSavedTeam", TEAM);
    let other = instantiate("CoreOtherTeam", OTHER_TEAM);
    drop(factory);
    admit_fixture_neutral_player(world.services());
    (team, other)
}

#[test]
fn object_restore_binds_receiving_team_handles_in_admission_order() {
    #[cfg(not(target_arch = "wasm32"))]
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        concat!(
            module_path!(),
            "::object_restore_binds_receiving_team_handles_in_admission_order"
        )
        .strip_prefix("gamelogic::")
        .unwrap(),
        "GENERALS_CORE_TEAM_RESTORE_CHILD",
    ) {
        return;
    }

    let _common = game_engine::common::common_services::CommonServicesScope::new();
    let file = std::env::temp_dir().join(format!("generals-core-team-{}.bin", std::process::id()));
    let authored = "Object RestoredTeamMember\nEnd\n";

    let source = Arc::new(EngineStores::new_for_world());
    let (saved_team, other_saved_team) = fixture_teams(&source);
    let mut source_logic = GameLogic::new_with_engine_stores(source.clone());
    with_active_stores(&source, || {
        assert_eq!(load_templates_from_ini_text(authored, "core-team.ini"), 1);
        let template =
            crate::helpers::TheThingFactory::find_template("RestoredTeamMember").unwrap();
        for (id, team) in [
            (MEMBER, &saved_team),
            (MEMBER + 1, &saved_team),
            (MEMBER + 2, &other_saved_team),
        ] {
            let object = Object::new_with_id(
                template.clone(),
                id,
                ObjectStatusMaskType::none(),
                Some(team.clone()),
            )
            .unwrap();
            source_logic.register_object(object).unwrap();
        }
        assert_eq!(
            saved_team.read().unwrap().get_members(),
            [MEMBER + 1, MEMBER]
        );
        let mut save = XferSave::new();
        save.open(file.to_string_lossy().into_owned()).unwrap();
        source_logic
            .xfer_native_snapshot_with_campaign(&mut save, &mut Default::default())
            .unwrap();
        save.close().unwrap();
    });

    let receiving = Arc::new(EngineStores::new_for_world());
    let (team, other) = fixture_teams(&receiving);
    with_active_stores(&receiving, || {
        assert_eq!(load_templates_from_ini_text(authored, "core-team.ini"), 1);
    });
    receiving
        .services()
        .session_flags()
        .next_drawable_id
        .store(10, Ordering::Relaxed);
    // Publish the source factory with the same TeamIDs while restoring Objects.
    // Receiving handles and roster order must come from the receiving world.
    with_active_stores(&source, || {
        assert!(OBJECT_REGISTRY.get_object(MEMBER).is_some());
        let mut logic = GameLogic::new_with_engine_stores(receiving.clone());
        let mut campaign = Default::default();
        let mut world_snapshot = CampaignGameLogicSnapshot {
            logic: &mut logic,
            campaign: &mut campaign,
        };
        assert!(team.read().unwrap().get_members().is_empty());
        assert!(other.read().unwrap().get_members().is_empty());
        let mut load = XferLoad::new();
        load.open(file.to_string_lossy().into_owned()).unwrap();
        world_snapshot.xfer(&mut load).unwrap();
        load.close().unwrap();
        world_snapshot.load_post_process().unwrap();

        assert_eq!(team.read().unwrap().get_members(), [MEMBER, MEMBER + 1]);
        assert_eq!(other.read().unwrap().get_members(), [MEMBER + 2]);
        assert_eq!(
            saved_team.read().unwrap().get_members(),
            [MEMBER + 1, MEMBER]
        );
        for (id, exact_team) in [(MEMBER, &team), (MEMBER + 1, &team), (MEMBER + 2, &other)] {
            let restored = logic.find_object_by_id(id).unwrap();
            assert!(restored.read().unwrap().is_admitted_to_team(exact_team));
        }
    });
    std::fs::remove_file(file).unwrap();
}

#[test]
fn core_object_xfer_rejects_duplicate_saved_identity() {
    #[cfg(not(target_arch = "wasm32"))]
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        concat!(
            module_path!(),
            "::core_object_xfer_rejects_duplicate_saved_identity"
        )
        .strip_prefix("gamelogic::")
        .unwrap(),
        "GENERALS_CORE_DUPLICATE_OBJECT_XFER_CHILD",
    ) {
        return;
    }

    let _common = game_engine::common::common_services::CommonServicesScope::new();
    let source = Arc::new(EngineStores::new_for_world());
    let (team, other_team) = fixture_teams(&source);
    let file = std::env::temp_dir().join(format!(
        "generals-core-duplicate-{}.bin",
        std::process::id()
    ));
    // Registering prepends, so the second object written is the duplicate.
    const FIRST: ObjectID = 0x2f10_a157;
    const SECOND: ObjectID = 0x3f2f_b247;
    with_active_stores(&source, || {
        let authored = "Object RestoredCoreIdentity\nEnd\n";
        assert_eq!(
            load_templates_from_ini_text(authored, "core-identity.ini"),
            1
        );
        let template =
            crate::helpers::TheThingFactory::find_template("RestoredCoreIdentity").unwrap();
        let mut writer = GameLogic::new_with_engine_stores(source.clone());
        for (id, team) in [(SECOND, other_team), (FIRST, team)] {
            let object = Object::new_with_id(
                template.clone(),
                id,
                ObjectStatusMaskType::none(),
                Some(team),
            )
            .unwrap();
            writer.register_object(object).unwrap();
        }
        let mut save = XferSave::new();
        save.open(file.to_string_lossy().into_owned()).unwrap();
        writer
            .xfer_native_snapshot_with_campaign(&mut save, &mut Default::default())
            .unwrap();
        save.close().unwrap();

        let mut bytes = std::fs::read(&file).unwrap();
        let needle = SECOND.to_le_bytes();
        let mut matching = bytes
            .windows(needle.len())
            .enumerate()
            .filter(|(_, bytes)| *bytes == needle);
        let (offset, _) = matching.next().expect("second object identity in the file");
        assert!(matching.next().is_none());
        bytes[offset..offset + needle.len()].copy_from_slice(&FIRST.to_le_bytes());
        std::fs::write(&file, bytes).unwrap();

        let receiving = Arc::new(EngineStores::new_for_world());
        let (receiving_team, receiving_other) = fixture_teams(&receiving);
        with_active_stores(&receiving, || {
            assert_eq!(
                load_templates_from_ini_text(authored, "core-identity.ini"),
                1
            );
        });
        receiving
            .services()
            .session_flags()
            .next_drawable_id
            .store(10, Ordering::Relaxed);
        let mut receiver = GameLogic::new_with_engine_stores(receiving);
        let mut load = XferLoad::new();
        load.open(file.to_string_lossy().into_owned()).unwrap();
        let status =
            receiver.xfer_native_snapshot_with_campaign(&mut load, &mut Default::default());
        load.close().unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(status, Err(XferStatus::InvalidData));
        assert_eq!(receiver.iter_all_object_ids().collect::<Vec<_>>(), [FIRST]);
        assert_eq!(receiving_team.read().unwrap().get_members(), [FIRST]);
        assert!(receiving_other.read().unwrap().get_members().is_empty());
    });
}
