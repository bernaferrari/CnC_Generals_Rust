//! Battle honors, medals and win streaks a finished skirmish adds to the
//! player's record.

use super::{ScoreScreenPlayerSnapshot, ScoreScreenSkirmishOutcome};
use crate::gui::skirmish_setup::{LobbySlot, SkirmishLobby, SlotState};
use game_engine::System::CHALLENGE_MAX_SLOTS;
use game_engine::common::rts::score_keeper::{KindOf, KindOfMaskType, ScoreKeeper};
use game_engine::common::skirmish_battle_honors::{
    BATTLE_HONOR_AIR_WING, BATTLE_HONOR_APOCALYPSE, BATTLE_HONOR_BATTLE_TANK, BATTLE_HONOR_BLITZ5,
    BATTLE_HONOR_BLITZ10, BATTLE_HONOR_CAMPAIGN_CHINA, BATTLE_HONOR_CAMPAIGN_GLA,
    BATTLE_HONOR_CAMPAIGN_USA, BATTLE_HONOR_CHALLENGE_MODE, BATTLE_HONOR_LOYALTY_CHINA,
    BATTLE_HONOR_LOYALTY_GLA, BATTLE_HONOR_LOYALTY_USA, BATTLE_HONOR_STREAK, BH_CHALLENGE_MASK_1,
    BH_CHALLENGE_MASK_2, BH_CHALLENGE_MASK_3, BH_CHALLENGE_MASK_4, BH_CHALLENGE_MASK_5,
    BH_CHALLENGE_MASK_6, BH_CHALLENGE_MASK_7, SkirmishBattleHonors,
};

pub(super) fn record_skirmish_result(
    game: &SkirmishLobby,
    player: &ScoreScreenPlayerSnapshot,
    outcome: &ScoreScreenSkirmishOutcome,
    score: &ScoreKeeper,
    end_frame: u32,
) {
    if should_skip_skirmish_honor_persist(
        outcome.sandbox,
        outcome.allied_defeat,
        outcome.allied_victory,
        outcome.local_player_active,
    ) {
        return;
    }
    let mut stats = SkirmishBattleHonors::new();
    if outcome.allied_victory {
        stats.set_wins(stats.get_wins() + 1);
        stats.set_win_streak(stats.get_win_streak() + 1);
        let best = stats.get_best_win_streak().max(stats.get_win_streak());
        stats.set_best_win_streak(best);
        update_skirmish_battle_honors(&mut stats, &player.side, score, end_frame, game);
        let mut challenge_medals = stats.get_challenge_medals();
        update_challenge_medals(&mut challenge_medals, game);
        stats.set_challenge_medals(challenge_medals);
    } else {
        stats.set_losses(stats.get_losses() + 1);
        stats.set_win_streak(0);
    }
    let last_general = stats.get_last_general();
    stats.set_last_general(player.side.clone());
    if last_general == stats.get_last_general() {
        stats.set_num_games_loyal(stats.get_num_games_loyal() + 1);
    } else {
        stats.set_num_games_loyal(0);
    }
    let _ = stats.write();
}

const LOGICFRAMES_PER_SECOND: u32 = 30;

// C++ ScoreScreen.cpp:1949-1960: Apocalypse battle honor counts only the 4
// non-Boss variants per superweapon (Boss variants appear only in the icon
// lookup at ScoreScreen.cpp:1105-1149).
const SUPERWEAPON_TEMPLATES_SCUD: &[&str] = &[
    "GLAScudStorm",
    "Chem_GLAScudStorm",
    "Slth_GLAScudStorm",
    "Demo_GLAScudStorm",
];
const SUPERWEAPON_TEMPLATES_PPC: &[&str] = &[
    "AmericaParticleCannonUplink",
    "AirF_AmericaParticleCannonUplink",
    "Lazr_AmericaParticleCannonUplink",
    "SupW_AmericaParticleCannonUplink",
];
const SUPERWEAPON_TEMPLATES_NUKE: &[&str] = &[
    "ChinaNuclearMissileLauncher",
    "Infa_ChinaNuclearMissileLauncher",
    "Nuke_ChinaNuclearMissileLauncher",
    "Tank_ChinaNuclearMissileLauncher",
];

fn is_slot_local_ally(game: &SkirmishLobby, slot: &LobbySlot) -> bool {
    let local_num = game.get_local_slot_num();
    let Some(local_slot) = game.get_slot(local_num.max(0) as usize) else {
        return true;
    };
    if std::ptr::eq(slot, local_slot) {
        return true;
    }
    if slot.get_team_number() < 0 {
        return false;
    }
    slot.get_team_number() == local_slot.get_team_number()
}

/// C++ ScoreScreen.cpp:1568-1576 persist skip.
fn should_skip_skirmish_honor_persist(
    sandbox: bool,
    allied_defeat: bool,
    allied_victory: bool,
    player_active: bool,
) -> bool {
    if sandbox || !(allied_defeat || allied_victory) {
        player_active
    } else {
        false
    }
}

