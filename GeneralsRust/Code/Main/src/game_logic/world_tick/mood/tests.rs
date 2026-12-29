//! Unit tests for mood policy, common targets, enemy scanning, and weapon/attack admission.
use super::*;

#[test]
fn player_attack_rejects_neutral_without_script_targetable() {
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TgtAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4201), {
        let mut o = Object::new(at, ObjectId(4201), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });
    let mut nt = ThingTemplate::new("CivInfantry");
    nt.add_kind_of(KindOf::Infantry);
    nt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4202), {
        let mut o = Object::new(nt, ObjectId(4202), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::NotPossible,
        "CMD_FROM_PLAYER must reject neutrals without SCRIPT_TARGETABLE"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            false,
        ),
        CanAttackResult::Possible,
        "AI/script attacks ignore SCRIPT_TARGETABLE"
    );
    logic
        .objects
        .get_mut(&ObjectId(4202))
        .unwrap()
        .apply_object_panel_flag("Player Targetable", true);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "leftover_sa objectTargetable must admit player attack on neutrals"
    );
    logic
        .objects
        .get_mut(&ObjectId(4202))
        .unwrap()
        .set_script_targetable(false);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTargetForced,
            true,
        ),
        CanAttackResult::Possible,
        "force attack still ignores SCRIPT_TARGETABLE"
    );
}

#[test]
fn player_attack_allows_non_allied_mine_without_script_targetable() {
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("MineAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4211), {
        let mut o = Object::new(at, ObjectId(4211), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });
    let mut mt = ThingTemplate::new("DemoTrap");
    mt.add_kind_of(KindOf::Mine);
    logic.objects.insert(ObjectId(4212), {
        let mut o = Object::new(mt, ObjectId(4212), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4211),
            ObjectId(4212),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "non-allied mines stay player-targetable without SCRIPT_TARGETABLE"
    );
}

#[test]
fn player_attack_rejects_hidden_garrison_without_script_targetable() {
    use crate::game_logic::{
        BuildingData, BuildingType, ContainModuleKind, ContainModuleMetadata, Player,
    };
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 1;
    let mut gla = Player::new(1, Team::GLA, "GLA", false);
    gla.alliance_team = 2;
    let civ = Player::new(9, Team::Neutral, "Civilian", false);
    logic.add_player(usa);
    logic.add_player(gla);
    logic.add_player(civ);

    let mut at = ThingTemplate::new("HideAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4301), {
        let mut o = Object::new(at, ObjectId(4301), Team::USA);
        o.set_position(Vec3::ZERO);
        o.owner_player_id = Some(0);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });

    let mut bunker = ThingTemplate::new("CivBunkerHide");
    bunker.add_kind_of(KindOf::Structure);
    bunker.add_kind_of(KindOf::Attackable);
    bunker.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        is_enclosing_container: true,
        ..Default::default()
    };
    logic.objects.insert(ObjectId(4302), {
        let mut o = Object::new(bunker, ObjectId(4302), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.original_team = Some(Team::Neutral);
        bd.hide_garrisoned_state = true;
        o.work.building_data = Some(Box::new(bd));
        o.set_team_and_owner(Team::GLA, Some(1), &mut logic.events.ownership_events);
        o
    });

    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::NotPossible,
        "FROM_PLAYER must reject hide-garrison whose apparent controller is the original non-enemy owner"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            false,
        ),
        CanAttackResult::Possible,
        "AI/script attacks ignore apparent-controller hide"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTargetForced,
            true,
        ),
        CanAttackResult::Possible,
        "force attack skips leftover apparent_controller_blocks_player"
    );
    logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .apply_object_panel_flag("Player Targetable", true);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "SCRIPT_TARGETABLE admits player attack on hidden garrison"
    );
    logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .set_script_targetable(false);
    if let Some(bd) = logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .work.building_data
        .as_mut()
    {
        bd.hide_garrisoned_state = false;
    }
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "visible occupant-owned garrison stays player-attackable"
    );
}

mod common_target_parity;
mod get_able_weapon_parity;
mod mood_matrix_cluster;
mod snapshot_parity;
