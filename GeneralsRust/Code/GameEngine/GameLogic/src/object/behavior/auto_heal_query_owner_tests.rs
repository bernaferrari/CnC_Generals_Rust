//! Real Common Object INI -> registered AutoHeal module -> exact Object entry.
//! The local resolver failure injection runs the same private cache operation
//! on that installed runtime; normal eligibility/grants use Object dispatch.

use super::*;
use crate::helpers::TheThingFactory;
use crate::object::{ModuleEntry, Object};
use crate::upgrade::{UpgradeTemplate, UpgradeType};
use game_engine::common::thing::thing_factory::{ensure_thing_factory_exists, get_thing_factory};
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};

const ID: ObjectID = 0x7A3E_2001;
const A: &str = "Upgrade_HealQueryA";
const B: &str = "Upgrade_HealQueryB";
const C: &str = "Upgrade_HealQueryConflict";
const D: &str = "Upgrade_HealQueryOther";
const TAG: &str = "AuthoredHealQuery";

fn child(name: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        matches!(
            crate::test_process::run_bounded(
                name.strip_prefix("gamelogic::").unwrap_or(name),
                "GENERALS_AUTOHEAL_QUERY_CHILD",
            ),
            crate::test_process::TestProcess::Child
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = name;
        true
    }
}

fn upgrade(name: &str) -> UpgradeTemplate {
    let allocated = crate::upgrade::center::with_upgrade_center_mut(|center| {
        center.new_upgrade(AsciiString::from(name))
    });
    let mut template = (*allocated).clone();
    template.set_upgrade_type(UpgradeType::Object);
    assert!(!template.mask().is_empty());
    template
}

fn mask(name: &str) -> UpgradeMaskType {
    UpgradeMaskType::from_bits_retain(crate::upgrade::test_upgrade_mask(name).bits())
}

struct Installed {
    object: Arc<RwLock<Object>>,
    entry: Arc<ModuleEntry>,
}

impl Installed {
    fn new(name: &str, triggers: &str, conflict: &str, requires_all: bool) -> Self {
        for name in [A, B, C, D] {
            let _ = upgrade(name);
        }
        assert!(ensure_thing_factory_exists());
        if game_engine::common::thing::module_factory::get_module_factory()
            .unwrap()
            .is_none()
        {
            game_engine::common::thing::module_factory::init_module_factory().unwrap();
        }
        crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
        let ini = format!(
            "Object {name}\n KindOf = INERT\n Behavior = AutoHealBehavior {TAG}\n StartsActive = No\n HealingAmount = 7\n HealingDelay = 1000\n TriggeredBy = {triggers}\n ConflictsWith = {conflict}\n RequiresAllTriggers = {}\n End\nEnd\n",
            if requires_all { "Yes" } else { "No" },
        );
        assert_eq!(
            get_thing_factory()
                .unwrap()
                .as_mut()
                .unwrap()
                .load_ini_text(&ini),
            1,
        );
        let template = TheThingFactory::find_template(name).expect("authored Common template");
        let object = Arc::new(RwLock::new(Object::new_raw(
            template.clone(),
            ID,
            crate::common::ObjectStatusMaskType::NONE,
            None,
        )));
        Object::init_modules_with_harness_catalog_for_test(&object, template.as_ref()).unwrap();
        let entry = object
            .read()
            .unwrap()
            .modules
            .iter()
            .find(|entry| entry.tag().as_str() == TAG)
            .expect("actual authored AutoHeal entry")
            .clone();
        entry.with_module(|module| {
            let module = module
                .as_any_mut()
                .downcast_mut::<AutoHealBehaviorModule>()
                .expect("registered concrete AutoHeal factory");
            let guard = module.behavior().module_data.read();
            let data = guard.downcast_ref::<AutoHealBehaviorModuleData>().unwrap();
            assert_eq!(data.healing_amount, 7);
            assert_eq!(data.healing_delay, 30);
            assert_eq!(data.initially_active, false);
            assert_eq!(
                module.behavior().upgrade_mask_cache_for_test(),
                ("unresolved", None)
            );
            assert!(!module.behavior().upgrade_executed);
        });
        if crate::player::player_list()
            .read()
            .unwrap()
            .get_player(0)
            .is_none()
        {
            crate::player::player_list()
                .write()
                .unwrap()
                .add_player(Arc::new(RwLock::new(crate::player::Player::new(0))));
        }
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("{name}Team").into(),
            ID + 5,
        )));
        team.write().unwrap().set_controlling_player_id(Some(0));
        object.write().unwrap().set_team(Some(team)).unwrap();
        assert!(object.read().unwrap().get_controlling_player().is_some());
        assert!(
            OBJECT_REGISTRY.get_object(ID).is_none(),
            "no fake owner admission"
        );
        Self { object, entry }
    }

    fn with_heal<R>(&self, run: impl FnOnce(&mut AutoHealBehavior) -> R) -> R {
        self.entry.with_module(|module| {
            let module = module
                .as_any_mut()
                .downcast_mut::<AutoHealBehaviorModule>()
                .unwrap();
            run(module.behavior_mut())
        })
    }

    fn cache(&self) -> (&'static str, Option<(UpgradeMaskType, UpgradeMaskType)>) {
        self.with_heal(|heal| heal.upgrade_mask_cache_for_test())
    }

    fn executed(&self) -> bool {
        self.with_heal(|heal| heal.upgrade_executed)
    }

    fn affected(&self, name: &str) -> bool {
        self.object
            .read()
            .unwrap()
            .affected_by_upgrade(&upgrade(name))
    }

    fn give(&self, name: &str) {
        self.object.write().unwrap().give_upgrade(&upgrade(name));
    }


}




