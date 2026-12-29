//! Attitude tokens, team AI profile defaults, team census, and repulsor flags.
use super::*;

impl GameLogic {
    /// C++ AIUpdateInterface::getNextMoodTarget.
    ///
    /// Returns a candidate enemy to auto-acquire, or None.

    #[cfg(test)]
    /// Parse C++ AttitudeType name/ordinal residual to host i8.
    pub fn parse_attitude_token(token: &str) -> i8 {
        use crate::game_logic::host_strategy_center::HostAiAttitude;
        match token.trim().to_ascii_uppercase().as_str() {
            "SLEEP" | "-2" => HostAiAttitude::Sleep.as_i8(),
            "PASSIVE" | "-1" => HostAiAttitude::Passive.as_i8(),
            "NORMAL" | "0" => HostAiAttitude::Normal.as_i8(),
            "ALERT" | "DEFENSIVE" | "1" => HostAiAttitude::Alert.as_i8(),
            "AGGRESSIVE" | "2" => HostAiAttitude::Aggressive.as_i8(),
            _ => HostAiAttitude::Normal.as_i8(),
        }
    }

    #[cfg(test)]
    /// C++ AIUpdateInterface::setAttitude (host mood matrix field).
    pub fn set_unit_attitude(&mut self, unit_id: ObjectId, attitude_i8: i8) -> bool {
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        u.set_ai_attitude_i8(attitude_i8.clamp(-2, 2));
        true
    }

