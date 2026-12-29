//! Immutable projectile definitions owned by the receiving match content.
//! Parsing constructs definitions only; it never publishes a simulation owner.
use super::weapon_bootstrap::{HostProjectileFlight, HostProjectileLifecycle};
use crate::assets::ini_parser::{BehaviorModuleDefinition, ObjectDefinition};
use generals_sim::physics_definition::PhysicsBehaviorDefinition;
use std::collections::HashMap;

fn parse_physics_definition(
    name: &str,
    module: &BehaviorModuleDefinition,
    gravity: f32,
) -> Result<PhysicsBehaviorDefinition, String> {
    let mut physics = PhysicsBehaviorDefinition::with_gravity(gravity);
    for (field, value) in &module.attributes {
        physics
            .apply_ini_field_with_gravity(field, value, gravity)
            .map_err(|error| format!("{name}: PhysicsBehavior {field}: {error:?}"))?;
    }
    Ok(physics)
}

/// C++ module families whose behavior module returns a ProjectileUpdateInterface.
/// MissileAIUpdate.h:50/70, DumbProjectileBehavior.h:53/66, and
/// NeutronMissileUpdate.h:49-51/67 are the only such leaves in the C++ tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::game_logic) enum ProjectileUpdateFamily {
    MissileAI,
    DumbProjectile,
    NeutronMissile,
}

impl ProjectileUpdateFamily {
    pub(in crate::game_logic) fn class_name(self) -> &'static str {
        match self {
            Self::MissileAI => "MissileAIUpdate",
            Self::DumbProjectile => "DumbProjectileBehavior",
            Self::NeutronMissile => "NeutronMissileUpdate",
        }
    }

    fn supported_by_receiving_flight(self) -> bool {
        matches!(self, Self::MissileAI | Self::DumbProjectile)
    }
}

pub(in crate::game_logic) fn projectile_update_family(
    class: &str,
) -> Option<ProjectileUpdateFamily> {
    if class.eq_ignore_ascii_case("MissileAIUpdate") {
        Some(ProjectileUpdateFamily::MissileAI)
    } else if class.eq_ignore_ascii_case("DumbProjectileBehavior") {
        Some(ProjectileUpdateFamily::DumbProjectile)
    } else if class.eq_ignore_ascii_case("NeutronMissileUpdate") {
        Some(ProjectileUpdateFamily::NeutronMissile)
    } else {
        None
    }
}

