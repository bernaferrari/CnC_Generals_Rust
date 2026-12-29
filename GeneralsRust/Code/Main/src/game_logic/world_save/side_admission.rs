//! Canonical host owners of retained map civilians. C++ PlayerList::init/newGame.
use super::*;

impl GameLogic {
    /// Allocate a host identity without conflating it with the C++ PlayerList ordinal.
    pub(in super::super) fn next_side_player_id(&self) -> u32 {
        let mut id = self
            .roster.players
            .keys()
            .copied()
            .max()
            .map_or(0, |id| id.wrapping_add(1));
        while self.roster.players.contains_key(&id) {
            id = id.wrapping_add(1);
        }
        id
    }

    pub(in super::super) fn admit_retained_map_civilians(&mut self, rows: &[Dict], general_name: Option<&str>) {
        for dict in rows {
            let name = dict.get_ascii_string(key_player_name());
            if name.is_empty() {
                self.admit_reserved_neutral(general_name);
            } else if dict.get_ascii_string(key_player_faction()) == "FactionCivilian" {
                self.admit_authored_civilian(dict, &name, general_name);
            }
        }
    }

    fn admit_reserved_neutral(&mut self, general_name: Option<&str>) -> u32 {
        let id = self
            .roster.players
            .iter()
            .filter_map(|(&id, p)| p.is_reserved_neutral().then_some(id))
            .min()
            .unwrap_or_else(|| self.next_side_player_id());
        // PlayerList keeps m_local as a pointer to the selected slot while
        // Player::init(NULL) reinitializes it in place. Carry that identity
        // across this host value replacement.
        // Player.cpp444–469 init(NULL): no template or authored side overrides.
        let mut player = Player::new(id, Team::Neutral, "", false);
        if let Some(name) = general_name {
            player.general_name = name.to_owned();
        }
        player.map_side.role = PlayerSideRole::Neutral;
        player.map_side.map_player_name.clear();
        player.resources.supplies = 0;
        player.color_rgb = (255, 255, 255);
        player.color_night_rgb = (255, 255, 255);
        player
            .map_side
            .relations
            .insert(id, game_engine::common::game_common::Relationship::Allies);
        self.add_player(player);
        id
    }

    fn admit_authored_civilian(&mut self, dict: &Dict, name: &str, general_name: Option<&str>) {
        let id = self
            .roster.players
            .iter()
            .find_map(|(&id, p)| (p.map_side.map_player_name == name).then_some(id))
            .unwrap_or_else(|| self.next_side_player_id());
        // C++ PlayerList::newGame reuses the existing Player slot, so its
        // selected-local pointer stays attached during initFromDict.
        let mut player = Player::new(
            id,
            Team::Neutral,
            &dict.get_unicode_string(key_player_display_name()),
            false,
        );
        if let Some(name) = general_name {
            player.general_name = name.to_owned();
        }
        // PlayerList::newGame initializes again even for an existing named
        // side. This is an admission operation, never a query/restore hook.
        player.resources.supplies = self.rules.match_rules.skirmish_rules.starting_cash;
        player.apply_map_side_identity_from_dict(dict);
        self.add_player(player);
        if let Some(identity) =
            self.player_template_identity_from_name(&dict.get_ascii_string(key_player_faction()))
        {
            let _ = self.bind_player_template_identity(id, identity);
        }
        // Player.cpp: init(template), then authored handicap/colors/money.
        self.roster.players
            .get_mut(&id)
            .expect("just admitted civilian")
            .apply_map_side_dict(dict, true, &mut self.events.economy_events);
    }
}
