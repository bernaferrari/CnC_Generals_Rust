//! C++ `HordeUpdate::update` (HordeUpdate.cpp:236-330) for every Object whose
//! template authors a `HordeUpdate` module. Membership parameters
//! (`Count`, `Radius`, `RubOffRadius`, `KindOf`, `AlliesOnly`, `ExactMatch`,
//! `UpdateRate`) and recipients come from that module; no unit name selects
//! a horde member.
use super::super::*;
use crate::game_logic::HordeUpdateRules;
use crate::game_logic::host_battlemaster::{
    HordeScanUnit, distance_2d, distance_from_bounding_sphere_3d,
    horde_bounding_sphere_radius, horde_take_wake,
};

struct HordeMember {
    id: ObjectId,
    team: Team,
    owner: Option<u32>,
    template_name: String,
    kind_of: u128,
    off_map: bool,
    is_infantry: bool,
    rules: HordeUpdateRules,
    scan: HordeScanUnit,
    true_horde_member: bool,
    scan_due: bool,
}

// Make a single snapshot of the positions. A bin spans the largest
// possible interaction, so even a large authored radius visits nine bins.
// An entire group shares the static eligibility checks. Test distance and
// true membership individually, stopping only when the threshold is met.
#[derive(Default)]
struct HordeGrid {
    side: f32,
    bins: game_engine::common::fast_hash::FxHashMap<(i32, i32), Vec<Vec<usize>>>,
}

impl HordeGrid {
    fn cell(&self, unit: &HordeScanUnit) -> (i32, i32) {
        ((unit.x / self.side).floor() as i32, (unit.z / self.side).floor() as i32)
    }

    fn build(members: &[HordeMember]) -> Self {
        let radius = members.iter().map(|m| m.scan.sphere_radius).fold(0., f32::max);
        let reach = members.iter().map(|m| m.rules.min_dist).fold(0., f32::max);
        let mut grid = Self { side: (reach + radius * 2.).max(1.), ..Default::default() };
        let mut groups = game_engine::common::fast_hash::FxHashMap::default();
        for (i, member) in members.iter().enumerate() {
            let cell = grid.cell(&member.scan);
            let key = (
                cell, member.owner, member.team, member.off_map,
                member.kind_of, member.template_name.as_str(),
            );
            let bin = grid.bins.entry(cell).or_default();
            let index = groups.entry(key).or_insert_with(|| {
                bin.push(Vec::new());
                bin.len() - 1
            });
            bin[*index].push(i);
        }
        grid
    }

    fn nearby<'a>(
        &'a self, unit: &HordeScanUnit, mut accepts: impl FnMut(usize) -> bool + 'a,
    ) -> impl Iterator<Item = usize> + 'a {
        let (x, z) = self.cell(unit);
        [(0,0),(-1,0),(1,0),(0,-1),(0,1),(-1,-1),(1,-1),(-1,1),(1,1)]
            .into_iter()
            .filter_map(move |(dx,dz)| self.bins.get(&(x.checked_add(dx)?, z.checked_add(dz)?)))
            .flatten()
            .filter(move |group| accepts(group[0]))
            .flatten()
            .copied()
    }
}

impl GameLogic {
    fn horde_scan(&self, members: &[HordeMember], grid: &HordeGrid, states: &[bool], i: usize) -> (bool, bool) {
        let me = &members[i];
        let mut needed = me.rules.min_count.saturating_sub(1);
        if needed <= 0 { return (true, true); }
        let mut honorary = false;
        // PartitionFilterHordeMember (HordeUpdate.cpp:62–86) precedes
        // counting. A rejected group never consumes a neighbor slot.
        let accepts = |j: usize| {
            let other = &members[j];
            me.off_map == other.off_map
                && (!me.rules.exact_match || me.template_name == other.template_name)
                && generals_sim::stealth_detector::detector_accepts_kindof(
                    other.kind_of, me.rules.kind_of_mask, 0)
                && (!me.rules.allies_only
                    || self.horde_allies_only(me.owner, me.team, other.owner, other.team))
        };
        for j in grid.nearby(&me.scan, accepts) {
            let other = &members[j];
            if i == j || distance_from_bounding_sphere_3d(&me.scan, &other.scan) >= me.rules.min_dist {
                continue;
            }
            needed -= 1;
            if needed == 0 { return (true, true); }
            honorary |= states[j] && distance_2d(me.scan.x, me.scan.z, other.scan.x, other.scan.z)
                <= me.rules.rub_off_radius;
        }
        (honorary, false)
    }