/// One authored obligation, including modules not yet executed by the host.
/// Declaration order and tags identify modules; class names alone do not.
#[derive(Debug, Clone)]
pub(in crate::game_logic) struct ProjectileBehaviorDefinition {
    pub(in crate::game_logic) authored: BehaviorModuleDefinition,
    pub(in crate::game_logic) physics: Option<PhysicsBehaviorDefinition>,
}
/// An authored set and its members resolved only against the receiving store.
#[derive(Debug, Clone)]
pub(in crate::game_logic) struct ProjectileLocomotorSet {
    pub(in crate::game_logic) name: String,
    pub(in crate::game_logic) members:
        Box<[(String, Option<super::locomotor_bootstrap::LocomotorBinding>)]>,
}
#[derive(Debug, Clone, Copy)]
pub(in crate::game_logic) struct ProjectileMissileLaunch {
    pub(in crate::game_logic) initial_velocity_per_frame: f32,
    pub(in crate::game_logic) use_weapon_speed: bool,
    pub(in crate::game_logic) distance_before_turning: f32,
    pub(in crate::game_logic) distance_before_diving: f32,
}
#[derive(Debug, Clone)]
pub(in crate::game_logic) struct ProjectileProfile {
    pub(in crate::game_logic) is_small_missile: bool,
    pub(in crate::game_logic) flight: HostProjectileFlight,
    pub(in crate::game_logic) lifecycle: HostProjectileLifecycle,
    pub(in crate::game_logic) behaviors: Box<[ProjectileBehaviorDefinition]>,
    pub(in crate::game_logic) locomotor_sets: Box<[ProjectileLocomotorSet]>,
    pub(in crate::game_logic) locomotor: Option<super::locomotor_bootstrap::LocomotorBinding>,
    pub(in crate::game_logic) missile_launch: Option<ProjectileMissileLaunch>,
    pub(in crate::game_logic) gravity: f32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::game_logic) enum ProjectileTemplateResolution {
    /// Empty/NONE or no object template row was admitted with this content.
    Absent,
    /// The object template row exists and has no ProjectileUpdateInterface.
    NoProjectileUpdateInterface,
    /// The first ProjectileUpdateInterface in authored module order.
    ProjectileUpdate(ProjectileUpdateFamily),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ProjectileDefinitions {
    entries: HashMap<String, ProjectileProfile>,
    template_updates: HashMap<String, Option<ProjectileUpdateFamily>>,
    geometry: HashMap<String, super::HostGeometryInfo>,
}
impl ProjectileDefinitions {
    /// Resolve object-template existence independently of whether this host
    /// supports the projectile flight family. Weapon.cpp:397-405 resolves the
    /// object name first; Weapon.cpp:1118-1142 then inspects behavior modules.
    pub(in crate::game_logic) fn template_resolution(
        &self,
        name: &str,
    ) -> ProjectileTemplateResolution {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return ProjectileTemplateResolution::Absent;
        }
        match self.template_updates.get(name) {
            None => ProjectileTemplateResolution::Absent,
            Some(None) => ProjectileTemplateResolution::NoProjectileUpdateInterface,
            Some(Some(family)) => ProjectileTemplateResolution::ProjectileUpdate(*family),
        }
    }
    pub(in crate::game_logic) fn get(&self, name: &str) -> Option<&ProjectileProfile> {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return None;
        }
        self.entries.get(name)
    }
    pub(in crate::game_logic) fn geometry(&self, name: &str) -> Option<super::HostGeometryInfo> {
        self.geometry.get(name.trim()).copied()
    }

    /// MissileAIUpdateModuleData `m_distanceScatterWhenJammed` for the admitted
    /// projectile object. C++ constructs the module with a 75.0 default and
    /// overrides it from the first MissileAIUpdate behavior block
    /// (MissileAIUpdate.cpp:42-59, 68-90, 781-795).
    pub(in crate::game_logic) fn missile_distance_scatter_when_jammed(&self, name: &str) -> f32 {
        const DEFAULT_SCATTER: f32 = 75.0;
        self.get(name)
            .and_then(|profile| {
                profile
                    .behaviors
                    .iter()
                    .find(|module| {
                        module
                            .authored
                            .class_name
                            .eq_ignore_ascii_case("MissileAIUpdate")
                    })
                    .and_then(|module| module.authored.attribute("DistanceScatterWhenJammed"))
                    .and_then(|value| value.trim().parse::<f32>().ok())
                    .filter(|value| value.is_finite())
            })
            .unwrap_or(DEFAULT_SCATTER)
    }
    /// Build one immutable effective catalog from the ordered receiving rows.
    pub(in crate::game_logic) fn from_effective_definitions<'a>(
        rows: impl IntoIterator<Item = (&'a str, &'a ObjectDefinition)>,
        gravity: f32,
    ) -> Result<Self, String> {
        let mut definitions = Self::default();
        for (name, row) in rows {
            definitions.admit_definition(name, row, gravity)?;
        }
        Ok(definitions)
    }
    /// Bind retained authored names to this session's effective locomotor content.
    /// An absent store or unresolved name is deliberately not replaced by a global.
    pub(in crate::game_logic) fn with_locomotors(
        mut self,
        store: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> Self {
        for profile in self.entries.values_mut() {
            for set in &mut profile.locomotor_sets {
                for (name, binding) in &mut set.members {
                    *binding = store.and_then(|store| {
                        super::locomotor_bootstrap::resolve_host_locomotor_binding_from_store(
                            store, name,
                        )
                    });
                }
            }
            profile.locomotor = profile
                .locomotor_sets
                .iter()
                .find(|set| set.name.eq_ignore_ascii_case("SET_NORMAL"))
                .and_then(|set| {
                    let bindings = || {
                        set.members
                            .iter()
                            .filter_map(|(_, binding)| binding.as_ref())
                    };
                    bindings()
                        .find(|binding| {
                            binding.locomotor_surfaces & super::object::LOCO_SURFACE_AIR != 0
                        })
                        .or_else(|| {
                            bindings().find(|binding| {
                                binding.locomotor_surfaces & super::object::LOCO_SURFACE_GROUND != 0
                            })
                        })
                        .or_else(|| bindings().next())
                        .cloned()
                });
        }
        self
    }
    /// Rebind only derived Physics module data from retained effective authored
    /// fields. The old catalog remains installed until every field validates.
    pub(in crate::game_logic) fn with_physics_gravity(&self, gravity: f32) -> Result<Self, String> {
        if !gravity.is_finite() {
            return Err("projectile Physics gravity must be finite".into());
        }
        let mut candidate = self.clone();
        for (name, profile) in &mut candidate.entries {
            profile.gravity = gravity;
            for module in &mut profile.behaviors {
                if module
                    .authored
                    .class_name
                    .eq_ignore_ascii_case("PhysicsBehavior")
                {
                    module.physics = Some(parse_physics_definition(
                        name,
                        &module.authored,
                        gravity,
                    )?);
                }
            }
        }
        Ok(candidate)
    }
    /// Resolve the effective archive row without constructing any runtime owner.
    /// PhysicsUpdate.cpp89-169 uses content gravity for defaults/height conversion.
    /// All authored obligations survive, even those after the flight module.
    pub(in crate::game_logic) fn admit_definition(
        &mut self,
        name: &str,
        definition: &ObjectDefinition,
        gravity: f32,
    ) -> Result<bool, String> {
        let name = name.trim();
        if name.is_empty() || self.entries.contains_key(name) {
            return Ok(false);
        }
        let first_update = definition
            .behavior_modules
            .iter()
            .find_map(|module| projectile_update_family(&module.class_name));
        self.template_updates.insert(name.to_owned(), first_update);
        let mut geometry_template = super::ThingTemplate::new(name);
        super::GameLogic::apply_authored_geometry(&mut geometry_template, definition);
        self.geometry
            .insert(name.to_owned(), geometry_template.geometry.geometry_info);
        let mut text = format!("Object {name}\n");
        let mut behaviors = Vec::new();
        let mut missile_launch = None;
        // Weapon.cpp:1118-1123 selects the first behavior module whose
        // getProjectileUpdateInterface is non-null. A template with no such
        // module is still a valid object template (it is placed at the
        // destination), while a NeutronMissileUpdate first interface is an
        // explicit unsupported-flight boundary for this host. Neither case may
        // become a supported flight profile merely because a later module or
        // the bare object name exists.
        let Some(first_update) = first_update else {
            return Ok(false);
        };
        if !first_update.supported_by_receiving_flight() {
            return Ok(false);
        }
        if !gravity.is_finite() {
            return Err(format!("{name}: nonfinite projectile definition gravity"));
        }
        for (index, module) in definition.behavior_modules.iter().enumerate() {
            let physics = if module.class_name.eq_ignore_ascii_case("PhysicsBehavior") {
                Some(parse_physics_definition(name, module, gravity)?)
            } else {
                None
            };
            behaviors.push(ProjectileBehaviorDefinition {
                authored: module.clone(),
                physics,
            });
            if missile_launch.is_none() && module.class_name.eq_ignore_ascii_case("MissileAIUpdate")
            {
                let real = |field: &str| -> Result<f32, String> {
                    let Some(value) = module.attribute(field) else {
                        return Ok(0.0);
                    };
                    let parsed = value
                        .trim()
                        .parse::<f32>()
                        .map_err(|_| format!("{name}: invalid MissileAIUpdate {field}"))?;
                    if !parsed.is_finite() {
                        return Err(format!("{name}: invalid MissileAIUpdate {field}"));
                    }
                    Ok(parsed)
                };
                let boolean = |field: &str| -> Result<bool, String> {
                    match module.attribute(field).map(str::trim) {
                        None => Ok(false),
                        Some(value)
                            if value.eq_ignore_ascii_case("yes")
                                || value.eq_ignore_ascii_case("true")
                                || value == "1" =>
                        {
                            Ok(true)
                        }
                        Some(value)
                            if value.eq_ignore_ascii_case("no")
                                || value.eq_ignore_ascii_case("false")
                                || value == "0" =>
                        {
                            Ok(false)
                        }
                        Some(_) => Err(format!("{name}: invalid MissileAIUpdate {field}")),
                    }
                };
                missile_launch = Some(ProjectileMissileLaunch {
                    initial_velocity_per_frame: real("InitialVelocity")? / 30.0,
                    use_weapon_speed: boolean("UseWeaponSpeed")?,
                    distance_before_turning: real("DistanceToTravelBeforeTurning")?,
                    distance_before_diving: real("DistanceToTargetBeforeDiving")?,
                });
            }
            if !is_flight(&module.class_name) {
                continue;
            }
            let fallback = format!("ModuleTag_Owned{index}");
            let tag = module.module_tag.as_deref().unwrap_or(&fallback);
            text.push_str(&format!(" Behavior = {} {tag}\n", module.class_name));
            // Effective scalar attributes have no remaining source-order dependence.
            let mut attributes: Vec<_> = module.attributes.iter().collect();
            attributes.sort_by(|a, b| a.0.cmp(b.0));
            for (key, value) in attributes {
                text.push_str(&format!("  {key} = {value}\n"));
            }
            text.push_str(" End\n");
        }
        text.push_str("End\n");
        // Existing shared immutable flight parser, with no installed match slot.
        let _ = game_engine::common::thing::module_factory::init_module_factory();
        let mut factory = game_engine::common::thing::thing_factory::ThingFactory::new();
        if factory.load_ini_text(&text) == 0 {
            return Err(format!(
                "{name}: projectile flight definition failed to parse"
            ));
        }
        let template = factory
            .find_effective_template(name)
            .ok_or_else(|| format!("{name}: projectile flight template missing"))?;
        let mut selected = None;
        for module in template.get_behavior_module_info().iter() {
            let class = module.name.as_str();
            let data_guard = module.data.read();
            let data = &*data_guard;
            let pair = if class.eq_ignore_ascii_case("MissileAIUpdate") {
                super::weapon_bootstrap::parse_missile_lifecycle(data).map(|lifecycle| {
                    (
                        HostProjectileFlight::Missile(
                            super::weapon_bootstrap::parse_missile_flight(data),
                        ),
                        lifecycle,
                    )
                })
            } else if class.eq_ignore_ascii_case("DumbProjectileBehavior") {
                super::weapon_bootstrap::parse_dumb_projectile_lifecycle(data).map(|lifecycle| {
                    (
                        HostProjectileFlight::Dumb(super::weapon_bootstrap::parse_dumb_flight(
                            data,
                        )),
                        lifecycle,
                    )
                })
            } else {
                continue;
            };
            let pair = pair.ok_or_else(|| format!("{name}: invalid {class} lifecycle"))?;
            if selected.is_none() {
                selected = Some(pair);
            }
        }
        let (flight, lifecycle) =
            selected.ok_or_else(|| format!("{name}: no parsed flight module"))?;
        self.entries.insert(
            name.into(),
            ProjectileProfile {
                is_small_missile: definition
                    .attributes
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case("KindOf"))
                    .is_some_and(|(_, kinds)| {
                        kinds
                            .split(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | '|'))
                            .any(|kind| kind.eq_ignore_ascii_case("SMALL_MISSILE"))
                    }),
                flight,
                lifecycle,
                behaviors: behaviors.into_boxed_slice(),
                locomotor_sets: definition
                    .locomotor_sets
                    .iter()
                    .map(|set| ProjectileLocomotorSet {
                        name: set.set_name.clone(),
                        members: set
                            .locomotor_names
                            .iter()
                            .map(|name| (name.clone(), None))
                            .collect(),
                    })
                    .collect(),
                locomotor: None,
                missile_launch,
                gravity,
            },
        );
        Ok(true)
    }
}
fn is_flight(class: &str) -> bool {
    class.eq_ignore_ascii_case("MissileAIUpdate")
        || class.eq_ignore_ascii_case("DumbProjectileBehavior")
}

