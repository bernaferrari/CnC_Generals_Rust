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

/// C++ VictoryConditions::isLocalAlliedDefeat / hasBeenDefeated:
/// single remaining alliance and the local player did not win.
fn is_local_allied_defeat_like_cpp(
    local: &Player,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) -> bool {
    let victory = session_port
        .map(|port| port.is_local_allied_victory())
        .unwrap_or_else(TheVictoryConditions::is_local_allied_victory);
    if victory {
        return false;
    }
    if local.is_player_observer() {
        return leftover_single_alliance_remaining(local);
    }
    leftover_single_alliance_remaining(local) && !leftover_has_achieved_victory(local)
}

fn leftover_player_individually_alive(player: &Player) -> bool {
    !player.is_player_observer()
        && player.get_player_type() != PlayerType::Neutral
        && player.has_any_objects()
}

fn leftover_players_are_allies(a: &Player, b: &Player) -> bool {
    if a.get_player_index() == b.get_player_index() {
        return true;
    }
    // C++ VictoryConditions.cpp:44-49: alliance requires mutual ALLIES in both directions.
    let (Some(team_a), Some(team_b)) = (a.get_default_team(), b.get_default_team()) else {
        return false;
    };
    let (Ok(team_a), Ok(team_b)) = (team_a.read(), team_b.read()) else {
        return false;
    };
    b.get_relationship_with_team(&team_a)
        == game_engine::common::game_common::Relationship::Allies
        && a.get_relationship_with_team(&team_b)
            == game_engine::common::game_common::Relationship::Allies
}

fn leftover_has_achieved_victory(local: &Player) -> bool {
    let __arc_bind = ThePlayerList();

    let Ok(list) = __arc_bind.read() else {
        return false;
    };
    for player_arc in list.iter() {
        let Ok(player) = player_arc.read() else {
            continue;
        };
        if leftover_player_individually_alive(&player)
            && leftover_players_are_allies(local, &player)
        {
            return true;
        }
    }
    false
}

fn leftover_single_alliance_remaining(local: &Player) -> bool {
    let __arc_bind = ThePlayerList();

    let Ok(list) = __arc_bind.read() else {
        return false;
    };
    let mut saw_local_alliance = false;
    let mut saw_other_alliance = false;
    for player_arc in list.iter() {
        let Ok(player) = player_arc.read() else {
            continue;
        };
        if !leftover_player_individually_alive(&player) {
            continue;
        }
        if leftover_players_are_allies(local, &player) {
            saw_local_alliance = true;
        } else {
            saw_other_alliance = true;
        }
    }
    saw_local_alliance != saw_other_alliance
}

trait SkirmishScoreMetrics {
    fn get_total_objects_built(&self, template_name: &str) -> i32;
    fn get_total_units_built_filtered(
        &self,
        required: &KindOfMaskType,
        excluded: &KindOfMaskType,
    ) -> i32;
}

impl SkirmishScoreMetrics for game_engine::common::rts::score_keeper::ScoreKeeper {
    fn get_total_objects_built(&self, template_name: &str) -> i32 {
        self.get_total_objects_built(template_name)
    }
    fn get_total_units_built_filtered(
        &self,
        required: &KindOfMaskType,
        excluded: &KindOfMaskType,
    ) -> i32 {
        self.get_total_units_built_filtered(required, excluded)
    }
}

impl SkirmishScoreMetrics for gamelogic::player::ScoreKeeper {
    fn get_total_objects_built(&self, template_name: &str) -> i32 {
        self.get_total_objects_built(template_name)
    }
    fn get_total_units_built_filtered(
        &self,
        required: &KindOfMaskType,
        excluded: &KindOfMaskType,
    ) -> i32 {
        self.get_total_units_built_filtered(required, excluded)
    }
}

fn update_skirmish_battle_honors<S: SkirmishScoreMetrics>(
    stats: &mut SkirmishBattleHonors,
    side: &str,
    score: &S,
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

    // C++ TheGameLogic->getFrame() is the live end frame. Leftover crate
    // clock stays 0; Eva already publishes the host logic frame.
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

/// C++ ScoreScreen.cpp:2163-2164 — ALLIES vs ENEMIES only. Neutral omitted.
fn include_in_campaign_side_row(
    is_friend: bool,
    relationship: game_engine::common::game_common::Relationship,
) -> bool {
    match relationship {
        game_engine::common::game_common::Relationship::Allies => is_friend,
        game_engine::common::game_common::Relationship::Enemies => !is_friend,
        game_engine::common::game_common::Relationship::Neutral => false,
    }
}
