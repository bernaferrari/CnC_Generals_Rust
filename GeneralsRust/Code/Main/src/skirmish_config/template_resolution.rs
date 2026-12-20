//! PlayerTemplate validation and exact/observer/random selection resolution.

use super::*;

/// Resolved one-time C++ GameSlot selection ready to bind into Main GameLogic.
///
/// The borrow keeps all validation/re-resolution above `start_new_game`; no
/// map or player mutation may begin until every occupied slot has a concrete,
/// valid PlayerTemplate identity.
#[derive(Clone, Copy)]
pub(super) struct ResolvedSkirmishColor {
    pub(super) index: i32,
    pub(super) rgb: (u8, u8, u8),
    pub(super) night_rgb: (u8, u8, u8),
}
pub(super) struct ResolvedSkirmishEntry<'a> {
    pub(super) slot: &'a SkirmishSlotConfig,
    pub(super) player_template: PlayerTemplateIdentity,
    pub(super) team: Team,
    pub(super) color: Option<ResolvedSkirmishColor>,
}

fn validate_skirmish_template(
    template: &game_engine::common::rts::player_template::PlayerTemplate,
) -> Result<Team, String> {
    // C++ GameLogic.cpp:1720-1723: occupied observer slots are valid and
    // get a permanent map reveal. Random-side lists still exclude them.
    if template.is_observer() {
        return Ok(Team::Neutral);
    }
    // C++ `PopulatePlayerTemplateComboBox` and `populateRandomSideAndColor`
    // both exclude entries with no starting building.
    if template.get_starting_building().trim().is_empty() {
        return Err(format!(
            "PlayerTemplate '{}' has no Skirmish StartingBuilding",
            template.get_name()
        ));
    }

    // C++ GameLogic.cpp:713-721 rejects authored Challenge personas that
    // start locked; a failed ChallengeMode load fails closed for General names.
    if game_engine::common::ini::ini_challenge_generals::get_authored_general_by_template_name(
        template.get_name(),
    )
    .is_some_and(|general| !general.is_starting_enabled())
    {
        return Err(format!(
            "PlayerTemplate '{}' is a locked General persona",
            template.get_name()
        ));
    }

    PlayerTemplateIdentity::team_for_template(template).ok_or_else(|| {
        format!(
            "PlayerTemplate '{}' has no supported USA/China/GLA base side",
            template.get_name()
        )
    })
}

pub(super) fn resolve_exact_skirmish_template_in(
    template_name: &str,
    template_index: i32,
    store: &game_engine::common::rts::player_template::PlayerTemplateStore,
) -> Result<(PlayerTemplateIdentity, Team), String> {
    let identity = PlayerTemplateIdentity::from_exact_indexed_name_in(
        template_name,
        template_index,
        store,
    )
    .ok_or_else(|| {
        format!(
            "selected Skirmish PlayerTemplate name/index pair is stale or missing: '{}' at {}",
            template_name, template_index
        )
    })?;
    let template = identity.resolve_in(store).ok_or_else(|| {
        format!(
            "selected Skirmish PlayerTemplate '{}' disappeared during validation",
            identity.template_name
        )
    })?;
    let team = validate_skirmish_template(template)?;
    Ok((identity, team))
}

#[cfg(test)]
pub(super) fn resolve_exact_skirmish_template(
    template_name: &str,
    template_index: i32,
) -> Result<(PlayerTemplateIdentity, Team), String> {
    game_engine::common::ini::ensure_player_templates_loaded();
    resolve_exact_skirmish_template_in(
        template_name,
        template_index,
        &game_engine::common::rts::player_template::get_player_template_store(),
    )
}

pub(super) fn resolve_observer_skirmish_template(
    store: &game_engine::common::rts::player_template::PlayerTemplateStore,
) -> Result<(PlayerTemplateIdentity, Team), String> {
    let identity = PlayerTemplateIdentity::from_exact_name_in("FactionObserver", store)
        .ok_or("occupied observer requires receiving FactionObserver definition")?;
    let template = identity
        .resolve_in(store)
        .ok_or("receiving FactionObserver disappeared")?;
    if !template.is_observer()
        || PlayerTemplateIdentity::team_for_template(template) != Some(Team::Neutral)
    {
        return Err("receiving FactionObserver is not a neutral observer template".into());
    }
    Ok((identity, Team::Neutral))
}

pub(super) fn random_skirmish_template_candidates_in(
    old_factions_only: bool,
    store: &game_engine::common::rts::player_template::PlayerTemplateStore,
) -> Vec<(PlayerTemplateIdentity, Team)> {
    store
        .iter()
        .enumerate()
        .filter_map(|(index, template)| {
            if old_factions_only && !template.is_old_faction() {
                return None;
            }
            if template.is_observer() {
                return None;
            }
            let template_index = i32::try_from(index).ok()?;
            let team = validate_skirmish_template(template).ok()?;
            Some((
                PlayerTemplateIdentity {
                    template_name: template.get_name().to_string(),
                    template_index: Some(template_index),
                },
                team,
            ))
        })
        .collect()
}

#[cfg(test)]
pub(super) fn random_skirmish_template_candidates(
    old_factions_only: bool,
) -> Vec<(PlayerTemplateIdentity, Team)> {
    game_engine::common::ini::ensure_player_templates_loaded();
    random_skirmish_template_candidates_in(
        old_factions_only,
        &game_engine::common::rts::player_template::get_player_template_store(),
    )
}

/// Resolve one C++ `PLAYERTEMPLATE_RANDOM` slot against the *already seeded*
/// GameLogic ADC stream.  `GameLogic.cpp:740-748` intentionally burns
/// `seed % 7` low-quality draws before it picks `RandomValue(0, 1000) % N`.
pub(super) fn resolve_random_skirmish_template(
    random_seed: u32,
    candidates: &[(PlayerTemplateIdentity, Team)],
    random: &mut game_engine::common::random_value::RandomState,
) -> Result<(PlayerTemplateIdentity, Team), String> {
    if candidates.is_empty() {
        return Err("no eligible PlayerTemplate is available for Random Skirmish selection".into());
    }

    for _ in 0..(random_seed % 7) {
        let _ = random.next_int(0, 1);
    }
    let candidate_index = (random.next_int(0, 1000) as usize) % candidates.len();
    Ok(candidates[candidate_index].clone())
}
