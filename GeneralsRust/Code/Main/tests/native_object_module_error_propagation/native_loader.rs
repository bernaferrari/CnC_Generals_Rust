//! Local receiving GameLogic + actual file-backed System XferLoad. The registered
//! service bridge's global mutex/liveness is deliberately outside this fixture.
use super::*;
use game_engine::{
    Snapshot as NativeSnapshot, Xfer as NativeXfer, XferLoad as NativeLoad, XferSave as NativeSave,
    XferStatus as NativeStatus,
};
use gamelogic::system::engine_stores::EngineStores;
use gamelogic::system::game_logic::GameLogic as NativeLogic;
use std::path::PathBuf;

const NATIVE_NAME: &str = "NativeModuleErrorReceivingFixture";
const SECOND_ID: u32 = ID + 1;

// Supplies only the trait-object boundary required by the real System loader.
// Both this adapter and the production registered bridge call the same facade.
struct LocalSnapshot<'a>(
    &'a mut NativeLogic,
    &'a mut game_engine::System::CampaignManagerXferState,
);

impl NativeSnapshot for LocalSnapshot<'_> {
    fn crc(&mut self, _: &mut dyn NativeXfer) -> Result<(), NativeStatus> {
        Ok(())
    }
    fn xfer(&mut self, xfer: &mut dyn NativeXfer) -> Result<(), NativeStatus> {
        self.0.xfer_native_snapshot_with_campaign(xfer, self.1)
    }
    fn load_post_process(&mut self) -> Result<(), NativeStatus> {
        panic!("fixture observes deferred registration, not execution of native postprocessing")
    }
}

fn path(case: &str, suffix: &str) -> PathBuf {
    let directory = std::env::var_os("GENERALS_NATIVE_MODULE_ERROR_EVIDENCE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    directory.join(format!("{case}-{}-{suffix}.bin", std::process::id()))
}

fn assert_catalog_pair(
    base: &dyn ThingTemplate,
    native: &Arc<EngineThingTemplate>,
    head: &Arc<EngineThingTemplate>,
) {
    let authored = base.as_any().downcast_ref::<AuthoredTemplate>().unwrap();
    let guard = try_get_thing_factory().unwrap();
    let factory = guard.as_ref().unwrap();
    // The parser's current copy-on-write path replaces the map entry but
    // retains its initial linked-list shell. Pin both real identities; do not
    // repair the production catalog merely to satisfy this fixture.
    assert!(Arc::ptr_eq(factory.first_template().unwrap(), head));
    assert!(!Arc::ptr_eq(head, native));
    assert_eq!(head.get_name().as_str(), NATIVE_NAME);
    assert_eq!(head.get_template_id(), 2);
    assert!(Arc::ptr_eq(
        head.get_next_template().as_ref().unwrap(),
        &authored.catalog_sentinel,
    ));
    assert_eq!(native.get_name().as_str(), NATIVE_NAME);
    assert_eq!(native.get_template_id(), 2);
    let marker = native.get_next_template().unwrap();
    assert!(Arc::ptr_eq(&marker, &authored.catalog_sentinel));
    assert_eq!(marker.get_name().as_str(), CATALOG_SENTINEL);
    assert!(marker.get_next_template().is_none());
    assert!(Arc::ptr_eq(
        &factory.find_template(NATIVE_NAME, false).unwrap(),
        native
    ));
    assert!(factory.find_template("", false).is_none());
    assert!(factory.find_template("GenericTracer", false).is_none());
    assert!(factory.find_template("GenericRope", false).is_none());
    assert!(generals_main::assets::get_asset_manager().is_none());
    assert_eq!(TheArmorStore::template_count(), 1);
    with_weapon_store(|store| {
        assert_eq!(store.get_template_count(), 0);
        assert!(store.host_bootstrap_is_complete());
    })
    .unwrap();
}

fn assert_admitted(object: &Arc<RwLock<Object>>, expected_id: u32, expected_ai: &[u8]) {
    let object = object.read().unwrap();
    assert_eq!(object.get_id(), expected_id);
    assert_eq!(object.get_template().get_name().as_str(), NATIVE_NAME);
    assert!(object.has_ctor_helpers());
    let body = object.get_body_module().unwrap();
    assert_eq!(body.lock().unwrap().get_health(), 100.0);
    let modules = object.behavior_modules();
    assert_eq!(
        modules.iter().map(|m| m.tag().as_str()).collect::<Vec<_>>(),
        [BODY_TAG, AI_TAG, SENTINEL_TAG]
    );
    assert!(modules[0].with_module(|m| m.get_module_data().as_any().is::<ActiveBodyModuleData>()));
    assert!(
        modules[1]
            .with_module_downcast::<AIUpdateInterfaceModule, _, _>(|_| ())
            .is_some()
    );
    let mut ai = Vec::new();
    modules[1]
        .with_module(|m| m.xfer(&mut XferSave::new(Cursor::new(&mut ai), 1)))
        .unwrap();
    assert_eq!(
        ai,
        expected_ai,
        "factory-born fixture requires matching state-machine-carrying AI envelopes"
    );
    assert!(
        modules[2]
            .with_module_downcast::<SentinelModule, _, _>(|_| ())
            .is_some()
    );
}

fn occurrences(bytes: &[u8], pattern: &[u8]) -> Vec<usize> {
    bytes
        .windows(pattern.len())
        .enumerate()
        .filter_map(|(i, part)| (part == pattern).then_some(i))
        .collect()
}

fn module_payloads(object: &Arc<RwLock<Object>>) -> Vec<(String, Vec<u8>)> {
    object
        .read()
        .unwrap()
        .behavior_modules()
        .into_iter()
        .map(|module| {
            let mut bytes = Vec::new();
            module
                .with_module(|value| value.xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1)))
                .unwrap();
            (module.tag().to_string(), bytes)
        })
        .collect()
}

