//! Host scripts `impl GameLogic` — `production_eva`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! unit training / demo suicide / radar messages / EVA / sell / overcharge
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[path = "production_refunds.rs"]
mod production_refunds;

/// C++ `DozerAIUpdate.cpp:615` reads the fixed VoiceTaskComplete slot from
/// this live Dozer's ThingTemplate (not the same-named global factory entry).
fn resolve_dozer_voice_task_complete(
    template: &crate::game_logic::ThingTemplate,
) -> Option<String> {
    use game_engine::common::thing::thing_template::ThingTemplateAudioType as Audio;

    let event = template
        .receiving_client_template
        .as_ref()?
        .audio_event(Audio::VoiceTaskComplete)?;
    let name = event.get_event_name();
    (!name.is_empty()).then(|| name.to_string())
}

impl GameLogic {
    /// Host SCIENCE unit-training residual honesty registry.
    pub fn unit_training(
        &self,
    ) -> &crate::game_logic::host_unit_training::HostUnitTrainingRegistry {
        &self.unit_training
    }

    /// `Command_DemoTertiarySuicide` (FIRE_WEAPON TERTIARY). The authored
    /// TERTIARY weapon (`TerroristSuicideNotARealWeapon`) carries
    /// `WEAPON_KILLS_SELF`: Weapon.cpp:1296-1306 damages the shooter for
    /// HUGE_DAMAGE_AMOUNT with the weapon's DamageType and DeathType
    /// (SUICIDED). The unit's authored FireWeaponWhenDeadBehavior modules
    /// (`DeathTypes = NONE +SUICIDED`, TriggeredBy Demo_Upgrade_SuicideBomb)
    /// then fire on the ordinary die path. No unit name selects the unit.
    pub fn issue_demo_tertiary_suicide(&mut self, unit_id: ObjectId) -> generals_sim::GameLogicResult<bool> {
        self.issue_demo_tertiary_suicide_with_effects(unit_id, &mut Default::default())
    }

    pub(crate) fn issue_demo_tertiary_suicide_with_effects(
        &mut self,
        unit_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        /// C++ `HUGE_DAMAGE_AMOUNT` (Damage.h).
        const HUGE_DAMAGE_AMOUNT: f32 = 999_999.0;
        let Some(object) = self.objects.get(&unit_id) else {
            return Ok(false);
        };
        if !object.is_alive() {
            return Ok(false);
        }
        let team = object.team;
        let template = &object.thing().template;
        let weapon = if template.has_receiving_weapon_sets() {
            let Some(rule) = object.selected_native_weapon_rule(2) else {
                return Ok(false);
            };
            (rule.affects_mask.bits(), rule.damage_type, rule.death_type)
        } else if template.receiving_client_template.is_some() {
            // An admitted object with no receiving row must not consult the
            // process-global catalog (including a legacy pre-bound row).
            return Ok(false);
        } else if let Some(rule) = object.selected_native_weapon_rule(2) {
            (rule.affects_mask.bits(), rule.damage_type, rule.death_type)
        } else {
            let Some(name) = object.authored_weapon_name_for_slot(2) else {
                return Ok(false);
            };
            let Ok(Some(rule)) = crate::game_logic::weapon_bootstrap::with_host_weapon_store(
                |store| store.find_weapon_template(name).cloned(),
            ) else {
                return Ok(false);
            };
            (rule.affects_mask.bits(), rule.damage_type, rule.death_type)
        };
        if weapon.0
            & generals_sim::weapon::WeaponAffectsMask::KILLS_SELF
            == 0
        {
            return Ok(false);
        }
        if self.apply_residual_damage_owned_with_effects(
            unit_id,
            HUGE_DAMAGE_AMOUNT,
            Some(unit_id),
            crate::game_logic::combat::DamageType::from_store(weapon.1),
            crate::game_logic::host_usa_pilot::HostDeathType::from_store(weapon.2),
            None,
            effects,
        )? {
            let _ = self.mark_object_for_destruction_with_effects(unit_id, Some(team), effects);
        }
        Ok(true)
    }

    /// Snapshot pending radar texts for PresentationFrame (does not drain).
    pub fn radar_notification_snapshot(
        &self,
    ) -> Vec<crate::game_logic::radar_notifications::RadarEntry> {
        self.radar_notifications.snapshot()
    }

    pub fn queue_radar_message<S: Into<String>>(&mut self, message: S) {
        self.queue_radar_message_at(message, Vec3::ZERO, radar_notifications::RadarKind::Generic);
    }

    pub fn queue_radar_message_at<S: Into<String>>(
        &mut self,
        message: S,
        position: Vec3,
        kind: radar_notifications::RadarKind,
    ) {
        self.queue_radar_label_at(message, Vec::new(), position, kind);
    }

    /// Queue a retail GameText label with its format arguments; the receiving
    /// HUD fetches and formats it from its own client's catalog.
    pub fn queue_radar_label_at<S: Into<String>>(
        &mut self,
        label: S,
        args: Vec<generals_presentation::events::TextArg>,
        position: Vec3,
        kind: radar_notifications::RadarKind,
    ) {
        let entry = RadarEntry {
            text: label.into(),
            args,
            position,
            timestamp: self.get_total_play_time(),
            kind,
        };
        self.radar_notifications.push(entry.clone());
        self.last_radar_event = Some(entry);
        // C++ W3DRadar.cpp:546-576: the `RadarEvent` chirp is not a queue-time
        // cue. It plays exactly once per radar event on the first visible draw
        // (`soundPlayed`, suppressed for beacons) inside `drawEvents`, which the
        // receiving HUD radar draw path owns. No message dedupe or audio
        // cooldown exists on this lane in C++.
    }

    /// Radar attack warning at a location.
    pub fn queue_radar_attack_at<S: Into<String>>(&mut self, message: S, position: Vec3) {
        self.queue_radar_message_at(message, position, radar_notifications::RadarKind::Attack);
    }

    /// Radar ally request cue.
    pub fn queue_radar_ally<S: Into<String>>(&mut self, message: S) {
        self.queue_radar_message_at(message, Vec3::ZERO, radar_notifications::RadarKind::Ally);
    }

    /// C++ Radar::tryInfiltrationEvent residual.
    ///
    /// Notifies the **victim** controlling team (local player residual) with
    /// RADAR_EVENT_INFILTRATION + audio honesty. Saboteur / hijack / special
    /// ability paths call this when an enemy structure/vehicle is compromised.

    /// Residual honesty: last radar message text (tests / presentation bridge).
    pub fn last_radar_message_text(&self) -> Option<&str> {
        self.last_radar_event.as_ref().map(|e| e.text.as_str())
    }