    #[cfg(test)]
    /// Apply attack priority set name to all objects on a host team.
    pub fn apply_attack_priority_set_to_team(
        &mut self,
        team: crate::game_logic::Team,
        set_name: Option<&str>,
    ) -> usize {
        let mut n = 0usize;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.team == team)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.set_unit_attack_priority_set(id, set_name);
            n += 1;
        }
        n
    }

    /// Inherit named team prototype attack priority + initial attitude.
    ///
    /// C++ Object.cpp:439-448 / leftover `apply_team_ai_profile`:
    /// `ai->setAttitude(getTeam()->getPrototype()->...m_initialTeamAttitude)`.
    /// The prototype is the object's Team instance (`AmericaTeamRangers`,
    /// `teamAmerica`), never the faction enum (`USA`/`America`).
    pub fn inherit_team_ai_defaults(&mut self, unit_id: ObjectId) {
        let (owner, team, instance) = match self.objects.get(&unit_id) {
            Some(o) => (o.owner_player_id, o.team, o.identity.team_instance_name.clone()),
            None => return,
        };
        let trimmed = instance.trim();
        if trimmed.is_empty() {
            let default = self.default_host_team_instance_name(owner, team);
            if default.is_empty() {
                return;
            }
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.identity.team_instance_name = default;
            }
        }
        if let Some(u) = self.objects.get_mut(&unit_id) {
            // Create / re-inherit: scripted setAttitude must win.
            u.apply_named_team_ai_profile(&self.team_factory, false);
        }
    }

    /// Resolve host Team from C++/script team name.
    pub fn resolve_host_team_name(team_name: &str) -> Option<crate::game_logic::Team> {
        let n = team_name.trim();
        let n = n
            .get(..4)
            .filter(|prefix| prefix.eq_ignore_ascii_case("team"))
            .and_then(|_| n.get(4..))
            .unwrap_or(n);
        let n = n
            .get(..6)
            .filter(|prefix| prefix.eq_ignore_ascii_case("player"))
            .and_then(|_| n.get(6..))
            .unwrap_or(n);
        if ["usa", "america", "us", "player_1", "plyrus", "teamamerica"]
            .iter()
            .any(|s| n.eq_ignore_ascii_case(s))
        {
            Some(crate::game_logic::Team::USA)
        } else if ["china", "prc", "player_2", "plyrchina", "teamchina"]
            .iter()
            .any(|s| n.eq_ignore_ascii_case(s))
        {
            Some(crate::game_logic::Team::China)
        } else if ["gla", "player_3", "plyrgla", "teamgla"]
            .iter()
            .any(|s| n.eq_ignore_ascii_case(s))
        {
            Some(crate::game_logic::Team::GLA)
        } else if ["neutral", "civilian", "pne"]
            .iter()
            .any(|s| n.eq_ignore_ascii_case(s))
        {
            Some(crate::game_logic::Team::Neutral)
        } else {
            None
        }
    }

    /// C++ default team name is `"team" + playerName` (Player.cpp).
    pub fn default_host_team_instance_name(
        &self,
        owner_player_id: Option<u32>,
        _team: crate::game_logic::Team,
    ) -> String {
        if let Some(pid) = owner_player_id {
            if let Some(player) = self.roster.players.get(&pid) {
                if let Some(name) = default_team_owner_name(player) {
                    return format!("team{name}");
                }
            }
        }
        // NULL is not the reserved neutral Player's actual default Team.
        // No controller or missing controller means no Team selection at all.
        String::new()
    }

    /// Live Team member ids for leftover TEAM_* census (includes dead, no faction bleed).
    pub fn host_script_team_census_member_ids(&self, team_name: &str) -> Vec<u32> {
        let needle = team_name.trim();
        if needle.is_empty() {
            return Vec::new();
        }
        self.host_objects()
            .registered_values()
            .filter(|obj| {
                if !obj.identity.team_instance_name.is_empty() {
                    return obj.identity.team_instance_name.eq_ignore_ascii_case(needle);
                }
                self.default_host_team_instance_name(obj.owner_player_id, obj.team)
                    .eq_ignore_ascii_case(needle)
            })
            .map(|obj| obj.id.0)
            .collect()
    }

    #[cfg(test)]
    /// Named team attitude token (TEAM_SET_ATTITUDE script action).
    /// C++ `updateTeamSetAttitude` walks the named team's live members.
    pub fn set_team_attitude_by_name(&mut self, team_name: &str, attitude_token: &str) -> usize {
        let att = Self::parse_attitude_token(attitude_token);
        let needle = team_name.trim();
        if needle.is_empty() {
            return 0;
        }
        let faction = Self::resolve_host_team_name(team_name);
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && ((!o.identity.team_instance_name.is_empty()
                        && o.identity.team_instance_name.eq_ignore_ascii_case(needle))
                        || faction.map(|t| o.team == t).unwrap_or(false)
                        || o.team.get_name().eq_ignore_ascii_case(needle))
            })
            .map(|(id, _)| *id)
            .collect();
        let mut n = 0usize;
        for id in ids {
            if self.set_unit_attitude(id, att) {
                n += 1;
            }
        }
        n
    }

    #[cfg(test)]
    /// Look up host ObjectId by unit name (named object tracker residual).
    pub fn find_object_id_by_name(&self, name: &str) -> Option<ObjectId> {
        // Prefer host object name (production path — no engine_object_id).
        let lower = name.to_ascii_lowercase();
        if let Some((id, _)) = self.objects.registered().find(|(_, o)| {
            (!o.identity.name.is_empty() && o.identity.name.eq_ignore_ascii_case(name))
                || o.thing().template.name.eq_ignore_ascii_case(name)
                || o.identity.template_name.eq_ignore_ascii_case(name)
                || o.thing()
                    .template
                    .name
                    .to_ascii_lowercase()
                    .contains(&lower)
        }) {
            return Some(*id);
        }
        // Engine named tracker residual only when dual-world object bridge is enabled.
        None
    }

    #[cfg(test)]
    /// C++ TAiData::m_enableRepulsors.
    pub fn set_enable_repulsors(&mut self, enabled: bool) {
        self.rules.enable_repulsors = enabled;
    }

    /// C++ GameEngine.cpp:480 TheAI init after AIData.ini — live player path.
    /// A missing definition keeps the C++ TAiData constructor default false.
    pub fn apply_aidata_enable_repulsors(&mut self) {
        self.rules.enable_repulsors = self.definitions.map_definitions.ai_definitions.data().enable_repulsors;
    }

    #[cfg(test)]
    pub fn set_unit_repulsor(&mut self, unit_id: ObjectId, repulsor: bool) -> bool {
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        u.status.repulsor = repulsor;
        true
    }

    #[cfg(test)]
    /// C++ ScriptActions::doTeamSetRepulsor.
    pub fn set_team_repulsor(&mut self, team: crate::game_logic::Team, repulsor: bool) -> usize {
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.team == team && o.is_alive())
            .map(|(id, _)| *id)
            .collect();
        let mut n = 0usize;
        for id in ids {
            if self.set_unit_repulsor(id, repulsor) {
                n += 1;
            }
        }
        n
    }

    #[cfg(test)]
    pub fn set_team_repulsor_by_name(&mut self, team_name: &str, repulsor: bool) -> usize {
        let Some(team) = Self::resolve_host_team_name(team_name) else {
            return 0;
        };
        self.set_team_repulsor(team, repulsor)
    }
}