#[cfg(test)]
#[path = "projectile_module_admission_tests.rs"]
mod module_admission_tests;

#[cfg(test)]
#[path = "projectile_save_owner_tests.rs"]
mod save_owner_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, Player, Team};
    use glam::Vec3;
    pub(super) fn world(delay: u32) -> (GameLogic, super::super::ObjectId, super::super::ObjectId) {
        world_with_kind(delay, "NONE")
    }
    fn world_with_kind(
        delay: u32,
        kind: &str,
    ) -> (GameLogic, super::super::ObjectId, super::super::ObjectId) {
        world_with_kind_and_fuel(delay, kind, 0)
    }
    fn world_with_kind_and_fuel(
        delay: u32,
        kind: &str,
        fuel: u32,
    ) -> (GameLogic, super::super::ObjectId, super::super::ObjectId) {
        let mut game = GameLogic::new();
        let mut owner = Player::new(0, Team::USA, "source", false);
        owner.alliance_team = 1;
        game.add_player(owner);
        let mut enemy = Player::new(1, Team::GLA, "target", false);
        enemy.alliance_team = 2;
        game.add_player(enemy);
        use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
        // C++ Objects come from authored INI: the launcher and its victim are
        // AIUpdate vehicles, the missile carries MissileAIUpdate.
        admit_fixture_content(
            &mut game,
            &[
                FixtureObject::new("SameMissile").kind_of(kind).missile_flight().module(format!(
                    "Behavior = MissileAIUpdate Profile\n IgnitionDelay = {delay}\n FuelLifetime = {fuel}\n TryToFollowTarget = Yes\nEnd"
                )),
                FixtureObject::new("ProfileSource")
                    .kind_of("VEHICLE")
                    .walker()
                    .armed("LocalProfileWeapon"),
                FixtureObject::new("ProfileTarget").kind_of("VEHICLE").walker(),
            ],
            &[FixtureWeapon::new("LocalProfileWeapon")
                .damage(20.0)
                .radius(5.0)
                .range(200.0)
                .field("WeaponSpeed = 300")
                .field("MinWeaponSpeed = 300")
                .field("ProjectileObject = SameMissile")
                .field("SuspendFXDelay = 233")
                .delay_ms(0)],
        );
        // Invalid detached content cannot replace the admitted receiving owner.
        assert!(
            game.admit_weapon_content_snapshot(
                vec![(
                    " ".into(),
                    generals_sim::weapon::WeaponDefinition::new("bad".into())
                )],
                &[]
            )
            .is_err()
        );
        game.timing.frame = 10;
        let source = game
            .create_object_for_player("ProfileSource", 0, Vec3::ZERO)
            .unwrap();
        let target = game
            .create_object_for_player("ProfileTarget", 1, Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        let admitted = game.host_object(source).unwrap();
        assert_eq!(admitted.selected_projectile_name(0), Some("SameMissile"));
        let weapon = admitted
            .armament.weapon
            .as_ref()
            .expect("real factory must instantiate supplied native row");
        assert_eq!(weapon.damage, 20.0);
        assert_eq!(weapon.splash_radius, 5.0);
        assert_eq!(
            weapon.suspend_fx_frame, 17,
            "factory instantiation must use its receiving frame"
        );
        // Advance this receiving match independently of the peer match clock.
        game.timing.frame = 40;
        (game, source, target)
    }
    #[test]
    fn native_shot_acceptance_captures_its_supplied_catalog_lifecycle() {
        let (mut owner, source, target) = world_with_kind_and_fuel(0, "NONE", 100);
        let frame = owner.timing.frame;
        let (_, pending) = owner
            .objects
            .get_mut(&source)
            .unwrap()
            .prepare_passive_weapon_shot(
                0,
                target,
                frame as f32 * (1.0 / generals_game_domain::primitives::LOGICFRAMES_PER_SECOND as f32),
                false,
                frame,
                Vec3::ZERO,
                &mut owner.weapons.combat_system.fire_sound_loop_events,
                &mut owner.events.attack_events,
                Some(&owner.rules.combat_rules.projectile_definitions),
                &mut crate::game_logic::ObjectAudio::queue(&mut owner.queued_audio_events),
            )
            .expect("actual native factory weapon admission");
        assert!(matches!(
            pending.projectile_lifecycle,
            Some(HostProjectileLifecycle::Missile {
                fuel_lifetime_frames: 3,
                ..
            })
        ));
        let (mut peer, _, _) = world_with_kind_and_fuel(0, "NONE", 2000);
        peer.reset();
        drop(peer);
        assert!(matches!(
            pending.projectile_lifecycle,
            Some(HostProjectileLifecycle::Missile {
                fuel_lifetime_frames: 3,
                ..
            })
        ));
    }

    #[test]
    fn same_name_queued_projectiles_use_each_receiving_catalog_without_process_seeds() {
        use crate::game_logic::combat::{
            queue_projectile, tests::lifecycle_test_pending_projectile,
        };
        let (mut owner, source, target) = world_with_kind_and_fuel(0, "NONE", 100);
        let (mut peer, other_source, other_target) = world_with_kind_and_fuel(0, "NONE", 2000);
        assert_eq!(source, other_source);
        assert_eq!(target, other_target);
        for (world, source, target) in [
            (&mut owner, source, target),
            (&mut peer, other_source, other_target),
        ] {
            let mut pending = lifecycle_test_pending_projectile(
                "SameMissile",
                Some(target),
                Vec3::new(10000., 0., 0.),
            );
            pending.shooter_id = source;
            queue_projectile(&mut world.weapons.combat_system, pending);
            world.drain_pending_projectiles_into_combat();
        }
        let lifecycle = |world: &GameLogic| {
            world
                .weapons.combat_system
                .projectiles_snapshot()
                .last()
                .unwrap()
                .projectile_lifecycle
        };
        assert!(matches!(
            lifecycle(&owner),
            Some(HostProjectileLifecycle::Missile {
                fuel_lifetime_frames: 3,
                ..
            })
        ));
        assert!(matches!(
            lifecycle(&peer),
            Some(HostProjectileLifecycle::Missile {
                fuel_lifetime_frames: 60,
                ..
            })
        ));
        peer.reset();
        drop(peer);
        assert!(matches!(
            lifecycle(&owner),
            Some(HostProjectileLifecycle::Missile {
                fuel_lifetime_frames: 3,
                ..
            })
        ));
        // Weapon.cpp:397–405 and 998–1075 route an unresolved name through
        // projectileless delivery. A retail name cannot create a flight here.
        let mut absent =
            lifecycle_test_pending_projectile("PatriotMissile", None, Vec3::new(10000., 0., 0.));
        absent.shooter_id = source;
        queue_projectile(&mut owner.weapons.combat_system, absent);
        owner.drain_pending_projectiles_into_combat();
        let flights = owner.weapons.combat_system.projectiles_snapshot();
        assert_eq!(flights.len(), 1);
        assert_eq!(flights[0].projectile_object_name, "SameMissile");
    }

    #[test]
    fn unresolved_native_projectile_fires_projectileless_after_ammo_commit() {
        let (mut owner, _, target) = world(0);
        owner.apply_receiving_weapon_overrides(&[
            "Weapon LocalProfileWeapon\n ProjectileObject = UnadmittedFlight\n ClipSize = 2\n End".into(),
        ]).unwrap();
        let source = owner
            .create_object_for_player("ProfileSource", 0, Vec3::ZERO)
            .unwrap();
        let object = owner.host_object(source).unwrap();
        let before = object.armament.weapon.as_ref().unwrap().clone();
        let marker = object.armament.firing.last_fire_frame;
        assert_eq!(before.ammo, Some(2));
        // Weapon.cpp:397-405 resolves a nonempty but absent ProjectileObject
        // to NULL (after its content-error assert), and Weapon.cpp:998-1075
        // then uses the ordinary projectileless delivery branch. The shot is
        // still accepted and committed; it is not rejected before ammo/effects.
        assert!(owner.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
        let object = owner.host_object(source).unwrap();
        let after = object.armament.weapon.as_ref().unwrap();
        assert_eq!(after.ammo, before.ammo.map(|ammo| ammo - 1));
        assert_ne!(after.last_fire_time, before.last_fire_time);
        assert_ne!(object.armament.firing.last_fire_frame, marker);
        assert!(owner.weapons.combat_system.projectiles_snapshot().is_empty());
    }

    #[test]
    fn map_then_solo_weapon_overrides_are_receiving_owned_and_reset_to_base() {
        let (mut owner, _, _) = world(0);
        let (mut peer, _, _) = world(0);
        // Weapon.cpp:1546-1586,1686-1690 copies the master for each new
        // override. Verify the explicit zero before Solo replaces the Map row.
        owner
            .apply_receiving_weapon_overrides(&[
                "Weapon LocalProfileWeapon\n PrimaryDamage = 0\n End".into(),
            ])
            .unwrap();
        let map_id = owner
            .create_object_for_player("ProfileSource", 0, Vec3::ZERO)
            .unwrap();
        let map_object = owner.host_object(map_id).unwrap();
        assert_eq!(map_object.selected_native_weapon_rule(0).unwrap().primary_damage, 0.0);
        assert_eq!(map_object.armament.weapon.as_ref().unwrap().damage, 0.0);
        owner
            .apply_receiving_weapon_overrides(&[
                "Weapon LocalProfileWeapon\n PrimaryDamage = 0\n End".into(),
                "Weapon LocalProfileWeapon\n SecondaryDamage = 9\n End".into(),
            ])
            .unwrap();
        // A bad later draft leaves both the effective Map/Solo row and the
        // immutable startup base unchanged; no factory ever sees the NaN.
        assert!(
            owner
                .apply_receiving_weapon_overrides(&[
                    "Weapon LocalProfileWeapon\n PrimaryDamage = NaN\n End".into(),
                ])
                .is_err()
        );
        assert_eq!(
            owner
                .rules.combat_rules.weapon_definition_base
                .as_ref()
                .unwrap()
                .get("localprofileweapon")
                .unwrap()
                .primary_damage,
            20.0
        );
        let id = owner
            .create_object_for_player("ProfileSource", 0, Vec3::ZERO)
            .unwrap();
        let object = owner.host_object(id).unwrap();
        let rule = object.selected_native_weapon_rule(0).unwrap();
        assert_eq!(rule.primary_damage, 20.0, "Solo inherits the master primary damage");
        assert_eq!(rule.secondary_damage, 9.0);
        assert_eq!(
            rule.weapon_speed,
            300.0_f32 * (1.0_f32 / 30.0),
            "overrides inherit the receiving base row"
        );
        assert_eq!(object.armament.weapon.as_ref().unwrap().damage, 20.0);
        let peer_id = peer
            .create_object_for_player("ProfileSource", 0, Vec3::ZERO)
            .unwrap();
        assert_eq!(
            peer.host_object(peer_id)
                .unwrap()
                .selected_native_weapon_rule(0)
                .unwrap()
                .primary_damage,
            20.0
        );
        owner.reset();
        let mut player = Player::new(0, Team::USA, "source", false);
        player.alliance_team = 1;
        owner.add_player(player);
        let fresh = owner
            .create_object_for_player("ProfileSource", 0, Vec3::ZERO)
            .unwrap();
        let rule = owner
            .host_object(fresh)
            .unwrap()
            .selected_native_weapon_rule(0)
            .unwrap();
        assert_eq!(rule.primary_damage, 20.0);
        assert_eq!(
            rule.secondary_damage, 0.0,
            "a fresh map does not inherit the preceding Solo override"
        );
    }

    #[test]
    fn encoded_save_reconstructs_receiving_native_rules_and_next_launch() {
        let (mut source_world, source, target) = world(0);
        assert!(source_world.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
        let builder = crate::save_load::snapshot::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source_world).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        // Definitions are external content, not mutable save state. This
        // independently admitted receiving match must retain its own rules.
        let (mut receiving, _, _) = world(1000);
        builder
            .restore_from_snapshot(&decoded, &mut receiving)
            .unwrap();
        let loaded = receiving.host_object(source).unwrap();
        let rule = loaded.selected_native_weapon_rule(0).unwrap();
        assert_eq!(rule.primary_damage, 20.0);
        assert_eq!(rule.projectile_name, "SameMissile");
        assert_eq!(loaded.armament.weapon.as_ref().unwrap().suspend_fx_frame, 17);
        // The saved launch retains its original profile. A later launch uses
        // the receiving definitions, without rewriting the flight already saved.
        assert_eq!(
            loaded.armament.firing.last_fire_frame,
            source_world.host_object(source).unwrap().armament.firing.last_fire_frame
        );
        let saved_projectiles = receiving.weapons.combat_system.projectiles_snapshot();
        assert_eq!(saved_projectiles.len(), 1);
        let saved_id = saved_projectiles[0].id;
        let HostProjectileFlight::Missile(saved_flight) =
            saved_projectiles[0].flight.as_ref().unwrap()
        else {
            panic!("restored live Missile flight");
        };
        assert_eq!(saved_flight.ignition_delay_frames, 0);
        assert!(receiving.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
        let shot = receiving
            .weapons.combat_system
            .projectiles_snapshot()
            .into_iter()
            .find(|shot| shot.id != saved_id)
            .unwrap();
        assert_eq!(shot.id.0, saved_id.0 + 1);
        let HostProjectileFlight::Missile(flight) = shot.flight.as_ref().unwrap() else {
            panic!("actual next receiving Missile launch");
        };
        assert_eq!(flight.ignition_delay_frames, 30);
        let HostProjectileFlight::Missile(profile) = &receiving
            .rules.combat_rules.projectile_definitions
            .get("SameMissile")
            .unwrap()
            .flight
        else {
            panic!("receiving immutable profile");
        };
        assert_eq!(profile.ignition_delay_frames, 30);
    }

    #[test]
    fn same_name_receiving_profiles_are_isolated_and_reset_preserves_content() {
        let (mut owner, source, target) = world(0);
        let (mut peer, peer_source, peer_target) = world(1000);
        assert_eq!(source, peer_source);
        assert_eq!(target, peer_target);
        assert!(owner.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
        assert!(peer.fire_owned_passive_weapon(peer_source, peer_target, 0, Vec3::ZERO));
        let own = owner.weapons.combat_system.projectiles_snapshot().pop().unwrap();
        let other = peer.weapons.combat_system.projectiles_snapshot().pop().unwrap();
        assert_eq!(own.projectile_object_name, "SameMissile");
        assert_eq!(own.speed, (300.0_f32 * (1.0_f32 / 30.0)) * 30.0);
        let HostProjectileFlight::Missile(own) = own.flight.as_ref().unwrap() else {
            panic!("actual owned Missile profile")
        };
        let HostProjectileFlight::Missile(other) = other.flight.as_ref().unwrap() else {
            panic!("actual peer Missile profile")
        };
        assert_eq!(own.ignition_delay_frames, 0);
        assert_eq!(other.ignition_delay_frames, 30);
        owner.reset();
        let profile = owner.rules.combat_rules.projectile_definitions.get("SameMissile").unwrap();
        let HostProjectileFlight::Missile(flight) = &profile.flight else {
            panic!("retained immutable Missile profile")
        };
        assert_eq!(flight.ignition_delay_frames, 0);
        let mut source_player = Player::new(0, Team::USA, "source", false);
        source_player.alliance_team = 1;
        owner.add_player(source_player);
        let mut target_player = Player::new(1, Team::GLA, "target", false);
        target_player.alliance_team = 2;
        owner.add_player(target_player);
        let source = owner
            .create_object_for_player("ProfileSource", 0, Vec3::ZERO)
            .unwrap();
        let target = owner
            .create_object_for_player("ProfileTarget", 1, Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        owner.timing.frame = 40;
        assert!(owner.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
        let shot = owner.weapons.combat_system.projectiles_snapshot().pop().unwrap();
        let HostProjectileFlight::Missile(flight) = shot.flight.as_ref().unwrap() else {
            panic!("reset actual materialization")
        };
        assert_eq!(flight.ignition_delay_frames, 0);
    }
    #[test]
    fn small_missile_reports_to_grounded_non_supersonic_countermeasure_victim_at_launch() {
        let (mut owner, source, target) = world_with_kind(0, "PROJECTILE SMALL_MISSILE");
        owner
            .objects
            .get_mut(&target)
            .unwrap()
            .armament.upgrades.applied_upgrades
            .insert("Upgrade_AmericaCountermeasures".into());
        assert!(owner.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
        let state = owner
            .special_ops.countermeasures
            .get(target)
            .expect("launch report state");
        assert_eq!(owner.special_ops.countermeasures.total_reports(), 1);
        assert_eq!(state.incoming_missiles, 1);
        assert!(owner.weapons.combat_system.projectiles_snapshot()[0].cm_reported);
    }

    #[test]
    fn small_missile_does_not_report_to_supersonic_or_upgradeless_victim_at_launch() {
        for (has_upgrade, supersonic) in [(false, false), (true, true)] {
            let (mut owner, source, target) = world_with_kind(0, "PROJECTILE SMALL_MISSILE");
            {
                let victim = owner.objects.get_mut(&target).unwrap();
                if has_upgrade {
                    victim
                        .armament.upgrades.applied_upgrades
                        .insert("Upgrade_AmericaCountermeasures".into());
                }
                if supersonic {
                    victim.motion.locomotor.cur_locomotor_set = Some("SET_SUPERSONIC".into());
                }
            }
            assert!(owner.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
            assert_eq!(owner.special_ops.countermeasures.total_reports(), 0);
        }
    }

    #[test]
    fn authored_small_missile_kind_is_frozen_at_actual_launch_and_survives_receiving_restore() {
        let (mut owner, source, target) = world_with_kind(0, "PROJECTILE SMALL_MISSILE");
        let (mut peer, peer_source, peer_target) =
            world_with_kind(0, "PROJECTILE BALLISTIC_MISSILE");
        assert_eq!((source, target), (peer_source, peer_target));
        assert!(owner.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
        assert!(peer.fire_owned_passive_weapon(peer_source, peer_target, 0, Vec3::ZERO));
        assert!(owner.weapons.combat_system.projectiles_snapshot()[0].is_small_missile);
        assert!(!peer.weapons.combat_system.projectiles_snapshot()[0].is_small_missile);
        let builder = crate::save_load::snapshot::SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&owner).unwrap();
        let (mut receiving, _, _) = world_with_kind(0, "PROJECTILE BALLISTIC_MISSILE");
        builder
            .restore_from_snapshot(&saved, &mut receiving)
            .unwrap();
        let old = receiving.weapons.combat_system.projectiles_snapshot()[0].id;
        assert!(
            receiving.weapons.combat_system.projectiles_snapshot()[0].is_small_missile,
            "saved live projectile keeps accepted source kind"
        );
        assert!(receiving.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
        assert!(
            !receiving
                .weapons.combat_system
                .projectiles_snapshot()
                .iter()
                .find(|shot| shot.id != old)
                .unwrap()
                .is_small_missile,
            "next launch reads receiving immutable profile, not another catalog"
        );
    }
}

/// Explicit local content for legacy characterization fixtures only. Production
/// never seeds named projectiles or reads disk during queue/materialization.
#[cfg(test)]
pub(in crate::game_logic) fn fixture_projectile_definitions() -> ProjectileDefinitions {
    use std::sync::Arc;
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(
                r#"
Object RangerFlashBangGrenade
 Behavior = DumbProjectileBehavior AuthoredGrenade
 MaxLifespan = 10000
 End
End
Object DragonTankFlameProjectile
 Behavior = MissileAIUpdate AuthoredFlame
 TryToFollowTarget = No
 FuelLifetime = 350
 DetonateOnNoFuel = Yes
 End
End
Object PatriotMissile
 Behavior = MissileAIUpdate AuthoredPatriot
 TryToFollowTarget = Yes
 FuelLifetime = 10000
 DetonateOnNoFuel = No
 IgnitionFX = None
 End
End
Object TomahawkMissile
 Behavior = MissileAIUpdate AuthoredTomahawk
 IgnitionFX = None
 End
End
Object StingerMissile
 Behavior = PhysicsBehavior AuthoredPhys
 Mass = 1
 End
 Behavior = MissileAIUpdate AuthoredStinger
 TryToFollowTarget = Yes
 FuelLifetime = 5000
 InitialVelocity = 200
 IgnitionDelay = 0
 DistanceToTravelBeforeTurning = 5
 IgnitionFX = None
 DistanceToTargetForLock = 100
 End
 Locomotor = SET_NORMAL StingerMissileLocomotor
End
Object GenericTankShell
 Behavior = DumbProjectileBehavior AuthoredShell
 FirstHeight = 10
 SecondHeight = 10
 FirstPercentIndent = 50%
 SecondPercentIndent = 90%
 MaxLifespan = 10000
 End
End
Object TestProjectile
 KindOf = PROJECTILE
 Behavior = DumbProjectileBehavior TestFlight
  MaxLifespan = 1
 End
End
Object FrameSpeedTestProjectile
 KindOf = PROJECTILE
 Behavior = DumbProjectileBehavior FrameSpeedTestFlight
  FirstPercentIndent = 33.333333%
  SecondPercentIndent = 66.666667%
  MaxLifespan = 20000
 End
End
Object StrategyCenterArtilleryShell
 Behavior = PhysicsBehavior AuthoredPhys
 Mass = 1
 End
 Behavior = MissileAIUpdate AuthoredShell
 TryToFollowTarget = No
 FuelLifetime = 4000
 IgnitionDelay = 0
 IgnitionFX = None
 InitialVelocity = 20
 DistanceToTravelBeforeTurning = 40
 DistanceToTargetBeforeDiving = 50
 End
 Locomotor = SET_NORMAL NuclearCannonShellLocomotor
End
"#,
                "explicit-projectile-fixture.ini",
            )
            .unwrap();
        let mut definitions = ProjectileDefinitions::default();
        let gravity = crate::game_logic::physics_rules::default_host_physics_rules().gravity;
        for (name, row) in parser.get_all_definitions() {
            definitions.admit_definition(name, row, gravity).unwrap();
        }
        definitions
    })
}