pub(super) fn execute(case: &str) {
    let base = authored_template();
    let ini = format!(
        "Object {NATIVE_NAME}\n KindOf = INERT\n Body = ActiveBody {BODY_TAG}\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface {AI_TAG}\n End\n Behavior = {SENTINEL_NAME} {SENTINEL_TAG}\n End\nEnd\n"
    );
    assert_eq!(
        get_thing_factory()
            .unwrap()
            .as_mut()
            .unwrap()
            .load_ini_text(&ini),
        1
    );
    let native = get_thing_factory()
        .unwrap()
        .as_ref()
        .unwrap()
        .find_template(NATIVE_NAME, false)
        .unwrap();
    let head = get_thing_factory()
        .unwrap()
        .as_ref()
        .unwrap()
        .first_template()
        .unwrap()
        .clone();
    assert_catalog_pair(base.as_ref(), &native, &head);
    // Match the actual loader branch instead of taking a template-miss skip or
    // invoking the team/factory route with different AI reconstruction policy.
    assert!(
        gamelogic::player::player_list()
            .read()
            .unwrap()
            .get_neutral_player()
            .and_then(|p| p.read().unwrap().get_default_team())
            .is_none()
    );
    let template = gamelogic::helpers::TheThingFactory::find_template(NATIVE_NAME).unwrap();
    let definitions = template.get_behavior_module_info();
    assert_eq!(
        definitions
            .iter()
            .map(|m| m.module_tag.as_str())
            .collect::<Vec<_>>(),
        [BODY_TAG, AI_TAG, SENTINEL_TAG]
    );
    let probe = definitions[2]
        .data
        .read()
        .as_any()
        .downcast_ref::<SentinelData>()
        .unwrap()
        .probe
        .clone();
    assert_eq!(probe.created.load(Ordering::SeqCst), 0);
    let published_team_factory = gamelogic::team::get_team_factory();
    let team = published_team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(91311)
        .unwrap();
    // A native Object record is born through the factory route. C++ creates the
    // AI state machine in onObjectCreated, and AIUpdateInterface::xfer then
    // serializes it unconditionally; authoring the direct runtime-free envelope
    // here would create a record no retail factory-born Object can emit.
    let source_stores = Arc::new(EngineStores::new_for_world());
    gamelogic::system::engine_stores::with_active_stores(&source_stores, || {
        // Factory birth in this owned writer world must resolve the same real
        // body/AI constructors and fixture sentinel as the receiving world.
        gamelogic::contain_module_overrides::ensure_module_overrides_installed().unwrap();
        register_module_override(
            SENTINEL_NAME,
            ModuleType::Behavior,
            sentinel_factory,
            sentinel_data,
        )
        .unwrap();
        init_module_factory().unwrap();
        get_module_factory()
            .unwrap()
            .as_mut()
            .unwrap()
            .add_module_internal(
                Some(sentinel_factory),
                Some(sentinel_data),
                ModuleType::Behavior,
                SENTINEL_NAME,
                ModuleInterfaceType::NONE,
            );
    });
    let mut writer = NativeLogic::new_with_engine_stores(Arc::clone(&source_stores));
    writer.set_object_id_counter(ID);
    let mut object_factory = ObjectFactory::new();
    let (first_id, second_id) =
        gamelogic::system::engine_stores::with_active_stores(&source_stores, || {
            let first_id = object_factory
                .prepare_object(
                    &mut writer,
                    template.clone(),
                    gamelogic::common::Coord3D::ZERO,
                    Some(team.clone()),
                    ObjectCreationFlags::NO_DRAWABLE,
                )
                .unwrap();
            let second_id = object_factory
                .prepare_object(
                    &mut writer,
                    template,
                    gamelogic::common::Coord3D::ZERO,
                    Some(team),
                    ObjectCreationFlags::NO_DRAWABLE,
                )
                .unwrap();
            (first_id, second_id)
        });
    assert_eq!(first_id, ID);
    assert_eq!(second_id, SECOND_ID);
    let first = object_factory
        .get_object(first_id)
        .and_then(|instance| instance.get_base_object())
        .unwrap();
    let second = object_factory
        .get_object(second_id)
        .and_then(|instance| instance.get_base_object())
        .unwrap();
    let first_modules = module_payloads(&first);
    let second_modules = module_payloads(&second);
    let module_ai_payload = |modules: &[(String, Vec<u8>)]| {
        modules
            .iter()
            .find(|(tag, _)| tag == AI_TAG)
            .map(|(_, payload)| payload.clone())
            .unwrap()
    };
    let first_ai_payload = module_ai_payload(&first_modules);
    let second_ai_payload = module_ai_payload(&second_modules);
    // Entering Idle consumes the C++ creation-time randomized sleep offset, so
    // equal factories still own distinct AI envelopes. Each record round-trips
    // its own bytes exactly.
    for payload in [&first_ai_payload, &second_ai_payload] {
        assert_ne!(payload, &AI_PAYLOAD);
        assert!(payload.len() > AI_PAYLOAD.len());
    }
    let native_ai_payloads = [first_ai_payload, second_ai_payload];
    assert_admitted(&first, ID, &native_ai_payloads[0]);
    assert_admitted(&second, SECOND_ID, &native_ai_payloads[1]);
    // Native registration prepends; ID must be the first serialized record.
    writer.register_object(second.clone()).unwrap();
    writer.register_object(first.clone()).unwrap();
    assert_eq!(writer.get_object_count(), 2);
    // Admission completes the birth-time Idle initialization. Capture the
    // authoritative envelopes after that lifecycle point, immediately before
    // native serialization consumes them.
    let first_ai_payload = module_ai_payload(&module_payloads(&first));
    let second_ai_payload = module_ai_payload(&module_payloads(&second));
    let native_ai_payloads = [first_ai_payload, second_ai_payload];
    let first_saved = super::save(&first);
    let second_saved = super::save(&second);
    let valid_path = path(case, "valid");
    {
        let mut save = NativeSave::new();
        save.open(valid_path.to_string_lossy().into_owned())
            .unwrap();
        writer.xfer_native_snapshot(&mut save).unwrap();
        let mut outer = OUTER_SENTINEL;
        save.xfer_unsigned_int(&mut outer).unwrap();
        save.close().unwrap();
    }
    let valid = std::fs::read(&valid_path).unwrap();
    assert_eq!(valid[0], 10, "actual native GameLogic current version");
    let mut ai_prefix = vec![AI_TAG.len() as u8];
    ai_prefix.extend_from_slice(AI_TAG.as_bytes());
    let ai_rows = occurrences(&valid, &ai_prefix);
    assert_eq!(ai_rows.len(), 2);
    let payloads: Vec<_> = ai_rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            // Native object serialization emits the prepended list oldest-first.
            let expected_ai = &native_ai_payloads[native_ai_payloads.len() - 1 - index];
            let size = row + ai_prefix.len();
            assert_eq!(
                &valid[size..size + 4],
                &(expected_ai.len() as i32).to_le_bytes()
            );
            assert_eq!(
                &valid[size + 4..size + 4 + expected_ai.len()],
                expected_ai.as_slice()
            );
            size + 4
        })
        .collect();
    let object_header = |id: u32| {
        let mut bytes = vec![9];
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes
    };
    let first_positions = occurrences(&valid, &object_header(ID));
    let second_positions = occurrences(&valid, &object_header(SECOND_ID));
    assert_eq!(first_positions.len(), 1);
    assert_eq!(second_positions.len(), 1);
    assert!(second_positions[0] < payloads[0] && payloads[0] < first_positions[0]);
    assert!(first_positions[0] < payloads[1]);
    let malformed = case.ends_with("native_loader_returns_error_before_receiver_registration");
    let mut input = valid.clone();
    if malformed {
        input[payloads[0]] = 5;
        assert_eq!(
            input
                .iter()
                .zip(&valid)
                .enumerate()
                .filter_map(|(i, (a, b))| (a != b).then_some(i))
                .collect::<Vec<_>>(),
            [payloads[0]]
        );
    }
    let input_path = path(case, "input");
    std::fs::write(&input_path, &input).unwrap();
    drop(writer);
    drop(first);
    drop(second);
    for id in [ID, SECOND_ID] {
        OBJECT_REGISTRY.unregister_object(id);
        gamelogic::ai::object_registry::unregister_legacy_object(id);
    }
    let created_before = probe.created.load(Ordering::SeqCst);
    let loaded_before = probe.loaded.load(Ordering::SeqCst);
    assert_eq!(created_before, 2);
    assert_eq!(loaded_before, 0);
    let receiving_stores = Arc::new(EngineStores::new_for_world());
    let neutral_default_team = {
        let mut teams = receiving_stores.services().team_factory().lock().unwrap();
        let prototype = teams
            .init_team_owned("NativeXferNeutral".into(), "".into(), false, None, Some(0))
            .unwrap();
        teams
            .create_team_on_prototype_with_id(&prototype, 94_000)
            .unwrap()
    };
    let mut neutral = gamelogic::player::Player::new_for_world(0, receiving_stores.services());
    neutral.init_from_dict_defaults();
    neutral.set_player_type(gamelogic::player::PlayerType::Neutral, false);
    neutral.set_default_team(Some(neutral_default_team.clone()));
    receiving_stores
        .services()
        .players()
        .write()
        .unwrap()
        .add_player(Arc::new(RwLock::new(neutral)));
    let receiving_team = {
        let mut teams = receiving_stores.services().team_factory().lock().unwrap();
        let prototype = teams
            .init_team_owned("NativeXferFixture".into(), "".into(), false, None, None)
            .unwrap();
        teams
            .create_team_on_prototype_with_id(&prototype, 91311)
            .unwrap()
    };
    let receiving_world = Arc::clone(receiving_stores.services());
    let mut receiving_probe = None;
    gamelogic::system::engine_stores::with_active_stores(&receiving_stores, || {
        // The receiving CommonServices owner has an independent module catalog.
        // Provision the same real body/AI constructors and fixture sentinel there
        // before parsing; using the legacy process-scope catalog would make this
        // an oracle about ambient global state rather than native loading.
        gamelogic::contain_module_overrides::ensure_module_overrides_installed().unwrap();
        register_module_override(
            SENTINEL_NAME,
            ModuleType::Behavior,
            sentinel_factory,
            sentinel_data,
        )
        .unwrap();
        init_module_factory().unwrap();
        get_module_factory()
            .unwrap()
            .as_mut()
            .unwrap()
            .add_module_internal(
                Some(sentinel_factory),
                Some(sentinel_data),
                ModuleType::Behavior,
                SENTINEL_NAME,
                ModuleInterfaceType::NONE,
            );
        assert_eq!(
            game_engine::common::thing::thing_factory::load_templates_from_ini_text(
                &ini,
                "native-loader-receiving.ini"
            ),
            1,
            "the receiving world must own the template used by the object records"
        );
        // Reparsing the same Object name copy-on-writes a receiving template. Its
        // sentinel ModuleData owns a fresh probe; the writer probe intentionally
        // remains silent and proves the loader is not reusing writer state.
        let receiving_template = get_thing_factory()
            .unwrap()
            .as_ref()
            .unwrap()
            .find_template(NATIVE_NAME, false)
            .unwrap();
        assert!(!Arc::ptr_eq(&receiving_template, &native));
        receiving_probe = Some(
            receiving_template.get_behavior_module_info()
                .iter()
                .nth(2)
                .unwrap()
                .data
                .read()
                .as_any()
                .downcast_ref::<SentinelData>()
                .unwrap()
                .probe
                .clone(),
        );
    });
    let receiving_probe = receiving_probe.unwrap();
    let receiving_created_before = receiving_probe.created.load(Ordering::SeqCst);
    let receiving_loaded_before = receiving_probe.loaded.load(Ordering::SeqCst);
    let mut receiver = NativeLogic::new_with_engine_stores(receiving_stores);
    assert_eq!(receiver.get_object_count(), 0);
    // C++ GameLogic.cpp:4732-4785 passes the neutral player's default team to
    // ThingFactory::newObject. Instance-isolated loading now validates that
    // retail invariant before constructing destinations; provision it in this
    // receiving world rather than relying on the legacy process-global PlayerList.
    let neutral_player = receiving_world
        .players()
        .read()
        .unwrap()
        .get_neutral_player()
        .unwrap();
    assert!(Arc::ptr_eq(
        &neutral_player.read().unwrap().get_default_team().unwrap(),
        &neutral_default_team
    ));
    let queued = Arc::new(AtomicUsize::new(0));
    let mut load = NativeLoad::new();
    load.open(input_path.to_string_lossy().into_owned())
        .unwrap();
    let queued_callback = queued.clone();
    load.set_post_process_snapshot_callback(Some(Box::new(move || {
        queued_callback.fetch_add(1, Ordering::SeqCst);
    })));
    let mut campaign = game_engine::System::CampaignManagerXferState::default();
    let result = load.xfer_snapshot(&mut LocalSnapshot(&mut receiver, &mut campaign));
    if malformed {
        assert_eq!(result, Err(NativeStatus::ReadError));
        // C++ Object construction itself registers the object with GameLogic
        // before Object::xfer runs (Object.cpp construction/registration order,
        // then GameLogic.cpp:4732-4785 transfers the constructed destination).
        // A module transfer failure therefore does not roll back the first
        // destination's registration; only the second record remains unreached.
        assert_eq!(receiver.get_object_count(), 1);
        assert!(receiver.find_object_by_id(SECOND_ID).is_some());
        assert!(receiver.find_object_by_id(ID).is_none());
        assert_eq!(probe.created.load(Ordering::SeqCst) - created_before, 0);
        assert_eq!(probe.loaded.load(Ordering::SeqCst) - loaded_before, 0);
        assert_eq!(
            receiving_probe.created.load(Ordering::SeqCst) - receiving_created_before,
            1,
            "Object construction creates the first destination's sentinel before the malformed AI payload stops the transfer"
        );
        assert_eq!(
            receiving_probe.loaded.load(Ordering::SeqCst) - receiving_loaded_before,
            0,
            "following module not transferred"
        );
        assert_eq!(
            queued.load(Ordering::SeqCst),
            0,
            "real System loader must not queue failed snapshot postprocessing"
        );
        // The real file reader has no public position getter. Exact remaining
        // bytes prove its cursor without substituting any reader/helper shim.
        let mut remaining = Vec::new();
        loop {
            let mut byte = 0;
            match load.xfer_unsigned_byte(&mut byte) {
                Ok(()) => remaining.push(byte),
                Err(status) => {
                    assert!(matches!(
                        status,
                        NativeStatus::Eof | NativeStatus::ReadError
                    ));
                    break;
                }
            }
        }
        assert_eq!(remaining, input[payloads[0] + 1..]);
        println!(
            "native_error={result:?} exact_cursor={} receiver_objects=1 destination_constructions=1 following_module_loads=0 queued_postprocess=0 unread_bytes={}",
            payloads[0] + 1,
            remaining.len()
        );
    } else {
        result.unwrap();
        assert_eq!(receiver.get_object_count(), 2);
        for (index, id) in [ID, SECOND_ID].into_iter().enumerate() {
            let object = receiver.find_object_by_id(id).unwrap();
            assert_admitted(&object, id, &native_ai_payloads[index]);
            assert!(Arc::ptr_eq(
                &object.read().unwrap().get_team().unwrap(),
                &receiving_team
            ));
            // C++ Object::xfer and Drawable::setID restore INVALID_DRAWABLE_ID
            // verbatim; normalizing it to a live id breaks multi-object loads.
            let drawable_id = object
                .read()
                .unwrap()
                .get_drawable()
                .map(|drawable| drawable.read().unwrap().get_drawable_id());
            assert_eq!(drawable_id, Some(0));
        }
        assert_eq!(probe.created.load(Ordering::SeqCst) - created_before, 0);
        assert_eq!(probe.loaded.load(Ordering::SeqCst) - loaded_before, 0);
        assert_eq!(
            receiving_probe.created.load(Ordering::SeqCst) - receiving_created_before,
            2
        );
        assert_eq!(
            receiving_probe.loaded.load(Ordering::SeqCst) - receiving_loaded_before,
            2
        );
        assert_eq!(queued.load(Ordering::SeqCst), 1);
        let mut outer = 0;
        load.xfer_unsigned_int(&mut outer).unwrap();
        assert_eq!(outer, OUTER_SENTINEL);
        let mut byte = 0;
        assert!(load.xfer_unsigned_byte(&mut byte).is_err());
        let resave_path = path(case, "resave");
        let mut save = NativeSave::new();
        save.open(resave_path.to_string_lossy().into_owned())
            .unwrap();
        receiver.xfer_native_snapshot(&mut save).unwrap();
        save.xfer_unsigned_int(&mut outer).unwrap();
        save.close().unwrap();
        // Preserve exact module fields. Registration creates new companion
        // drawables, so whole-Object/native-container resave identity is outside
        // this control. Record any byte differences without repairing them.
        let loaded_first = receiver.find_object_by_id(ID).unwrap();
        let loaded_second = receiver.find_object_by_id(SECOND_ID).unwrap();
        assert_eq!(module_payloads(&loaded_first), first_modules);
        assert_eq!(module_payloads(&loaded_second), second_modules);
        for (id, before, loaded) in [
            (ID, first_saved, loaded_first),
            (SECOND_ID, second_saved, loaded_second),
        ] {
            let after = super::save(&loaded);
            let offsets: Vec<_> = before
                .iter()
                .zip(&after)
                .enumerate()
                .filter_map(|(i, (a, b))| (a != b).then_some(i))
                .collect();
            std::fs::write(path(case, &format!("object-{id}-before")), &before).unwrap();
            std::fs::write(path(case, &format!("object-{id}-after")), &after).unwrap();
            println!(
                "native_object_resave_observation id={id} before_bytes={} after_bytes={} differing_offsets={offsets:?}; companion identity equivalence is not asserted",
                before.len(),
                after.len()
            );
        }
        println!(
            "native_valid receiver_objects=2 destination_constructions=2 following_module_loads=2 queued_postprocess=1 outer_sentinel={outer:#x} input_bytes={}",
            input.len()
        );
    }
    load.close().unwrap();
    assert_catalog_pair(base.as_ref(), &native, &head);
}

#[test]
fn native_loader_returns_error_before_receiver_registration() {
    bounded_child("native_loader::native_loader_returns_error_before_receiver_registration");
}

#[test]
fn native_loader_accepts_matching_current_object_records() {
    bounded_child("native_loader::native_loader_accepts_matching_current_object_records");
}