    /// C++ Object::isLocallyControlled — controlling player is local, not faction Team.
    pub fn is_object_locally_controlled(&self, object_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&object_id) else {
            return false;
        };
        self.player_owner_for_host_object(obj)
            .is_some_and(|id| self.is_local_player(id))
    }

    /// C++ TheEva->setShouldPlay(EVA_BuildingSabotaged) when victim is local.

    /// C++ CrateCollide::doSabotageFeedbackFX residual.
    ///
    /// Type-specific MiscAudio cue + Drawable::flashAsSelected on the victim.
    /// Fake buildings skip additional feedback (C++ early return).

    /// C++ SabotageSupplyCenter floating cash text residual:
    /// green GUI:AddCash over saboteur (z+20), red GUI:LoseCash over victim (z+30).
    pub fn spawn_sabotage_cash_floating_texts(
        &mut self,
        saboteur_id: ObjectId,
        victim_id: ObjectId,
        amount: u32,
    ) {
        if amount == 0 {
            return;
        }
        use crate::game_logic::host_money_crate::HostMoneyFloatingText;
        use crate::game_logic::host_saboteur::{
            SABOTEUR_ADD_CASH_COLOR_RGBA, SABOTEUR_ADD_CASH_TEXT_KEY, SABOTEUR_ADD_CASH_Z_OFFSET,
            SABOTEUR_LOSE_CASH_COLOR_RGBA, SABOTEUR_LOSE_CASH_TEXT_KEY,
            SABOTEUR_LOSE_CASH_Z_OFFSET,
        };
        let sab_pos = self
            .objects
            .get(&saboteur_id)
            .map(|o| o.get_position())
            .unwrap_or(glam::Vec3::ZERO);
        let vic_pos = self
            .objects
            .get(&victim_id)
            .map(|o| o.get_position())
            .unwrap_or(glam::Vec3::ZERO);
        let frame = self.frame;
        // Host world uses Y-up; C++ Coord3D.z is height → map to .y.
        let add = HostMoneyFloatingText {
            text: format!("+${amount}"),
            text_key: SABOTEUR_ADD_CASH_TEXT_KEY.to_string(),
            position: glam::Vec3::new(sab_pos.x, sab_pos.y + SABOTEUR_ADD_CASH_Z_OFFSET, sab_pos.z),
            color_rgba: SABOTEUR_ADD_CASH_COLOR_RGBA,
            amount,
            spawn_frame: frame,
            crate_id: saboteur_id,
            picker_id: victim_id,
        };
        let lose = HostMoneyFloatingText {
            text: format!("-${amount}"),
            text_key: SABOTEUR_LOSE_CASH_TEXT_KEY.to_string(),
            position: glam::Vec3::new(
                vic_pos.x,
                vic_pos.y + SABOTEUR_LOSE_CASH_Z_OFFSET,
                vic_pos.z,
            ),
            color_rgba: SABOTEUR_LOSE_CASH_COLOR_RGBA,
            amount,
            spawn_frame: frame,
            crate_id: victim_id,
            picker_id: saboteur_id,
        };
        self.host_money_crates.record_money_floating_text(add);
        self.host_money_crates.record_money_floating_text(lose);
        self.saboteur.record_cash_floating_texts();
    }

    pub fn do_sabotage_feedback_fx(
        &mut self,
        victim_id: ObjectId,
        kind: crate::game_logic::host_saboteur::SaboteurEffectKind,
    ) {
        use crate::game_logic::host_saboteur::SaboteurEffectKind;
        // Flash first so FakeBuilding still returns without audio but we match
        // C++: FakeBuilding returns before flash. So skip entirely for fake.
        if matches!(kind, SaboteurEffectKind::FakeBuilding) {
            return;
        }
        if let Some(audio) = kind.feedback_audio() {
            let pos = self
                .objects
                .get(&victim_id)
                .map(|o| o.get_position())
                .unwrap_or(glam::Vec3::ZERO);
            self.queue_audio_event(
                AudioEventRequest::new(audio)
                    .with_object(victim_id)
                    .with_position(pos)
                    .with_priority(170),
            );
        }
        if let Some(obj) = self.objects.get_mut(&victim_id) {
            obj.flash_as_selected();
            self.saboteur.record_flash_as_selected();
        }
        self.saboteur.record_feedback_fx();
    }

    /// C++ TheEva->setShouldPlay(EVA_BuildingBeingStolen) when capture prep starts.

    /// C++ TheEva->setShouldPlay(EVA_VehicleStolen) when hijack victim is local.

    /// C++ Object::onDie EVA residual for local non-self-inflicted losses.
    ///
    /// - STRUCTURE + MP_COUNT_FOR_VICTORY-class → EVA_BuildingLost (C++ typo BuldingLost)
    /// - INFANTRY or VEHICLE → EVA_UnitLost + RADAR_EVENT_FAKE residual

    /// C++ Radar::tryUnderAttackEvent residual.
    ///
    /// Throttled by tryEvent distance/time residual. Fires radar attack message,
    /// audio honesty, and EVA BaseUnderAttack / AllyUnderAttack for victory-class
    /// structures owned by local / allied players.

    /// C++ Eva::shouldPlayLowPower residual for the local player.

    /// C++ TheEva->setShouldPlay(EVA_UpgradeComplete) residual (local player).

    /// Classify superweapon residual family from template name.
    /// Returns Some("particle"|"nuke"|"scud") for EVA SuperweaponReady paths.
    pub fn classify_superweapon_eva_kind(template_name: &str) -> Option<&'static str> {
        let n = template_name.to_ascii_lowercase();
        if n.contains("particle") && (n.contains("cannon") || n.contains("uplink")) {
            Some("particle")
        } else if n.contains("scudstorm") || n.contains("scud_storm") {
            Some("scud")
        } else if n.contains("nuclearmissile")
            || n.contains("nuclear_missile")
            || (n.contains("nuke") && n.contains("silo"))
            || n.contains("neutronmissile")
        {
            Some("nuke")
        } else if n.contains("particlecannon") || n.contains("particleuplink") {
            Some("particle")
        } else {
            None
        }
    }

    /// Map an already parsed SpecialPower command adapter to the three C++
    /// structure-superweapon EVA families.  This is intentionally separate
    /// from the legacy name helper above: live Object creation/readiness uses
    /// the exact parsed Behavior module, while the string helper remains a
    /// compatibility API for old scripted/test callers.
    pub(in crate::game_logic) fn classify_superweapon_eva_power(
        power: &crate::command_system::SpecialPowerType,
    ) -> Option<&'static str> {
        use crate::command_system::SpecialPowerType as P;
        match power {
            P::ParticleCannon | P::SuperweaponParticleCannon | P::LaserCannon => Some("particle"),
            P::ScudStorm => Some("scud"),
            P::NuclearMissile | P::NukeNeutronMissile | P::SuperweaponNeutronMissile => {
                Some("nuke")
            }
            _ => None,
        }
    }

    fn parsed_superweapon_eva_source(
        &self,
        source_id: ObjectId,
    ) -> Option<(Option<u32>, Team, &'static str)> {
        let obj = self.objects.get(&source_id)?;
        let kind = obj
            .thing()
            .template
            .special_power_modules
            .iter()
            .filter(|module| module.public_timer)
            .filter_map(|module| module.command_power.as_ref())
            .find_map(Self::classify_superweapon_eva_power)?;
        Some((obj.owner_player_id, obj.team, kind))
    }

    fn parsed_superweapon_eva_source_module(
        &self,
        source_id: ObjectId,
        module_index: u32,
    ) -> Option<(Option<u32>, Team, &'static str)> {
        let obj = self.objects.get(&source_id)?;
        let kind = obj
            .thing()
            .template
            .special_power_modules
            .iter()
            .find(|module| module.public_timer && module.source_index == module_index)
            .and_then(|module| module.command_power.as_ref())
            .and_then(Self::classify_superweapon_eva_power)?;
        Some((obj.owner_player_id, obj.team, kind))
    }

    /// C++ InGameUI SuperweaponReady EVA residual (own/ally/enemy × type).

    /// C++ Player::onStructureConstructionComplete SuperweaponDetected EVA residual.

    /// Map HostSuperweaponKind residual to EVA SuperweaponLaunched family key.
    /// Only ParticleCannon / NuclearMissile / ScudStorm map to C++ launched EVA.
    pub fn classify_superweapon_launched_kind(
        kind: crate::game_logic::special_power_strikes::HostSuperweaponKind,
    ) -> Option<&'static str> {
        use crate::game_logic::special_power_strikes::HostSuperweaponKind;
        match kind {
            HostSuperweaponKind::ParticleCannon => Some("particle"),
            HostSuperweaponKind::NuclearMissile => Some("nuke"),
            HostSuperweaponKind::ScudStorm => Some("scud"),
            _ => None,
        }
    }

    fn eva_local_player_id(&self) -> Option<u32> {
        // C++ keeps the selected Player after defeat; liveness is an
        // event-specific condition, not part of local identity.
        self.local_player_id()
    }

    /// Event-time controller identity stays exact, including explicit NULL.
    /// A faction label never supplies a different announcement owner.
    fn eva_resolve_owner_player_id(
        &self,
        owner_player_id: Option<u32>,
        owner_team: Team,
    ) -> Option<u32> {
        self.player_owner_for_event(owner_player_id, owner_team)
    }

    /// C++ Superweapon Detected/Launched/Ready:
    /// controllingPlayer == local → own; else getRelationship != ENEMIES → ally
    /// (NEUTRAL counted as ally); else enemy.
    fn eva_own_ally_enemy(
        &self,
        owner_player_id: Option<u32>,
        owner_team: Team,
    ) -> Option<&'static str> {
        let local_id = self.eva_local_player_id()?;
        let Some(owner_id) = self.eva_resolve_owner_player_id(owner_player_id, owner_team) else {
            return Some("enemy");
        };
        if owner_id == local_id {
            return Some("own");
        }
        Some(match self.player_relationship(local_id, owner_id) {
            game_engine::common::game_common::Relationship::Enemies => "enemy",
            _ => "ally",
        })
    }

    /// C++ SpecialPowerModule SuperweaponLaunched EVA residual (own/ally/enemy × type).

    /// C++ GameLogicDispatch beacon place residual:
    /// EVA_BeaconDetected when local player is ALLIES with the placer (not self).

    /// C++ SpecialPowerModule SuperweaponLaunched GPS Scrambler / Sneak Attack residual.
    ///
    /// `kind`: "gps" | "sneak"
    pub fn try_eva_special_launched_misc(&mut self, owner_team: Team, kind: &str) {
        self.try_eva_special_launched_misc_owned(None, owner_team, kind);
    }

    pub fn try_eva_special_launched_misc_owned(
        &mut self,
        owner_player_id: Option<u32>,
        owner_team: Team,
        kind: &str,
    ) {
        let Some(relation) = self.eva_own_ally_enemy(owner_player_id, owner_team) else {
            return;
        };
        use generals_sim::eva::EvaEvent;
        let event = match (kind, relation) {
            ("gps", "own") => EvaEvent::SuperweaponLaunchedOwnGpsScrambler,
            ("gps", "ally") => EvaEvent::SuperweaponLaunchedAllyGpsScrambler,
            ("gps", _) => EvaEvent::SuperweaponLaunchedEnemyGpsScrambler,
            ("sneak", "own") => EvaEvent::SuperweaponLaunchedOwnSneakAttack,
            ("sneak", "ally") => EvaEvent::SuperweaponLaunchedAllySneakAttack,
            ("sneak", _) => EvaEvent::SuperweaponLaunchedEnemySneakAttack,
            _ => return,
        };
        self.eva_announcements.request(event);
        self.eva_special_launched_misc = self.eva_special_launched_misc.saturating_add(1);
    }

    pub fn try_eva_beacon_detected(&mut self, placer_player_id: u32) {
        let Some(local_id) = self.eva_local_player_id() else {
            return;
        };
        // C++ GameLogicDispatch.cpp:1632 — getRelationship(placer default team) == ALLIES.
        // PlayerList seeds self-relationship as ALLIES, so own place also plays EVA.
        if self.player_relationship(local_id, placer_player_id)
            != game_engine::common::game_common::Relationship::Allies
        {
            return;
        }
        self.eva_announcements
            .request(generals_sim::eva::EvaEvent::BeaconDetected);
        self.eva_beacon_detected = self.eva_beacon_detected.saturating_add(1);
    }

    pub fn eva_beacon_detected_count(&self) -> u32 {
        self.eva_beacon_detected
    }

    /// C++ stealth detector hero EVA residual (own vs enemy).
    ///
    /// When a stealth hero is newly detected, fire Own* if local owns the hero,
    /// else Enemy* if local is hostile to the hero team.
    pub fn try_eva_hero_detected(&mut self, hero_id: ObjectId) {
        let Some(obj) = self.objects.get(&hero_id) else {
            return;
        };
        let owner_player_id = obj.owner_player_id;
        let team = obj.team;
        let Some(local_id) = self.eva_local_player_id() else {
            return;
        };
        let Some(owner_id) = self.eva_resolve_owner_player_id(owner_player_id, team) else {
            return;
        };
        self.try_eva_hero_detected_kind(hero_id, owner_id == local_id);
    }

    /// C++ StealthDetectorUpdate.cpp:233-237 Enemy* / :269-274 Own*.
    /// `want_own` selects OwnDetectionEvaEvent vs EnemyDetectionEvaEvent.
    /// Callers must already be inside Radar tryEvent `doFeedback`.
    pub(crate) fn try_eva_hero_detected_kind(&mut self, hero_id: ObjectId, want_own: bool) {
        let Some(obj) = self.objects.get(&hero_id) else {
            return;
        };
        if !obj.is_alive() {
            return;
        }
        let event = if want_own {
            obj.thing().template.stealth_own_detection_eva.as_deref()
        } else {
            obj.thing().template.stealth_enemy_detection_eva.as_deref()
        };
        let Some(event) = event else {
            return;
        };
        let team = obj.team;
        let owner_player_id = obj.owner_player_id;
        let Some(local_id) = self.eva_local_player_id() else {
            return;
        };
        let Some(owner_id) = self.eva_resolve_owner_player_id(owner_player_id, team) else {
            return;
        };
        let is_own = owner_id == local_id;
        if is_own != want_own {
            return;
        }
        // C++ StealthDetectorUpdate: Own* only for local controller, Enemy* only
        // when the detector/victim pair is not ALLIES. No ally hero EVA names.
        if !is_own
            && self.player_relationship(local_id, owner_id)
                == game_engine::common::game_common::Relationship::Allies
        {
            return;
        }
        // The event comes from this object's admitted StealthUpdate, not its name.
        self.eva_announcements.request_named(event);
        self.eva_hero_detected = self.eva_hero_detected.saturating_add(1);
    }

    pub fn try_eva_superweapon_launched(
        &mut self,
        owner_team: Team,
        kind: crate::game_logic::special_power_strikes::HostSuperweaponKind,
    ) {
        self.try_eva_superweapon_launched_owned(None, owner_team, kind);
    }

    pub fn try_eva_superweapon_launched_owned(
        &mut self,
        owner_player_id: Option<u32>,
        owner_team: Team,
        kind: crate::game_logic::special_power_strikes::HostSuperweaponKind,
    ) {
        let Some(family) = Self::classify_superweapon_launched_kind(kind) else {
            return;
        };
        let Some(relation) = self.eva_own_ally_enemy(owner_player_id, owner_team) else {
            return;
        };
        use generals_sim::eva::EvaEvent;
        let event = match (family, relation) {
            ("particle", "own") => EvaEvent::SuperweaponLaunchedOwnParticleCannon,
            ("particle", "ally") => EvaEvent::SuperweaponLaunchedAllyParticleCannon,
            ("particle", _) => EvaEvent::SuperweaponLaunchedEnemyParticleCannon,
            ("nuke", "own") => EvaEvent::SuperweaponLaunchedOwnNuke,
            ("nuke", "ally") => EvaEvent::SuperweaponLaunchedAllyNuke,
            ("nuke", _) => EvaEvent::SuperweaponLaunchedEnemyNuke,
            ("scud", "own") => EvaEvent::SuperweaponLaunchedOwnScudStorm,
            ("scud", "ally") => EvaEvent::SuperweaponLaunchedAllyScudStorm,
            ("scud", _) => EvaEvent::SuperweaponLaunchedEnemyScudStorm,
            _ => return,
        };
        self.eva_announcements.request(event);
        self.eva_superweapon_launched = self.eva_superweapon_launched.saturating_add(1);
    }

    pub fn try_eva_superweapon_detected(&mut self, owner_team: Team, template_name: &str) {
        let Some(kind) = Self::classify_superweapon_eva_kind(template_name) else {
            return;
        };
        self.try_eva_superweapon_detected_kind(None, owner_team, kind);
    }

    /// C++ SpecialPowerModule detection names the controlling Player.
    pub fn try_eva_superweapon_detected_for_player(&mut self, owner_player_id: u32, template_name: &str) {
        let Some(kind) = Self::classify_superweapon_eva_kind(template_name) else {
            return;
        };
        let owner_team = self
            .players
            .get(&owner_player_id)
            .map(|player| player.team)
            .unwrap_or(Team::Neutral);
        self.try_eva_superweapon_detected_kind(Some(owner_player_id), owner_team, kind);
    }

    /// Live construction path: exact parsed module authority, never a
    /// superweapon-shaped object name.
    pub fn try_eva_superweapon_detected_for_source(&mut self, source_id: ObjectId) {
        let Some((owner_player_id, owner_team, kind)) =
            self.parsed_superweapon_eva_source(source_id)
        else {
            return;
        };
        self.try_eva_superweapon_detected_kind(owner_player_id, owner_team, kind);
    }

    fn try_eva_superweapon_detected_kind(
        &mut self,
        owner_player_id: Option<u32>,
        owner_team: Team,
        kind: &'static str,
    ) {
        let Some(relation) = self.eva_own_ally_enemy(owner_player_id, owner_team) else {
            return;
        };
        use generals_sim::eva::EvaEvent;
        let event = match (kind, relation) {
            ("particle", "own") => EvaEvent::SuperweaponDetectedOwnParticleCannon,
            ("particle", "ally") => EvaEvent::SuperweaponDetectedAllyParticleCannon,
            ("particle", _) => EvaEvent::SuperweaponDetectedEnemyParticleCannon,
            ("nuke", "own") => EvaEvent::SuperweaponDetectedOwnNuke,
            ("nuke", "ally") => EvaEvent::SuperweaponDetectedAllyNuke,
            ("nuke", _) => EvaEvent::SuperweaponDetectedEnemyNuke,
            ("scud", "own") => EvaEvent::SuperweaponDetectedOwnScudStorm,
            ("scud", "ally") => EvaEvent::SuperweaponDetectedAllyScudStorm,
            ("scud", _) => EvaEvent::SuperweaponDetectedEnemyScudStorm,
            _ => return,
        };
        self.eva_announcements.request(event);
        self.eva_superweapon_detected = self.eva_superweapon_detected.saturating_add(1);
    }

    /// C++ InGameUI.cpp:3513 `!info->m_hiddenByScript && !info->m_hiddenByScience`.
    /// Global `m_superweaponHiddenByScript` is draw-only — do not consult
    /// `script_superweapon_display_enabled` here.
    fn eva_superweapon_ready_timer_hidden(&mut self, source_id: ObjectId) -> bool {
        if self.script_superweapon_hidden_objects.contains(&source_id) {
            return true;
        }
        self.latch_eva_superweapon_science_hidden(source_id)
    }

    /// C++ SuperweaponInfo::m_hiddenByScience is captured at addSuperweapon
    /// (InGameUI.cpp:559) and never cleared (srj :568-570).
    fn latch_eva_superweapon_science_hidden(&mut self, source_id: ObjectId) -> bool {
        if let Some(&hidden) = self.eva_superweapon_science_hidden.get(&source_id) {
            return hidden;
        }
        if !self.objects.contains_key(&source_id) {
            return false;
        }
        let hidden = self.compute_eva_hidden_by_science_now(source_id);
        self.eva_superweapon_science_hidden
            .insert(source_id, hidden);
        hidden
    }

    #[cfg(test)]
    fn eva_science_hidden_latched(&self, source_id: ObjectId) -> bool {
        self.eva_superweapon_science_hidden
            .get(&source_id)
            .copied()
            .unwrap_or(false)
    }

    #[cfg(test)]
    fn clear_eva_science_hidden_latch(&mut self, source_id: ObjectId) {
        self.eva_superweapon_science_hidden.remove(&source_id);
        if let Some(obj) = self.objects.get_mut(&source_id) {
            obj.authored_public_timer_registered.clear();
            obj.authored_public_timer_hidden_by_science.clear();
        }
    }

    fn eva_superweapon_ready_timer_hidden_for_module(
        &mut self,
        source_id: ObjectId,
        module_index: u32,
    ) -> bool {
        if self.script_superweapon_hidden_objects.contains(&source_id) {
            return true;
        }
        self.latch_eva_superweapon_science_hidden_for_module(source_id, module_index)
    }

    fn latch_eva_superweapon_science_hidden_for_module(
        &mut self,
        source_id: ObjectId,
        module_index: u32,
    ) -> bool {
        let Some(obj) = self.objects.get(&source_id) else {
            return false;
        };
        if obj.authored_public_timer_registered.contains(&module_index) {
            return obj
                .authored_public_timer_hidden_by_science
                .contains(&module_index);
        }
        let hidden = self.compute_eva_hidden_by_science_for_module_now(source_id, module_index);
        if let Some(obj) = self.objects.get_mut(&source_id) {
            obj.authored_public_timer_registered.insert(module_index);
            if hidden {
                obj.authored_public_timer_hidden_by_science
                    .insert(module_index);
            }
        }
        hidden
    }

    fn compute_eva_hidden_by_science_for_module_now(
        &self,
        source_id: ObjectId,
        module_index: u32,
    ) -> bool {
        let Some(obj) = self.objects.get(&source_id) else {
            return false;
        };
        let required = obj
            .thing()
            .template
            .special_power_modules
            .iter()
            .find(|module| module.public_timer && module.source_index == module_index)
            .and_then(|module| {
                module
                    .required_science
                    .as_deref()
                    .filter(|science| !science.is_empty())
                    .or_else(|| {
                        module.command_power.as_ref().and_then(
                            crate::game_logic::host_special_power_enum_residual::special_power_required_science,
                        )
                    })
            });
        let Some(req) = required else {
            return false;
        };
        match obj.owner_player_id.and_then(|id| self.players.get(&id)) {
            Some(player) => !player.has_unlocked_science(req),
            None => true,
        }
    }

    fn compute_eva_hidden_by_science_now(&self, source_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&source_id) else {
            return false;
        };
        let required = obj
            .thing()
            .template
            .special_power_modules
            .iter()
            .filter(|module| module.public_timer)
            .filter(|module| {
                module
                    .command_power
                    .as_ref()
                    .and_then(Self::classify_superweapon_eva_power)
                    .is_some()
            })
            .find_map(|module| {
                module
                    .required_science
                    .as_deref()
                    .filter(|science| !science.is_empty())
                    .or_else(|| {
                        module.command_power.as_ref().and_then(
                            crate::game_logic::host_special_power_enum_residual::special_power_required_science,
                        )
                    })
            });
        let Some(req) = required else {
            return false;
        };
        match obj.owner_player_id.and_then(|id| self.players.get(&id)) {
            Some(player) => !player.has_unlocked_science(req),
            None => true,
        }
    }

    fn eva_player_superweapon_ready_hidden(&mut self, owner_player_id: u32, kind: &str) -> bool {
        let matching: Vec<(ObjectId, u32)> = self
            .objects
            .registered()
            .flat_map(|(id, obj)| {
                let is_owner = obj.owner_player_id == Some(owner_player_id);
                obj.thing()
                    .template
                    .special_power_modules
                    .iter()
                    .filter(move |module| {
                        is_owner
                            && module.public_timer
                            && module
                                .command_power
                                .as_ref()
                                .and_then(Self::classify_superweapon_eva_power)
                                == Some(kind)
                    })
                    .map(move |module| (*id, module.source_index))
            })
            .collect();
        if matching.is_empty() {
            return false;
        }
        matching
            .into_iter()
            .all(|(id, module_index)| self.eva_superweapon_ready_timer_hidden_for_module(id, module_index))
    }

    pub fn try_eva_superweapon_ready(
        &mut self,
        source_id: ObjectId,
        owner_team: Team,
        template_name: &str,
    ) {
        if self
            .objects
            .get(&source_id)
            .is_some_and(|obj| obj.status.under_construction)
        {
            return;
        }
        let Some(kind) = Self::classify_superweapon_eva_kind(template_name) else {
            return;
        };
        if self.eva_superweapon_ready_timer_hidden(source_id) {
            return;
        }
        let owner_player_id = self
            .objects
            .get(&source_id)
            .and_then(|obj| obj.owner_player_id);
        self.try_eva_superweapon_ready_kind(owner_player_id, owner_team, kind);
    }

    pub fn try_eva_superweapon_ready_for_player(
        &mut self,
        owner_player_id: u32,
        template_name: &str,
    ) {
        let Some(kind) = Self::classify_superweapon_eva_kind(template_name) else {
            return;
        };
        let owner_team = self
            .players
            .get(&owner_player_id)
            .map(|player| player.team)
            .unwrap_or(Team::Neutral);
        if self.eva_player_superweapon_ready_hidden(owner_player_id, kind) {
            return;
        }
        self.try_eva_superweapon_ready_kind(Some(owner_player_id), owner_team, kind);
    }

    /// Live cooldown-ready path: resolve family from the source's parsed
    /// module list rather than its template basename.
    pub fn try_eva_superweapon_ready_for_source(&mut self, source_id: ObjectId) {
        if self
            .objects
            .get(&source_id)
            .is_some_and(|obj| obj.status.under_construction)
        {
            return;
        }
        let Some((owner_player_id, owner_team, kind)) =
            self.parsed_superweapon_eva_source(source_id)
        else {
            return;
        };
        if self.eva_superweapon_ready_timer_hidden(source_id) {
            return;
        }
        self.try_eva_superweapon_ready_kind(owner_player_id, owner_team, kind);
    }

    /// Per-`SuperweaponInfo` ready EVA path (`InGameUI.cpp:3503-3617`):
    /// resolves the exact `module_index` family and per-module science latch so
    /// an object carrying multiple superweapon modules announces each family as
    /// its own timer becomes ready.
    pub fn try_eva_superweapon_ready_for_source_module(
        &mut self,
        source_id: ObjectId,
        module_index: u32,
    ) {
        if self
            .objects
            .get(&source_id)
            .is_some_and(|obj| obj.status.under_construction)
        {
            return;
        }
        let Some((owner_player_id, owner_team, kind)) =
            self.parsed_superweapon_eva_source_module(source_id, module_index)
        else {
            return;
        };
        if self.eva_superweapon_ready_timer_hidden_for_module(source_id, module_index) {
            return;
        }
        self.try_eva_superweapon_ready_kind(owner_player_id, owner_team, kind);
    }

    fn try_eva_superweapon_ready_kind(
        &mut self,
        owner_player_id: Option<u32>,
        owner_team: Team,
        kind: &'static str,
    ) {
        let Some(relation) = self.eva_own_ally_enemy(owner_player_id, owner_team) else {
            return;
        };

        use generals_sim::eva::EvaEvent;
        let event = match (kind, relation) {
            ("particle", "own") => EvaEvent::SuperweaponReadyOwnParticleCannon,
            ("particle", "ally") => EvaEvent::SuperweaponReadyAllyParticleCannon,
            ("particle", _) => EvaEvent::SuperweaponReadyEnemyParticleCannon,
            ("nuke", "own") => EvaEvent::SuperweaponReadyOwnNuke,
            ("nuke", "ally") => EvaEvent::SuperweaponReadyAllyNuke,
            ("nuke", _) => EvaEvent::SuperweaponReadyEnemyNuke,
            ("scud", "own") => EvaEvent::SuperweaponReadyOwnScudStorm,
            ("scud", "ally") => EvaEvent::SuperweaponReadyAllyScudStorm,
            ("scud", _) => EvaEvent::SuperweaponReadyEnemyScudStorm,
            _ => return,
        };
        self.eva_announcements.request(event);
        self.eva_superweapon_ready = self.eva_superweapon_ready.saturating_add(1);
    }

    /// C++ ProductionUpdate RADAR_EVENT_UPGRADE + UPGRADE:UpgradeComplete residual.
    ///
    /// Creates a radar event at a producer structure (or team centroid residual)
    /// and queues a localized upgrade-complete radar message for the local player.

    /// C++ structure construction-complete residual feedback for local owner:
    /// radar message + authored dozer getVoiceTaskComplete + model condition bit.

    /// C++ SpecialPowerModule::onSpecialPowerCreation residual for SW structures.
    ///
    /// Walks every `getSpecialPower()` module — including SharedNSync and
    /// ScriptedSpecialPowerOnly. SharedNSync then expresses ready-now on the
    /// player timer (Dustin: start ready to fire). StartsPaused still applies
    /// after startPowerRecharge.
    pub fn on_structure_superweapon_creation(&mut self, structure_id: ObjectId) {
        let Some(obj) = self.objects.get(&structure_id) else {
            return;
        };
        if !obj.is_alive() || !obj.is_constructed() {
            return;
        }
        let owner_id = self.player_owner_for_host_object(obj);
        // C++ SpecialPowerCreate walks every getSpecialPower() behavior — not a type whitelist.
        let modules: Vec<_> = obj.thing().template.special_power_modules.clone();
        let hidden_indices: std::collections::HashSet<u32> = modules.iter()
            .filter(|module| module.required_science.as_deref().is_some_and(|science|
                !owner_id.and_then(|id| self.players.get(&id)).is_some_and(|p| p.has_unlocked_science(science))))
            .map(|module| module.source_index).collect();
        if modules.is_empty() {
            return;
        }
        // C++ `SpecialPowerModule::onSpecialPowerCreation` starts the authored
        // reload *before* applying StartsPaused, then expresses SharedNSync
        // ready-now (and a second CC therefore resets a ticking A10 timer).
        // It is invoked only from SpecialPowerCreate::onBuildComplete
        // (SpecialPowerCreate.cpp:36-53): objects whose INI does not carry the
        // SpecialPowerCreate module never run this residual, so hand-built /
        // map-spawned fixtures stay ready instead of silently arming a reload.
        let mut shared_ready = Vec::new();
        if obj.thing().template.has_special_power_create {
            if let Some(obj) = self.objects.get_mut(&structure_id) {
                let register_public = owner_id.is_some() && obj.is_kind_of(KindOf::Structure);
                for module in modules.iter() {
                    let state = obj.authored_special_power_timers.entry(module.source_index).or_default();
                    if module.shared_n_sync {
                        shared_ready.push(module.special_power_template.to_ascii_lowercase());
                        state.0 = 0.0;
                    } else {
                        state.0 = module.reload_time_frames as f32 / 30.0;
                    }
                    if module.starts_paused {
                        state.1 = state.1.saturating_add(1);
                    }
                    if module.public_timer && register_public
                        && obj.authored_public_timer_registered.insert(module.source_index)
                        && hidden_indices.contains(&module.source_index) {
                        obj.authored_public_timer_hidden_by_science.insert(module.source_index);
                    }
                }
                obj.refresh_special_power_aggregate_cooldown();
            }
        }
        if let Some(player_id) = owner_id {
            if let Some(player) = self.players.get_mut(&player_id) {
                for template in shared_ready {
                    player.authored_special_power_timers.insert(template, 0.0);
                }
            }
        }
        let _ = self
            .special_power_strikes
            .reset_timers_for_source_object(structure_id);
        let _ = self.latch_eva_superweapon_science_hidden(structure_id);
        for module in modules.iter().filter(|m| m.public_timer) {
            let _ = self.latch_eva_superweapon_science_hidden_for_module(
                structure_id,
                module.source_index,
            );
        }
    }

    /// C++ Object::updateUpgradeModules — walk the player's completed PLAYER
    /// upgrades onto a building that just left UNDER_CONSTRUCTION.
    pub(crate) fn apply_researched_player_upgrades_to_object(&mut self, structure_id: ObjectId) {
        self.apply_researched_player_upgrades_to_object_with_effects(
            structure_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn apply_researched_player_upgrades_to_object_with_effects(
        &mut self,
        structure_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.apply_researched_player_upgrades_to_object_with_interpreter(
            structure_id,
            None,
            effects,
        )
    }
    pub(crate) fn apply_researched_player_upgrades_to_object_with_interpreter(
        &mut self,
        structure_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(birth) = self.objects.get(&structure_id)
            .map(|object| std::sync::Arc::downgrade(&object.visual_draw_identity_token))
        else {
            return;
        };
        self.apply_researched_player_upgrade_residuals_to_object_with_interpreter(
            structure_id, interpreter, effects,
        );
        // C++ traverses once with the combined mask. It also admits grants
        // deferred by UNDER_CONSTRUCTION now that the Object can run them.
        if self.object_birth_matches(structure_id, &birth) {
            self.update_authored_upgrade_modules_with_effects(
                structure_id, interpreter, effects,
            )
            .expect("owned upgrade completion callback must complete");
        }
    }

    pub(crate) fn apply_researched_player_upgrade_residuals_to_object_with_interpreter(
        &mut self,
        structure_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(obj) = self.objects.get(&structure_id) else {
            return;
        };
        let structure_birth = std::sync::Arc::downgrade(&obj.visual_draw_identity_token);
        // Object::updateUpgradeModules never runs for construction or an
        // object already marked destroyed, even if it is still in a Team.
        if obj.under_construction_status() || obj.status.destroyed {
            return;
        }
        let Some(player_id) = self.player_owner_for_host_object(obj) else {
            return;
        };
        let upgrades: Vec<String> = self
            .players
            .get(&player_id)
            .map(|player| {
                let mut names: Vec<String> = player.completed_upgrades.iter().cloned().collect();
                // Research complete lands in unlocked_sciences; completed_upgrades
                // is only filled by add_completed_upgrade / GrantUpgradeCreate.
                for name in &player.unlocked_sciences {
                    if !names
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(name))
                    {
                        names.push(name.clone());
                    }
                }
                names
            })
            .unwrap_or_default();
        for name in upgrades {
            if !self.object_birth_matches(structure_id, &structure_birth) {
                return;
            }
            if self.is_object_scoped_upgrade(&name) {
                continue;
            }
            self.apply_player_research_residuals_with_interpreter_checked(
                structure_id,
                &name,
                interpreter,
                effects,
            )
            .expect("owned upgrade callback admission must complete");
        }
    }

    pub fn notify_structure_construction_complete(
        &mut self,
        structure_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.notify_structure_construction_complete_with_prepared_observer(
            structure_id,
            |_, _| {},
        )?;

        Ok(())
    }

    pub(crate) fn notify_structure_construction_complete_with_prepared_observer(
        &mut self,
        structure_id: ObjectId,
        observe_prepared: impl FnMut(&GameLogic, ObjectId),
    ) -> generals_sim::GameLogicResult<()> {
        self.finish_structure_construction(
            structure_id,
            None,
            observe_prepared,
            &mut Default::default(),
        )?;

        Ok(())
    }

    pub(crate) fn notify_structure_construction_complete_with_interpreter(
        &mut self,
        structure_id: ObjectId,
        interpreter: crate::game_logic::ScriptExecution<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.notify_structure_construction_complete_with_effects(
            structure_id,
            Some(interpreter),
            &mut Default::default(),
        )?;

        Ok(())
    }

    pub(crate) fn notify_structure_construction_complete_with_effects(
        &mut self,
        structure_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.finish_structure_construction(structure_id, interpreter, |_, _| {}, ui)?;

        Ok(())
    }
    // Explicit UI-only adapter for standalone callers; native roots lend both domains.
    pub(crate) fn notify_structure_construction_complete_with_ui(
        &mut self,
        structure_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut Option<&mut dyn crate::game_logic::ScriptUiEffects>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: None,
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: None,
            terrain: None,
            ui: ui
                .as_mut()
                .map(|ui| &mut **ui as &mut dyn crate::game_logic::ScriptUiEffects),
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: None,
        };
        Ok(self.notify_structure_construction_complete_with_effects(
            structure_id,
            interpreter,
            &mut effects,
        )?)
    }

    fn finish_structure_construction(
        &mut self,
        structure_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        observe_prepared: impl FnMut(&GameLogic, ObjectId),
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.finish_structure_construction_from_builder(
            structure_id,
            None,
            interpreter,
            observe_prepared,
            effects,
        )
    }

    /// C++ unit production complete residual: VoiceCreated + UnitReady radar for local.
    pub fn notify_unit_production_complete(
        &mut self,
        unit_id: ObjectId,
        producer_id: ObjectId,
        template_name: &str,
    ) -> generals_sim::GameLogicResult<()> {
        self.notify_unit_production_complete_with_build_complete(
            unit_id,
            producer_id,
            template_name,
            &mut Default::default(),
            |world, id, _effects| Self::apply_create_modules_on_build_complete(world, id),
        )
    }

    /// Synchronous domain callback seam: production owns delivery ordering,
    /// while authored Create modules retain their ordinary mutable world access.
    pub(crate) fn notify_unit_production_complete_with_build_complete(
        &mut self,
        unit_id: ObjectId,
        producer_id: ObjectId,
        template_name: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        on_build_complete: impl FnOnce(
            &mut Self,
            ObjectId,
            &mut crate::game_logic::ScriptPresentationEffects<'_>,
        ),
    ) -> generals_sim::GameLogicResult<()> {
        if !self.objects.contains_key(&unit_id) {
            return Ok(());
        }
        self.notify_unit_production_presentation(unit_id, template_name);
        // C++ Player::onUnitCreated (ProductionUpdate.cpp:815) completes
        // this match's AI work order before authored Create callbacks.
        self.notify_script_object_count_changed(effects.script_interpreter())?;
        self.notify_owned_ai_unit_produced_with_effects(producer_id, unit_id, effects)?;
        // C++ ProductionUpdate.cpp:819-825 create onBuildComplete after spawn,
        // including SpecialPowerCreate::startPowerRecharge.
        on_build_complete(self, unit_id, effects);
        self.unit_ready_events = self.unit_ready_events.saturating_add(1);
        Ok(())
    }

    /// Existing VoiceCreated presentation, independent of the two original
    /// Player/AI notification points used by SpawnBehavior and ProductionUpdate.
    pub(crate) fn notify_unit_production_presentation(
        &mut self,
        unit_id: ObjectId,
        _template_name: &str,
    ) {
        let Some(unit) = self.objects.get(&unit_id) else {
            return;
        };
        let team = unit.team;
        let pos = unit.get_position();
        let local = self
            .local_player_id()
            .and_then(|id| self.players.get(&id))
            .is_some_and(|p| p.is_alive && p.team == team);
        // C++ getVoiceCreated() — authored Voice.ini name, not the slot token.
        if let Some(event) = crate::game_logic::audio_dispatch_impl::resolve_receiving_unit_voice(
            unit.get_template(),
            crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Created,
        ) {
            self.queue_audio_event(
                AudioEventRequest::new(&event)
                    .with_object(unit_id)
                    .with_position(pos)
                    .with_priority(140),
            );
        }
        let _ = local;
    }

    /// C++ DozerAIUpdate / ProductionUpdate ACTIVELY_CONSTRUCTING residual.
    ///
    /// - Dozers get the bit only while Constructing/Repairing **and at the dock**
    ///   (DozerAIUpdate.cpp:511/670). Driving to the site stays un-animated.
    /// - Factories with non-empty production queue get the bit set
    /// - Cleared when idle / empty queue
    pub fn update_actively_constructing_model_conditions(&mut self) {
        use crate::game_logic::host_enum_table_residual::actively_constructing_model_bit;
        let ac_mask = 1u128 << actively_constructing_model_bit();
        let mut updates = 0u32;
        // Only workers / producers / objects already carrying the bit — skip the
        // rest of Lone Eagle's ~900 decorative props each frame.
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && (o.can_construct()
                        || o.building_data
                            .as_ref()
                            .map(|b| !b.production_queue.is_empty())
                            .unwrap_or(false)
                        || (o.model_condition_bits & ac_mask) != 0)
            })
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            use generals_sim::dozer::{DozerBuildSubTask, DozerTask};
            let is_dozer_building = (obj.dozer_tasks.action_is_running(DozerTask::Build)
                && obj.dozer_tasks.build_sub_task == DozerBuildSubTask::DoBuildAtDock)
                || obj.dozer_tasks.action_is_running(DozerTask::Repair);
            let is_producing = obj
                .building_data
                .as_ref()
                .map(|b| !b.production_queue.is_empty())
                .unwrap_or(false);
            let want = is_dozer_building || is_producing;
            // Cheap edge: always set to desired state (idempotent bit ops).
            let bit_before = obj.model_condition_bits;
            obj.set_actively_constructing(want);
            if obj.model_condition_bits != bit_before {
                updates = updates.saturating_add(1);
            }
        }
        if updates > 0 {
            self.actively_constructing_updates =
                self.actively_constructing_updates.saturating_add(updates);
        }
    }

    /// C++ BuildAssistant::sellObject residual — start multi-frame sell process.

    /// Object::setDisabled(DISABLED_UNMANNED) calls Object::kill for a
    /// non-drone whose template has a matching CARBOMB weapon set. Any
    /// explosion is produced by the object's authored death modules.
    pub fn maybe_detonate_carbomb_on_unmanned(&mut self, vehicle_id: ObjectId) -> generals_sim::GameLogicResult<bool> {
        self.maybe_detonate_carbomb_on_unmanned_with_effects(vehicle_id, &mut Default::default())
    }

    pub(crate) fn maybe_detonate_carbomb_on_unmanned_with_effects(
        &mut self,
        vehicle_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let dead_man = self.objects.get(&vehicle_id).is_some_and(|object| {
            object.is_alive()
                && !object.is_kind_of(KindOf::Drone)
                && object.authors_carbomb_weapon_set()
        });
        if !dead_man {
            return Ok(false);
        }
        if let Some(object) = self.objects.get_mut(&vehicle_id) {
            if !object.status.disabled_unmanned {
                object.apply_kill_pilot_unmanned_at_frame(
                    &mut self.health_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.frame,
                );
            }
        }
        self.admit_host_radar_disabled_edges(vehicle_id);
        self.detonate_unmanned_carbomb_with_effects(vehicle_id, effects)
    }

    /// Object::setDisabledUntil invokes the dead-man switch before onDisabledEdge.
    pub(in crate::game_logic) fn detonate_unmanned_carbomb_with_effects(
        &mut self,
        vehicle_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(object) = self.objects.get(&vehicle_id) else { return Ok(false) };
        let birth = std::sync::Arc::downgrade(&object.visual_draw_identity_token);
        if let Some(source) = object.last_damage_source.filter(|id| self.objects.get(id).is_some()) {
            self.score_the_kill_experience_with_effects_and_interpreter(
                source, vehicle_id, None, effects,
            )?;
        }
        if !self.object_birth_matches(vehicle_id, &birth) {
            return Ok(false);
        }
        let ok = self.apply_owned_kill_with_effects(
            vehicle_id,
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            effects,
        )?.is_some();
        if ok {
            self.carbomb_unmanned_detonations = self.carbomb_unmanned_detonations.saturating_add(1);
        }
        Ok(ok)
    }

    /// C++ `OverchargeBehavior::enable(FALSE)`: PowerPlantUpdate owns rod
    /// model conditions, then the controlling player's exact ThingTemplate
    /// EnergyBonus is removed.  Callers provide the typed values captured
    /// from the same authoritative template that enabled the behavior.
    fn disable_overcharge_object(
        &mut self,
        object_id: ObjectId,
        energy_bonus: i32,
        has_power_plant_update: bool,
    ) -> bool {
        if !self.objects.get(&object_id).is_some_and(|obj| obj.overcharge_enabled) {
            return false;
        }
        if has_power_plant_update {
            let _ = self.retract_power_plant_rods(object_id);
        }
        let Some(object) = self.change_object_power_bonus(object_id, energy_bonus.wrapping_neg()) else {
            return false;
        };
        object.set_overcharge_enabled(false);
        true
    }

    /// C++ OverchargeBehavior::toggle / enable residual.
    ///
    /// Object INI `OverchargeBehavior` is the only authority gate.  A China
    /// name, `PowerPlant` KindOf, or a legacy fixed +5 value cannot authorize
    /// this action.  C++ does not reject an enable click at the health
    /// threshold; the active behavior checks it after its next drain update.
    pub fn toggle_overcharge_object(&mut self, object_id: ObjectId) -> bool {
        let Some((energy_bonus, has_power_plant_update, was_active)) =
            self.objects.get(&object_id).and_then(|obj| {
                (obj.is_alive() && obj.thing().template.supports_overcharge()).then(|| {
                    (
                        obj.thing().template.energy_bonus.unwrap_or(0),
                        obj.thing().template.power_plant_update.is_some(),
                        obj.overcharge_enabled,
                    )
                })
            })
        else {
            return false;
        };

        let changed = if was_active {
            self.disable_overcharge_object(object_id, energy_bonus, has_power_plant_update)
        } else {
            // C++ walks every PowerPlantUpdate interface before it adds the
            // power bonus.  This route is deliberately optional: an authored
            // OverchargeBehavior without PowerPlantUpdate still toggles.
            if has_power_plant_update {
                let _ = self.begin_power_plant_rods_extend(object_id);
            }
            // No click-time health threshold: C++ evaluates the strict `<`
            // threshold only in OverchargeBehavior::update after damage.
            let Some(object) = self.change_object_power_bonus(object_id, energy_bonus) else {
                return false;
            };
            object.set_overcharge_enabled(true);
            true
        };
        if changed {
            self.overcharge_toggles = self.overcharge_toggles.saturating_add(1);
        }
        changed
    }

    /// C++ OverchargeBehavior::update residual — drain HP while the typed
    /// behavior is active, then evaluate its authored strict health threshold.
    pub fn update_overcharge_drain(&mut self, dt: f32) -> generals_sim::GameLogicResult<()> {
        self.update_overcharge_drain_with_effects(dt, &mut Default::default())
    }

    pub(crate) fn update_overcharge_drain_with_effects(
        &mut self,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if dt <= 0.0 {
            return Ok(());
        }
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, object)| object.overcharge_enabled)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let Some((behavior, energy_bonus, has_power_plant_update)) =
                self.objects.get(&id).and_then(|obj| {
                    obj.thing().template.overcharge_behavior.map(|behavior| {
                        (
                            behavior,
                            obj.thing().template.energy_bonus.unwrap_or(0),
                            obj.thing().template.power_plant_update.is_some(),
                        )
                    })
                })
            else {
                // An old snapshot or malformed template must not keep an
                // active effect when it cannot revalidate the source module.
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.set_overcharge_enabled(false);
                }
                continue;
            };

            let (dead, below_threshold) = {
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                if !obj.is_alive() {
                    (true, false)
                } else {
                    // C++ reads BodyModule::getMaxHealth directly; do not
                    // synthesize a 1 HP minimum for malformed/zero-body data.
                    let max_health = obj.max_health.max(0.0);
                    // C++ computes this once per 30 Hz logic frame.  This
                    // host receives seconds, so the equivalent is max × rate
                    // × dt and retains the parsed per-template rate.
                    let damage = max_health * behavior.health_percent_to_drain_per_second * dt;
                    if damage > 0.0 {
                        // C++ explicitly issues DAMAGE_PENALTY here, rather
                        // than the generic unresistable residual damage type.
                        let _ = {
                            let owned_victim_id = obj.id;
                            let owned_damage_type = crate::game_logic::combat::DamageType::Penalty;
                            self.apply_residual_damage_owned_with_effects(owned_victim_id, damage, Some(id), owned_damage_type, crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(owned_damage_type), None, effects)
                        }?;
                    }
                    self.overcharge_drain_ticks = self.overcharge_drain_ticks.saturating_add(1);
                    let Some(obj) = self.objects.get(&id) else {
                        continue;
                    };
                    (
                        !obj.is_alive() || obj.health.current <= 0.0,
                        obj.health.current
                            < max_health * behavior.not_allowed_when_health_below_percent,
                    )
                }
            };

            // `OverchargeBehavior::update` only calls enable(FALSE) through
            // this strict post-damage threshold.  With retail's 0% threshold,
            // a lethal hit instead keeps the module active until normal Object
            // deletion, where C++ `onDelete` removes its power bonus.  Removing
            // it here would incorrectly turn that 0% case into an exhaustion
            // branch and retract rods before the death path owns the object.
            if below_threshold {
                let (pos, local) = self
                    .objects
                    .get(&id)
                    .map(|obj| {
                        let local = obj
                            .owner_player_id
                            .is_some_and(|pid| self.is_local_player(pid));
                        (obj.get_position(), local)
                    })
                    .unwrap_or((glam::Vec3::ZERO, false));
                let _ = self.disable_overcharge_object(id, energy_bonus, has_power_plant_update);
                // C++ posts OverchargeExhausted only through the authored
                // threshold branch.  Destruction itself is cleaned up by
                // onDelete and is not an exhaustion message at the 0% default.
                self.overcharge_exhaustions = self.overcharge_exhaustions.saturating_add(1);
                if local {
                    self.queue_radar_message_at(
                        "GUI:OverchargeExhausted",
                        pos,
                        radar_notifications::RadarKind::Generic,
                    );
                    self.host_create_radar_event(
                        pos,
                        game_engine::common::system::radar::RadarEventType::Information,
                    );
                }
            }
            if dead {
                let _ = self.mark_object_for_destruction_with_effects(id, None, effects);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;
    use crate::game_logic::{
        GameLogic, KindOf, ObjectId, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata,
        Team, ThingTemplate,
    };
    use generals_sim::eva::EvaEvent;

    #[test]
    fn campaign_ally_superweapon_is_ally_not_enemy() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "Local", true);
        let china = Player::new(1, Team::China, "China", false);
        local.set_map_relationship(1, game_engine::common::game_common::Relationship::Allies);
        logic.add_player(local);
        logic.add_player(china);

        logic.try_eva_superweapon_detected_kind(Some(1), Team::China, "nuke");

        let events = logic.take_eva_requests();
        assert!(
            events
                .iter()
                .any(|e| *e == EvaEvent::SuperweaponDetectedAllyNuke),
            "{events:?}"
        );

        let _ = logic.take_eva_requests();
        logic.try_eva_superweapon_launched_owned(
            Some(1),
            Team::China,
            HostSuperweaponKind::NuclearMissile,
        );
        let events = logic.take_eva_requests();
        assert!(
            events
                .iter()
                .any(|e| *e == EvaEvent::SuperweaponLaunchedAllyNuke),
            "{events:?}"
        );

        let _ = logic.take_eva_requests();
        logic.try_eva_superweapon_ready_for_player(1, "ChinaNuclearMissileLauncher");
        let events = logic.take_eva_requests();
        assert!(
            events
                .iter()
                .any(|e| *e == EvaEvent::SuperweaponReadyAllyNuke),
            "{events:?}"
        );
    }

    #[test]
    fn same_faction_other_player_superweapon_is_ally_not_own() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "Local", true);
        let mut ally = Player::new(1, Team::USA, "Ally", false);
        local.alliance_team = 1;
        ally.alliance_team = 1;
        logic.add_player(local);
        logic.add_player(ally);

        logic.try_eva_superweapon_detected_kind(Some(1), Team::USA, "particle");

        let events = logic.take_eva_requests();
        assert!(
            events
                .iter()
                .any(|e| *e == EvaEvent::SuperweaponDetectedAllyParticleCannon),
            "{events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| *e == EvaEvent::SuperweaponDetectedOwnParticleCannon),
            "{events:?}"
        );
    }

    #[test]
    fn same_faction_ally_beacon_detected() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "Local", true);
        let mut ally = Player::new(1, Team::USA, "Ally", false);
        local.alliance_team = 1;
        ally.alliance_team = 1;
        logic.add_player(local);
        logic.add_player(ally);
        logic.try_eva_beacon_detected(1);
        assert!(logic.eva_beacon_detected > 0);
        let events = logic.take_eva_requests();
        assert!(
            events.iter().any(|e| *e == EvaEvent::BeaconDetected),
            "{events:?}"
        );
    }

    #[test]
    fn campaign_ally_hero_detection_skipped() {
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "Local", true);
        let china = Player::new(1, Team::China, "China", false);
        local.set_map_relationship(1, game_engine::common::game_common::Relationship::Allies);
        logic.add_player(local);
        logic.add_player(china);
        let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
        lotus.capture_power = crate::game_logic::CapturePowerKind::BlackLotus;
        lotus
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Hero)
            .set_health(100.0);
        logic
            .templates
            .insert("ChinaInfantryBlackLotus".into(), lotus);
        let id = logic
            .create_object_for_player("ChinaInfantryBlackLotus", 1, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("ally lotus");
        logic.try_eva_hero_detected(id);
        assert!(logic.eva_hero_detected == 0);
    }

    #[test]
    fn fire_stealth_discover_skips_hero_eva_when_detector_not_local() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.add_player(Player::new(1, Team::China, "China", false));
        logic.add_player(Player::new(2, Team::GLA, "GLA", false));
        let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
        lotus.capture_power = crate::game_logic::CapturePowerKind::BlackLotus;
        lotus
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Hero)
            .set_health(100.0);
        logic
            .templates
            .insert("ChinaInfantryBlackLotus".into(), lotus);
        let mut det_t = ThingTemplate::new("GLAVehicleRadarVan");
        det_t.add_kind_of(KindOf::Vehicle).set_health(200.0);
        logic.templates.insert("GLAVehicleRadarVan".into(), det_t);
        let hero = logic
            .create_object_for_player("ChinaInfantryBlackLotus", 1, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("lotus");
        let det = logic
            .create_object_for_player("GLAVehicleRadarVan", 2, glam::Vec3::new(5.0, 0.0, 0.0))
            .expect("ai detector");
        logic.fire_stealth_discover_feedback(hero, &[det]);
        assert!(
            logic.eva_hero_detected == 0,
            "AI detector revealing an enemy hero must not announce to local"
        );
    }

    #[test]
    fn fire_stealth_discover_enemy_hero_eva_throttled_by_try_event() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.add_player(Player::new(1, Team::China, "China", false));
        let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
        lotus.capture_power = crate::game_logic::CapturePowerKind::BlackLotus;
        // StealthUpdate EnemyDetectionEvaEvent: the EVA name comes from the
        // admitted module (StealthUpdate.cpp), never the template name.
        lotus.stealth_enemy_detection_eva = Some("EnemyBlackLotusDetected".into());
        lotus
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Hero)
            .set_health(100.0);
        logic
            .templates
            .insert("ChinaInfantryBlackLotus".into(), lotus);
        let mut det_t = ThingTemplate::new("AmericaVehicleHumvee");
        det_t.add_kind_of(KindOf::Vehicle).set_health(200.0);
        logic.templates.insert("AmericaVehicleHumvee".into(), det_t);
        let hero_a = logic
            .create_object_for_player("ChinaInfantryBlackLotus", 1, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("lotus a");
        let hero_b = logic
            .create_object_for_player(
                "ChinaInfantryBlackLotus",
                1,
                glam::Vec3::new(40.0, 0.0, 0.0),
            )
            .expect("lotus b");
        let det = logic
            .create_object_for_player("AmericaVehicleHumvee", 0, glam::Vec3::new(5.0, 0.0, 0.0))
            .expect("local detector");
        logic.fire_stealth_discover_feedback(hero_a, &[det]);
        assert!(logic.eva_hero_detected > 0);
        // The admitted StealthUpdate EnemyDetectionEvaEvent is an authored name,
        // so it is delivered as a named operation, not a typed EvaEvent request.
        let events = logic.eva_announcements.take_delivery().operations;
        assert!(
            events.iter().any(|e| *e
                == crate::game_logic::host_eva_log::EvaOperation::RequestNamed(
                    "EnemyBlackLotusDetected".into()
                )),
            "{events:?}"
        );
        let before = logic.eva_hero_detected;
        logic.fire_stealth_discover_feedback(hero_b, &[det]);
        assert_eq!(
            logic.eva_hero_detected, before,
            "second hero in one scan must be throttled by Radar tryEvent"
        );
    }

    fn particle_cannon_module(required_science: Option<&str>) -> SpecialPowerModuleMetadata {
        SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_ParticleCannon".into()),
            module_kind: SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: "SuperweaponParticleCannon".into(),
            special_power_template_id: 1,
            command_power: Some(crate::command_system::SpecialPowerType::ParticleCannon),
            reload_time_frames: 300,
            required_science: required_science.map(str::to_string),
            public_timer: true,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
        }
}

    fn spawn_local_particle_cannon(
        logic: &mut GameLogic,
        required_science: Option<&str>,
    ) -> ObjectId {
        if !logic.players.contains_key(&0) {
            logic.add_player(Player::new(0, Team::USA, "Local", true));
        }
        let mut template = ThingTemplate::new("AmericaParticleUplinkCannon");
        template
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSSuperweapon)
            .set_health(4000.0);
        template
            .special_power_modules
            .push(particle_cannon_module(required_science));
        logic
            .templates
            .insert("AmericaParticleUplinkCannon".into(), template);
        let id = logic
            .create_object_for_player("AmericaParticleUplinkCannon", 0, glam::Vec3::ZERO)
            .expect("puc");
        if let Some(obj) = logic.host_object_mut(id) {
            obj.template_mut().special_power_modules.clear();
            obj.template_mut()
                .special_power_modules
                .push(particle_cannon_module(required_science));
        }
        logic.clear_eva_science_hidden_latch(id);
        id
    }

    #[test]
    fn superweapon_ready_skips_hidden_by_script_timer() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.hide_script_superweapon_object_for_test(ObjectId(1));
        logic.try_eva_superweapon_ready(ObjectId(1), Team::USA, "AmericaParticleUplinkCannon");
        assert!(
            logic.eva_superweapon_ready == 0,
            "hideObjectSuperweaponDisplayByScript must skip SuperweaponReady EVA"
        );
    }

    #[test]
    fn superweapon_ready_ignores_global_display_hide() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        let source_id = spawn_local_particle_cannon(&mut logic, None);
        assert!(logic.is_object_locally_controlled(source_id));
        logic.set_script_superweapon_display_enabled_for_test(false);
        logic.try_eva_superweapon_ready(source_id, Team::USA, "AmericaParticleUplinkCannon");
        assert!(
            logic.eva_superweapon_ready > 0,
            "global m_superweaponHiddenByScript is draw-only"
        );
        let events = logic.take_eva_requests();
        assert!(
            events
                .iter()
                .any(|e| *e == EvaEvent::SuperweaponReadyOwnParticleCannon),
            "{events:?}"
        );
    }

    #[test]
    fn superweapon_ready_skips_hidden_by_science_and_never_clears() {
        let mut logic = GameLogic::new();
        let id = spawn_local_particle_cannon(&mut logic, Some("SCIENCE_ParticleCannonTest"));
        logic.on_structure_superweapon_creation(id);
        assert!(
            logic.eva_science_hidden_latched(id),
            "creation without RequiredScience must latch hiddenByScience"
        );
        assert!(logic
            .players
            .get_mut(&0)
            .unwrap()
            .unlock_science("SCIENCE_ParticleCannonTest"));
        let _ = logic.take_eva_requests();
        logic.try_eva_superweapon_ready_for_source(id);
        assert!(
            logic.eva_superweapon_ready == 0,
            "m_hiddenByScience never clears after later science grant"
        );
    }

    #[test]
    fn superweapon_ready_announces_when_science_owned_at_creation() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        assert!(logic
            .players
            .get_mut(&0)
            .unwrap()
            .unlock_science("SCIENCE_ParticleCannonTest"));
        let id = spawn_local_particle_cannon(&mut logic, Some("SCIENCE_ParticleCannonTest"));
        logic.on_structure_superweapon_creation(id);
        let _ = logic.take_eva_requests();
        logic.try_eva_superweapon_ready_for_source(id);
        assert!(logic.eva_superweapon_ready > 0);
        let events = logic.take_eva_requests();
        assert!(
            events
                .iter()
                .any(|e| *e == EvaEvent::SuperweaponReadyOwnParticleCannon),
            "{events:?}"
        );
    }

    #[test]
    fn superweapon_ready_resumes_after_script_show() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.hide_script_superweapon_object_for_test(ObjectId(1));
        logic.try_eva_superweapon_ready(ObjectId(1), Team::USA, "AmericaParticleUplinkCannon");
        assert!(logic.eva_superweapon_ready == 0);
        logic.restore_script_superweapon_hidden_objects([]);
        logic.try_eva_superweapon_ready(ObjectId(1), Team::USA, "AmericaParticleUplinkCannon");
        assert!(logic.eva_superweapon_ready > 0);
    }

    #[test]
    fn superweapon_ready_for_player_skips_when_all_sources_hidden() {
        let mut logic = GameLogic::new();
        let id = spawn_local_particle_cannon(&mut logic, None);
        logic.hide_script_superweapon_object_for_test(id);
        logic.try_eva_superweapon_ready_for_player(0, "AmericaParticleUplinkCannon");
        assert!(
            logic.eva_superweapon_ready == 0,
            "shared-timer ready must skip when every matching object is hidden"
        );
    }

    #[test]
    fn superweapon_ready_suppressed_while_under_construction_then_announces_on_completion() {
        let mut logic = GameLogic::new();
        let id = spawn_local_particle_cannon(&mut logic, None);
        {
            let obj = logic.objects.get_mut(&id).unwrap();
            obj.status.under_construction = true;
            obj.authored_special_power_timers.clear();
            obj.authored_special_power_timers.insert(0, (0.05, 0));
            obj.special_power_cooldowns.clear();
            obj.refresh_special_power_aggregate_cooldown();
            assert!(!obj.special_power_ready);
        }
        let _ = logic.take_eva_requests();
        // Cooldown expires while still under construction: must NOT announce.
        logic.update_construction(&[id], 0.1).unwrap();
        assert_eq!(
            logic.eva_superweapon_ready, 0,
            "C++ InGameUI.cpp:3535 suppresses ready EVA while UNDER_CONSTRUCTION"
        );
        assert!(logic.objects.get(&id).unwrap().special_power_ready);
        // Construction completes: next tick must announce once, not lose the edge.
        logic.objects.get_mut(&id).unwrap().status.under_construction = false;
        logic.update_construction(&[id], 0.1).unwrap();
        assert_eq!(
            logic.eva_superweapon_ready, 1,
            "ready EVA must fire once after construction finishes"
        );
        let events = logic.take_eva_requests();
        assert!(
            events
                .iter()
                .any(|e| *e == EvaEvent::SuperweaponReadyOwnParticleCannon),
            "{events:?}"
        );
        // Subsequent ticks must not re-announce while still ready.
        logic.update_construction(&[id], 0.1).unwrap();
        assert_eq!(logic.eva_superweapon_ready, 1);
    }

    #[test]
    fn multi_superweapon_object_announces_each_module_independently_on_its_own_timer() {
        let mut logic = GameLogic::new();
        let id = spawn_local_particle_cannon(&mut logic, None);
        {
            let obj = logic.host_object_mut(id).unwrap();
            let mut nuke_module = particle_cannon_module(None);
            nuke_module.source_index = 1;
            nuke_module.special_power_template = "SuperweaponNeutronMissile".into();
            nuke_module.command_power =
                Some(crate::command_system::SpecialPowerType::NuclearMissile);
            obj.template_mut().special_power_modules.push(nuke_module);
            obj.authored_special_power_timers.clear();
            // Module 0 (ParticleCannon) ready in 0.05s; Module 1 (NuclearMissile) ready in 0.25s.
            obj.authored_special_power_timers.insert(0, (0.05, 0));
            obj.authored_special_power_timers.insert(1, (0.25, 0));
            obj.refresh_special_power_aggregate_cooldown();
            assert!(!obj.special_power_ready);
        }
        let _ = logic.take_eva_requests();

        // Tick 1 (0.10s): ParticleCannon becomes ready while NuclearMissile still has 0.15s left.
        // C++ InGameUI.cpp:3503-3617 announces ParticleCannon immediately without waiting for module 1.
        logic.update_construction(&[id], 0.1).unwrap();
        assert!(
            !logic.objects.get(&id).unwrap().special_power_ready,
            "aggregate readiness is still false while module 1 is reloading"
        );
        assert_eq!(logic.eva_superweapon_ready, 1);
        assert_eq!(
            logic.take_eva_requests(),
            vec![EvaEvent::SuperweaponReadyOwnParticleCannon]
        );

        // Tick 2 (0.10s): ParticleCannon stays latched, NuclearMissile still has 0.05s left.
        logic.update_construction(&[id], 0.1).unwrap();
        assert_eq!(logic.eva_superweapon_ready, 1);
        assert!(logic.take_eva_requests().is_empty());

        // Tick 3 (0.10s): NuclearMissile becomes ready and announces its own family!
        logic.update_construction(&[id], 0.1).unwrap();
        assert_eq!(logic.eva_superweapon_ready, 2);
        assert_eq!(
            logic.take_eva_requests(),
            vec![EvaEvent::SuperweaponReadyOwnNuke]
        );

        // Re-arm only ParticleCannon: latch resets for module 0 only, then re-announces once ready.
        logic
            .objects
            .get_mut(&id)
            .unwrap()
            .authored_special_power_timers
            .insert(0, (0.05, 0));
        logic.update_construction(&[id], 0.02).unwrap();
        assert!(logic.take_eva_requests().is_empty());
        logic.update_construction(&[id], 0.05).unwrap();
        assert_eq!(logic.eva_superweapon_ready, 3);
        assert_eq!(
            logic.take_eva_requests(),
            vec![EvaEvent::SuperweaponReadyOwnParticleCannon]
        );
    }

    #[test]
    fn baikonur_rocket_does_not_announce_nuke_ready_or_launched_eva() {
        let mut logic = GameLogic::new();
        let mut player = Player::new(0, Team::China, "Local", true);
        player.reset_shared_special_power_timer(
            &crate::command_system::SpecialPowerType::BaikonurRocket,
            0.05,
        );
        logic.add_player(player);
        let _ = logic.take_eva_requests();
        logic.tick_shared_special_power_timers(0.1);
        assert_eq!(
            logic.eva_superweapon_ready, 0,
            "BaikonurRocket must not fire NuclearMissile ready EVA"
        );
        assert!(
            GameLogic::classify_superweapon_eva_power(
                &crate::command_system::SpecialPowerType::BaikonurRocket
            )
            .is_none(),
            "C++ SpecialPowerModule.cpp:545 excludes SPECIAL_LAUNCH_BAIKONUR_ROCKET from nuke EVA"
        );
    }
}