#[test]
fn installed_autoheal_keeps_its_first_wake_at_registration() {
    if !child(concat!(
        module_path!(),
        "::installed_autoheal_keeps_its_first_wake_at_registration"
    )) {
        return;
    }

    use crate::system::engine_stores::{new_for_world, with_active_stores};
    use crate::system::game_logic::get_game_logic;
    let first = new_for_world();
    let second = new_for_world();
    let admit = |world: &Arc<_>, frame: u32| {
        with_active_stores(world, || {
            assert!(ensure_thing_factory_exists());
            game_engine::common::thing::module_factory::init_module_factory().unwrap();
            crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
            let logic = get_game_logic();
            logic.lock().unwrap().set_current_frame(u64::from(frame));
            let ini = ["Yes", "No"]
                .map(|active| {
                    format!(
                        r#"
Object AuthoredHealBirth{active}
    KindOf = INERT IMMOBILE
    Body = ActiveBody Health
        InitialHealth = 100
        MaxHealth = 100
    End
    Behavior = AutoHealBehavior Heal
        StartsActive = {active}
        HealingAmount = 2
        HealingDelay = 5000
    End
End
"#
                    )
                })
                .concat();
            assert_eq!(
                get_thing_factory()
                    .unwrap()
                    .as_mut()
                    .unwrap()
                    .load_ini_text(&ini),
                2
            );
            ["Yes", "No"].map(|active| {
                let actor = TheThingFactory::get()
                    .unwrap()
                    .new_object_optional_team(
                        TheThingFactory::find_template(&format!("AuthoredHealBirth{active}"))
                            .unwrap(),
                        None,
                    )
                    .unwrap();
                let x = if active == "Yes" { 100.0 } else { 200.0 };
                actor
                    .write()
                    .unwrap()
                    .set_position(&Coord3D::new(x, 100.0, 0.0))
                    .unwrap();
                let (id, entry, registration) = {
                    let actor = actor.read().unwrap();
                    let registrations = actor.named_update_registrations("AutoHealBehavior");
                    assert_eq!(registrations.len(), 1);
                    (
                        actor.get_id(),
                        actor.find_module_by_name("AutoHealBehavior").unwrap(),
                        registrations[0].clone(),
                    )
                };
                let requested = entry.with_module(|module| {
                    module
                        .as_any_mut()
                        .downcast_mut::<AutoHealBehaviorModule>()
                        .unwrap()
                        .behavior()
                        .last_wake_sleep()
                        .unwrap()
                });
                let deadline = match (active, requested) {
                    ("Yes", UpdateSleepTime::Frames(delay @ 1..=150)) => frame + delay,
                    ("No", UpdateSleepTime::Forever) => 0x3fff_ffff,
                    _ => panic!("unexpected authored constructor sleep {requested:?}"),
                };
                assert_eq!(
                    logic.lock().unwrap().sleepy_entry_for(&registration),
                    Some((id, deadline))
                );
                (id, deadline, registration)
            })
        })
    };
    let [
        (first_id, first_wake, first_registration),
        (first_inactive_id, _, _),
    ] = admit(&first, 37);
    let [
        (second_id, second_wake, second_registration),
        (second_inactive_id, _, _),
    ] = admit(&second, 211);
    assert_eq!(first_id, second_id);
    assert_eq!(first_inactive_id, second_inactive_id);
    assert!(first_wake < second_wake);
    with_active_stores(&first, || {
        let logic = get_game_logic();
        let mut logic = logic.lock().unwrap();
        logic.update(first_wake - 1, || None).unwrap();
        assert_eq!(
            logic.sleepy_entry_for(&first_registration),
            Some((first_id, first_wake))
        );
        logic.update(first_wake, || None).unwrap();
        assert_eq!(
            logic.sleepy_entry_for(&first_registration),
            Some((first_id, 0x3fff_ffff))
        );
    });
    with_active_stores(&second, || {
        assert_eq!(
            get_game_logic()
                .lock()
                .unwrap()
                .sleepy_entry_for(&second_registration),
            Some((second_id, second_wake))
        );
    });
}

