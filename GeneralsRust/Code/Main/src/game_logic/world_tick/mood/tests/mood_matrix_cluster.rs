use super::*;
use crate::game_logic::mood_action_adjust::{
    ACTION_OK, ACTION_TO_IDLE, AFFECT_RANGE_IGNORE_ALL,
};
use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate};

/// Human/mob mood exemptions:
/// controlling PlayerType and IGNORED_IN_GUI infantry force ACTION_OK.
#[test]
fn ai_update_cluster_mood_matrix_human_and_mob_exemptions() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::USA, "Human", true));

    let mut ai_t = ThingTemplate::new("MoodAiTank");
    ai_t.set_authored_ai_update_interface(Some(true));
    ai_t.add_kind_of(KindOf::Vehicle);
    let ai_id = ObjectId(5101);
    logic.objects.insert(ai_id, {
        let mut o = Object::new(ai_t, ai_id, Team::USA);
        o.owner_player_id = Some(1);
        o.orders.ai_attitude = -2; // Sleep would otherwise force idle on Attack
        o
    });

    let sleep_attack = logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Attack);
    assert_eq!(
        sleep_attack & ACTION_TO_IDLE,
        ACTION_TO_IDLE,
            "AI sleep mood must rewrite Attack to idle"
    );

    // Human controller exemption.
    if let Some(o) = logic.objects.get_mut(&ai_id) {
        o.owner_player_id = Some(2);
    }
    assert_eq!(
        logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Attack),
        ACTION_OK,
            "human controller must keep ACTION_OK regardless of Sleep"
    );

    // Mob infantry exemption (Infantry + IGNORED_IN_GUI) under AI controller.
    let mut mob_t = ThingTemplate::new("MoodMob");
    mob_t.set_authored_ai_update_interface(Some(true));
    mob_t.add_kind_of(KindOf::Infantry);
    mob_t.add_kind_of(KindOf::IgnoredInGui);
    let mob_id = ObjectId(5102);
    logic.objects.insert(mob_id, {
        let mut o = Object::new(mob_t, mob_id, Team::USA);
        o.owner_player_id = Some(1);
        o.orders.ai_attitude = -2;
        o
    });
    assert_eq!(
        logic.get_mood_matrix_action_adjustment(mob_id, MoodMatrixAction::Move),
        ACTION_OK,
            "IGNORED_IN_GUI infantry must skip mood rewrite"
    );

    // No controller → ACTION_OK default.
    if let Some(o) = logic.objects.get_mut(&ai_id) {
        o.owner_player_id = None;
        o.orders.ai_attitude = 2;
    }
    assert_eq!(
        logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Idle),
        ACTION_OK
    );
    let _ = AFFECT_RANGE_IGNORE_ALL; // keep import used if attitude paths change
}