    /// One logic frame of every live authored `HordeUpdate` module.
    pub(crate) fn update_horde_modules(&mut self) {
        let wake_frame = self.timing.frame;
        let members: Vec<HordeMember> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                let rules = object.thing().template.upgrades.horde_update.clone()?;
                if !object.is_alive() {
                    return None;
                }
                // Pure read-only evaluation of the same wake inputs the update
                // loop mutates below; a member's fields only change when that
                // member itself is processed, so this precomputation is exact.
                let (_, scan_due, ..) = horde_take_wake(
                    object.armament.bonuses.horde_wake_initialized,
                    object.is_kind_of(KindOf::Infantry),
                    wake_frame,
                    object.armament.bonuses.last_horde_refresh_frame,
                    object.armament.bonuses.horde_next_wake_frame,
                    rules.update_rate_frames,
                );
                let position = object.get_position();
                let geometry = &(*object.geometry_info());
                Some(HordeMember {
                    id: *id,
                    team: object.team,
                    owner: object.owner_player_id,
                    template_name: object.identity.template_name.clone(),
                    kind_of: object.kind_of_cpp_mask(),
                    off_map: object.status.off_map,
                    is_infantry: object.is_kind_of(KindOf::Infantry),
                    rules,
                    true_horde_member: object.armament.bonuses.horde_true_member && object.armament.bonuses.horde,
                    scan_due,
                    scan: HordeScanUnit {
                        x: position.x,
                        // distCalcProc_BoundaryAndBoundary_3D compares geometry
                        // centers: spheres are centered on the Object position;
                        // boxes/cylinders rise height/2 above it.
                        y: position.y + geometry.center_height(),
                        z: position.z,
                        sphere_radius: horde_bounding_sphere_radius(
                            geometry.authored,
                            geometry.bounding_sphere_radius(),
                            object.display.selection_radius,
                        ),
                        alive: true,
                    },
                })
            })
            .collect();
        if members.is_empty() {
            return;
        }

        // Keep original update order for true vs honorary membership.
        // Sleeping hordes never allocate a grid.
        let grid = members.iter().any(|m| m.scan_due).then(|| HordeGrid::build(&members));
        let mut true_states: Vec<bool> = members.iter().map(|m| m.true_horde_member).collect();

        let draw_icon = self.get_draw_icon_ui();
        let frame = self.timing.frame;
        for (member_index, member) in members.iter().enumerate() {
            let membership = grid.as_ref().filter(|_| member.scan_due)
                .map(|grid| self.horde_scan(&members, grid, &true_states, member_index));
            let morale = self.owner_morale_upgrades(member.owner);
            let (_awake, due, was, now, true_member) = {
                let Some(object) = self.objects.get_mut(&member.id) else {
                    continue;
                };
                let (awake, due, initialized, last, next) = horde_take_wake(
                    object.armament.bonuses.horde_wake_initialized,
                    member.is_infantry,
                    frame,
                    object.armament.bonuses.last_horde_refresh_frame,
                    object.armament.bonuses.horde_next_wake_frame,
                    member.rules.update_rate_frames,
                );
                object.armament.bonuses.horde_wake_initialized = initialized;
                object.armament.bonuses.last_horde_refresh_frame = last;
                object.armament.bonuses.horde_next_wake_frame = next;
                if !awake {
                    continue;
                }
                let was = object.armament.bonuses.horde;
                let mut now = was;
                let mut true_member = object.armament.bonuses.horde_true_member;
                if due {
                    (now, true_member) = membership.expect("wake and scan share the same frame");
                    object.armament.bonuses.horde_true_member = true_member;
                }
                (awake, due, was, now, true_member)
            };
            if due {
                true_states[member_index] = now && true_member;
                // The C++ morale evaluation changes each condition separately.
                // Release the object borrow between changes so each callback sees
                // the receiving world's current bonus tables and containment.
                self.apply_owned_horde_morale(member.id, now, morale);
                if now != was || now {
                    self.refresh_horde_weapon(member.id, now && !was);
                }
            }
            if let Some(object) = self.objects.get_mut(&member.id) {
                object.apply_horde_terrain_decal(was, now, draw_icon);
            }
        }
    }

    pub(crate) fn apply_owned_horde_morale(
        &mut self,
        id: ObjectId,
        horde: bool,
        upgrades: super::tanks_and_upgrades::MoraleUpgrades,
    ) {
        let Some(object) = self.objects.get(&id) else { return };
        let nationalism = super::tanks_and_upgrades::nationalism_bonus_from_upgrade(
            upgrades.nationalism, horde, object.horde_allowed_nationalism(),
        );
        for (index, enabled) in [(0, horde), (1, nationalism)] {
            self.set_owned_morale_condition(id, index, enabled);
        }
        // C++ only touches FANATICISM inside the nationalism branch.
        if nationalism {
            self.set_owned_morale_condition(id, 2, upgrades.fanaticism);
        }
    }

    fn set_owned_morale_condition(&mut self, id: ObjectId, index: u8, enabled: bool) {
        let Some(object) = self.objects.get_mut(&id) else { return };
        let flag = match index {
            0 => &mut object.armament.bonuses.horde,
            1 => &mut object.armament.bonuses.nationalism,
            _ => &mut object.armament.bonuses.fanaticism,
        };
        if *flag == enabled { return; }
        *flag = enabled;
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let rates = self.receiving_weapon_rates_of_fire(object);
        if let Some(object) = self.objects.get_mut(&id) {
            object.on_owned_weapon_bonus_change(
                self.timing.frame,
                &rates,
                &self.timing.logic_random,
            );
        }
    }

    /// Re-derive the residual weapon stats that still bake HORDE /
    /// NATIONALISM into the bound Weapon. Each refresh is keyed on the
    /// authored weapon it owns and is a no-op for other objects.
    pub(crate) fn refresh_horde_weapon(&mut self, id: ObjectId, _granted: bool) {
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let red_guard = object.authors_red_guard_machine_gun();
        let tank_hunter = object.authors_tank_hunter_missile();
        let minigunner = object.authors_minigunner_gun();
        // Rebuilding an authored WeaponSet discards its live reload state.
        if (0..3).any(|slot| object.selected_native_weapon_rule(slot).is_some()) {
            return;
        }
        if red_guard {
            self.refresh_red_guard_weapon(id);
        } else if tank_hunter {
            self.refresh_tank_hunter_weapon(id);
        } else if minigunner {
            self.refresh_minigunner_weapon(id);
        } else {
            self.refresh_battlemaster_weapon(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::game_logic::{GameLogic, ObjectId, Player, Team};
    use glam::Vec3;

    const INFANTRY_HORDE: &str = "Behavior = HordeUpdate HordeTag\nUpdateRate = 1000\nRadius = 30\nKindOf = INFANTRY\nAlliesOnly = Yes\nExactMatch = No\nCount = 5\nAction = HORDE\n";

    fn object_ini(name: &str, kind_of: &str, modules: &str) -> String {
        format!(
            "Object {name}\nKindOf = {kind_of} SELECTABLE\nGeometry = CYLINDER\nGeometryMajorRadius = 1.0\nGeometryHeight = 2.0\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{modules}End\n"
        )
    }

    fn world(objects: &[String]) -> GameLogic {
        let mut world = GameLogic::new();
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-horde.ini".into(),
                    objects.concat(),
                )])
                .unwrap(),
            )
            .unwrap();
        world.add_player(Player::new(0, Team::China, "Owner", true));
        world
    }

    fn spawn(world: &mut GameLogic, name: &str, player: u32, xs: &[f32]) -> Vec<ObjectId> {
        xs.iter()
            .map(|&x| {
                let id = world
                    .create_object_for_player(name, player, Vec3::new(x, 0.0, 0.0))
                    .unwrap();
                // Membership tests below exercise the scan/filter semantics, not
                // the constructor's random first wake. Wake them deterministically;
                // dedicated scheduling tests cover the constructor stagger.
                let object = world.objects.get_mut(&id).unwrap();
                if object.thing().template.upgrades.horde_update.is_some() {
                    object.armament.bonuses.horde_wake_initialized = true;
                    object.armament.bonuses.last_horde_refresh_frame = 0;
                    object.armament.bonuses.horde_next_wake_frame = 0;
                }
                id
            })
            .collect()
    }

    fn in_horde(world: &GameLogic, id: ObjectId) -> bool {
        world.host_object(id).unwrap().armament.bonuses.horde
    }

    #[test]
    fn morale_edges_restart_the_receiving_weapon_without_touching_another_world() {
        use crate::game_logic::Weapon;
        use super::super::tanks_and_upgrades::MoraleUpgrades;
        let modules = format!("{INFANTRY_HORDE}End\n");
        let ini = object_ini("PlainRifleman", "INFANTRY", &modules);
        let mut a = world(&[ini.clone()]);
        let mut b = world(&[ini]);
        let id_a = spawn(&mut a, "PlainRifleman", 0, &[0.0])[0];
        let id_b = spawn(&mut b, "PlainRifleman", 0, &[0.0])[0];
        for (world, id) in [(&mut a, id_a), (&mut b, id_b)] {
            world.objects.get_mut(&id).unwrap().armament.weapon = Some(Weapon {
                reload_time: 10.0,
                last_fire_time: 0.25,
                ..Weapon::default()
            });
            world.timing.frame = 30;
        }
        a.apply_owned_horde_morale(id_a, true, MoraleUpgrades::default());
        assert_eq!(a.objects.get(&id_a).unwrap().armament.weapon.as_ref().unwrap().last_fire_time, 1.0);
        assert_eq!(b.objects.get(&id_b).unwrap().armament.weapon.as_ref().unwrap().last_fire_time, 0.25);
        a.timing.frame = 60;
        a.apply_owned_horde_morale(id_a, false, MoraleUpgrades::default());
        assert_eq!(a.objects.get(&id_a).unwrap().armament.weapon.as_ref().unwrap().last_fire_time, 2.0);
    }

    #[test]
    fn nationalism_removal_preserves_fanaticism_as_in_cpp() {
        use super::super::tanks_and_upgrades::MoraleUpgrades;
        let modules = format!("{INFANTRY_HORDE}End\n");
        let mut world = world(&[object_ini("PlainRifleman", "INFANTRY", &modules)]);
        let id = spawn(&mut world, "PlainRifleman", 0, &[0.0])[0];
        world.apply_owned_horde_morale(id, false, MoraleUpgrades {
            nationalism: true,
            fanaticism: true,
        });
        world.apply_owned_horde_morale(id, false, MoraleUpgrades::default());
        let object = world.objects.get(&id).unwrap();
        assert!(!object.armament.bonuses.nationalism);
        assert!(object.armament.bonuses.fanaticism);
    }

    #[test]
    fn fired_weapon_and_morale_edges_continue_after_encoded_restore() {
        use super::super::tanks_and_upgrades::MoraleUpgrades;
        fn armed_world(ini: &str) -> GameLogic {
            let mut world = GameLogic::new();
            let mut weapon = generals_sim::weapon::WeaponDefinition::new("MoraleTestGun".into());
            weapon.primary_damage = 1.0;
            weapon.attack_range = 100.0;
            weapon.min_delay_between_shots = 30;
            weapon.max_delay_between_shots = 30;
            weapon.projectile_name = "NONE".into();
            world.admit_receiving_weapon_snapshot(vec![("MoraleTestGun".into(), weapon)]).unwrap();
            world.admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-horde-armed.ini".into(), ini.to_owned(),
                )]).unwrap(),
            ).unwrap();
            world.add_player(Player::new(0, Team::China, "Owner", true));
            world.add_player(Player::new(1, Team::USA, "Enemy", false));
            world
        }
        let modules = format!(
            "WeaponSet\nConditions = None\nWeapon = PRIMARY MoraleTestGun\nEnd\nBehavior = AIUpdateInterface AI\nEnd\n{INFANTRY_HORDE}End\n"
        );
        let ini = object_ini("PlainRifleman", "INFANTRY CAN_ATTACK", &modules);
        let mut source = armed_world(&ini);
        let shooter = spawn(&mut source, "PlainRifleman", 0, &[0.0])[0];
        let target = spawn(&mut source, "PlainRifleman", 1, &[20.0])[0];
        source.objects.get_mut(&shooter).unwrap().armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        source.timing.frame = 30;
        assert!(source.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
        source.timing.frame = 35;
        source.apply_owned_horde_morale(shooter, true, MoraleUpgrades {
            nationalism: true,
            fanaticism: true,
        });
        source.apply_owned_horde_morale(shooter, true, MoraleUpgrades::default());
        let builder = crate::save_load::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut restored = armed_world(&ini);
        builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
        let restored_shooter = restored.host_object(shooter).unwrap();
        assert!(restored_shooter.armament.bonuses.horde);
        assert!(!restored_shooter.armament.bonuses.nationalism);
        assert!(restored_shooter.armament.bonuses.fanaticism);
        for game in [&mut source, &mut restored] {
            game.timing.frame = 36;
            assert!(!game.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
            game.timing.frame = 37;
            game.apply_owned_horde_morale(shooter, false, MoraleUpgrades::default());
            game.timing.frame = 38;
            assert!(!game.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
            game.timing.frame = 90;
            assert!(game.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
        }
    }

    #[test]
    fn horde_rate_comes_from_receiving_gamedata_not_weapon_refresh() {
        use super::super::tanks_and_upgrades::MoraleUpgrades;
        fn session(with_bonus: bool) -> (GameLogic, ObjectId, ObjectId) {
            let mut game = GameLogic::new();
            if with_bonus {
                game.admit_combat_bonus_ini_sources([
                    "GameData\nWeaponBonus = HORDE RATE_OF_FIRE 150%\nEnd\n",
                ]).unwrap();
            }
            let mut weapon = generals_sim::weapon::WeaponDefinition::new("RedguardMachineGun".into());
            weapon.primary_damage = 1.0;
            weapon.attack_range = 100.0;
            weapon.min_delay_between_shots = 30;
            weapon.max_delay_between_shots = 30;
            weapon.projectile_name = "NONE".into();
            game.admit_receiving_weapon_snapshot(vec![("RedguardMachineGun".into(), weapon)]).unwrap();
            let modules = format!(
                "WeaponSet\nConditions = None\nWeapon = PRIMARY RedguardMachineGun\nEnd\nBehavior = AIUpdateInterface AI\nEnd\n{INFANTRY_HORDE}End\n"
            );
            let ini = object_ini("FiringProbe", "INFANTRY CAN_ATTACK", &modules);
            game.admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "horde-rof.ini".into(), ini,
                )]).unwrap(),
            ).unwrap();
            game.add_player(Player::new(0, Team::China, "Owner", true));
            game.add_player(Player::new(1, Team::USA, "Enemy", false));
            let shooter = spawn(&mut game, "FiringProbe", 0, &[0.0])[0];
            let target = spawn(&mut game, "FiringProbe", 1, &[20.0])[0];
            (game, shooter, target)
        }
        let (mut authored, a, a_target) = session(true);
        let (mut empty, b, b_target) = session(false);
        for (world, shooter, target) in [(&mut authored, a, a_target), (&mut empty, b, b_target)] {
            world.timing.frame = 15;
            assert!(world.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
            world.timing.frame = 35;
            world.apply_owned_horde_morale(shooter, true, MoraleUpgrades::default());
            world.refresh_red_guard_weapon(shooter);
        }
        // Restart at the receiving callback frame, not the previous shot:
        // floor(30 / 1.5) = 20 frames. Frame 55 must not slip to 56
        // when its deadline cannot be represented exactly in seconds.
        assert_eq!(authored.objects[&a].armament.weapon.as_ref().unwrap().next_fire_frame, 55);
        assert_eq!(empty.objects[&b].armament.weapon.as_ref().unwrap().next_fire_frame, 65);
        authored.timing.frame = 54;
        empty.timing.frame = 54;
        assert!(!authored.fire_owned_passive_weapon(a, a_target, 0, Vec3::ZERO));
        assert!(!empty.fire_owned_passive_weapon(b, b_target, 0, Vec3::ZERO));
        authored.timing.frame = 55;
        empty.timing.frame = 55;
        assert!(authored.fire_owned_passive_weapon(a, a_target, 0, Vec3::ZERO));
        assert!(!empty.fire_owned_passive_weapon(b, b_target, 0, Vec3::ZERO));
        empty.timing.frame = 65;
        assert!(empty.fire_owned_passive_weapon(b, b_target, 0, Vec3::ZERO));
    }

    /// HordeUpdate.cpp:268-283: an object short of `Count` joins as an
    /// honorary member within the authored `RubOffRadius` (retail infantry
    /// author 60, not the module default 20) of a true member it scanned.
    #[test]
    fn rub_off_radius_comes_from_the_authored_module() {
        for (rub_off, expected) in [("60", true), ("20", false)] {
            let modules = format!("{INFANTRY_HORDE}RubOffRadius = {rub_off}\nEnd\n");
            let mut world = world(&[object_ini("PlainRifleman", "INFANTRY", &modules)]);
            let core = spawn(&mut world, "PlainRifleman", 0, &[0.0, 5.0, 10.0, 15.0, 20.0]);
            let straggler = spawn(&mut world, "PlainRifleman", 0, &[45.0])[0];
            // Reverse-linked object order means the later-spawned straggler
            // scans before the core has become true on frame zero. At the next
            // infantry wake the core's persisted true-member state is visible.
            world.update_horde_modules();
            assert!(core.iter().all(|&id| in_horde(&world, id)));
            world.timing.frame = 30;
            world.update_horde_modules();
            assert_eq!(in_horde(&world, straggler), expected, "RubOffRadius {rub_off}");
        }
    }

    /// `Radius` / `Count` are the module's: five units 40 apart horde only
    /// when the authored scan radius reaches them.
    #[test]
    fn radius_and_count_come_from_the_authored_module() {
        for (radius, count, expected) in [("30", "5", false), ("200", "5", true), ("200", "6", false)] {
            let modules = format!(
                "Behavior = HordeUpdate HordeTag\nRadius = {radius}\nCount = {count}\nKindOf = INFANTRY\nEnd\n"
            );
            let mut world = world(&[object_ini("PlainRifleman", "INFANTRY", &modules)]);
            let ids = spawn(&mut world, "PlainRifleman", 0, &[0.0, 40.0, 80.0, 120.0, 160.0]);
            world.update_horde_modules();
            assert!(
                ids.iter().all(|&id| in_horde(&world, id) == expected),
                "Radius {radius} Count {count}"
            );
        }
    }

    /// Recipients and neighbours are objects authoring HordeUpdate
    /// (`getHUI`), never a template name: a retail-named template without
    /// the module neither hordes nor counts.
    #[test]
    fn only_objects_authoring_horde_update_participate() {
        let modules = format!("{INFANTRY_HORDE}End\n");
        let mut world = world(&[
            object_ini("PlainRifleman", "INFANTRY", &modules),
            object_ini("ChinaInfantryRedguard", "INFANTRY", ""),
        ]);
        let authored = spawn(&mut world, "PlainRifleman", 0, &[0.0, 5.0, 10.0]);
        let named = spawn(&mut world, "ChinaInfantryRedguard", 0, &[2.0, 7.0, 12.0]);
        world.update_horde_modules();
        assert!(authored.iter().all(|&id| !in_horde(&world, id)));
        assert!(named.iter().all(|&id| !in_horde(&world, id)));

        let mut world2 = self::world(&[object_ini("PlainRifleman", "INFANTRY", &modules)]);
        let five = spawn(&mut world2, "PlainRifleman", 0, &[0.0, 5.0, 10.0, 2.0, 7.0]);
        world2.update_horde_modules();
        assert!(five.iter().all(|&id| in_horde(&world2, id)));
    }

    /// PartitionFilterHordeMember: `ExactMatch` requires the same template
    /// and `KindOf` must match the other object.
    #[test]
    fn exact_match_and_kind_of_filter_neighbours() {
        let vehicle = "Behavior = HordeUpdate HordeTag\nRadius = 75\nKindOf = VEHICLE\nExactMatch = Yes\nCount = 5\nRubOffRadius = 150\nEnd\n";
        let infantry = format!("{INFANTRY_HORDE}End\n");
        let mut world = world(&[
            object_ini("PlainTankA", "VEHICLE", vehicle),
            object_ini("PlainTankB", "VEHICLE", vehicle),
            object_ini("PlainRifleman", "INFANTRY", &infantry),
        ]);
        let a = spawn(&mut world, "PlainTankA", 0, &[0.0, 10.0, 20.0]);
        let b = spawn(&mut world, "PlainTankB", 0, &[5.0, 15.0]);
        let riflemen = spawn(&mut world, "PlainRifleman", 0, &[1.0, 6.0, 11.0]);
        world.update_horde_modules();
        assert!(a.iter().chain(&b).all(|&id| !in_horde(&world, id)));
        // Riflemen do not count vehicles toward their INFANTRY horde.
        assert!(riflemen.iter().all(|&id| !in_horde(&world, id)));

        let more = spawn(&mut world, "PlainTankA", 0, &[30.0, 40.0]);
        world.timing.frame = 31;
        world.update_horde_modules();
        assert!(a.iter().chain(&more).all(|&id| in_horde(&world, id)));
        assert!(b.iter().all(|&id| !in_horde(&world, id)));
    }

    /// C++ HordeUpdate.cpp:77-79 AlliesOnly uses getRelationship == ALLIES:
    /// a same-faction enemy blob is not one horde.
    #[test]
    fn allies_only_excludes_same_faction_enemies() {
        let modules = format!("{INFANTRY_HORDE}End\n");
        let mut world = world(&[object_ini("PlainRifleman", "INFANTRY", &modules)]);
        let mut a = Player::new(1, Team::China, "ChinaA", true);
        a.alliance_team = 0;
        let mut b = Player::new(2, Team::China, "ChinaB", false);
        b.alliance_team = 1;
        world.add_player(a);
        world.add_player(b);
        let a_ids = spawn(&mut world, "PlainRifleman", 1, &[0.0, 8.0, 16.0]);
        let b_ids = spawn(&mut world, "PlainRifleman", 2, &[4.0, 12.0, 20.0]);
        world.update_horde_modules();
        assert!(a_ids.iter().chain(&b_ids).all(|&id| !in_horde(&world, id)));

        let a_more = spawn(&mut world, "PlainRifleman", 1, &[24.0, 2.0]);
        world.timing.frame = 30;
        world.update_horde_modules();
        assert!(in_horde(&world, a_ids[0]));
        assert!(a_more.iter().all(|&id| in_horde(&world, id)));
        assert!(!in_horde(&world, b_ids[0]));
    }
    /// HordeUpdate ctor random-sleeps the first wake by 1..UpdateRate frames
    /// instead of scanning every horde object in lockstep on the spawn frame.
    #[test]
    fn constructor_stagger_delays_the_first_scan() {
        let modules = "Behavior = HordeUpdate HordeTag
UpdateRate = 1000
Radius = 30
Count = 2
KindOf = INFANTRY
End
";
        let ini = object_ini("PlainRifleman", "INFANTRY", modules);
        let mut world = world(&[ini]);
        let a = world.create_object_for_player("PlainRifleman", 0, Vec3::new(0.0, 0.0, 0.0)).unwrap();
        let b = world.create_object_for_player("PlainRifleman", 0, Vec3::new(10.0, 0.0, 0.0)).unwrap();
        for id in [a, b] {
            let object = world.objects.get(&id).unwrap();
            assert!(!object.armament.bonuses.horde_wake_initialized);
            assert!((1..=30).contains(&object.armament.bonuses.horde_next_wake_frame));
        }
        world.update_horde_modules();
        assert!(!in_horde(&world, a));
        assert!(!in_horde(&world, b));
        world.timing.frame = 30;
        world.update_horde_modules();
        assert!(in_horde(&world, a));
        assert!(in_horde(&world, b));
    }

    /// PartitionManager strict squared-distance iteration: edge distance exactly
    /// equal to Radius is outside; just inside Radius counts.
    #[test]
    fn radius_boundary_is_strictly_outside() {
        for (separation, expected) in [(32.0, false), (31.9, true)] {
            let modules = "Behavior = HordeUpdate HordeTag
Radius = 30
Count = 2
KindOf = INFANTRY
End
";
            let ini = object_ini("PlainRifleman", "INFANTRY", modules);
            let mut world = world(&[ini]);
            let ids = spawn(&mut world, "PlainRifleman", 0, &[0.0, separation]);
            world.update_horde_modules();
            assert_eq!(in_horde(&world, ids[0]), expected, "separation {separation}");
            assert_eq!(in_horde(&world, ids[1]), expected, "separation {separation}");
        }
    }

    /// Infantry UPDATE_SLEEP(UpdateRate): scattering is not observed until the
    /// object's next wake, then membership is removed on that scan.
    #[test]
    fn infantry_rescans_only_at_update_rate_wake() {
        let modules = "Behavior = HordeUpdate HordeTag
UpdateRate = 1000
Radius = 30
Count = 2
KindOf = INFANTRY
End
";
        let ini = object_ini("PlainRifleman", "INFANTRY", modules);
        let mut world = world(&[ini]);
        let ids = spawn(&mut world, "PlainRifleman", 0, &[0.0, 10.0]);
        world.timing.frame = 10;
        for &id in &ids {
            let object = world.objects.get_mut(&id).unwrap();
            object.armament.bonuses.horde_next_wake_frame = 10;
        }
        world.update_horde_modules();
        assert!(ids.iter().all(|&id| in_horde(&world, id)));
        let frame = world.timing.frame;
        let (object, partition) = world.host_object_and_partition_mut(ids[1]).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(200.0, 0.0, 0.0),
            frame,
            &mut Default::default(),
            partition,
        );
        world.timing.frame = 39;
        world.update_horde_modules();
        assert!(ids.iter().all(|&id| in_horde(&world, id)), "still asleep before frame 40");
        world.timing.frame = 40;
        world.update_horde_modules();
        assert!(ids.iter().all(|&id| !in_horde(&world, id)));
    }

    /// Vehicles rescan only when frame > last + UpdateRate. At exact equality
    /// they keep the prior membership; the next frame observes the scatter.
    #[test]
    fn vehicle_membership_gate_is_strictly_after_update_rate() {
        let modules = "Behavior = HordeUpdate HordeTag
UpdateRate = 1000
Radius = 30
Count = 2
KindOf = VEHICLE
End
";
        let ini = object_ini("PlainTank", "VEHICLE", modules);
        let mut world = world(&[ini]);
        let ids = spawn(&mut world, "PlainTank", 0, &[0.0, 10.0]);
        world.timing.frame = 41;
        world.update_horde_modules();
        assert!(ids.iter().all(|&id| in_horde(&world, id)));
        let frame = world.timing.frame;
        let (object, partition) = world.host_object_and_partition_mut(ids[1]).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(200.0, 0.0, 0.0),
            frame,
            &mut Default::default(),
            partition,
        );
        world.timing.frame = 71;
        world.update_horde_modules();
        assert!(ids.iter().all(|&id| in_horde(&world, id)), "frame == last + rate is not due");
        world.timing.frame = 72;
        world.update_horde_modules();
        assert!(ids.iter().all(|&id| !in_horde(&world, id)));
    }

    /// C++ rub-off reads each neighbour's current HordeUpdateInterface state
    /// when that module runs; it is not a synchronized two-generation blob scan.
    /// This pins sensitivity to the host pass order. Exact retail tie ordering
    /// inside the sleepy-update heap is a scheduler boundary documented in the
    /// slice audit.
    #[test]
    fn rub_off_propagation_follows_object_update_order() {
        let modules = "Behavior = HordeUpdate HordeTag
Radius = 20
Count = 3
RubOffRadius = 30
KindOf = INFANTRY
End
";
        let ini = object_ini("PlainRifleman", "INFANTRY", modules);

        // The host roster prepends new Objects, so the latest spawn updates
        // first in this pass. Spawn the recipient last to make it scan before
        // its source becomes true.
        let mut recipient_first = world(&[ini.clone()]);
        let s1 = spawn(&mut recipient_first, "PlainRifleman", 0, &[0.0])[0];
        let n1 = spawn(&mut recipient_first, "PlainRifleman", 0, &[10.0])[0];
        let r1 = spawn(&mut recipient_first, "PlainRifleman", 0, &[-15.0])[0];
        recipient_first.update_horde_modules();
        assert!(!in_horde(&recipient_first, r1), "recipient scanned before its source became true");
        assert!(in_horde(&recipient_first, s1));
        assert!(!in_horde(&recipient_first, n1), "the middle object also scanned before that source");

        // Spawn the source last so it updates first and is freshly true when
        // the recipient scans later in the same frame.
        let mut source_first = world(&[ini]);
        let r2 = spawn(&mut source_first, "PlainRifleman", 0, &[-15.0])[0];
        let n2 = spawn(&mut source_first, "PlainRifleman", 0, &[10.0])[0];
        let s2 = spawn(&mut source_first, "PlainRifleman", 0, &[0.0])[0];
        source_first.update_horde_modules();
        assert!(in_horde(&source_first, s2));
        assert!(in_horde(&source_first, r2), "recipient scanned after its freshly true source");
        assert!(in_horde(&source_first, n2));
    }

    /// Death removes the dead object from subsequent scans, so the survivor's
    /// bonus is removed at its next infantry wake.
    #[test]
    fn dense_battle_keeps_a_five_man_squad_among_ineligible_neighbors() {
        use generals_sim::world_rules::MotionRules;
        for mode in [MotionRules::Classic, MotionRules::Enhanced] {
            let modules = format!("{INFANTRY_HORDE}End\n");
            let mut world = world(&[
                object_ini("Rifle", "INFANTRY", &modules),
                object_ini("Tank", "VEHICLE", &modules),
            ]);
            world.rules.motion_rules = mode;
            let squad = spawn(&mut world, "Rifle", 0, &[0., 1., 2., 3., 4.]);
            spawn(&mut world, "Tank", 0, &[6.; 192]);
            world.update_horde_modules();
            for id in squad {
                assert!(world.objects[&id].armament.bonuses.horde_true_member, "lost member {id:?} in {mode:?}");
                assert!(in_horde(&world, id));
            }
        }
    }

    #[test]
    fn horde_bonus_disappears_when_a_member_dies() {
        let modules = "Behavior = HordeUpdate HordeTag
UpdateRate = 1000
Radius = 30
Count = 2
KindOf = INFANTRY
End
";
        let ini = object_ini("PlainRifleman", "INFANTRY", modules);
        let mut world = world(&[ini]);
        let ids = spawn(&mut world, "PlainRifleman", 0, &[0.0, 10.0]);
        world.timing.frame = 10;
        for &id in &ids {
            world.objects.get_mut(&id).unwrap().armament.bonuses.horde_next_wake_frame = 10;
        }
        world.update_horde_modules();
        assert!(ids.iter().all(|&id| in_horde(&world, id)));
        world.objects.get_mut(&ids[1]).unwrap().active_body_ledger.health.current = 0.0;
        world.timing.frame = 40;
        world.update_horde_modules();
        assert!(!in_horde(&world, ids[0]));
    }

}

#[test]
fn horde_grid_rejects_ineligible_groups_once_and_crosses_cell_boundaries() {
    let mut grid = HordeGrid { side: 100., ..Default::default() };
    grid.bins.insert((0, 0), vec![(0..2000).collect(), vec![2001]]);
    grid.bins.insert((-1, -1), vec![vec![2000]]);
    grid.bins.insert((0, 2), vec![vec![2002]]);
    let unit = HordeScanUnit::xz(0., 0., true);
    let mut checks = 0;
    let indices = grid.nearby(&unit, |first| {
        checks += 1;
        first >= 2000
    }).collect::<Vec<_>>();
    assert_eq!(indices, [2001, 2000]);
    assert_eq!(checks, 3);
}