#[test]
fn installed_autoheal_self_pulse_releases_parent_and_module_before_body_callbacks() {
    if !child(concat!(
        module_path!(),
        "::installed_autoheal_self_pulse_releases_parent_and_module_before_body_callbacks"
    )) {
        return;
    }
    use crate::system::engine_stores::{new_for_world, with_active_stores};
    use crate::system::game_logic::get_game_logic;
    const BIRTH: u32 = 37;
    let first = new_for_world();
    let peer = new_for_world();
    let mount = |world: &Arc<_>| {
        with_active_stores(world, || {
            assert!(ensure_thing_factory_exists());
            game_engine::common::thing::module_factory::init_module_factory().unwrap();
            crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
            let logic = get_game_logic();
            logic.lock().unwrap().set_current_frame(u64::from(BIRTH));
            assert_eq!(
                get_thing_factory()
                    .unwrap()
                    .as_mut()
                    .unwrap()
                    .load_ini_text(
                        r#"
Object AuthoredDamagedAutoHeal
    KindOf = INERT IMMOBILE
    Body = ActiveBody Health
        InitialHealth = 50
        MaxHealth = 100
    End
    Behavior = AutoHealBehavior Heal
        StartsActive = Yes
        HealingAmount = 2
        HealingDelay = 5000
    End
End
"#
                    ),
                1
            );
            let actor = TheThingFactory::get()
                .unwrap()
                .new_object_optional_team(
                    TheThingFactory::find_template("AuthoredDamagedAutoHeal").unwrap(),
                    None,
                )
                .unwrap();
            let (id, registration) = {
                let actor = actor.read().unwrap();
                assert_eq!(actor.get_health(), 50.0);
                let registrations = actor.named_update_registrations("AutoHealBehavior");
                assert_eq!(registrations.len(), 1);
                (actor.get_id(), registrations[0].clone())
            };
            let (_, wake) = logic
                .lock()
                .unwrap()
                .sleepy_entry_for(&registration)
                .unwrap();
            assert!((BIRTH + 1..=BIRTH + 150).contains(&wake));
            (actor, id, registration, wake)
        })
    };
    let (actor, id, registration, wake) = mount(&first);
    let (peer_actor, peer_id, peer_registration, peer_wake) = mount(&peer);
    assert_eq!(id, peer_id);
    with_active_stores(&first, || {
        let mut logic = get_game_logic().lock().unwrap();
        logic.update(wake - 1, || None).unwrap();
        assert_eq!(actor.read().unwrap().get_health(), 50.0);
        logic.update(wake, || None).unwrap();
        let (body, entry) = {
            let actor = actor.read().unwrap();
            (
                actor.get_body_module().unwrap(),
                actor.find_module_by_name("AutoHealBehavior").unwrap(),
            )
        };
        {
            let body = body.lock().unwrap();
            assert_eq!(body.get_health(), 52.0);
            assert_eq!(body.get_previous_health(), 50.0);
            assert_eq!(body.get_last_healing_timestamp(), wake);
            let info = body.get_last_damage_info().unwrap();
            assert_eq!(info.input.damage_type, DamageType::Healing);
            assert_eq!(info.input.source_id, id);
            assert_eq!(info.output.actual_damage_dealt, 2.0);
            assert_eq!(info.output.actual_damage_clipped, -2.0);
        }
        assert_eq!(
            entry.with_module(|module| {
                module
                    .as_any_mut()
                    .downcast_mut::<AutoHealBehaviorModule>()
                    .unwrap()
                    .behavior()
                    .soonest_heal_frame
            }),
            wake + 150
        );
        assert_eq!(
            logic.sleepy_entry_for(&registration),
            Some((id, wake + 150))
        );
        logic.update(wake + 149, || None).unwrap();
        assert_eq!(actor.read().unwrap().get_health(), 52.0);
        logic.update(wake + 150, || None).unwrap();
        assert_eq!(actor.read().unwrap().get_health(), 54.0);
        assert_eq!(
            logic.sleepy_entry_for(&registration),
            Some((id, wake + 300))
        );
    });
    with_active_stores(&peer, || {
        assert_eq!(peer_actor.read().unwrap().get_health(), 50.0);
        assert_eq!(
            get_game_logic()
                .lock()
                .unwrap()
                .sleepy_entry_for(&peer_registration),
            Some((peer_id, peer_wake))
        );
    });
}