#[cfg(test)]
#[path = "construction_ui_tests.rs"]
mod construction_ui_tests;

impl GameLogic {
    fn finish_structure_construction_from_builder(
        &mut self,
        structure_id: ObjectId,
        source_builder: Option<ObjectId>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        mut observe_prepared: impl FnMut(&GameLogic, ObjectId),
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self
            .objects
            .get(&structure_id)
            .is_some_and(|object| object.construction_power_admitted)
        {
            return Ok(());
        }
        let Some(object) = self.objects.get(&structure_id) else {
            return Ok(());
        };
        let birth = std::sync::Arc::clone(&object.visual_draw_identity_token);
        let builder = source_builder.or(object.builder_id).and_then(|id| {
            self.objects
                .get(&id)
                .map(|actor| (id, std::sync::Arc::clone(&actor.visual_draw_identity_token)))
        });
        if source_builder.is_some() && builder.is_none() {
            return Err(generals_sim::GameLogicError::Configuration(
                "Construction builder missing before callbacks".into(),
            ));
        }
        let stable = |world: &GameLogic| -> generals_sim::GameLogicResult<()> {
            if !world.objects.get(&structure_id).is_some_and(|object| {
                std::sync::Arc::ptr_eq(&birth, &object.visual_draw_identity_token)
            }) || builder.as_ref().is_some_and(|(id, birth)| {
                !world.objects.get(id).is_some_and(|actor| {
                    std::sync::Arc::ptr_eq(birth, &actor.visual_draw_identity_token)
                })
            }) {
                return Err(generals_sim::GameLogicError::Configuration(
                    "Construction lifetime changed during completion callbacks".into(),
                ));
            }
            Ok(())
        };
        // Complete the inline status callback before model/player/Create callbacks.
        let now = self.frame.max(1);
        self.set_object_under_construction_with_effects(structure_id, false, ui);
        stable(self)?;
        if let Some(object) = self.objects.get_mut(&structure_id) {
            object.status.reconstructing = false;
        }
        self.finish_building_sound(structure_id); // CPP539-548 before construction model clear
        let Some(obj) = self.objects.get_mut(&structure_id) else {
            return Ok(());
        };
        obj.status.reconstructing = false;
        obj.clear_under_construction_model_conditions();
        obj.construction_percent = 1.0;
        // Setting COMPLETE refreshes damage visuals from canonical body HP,
        // after construction model flags have been cleared (CPP544-559).
        obj.set_construction_complete_condition_at(now);
        observe_prepared(self, structure_id);
        let rebuilding = builder
            .as_ref()
            .and_then(|(id, _)| self.objects.get(id))
            .is_some_and(|actor| actor.dozer_tasks.construct_is_rebuild);
        let owner_and_rebuild = self
            .objects
            .get(&structure_id)
            .and_then(|object| object.owner_player_id)
            .map(|owner| (owner, rebuilding));
        if let Some((owner, rebuilding)) = owner_and_rebuild {
            self.complete_owned_structure_player_with_effects(
                structure_id,
                owner,
                rebuilding,
                interpreter,
                ui,
            )?;
            stable(self)?;
        }
        // DozerAIUpdate: owning Academy observes completed Player/AI effects
        // before any CreateModule callback. Re-resolve after synchronous scripts.
        if let Some((owner, _)) = owner_and_rebuild {
            if let Some(object) = self.objects.get(&structure_id) {
                let mask =
                    crate::game_logic::host_radar_stealth_vision_residual::live_object_kind_of_cpp_mask(
                        object.thing().template.kind_of.iter(),
                    );
                let tunnel = object.is_tunnel_network;
                if let Some(player) = self.players.get_mut(&owner) {
                    player
                        .academy_stats
                        .record_production_at(mask, tunnel, self.frame);
                }
            }
        }
        if owner_and_rebuild.is_some() {
            let Some(obj) = self.objects.get_mut(&structure_id) else {
                return Ok(());
            };
            // C++ SpecialPowerModule ctor (SpecialPowerModule.cpp:88-94) skips
            // startPowerRecharge while UNDER_CONSTRUCTION; construction completion
            // resolves that skip, so non-SharedNSync, non-StartsPaused modules
            // begin their authored ReloadTime countdown here.
            let arm_recharge: Vec<(crate::command_system::SpecialPowerType, u32)> = obj
                .thing()
                .template
                .special_power_modules
                .iter()
                .filter(|module| !module.starts_paused && !module.shared_n_sync)
                .filter_map(|module| {
                    module
                        .command_power
                        .clone()
                        .map(|power| (power, module.reload_time_frames))
                })
                .collect();
            for (power, frames) in arm_recharge {
                obj.start_power_recharge_with_frames(&power, frames);
            }
            // C++ CreateModules onBuildComplete (Preorder/GrantUpgrade/LockWeapon/SP/Supply).
            self.apply_create_modules_on_build_complete_with_effects_checked(
                structure_id,
                interpreter,
                ui,
            )?;
            stable(self)?;
        }
        if let Some(object) = self.objects.get_mut(&structure_id) {
            object.handle_partition_cell_maintenance_with_partition_owner(
                &mut self.partition_manager,
            );
            object.stamp_partition_value_threat_with_partition_owner(&mut self.partition_manager);
        }
        // C++ Object::updateUpgradeModules after UNDER_CONSTRUCTION clears
        // (DozerAIUpdate.cpp:539-591 / Object.cpp:2410-2438).
        self.apply_researched_player_upgrades_to_object_with_interpreter(
            structure_id,
            interpreter,
            ui,
        );
        stable(self)?;
        let object = self
            .objects
            .get(&structure_id)
            .expect("validated completion birth");
        let (team, pos, name) = (
            object.team,
            object.get_position(),
            // C++ getTemplate()->getDisplayName(); the unauthored default
            // (the template name) counts as empty.
            Some(object.get_template().display_name.clone())
                .filter(|label| !label.is_empty() && label != &object.template_name)
                .unwrap_or_default(),
        );
        let template_name = object.template_name.clone();
        let local = builder
            .as_ref()
            .map(|(id, _)| self.is_object_locally_controlled(*id))
            .unwrap_or_else(|| {
                self.local_player_id()
                    .and_then(|id| self.players.get(&id))
                    .is_some_and(|p| p.is_alive && p.team == team)
            });
        if !local {
            self.structure_complete_events = self.structure_complete_events.saturating_add(1);
            return Ok(());
        }
        // C++ DozerAIUpdate complete residual: DOZER:ConstructionComplete +
        // VoiceTaskComplete on dozer + RADAR_EVENT_CONSTRUCTION.
        // C++ DozerAIUpdate.cpp:601-611: format(fetch("DOZER:ConstructionComplete"),
        // displayName), or INI:MissingDisplayName formatted with the template name.
        let object_name = if name.is_empty() {
            generals_presentation::events::TextArg::Format(
                "INI:MissingDisplayName".to_string(),
                vec![generals_presentation::events::TextArg::Literal(template_name)],
            )
        } else {
            generals_presentation::events::TextArg::Label(name)
        };
        self.queue_radar_label_at(
            "DOZER:ConstructionComplete",
            vec![object_name],
            pos,
            radar_notifications::RadarKind::Generic,
        );
        // CPP607 VoiceTaskComplete belongs to this exact builder, never a proximity scan.
        if let Some((did, _)) = builder.as_ref() {
            if let Some(object) = self.objects.get(did) {
                let pos = object.get_position();
                if let Some(event) = resolve_dozer_voice_task_complete(object.get_template()) {
                    self.queue_audio_event(
                        AudioEventRequest::new(&event)
                            .with_object(*did)
                            .with_position(pos)
                            .with_priority(155),
                    );
                }
            }
        }
        self.host_create_radar_event(
            pos,
            game_engine::common::system::radar::RadarEventType::Construction,
        );
        self.radar_construction_events = self.radar_construction_events.saturating_add(1);
        self.structure_complete_events = self.structure_complete_events.saturating_add(1);

        Ok(())
    }

    pub(in crate::game_logic) fn notify_structure_construction_complete_from_builder_with_effects(
        &mut self,
        structure_id: ObjectId,
        builder: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.finish_structure_construction_from_builder(
            structure_id,
            Some(builder),
            None,
            |_, _| {},
            effects,
        )
    }
}