fn update_skirmish_battle_honors(
    stats: &mut SkirmishBattleHonors,
    side: &str,
    score: &ScoreKeeper,
    end_frame: u32,
    game: &SkirmishLobby,
) {
    if stats.get_win_streak() >= 5 {
        stats.set_honors(BATTLE_HONOR_STREAK as i32);
    }
    for name in SUPERWEAPON_TEMPLATES_SCUD {
        if score.get_total_objects_built(name) > 0 {
            stats.set_built_scud();
        }
    }
    for name in SUPERWEAPON_TEMPLATES_PPC {
        if score.get_total_objects_built(name) > 0 {
            stats.set_built_particle_cannon();
        }
    }
    for name in SUPERWEAPON_TEMPLATES_NUKE {
        if score.get_total_objects_built(name) > 0 {
            stats.set_built_nuke();
        }
    }
    if stats.built_nuke() && stats.built_particle_cannon() && stats.built_scud() {
        stats.set_honors(BATTLE_HONOR_APOCALYPSE as i32);
    }

    let mut vehicle_mask = KindOfMaskType::new();
    vehicle_mask.set(KindOf::Vehicle);
    let mut aircraft_invalid = KindOfMaskType::new();
    aircraft_invalid.set(KindOf::Aircraft);
    if score.get_total_units_built_filtered(&vehicle_mask, &aircraft_invalid) >= 50 {
        stats.set_honors(BATTLE_HONOR_BATTLE_TANK as i32);
    }
    let mut aircraft_mask = KindOfMaskType::new();
    aircraft_mask.set(KindOf::Aircraft);
    let none_mask = KindOfMaskType::new();
    if score.get_total_units_built_filtered(&aircraft_mask, &none_mask) >= 20 {
        stats.set_honors(BATTLE_HONOR_AIR_WING as i32);
    }

    let minutes = end_frame / LOGICFRAMES_PER_SECOND / 60;
    if minutes < 5 {
        stats.set_honors(BATTLE_HONOR_BLITZ5 as i32);
    }
    if minutes < 10 {
        stats.set_honors(BATTLE_HONOR_BLITZ10 as i32);
    }

    if stats.get_num_games_loyal() >= 20 {
        if side == "America" {
            stats.set_honors(BATTLE_HONOR_LOYALTY_USA as i32);
        } else if side == "China" {
            stats.set_honors(BATTLE_HONOR_LOYALTY_CHINA as i32);
        } else if side == "GLA" {
            stats.set_honors(BATTLE_HONOR_LOYALTY_GLA as i32);
        }
    }

    let mut num_easy = 0;
    let mut num_medium = 0;
    let mut num_brutal = 0;
    for i in 0..CHALLENGE_MAX_SLOTS {
        let Some(slot) = game.get_slot(i) else {
            continue;
        };
        if slot.is_ai() && !is_slot_local_ally(game, slot) {
            match slot.get_state() {
                SlotState::EasyAI => num_easy += 1,
                SlotState::MedAI => num_medium += 1,
                SlotState::BrutalAI => num_brutal += 1,
                _ => {}
            }
        }
    }
    if num_easy > 0 || num_medium > 0 || num_brutal > 0 {
        let map = game.get_map().to_string();
        if num_easy > 0 {
            let old = stats.get_endurance_medal(&map, SlotState::EasyAI as i32);
            stats.set_endurance_medal(
                &map,
                SlotState::EasyAI as i32,
                old.max(num_easy + num_medium + num_brutal),
            );
        }
        if num_medium > 0 {
            let old = stats.get_endurance_medal(&map, SlotState::MedAI as i32);
            stats.set_endurance_medal(
                &map,
                SlotState::MedAI as i32,
                old.max(num_medium + num_brutal),
            );
        }
        if num_brutal > 0 {
            let old = stats.get_endurance_medal(&map, SlotState::BrutalAI as i32);
            stats.set_endurance_medal(&map, SlotState::BrutalAI as i32, old.max(num_brutal));
        }
    }
}

fn update_challenge_medals(medals: &mut i32, game: &SkirmishLobby) {
    if !game.is_skirmish() {
        return;
    }
    let mut num_ais = 0;
    let mut num_brutals = 0;
    for i in 0..CHALLENGE_MAX_SLOTS {
        let Some(slot) = game.get_slot(i) else {
            continue;
        };
        if slot.is_ai() && !is_slot_local_ally(game, slot) {
            num_ais += 1;
            if slot.get_state() == SlotState::BrutalAI {
                num_brutals += 1;
            }
        } else if slot.is_ai() {
            return;
        }
    }
    if num_ais == 0 {
        return;
    }
    *medals |= match num_brutals {
        1 => BH_CHALLENGE_MASK_1,
        2 => BH_CHALLENGE_MASK_2,
        3 => BH_CHALLENGE_MASK_3,
        4 => BH_CHALLENGE_MASK_4,
        5 => BH_CHALLENGE_MASK_5,
        6 => BH_CHALLENGE_MASK_6,
        7 => BH_CHALLENGE_MASK_7,
        _ => 0,
    } as i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honor_persist_skip_matches_cpp_sandbox_and_defeat() {
        for (sandbox, defeat, victory, active, skip) in [
            (true, false, true, true, true),
            (false, false, false, true, true),
            // Finished allied defeat while still watching the AI records a loss.
            (false, true, false, true, false),
            // A dead local player always records.
            (true, false, false, false, false),
            (false, false, true, true, false),
        ] {
            assert_eq!(
                should_skip_skirmish_honor_persist(sandbox, defeat, victory, active),
                skip
            );
        }
    }

    #[test]
    fn boss_superweapons_are_excluded_from_apocalypse_honor_lists() {
        // C++ ScoreScreen.cpp:1949-1960 counts only the 4 non-Boss templates.
        for list in
            [SUPERWEAPON_TEMPLATES_SCUD, SUPERWEAPON_TEMPLATES_PPC, SUPERWEAPON_TEMPLATES_NUKE]
        {
            assert_eq!(list.len(), 4);
            assert!(list.iter().all(|name| !name.starts_with("Boss_")));
        }
    }
}
