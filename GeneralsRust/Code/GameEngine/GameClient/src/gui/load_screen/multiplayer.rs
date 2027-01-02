//! Skirmish and multiplayer loading: the player rows and the local general.

use game_engine::common::ini::ini_multiplayer::with_multiplayer_settings;
use game_engine::common::rts::player_template::{PlayerTemplate, get_player_template_store};

use super::{LoadScreen, LoadScreenInitContext, LoadScreenSlotInitContext, MAX_LOAD_SCREEN_SLOTS};
use crate::game_text::GameText;
use crate::gui::challenge_generals::ChallengeGenerals;

impl LoadScreen<'_> {
    /// Start the faction music and fill in what the screen shows. Only
    /// occupied slots get a row, and a general without a portrait or text
    /// falls back to its faction's.
    pub fn begin_multiplayer(&mut self, context: &LoadScreenInitContext) -> LoadScreenInitContext {
        if !context.local_load_screen_music.is_empty() {
            // LoadScreen.cpp:1351: fade the old music out, the new one in.
            self.audio.stop_the_music_fade();
            self.audio.play_fading(&context.local_load_screen_music);
            self.audio.pump();
        }
        let mut view = context.clone();
        view.slots = multiplayer_slot_contexts(context);
        if view.local_general_portrait.is_none() {
            view.local_general_portrait = faction_logo(&context.local_template_name)
                .or_else(|| faction_logo(&context.local_side_name))
                .map(str::to_owned);
        }
        for text in [&mut view.local_general_name, &mut view.local_general_features] {
            if text.is_empty() {
                text.clone_from(&context.local_side_name);
            }
        }
        view
    }

    pub fn end_multiplayer(&mut self) {
        self.audio.stop_the_music_fade();
    }
}

pub fn load_screen_init_context_from_lobby(
    lobby: &crate::gui::skirmish_setup::SkirmishLobby,
    generals: &ChallengeGenerals,
) -> LoadScreenInitContext {
    use crate::gui::skirmish_setup::PLAYERTEMPLATE_MIN;
    let slots = (0..MAX_LOAD_SCREEN_SLOTS)
        .filter_map(|player_id| {
            let slot = lobby.get_slot(player_id)?;
            slot.is_occupied().then(|| {
                let template_id = slot.get_player_template();
                let store = get_player_template_store();
                let side_name = if template_id == PLAYERTEMPLATE_MIN {
                    GameText::fetch("GUI:Observer")
                } else {
                    usize::try_from(template_id)
                        .ok()
                        .and_then(|index| store.get_nth_player_template(index))
                        .map(|template| multiplayer_template_display_name(template, GameText::fetch))
                        .unwrap_or_else(|| GameText::fetch("GUI:Random"))
                };
                let color = slot.get_color();
                LoadScreenSlotInitContext {
                    player_id: player_id as i32,
                    player_name: slot.get_name().to_string(),
                    side_name,
                    team_number: slot.get_team_number(),
                    apparent_color: (color >= 0).then_some(color),
                    apparent_text_color: multiplayer_apparent_text_color(color),
                    is_ai: slot.is_ai(),
                    has_map: slot.has_map(),
                    visible: true,
                }
            })
        })
        .collect();
    let start_positions = (0..MAX_LOAD_SCREEN_SLOTS)
        .map(|index| {
            let slot = lobby.get_slot(index)?;
            let start = slot.get_start_pos();
            (start >= 0 && slot.get_player_template() > PLAYERTEMPLATE_MIN)
                .then_some(start as usize)
        })
        .collect();
    let local_player_id = lobby.get_local_slot_num();
    let local_slot_has_map = usize::try_from(local_player_id)
        .ok()
        .and_then(|index| lobby.get_slot(index))
        .is_some_and(|slot| slot.has_map());
    let map_name = (!lobby.get_map().is_empty()
        && (lobby.is_game_in_progress() || local_slot_has_map))
        .then(|| lobby.get_map().to_string());
    load_screen_context_from_slots(
        slots,
        start_positions,
        local_player_id,
        map_name,
        generals,
        |index| lobby.get_slot(index).map(|slot| slot.get_player_template()),
    )
}

fn load_screen_context_from_slots(
    slots: Vec<LoadScreenSlotInitContext>,
    start_positions: Vec<Option<usize>>,
    local_player_id: i32,
    map_name: Option<String>,
    generals: &ChallengeGenerals,
    local_player_template: impl FnOnce(usize) -> Option<i32>,
) -> LoadScreenInitContext {
    let local_slot = if local_player_id >= 0 {
        slots.iter().find(|slot| slot.player_id == local_player_id)
    } else {
        slots.first()
    };

    let Some(local_slot) = local_slot else {
        return LoadScreenInitContext::default();
    };
    let local_template = if local_slot.player_id >= 0 {
        let template_index = local_player_template(local_slot.player_id as usize)
            .and_then(|index| usize::try_from(index).ok());
        let store = get_player_template_store();
        template_index
            .and_then(|index| store.get_nth_player_template(index).cloned())
            .or_else(|| store.find_template("FactionObserver").cloned())
    } else {
        None
    };
    let mut context = LoadScreenInitContext {
        local_player_name: local_slot.player_name.clone(),
        local_side_name: local_slot.side_name.clone(),
        local_team_number: local_slot.player_id,
        map_name,
        start_positions,
        slots,
        ..LoadScreenInitContext::default()
    };
    set_multiplayer_load_screen_general(&mut context, local_template.as_ref(), generals, GameText::fetch);
    context
}

/// The Rust template retains the authored label that C++ translates on parse.
pub fn multiplayer_template_display_name(
    template: &PlayerTemplate,
    mut text: impl FnMut(&str) -> String,
) -> String {
    let display_name = template.get_display_name();
    if display_name.contains(':') {
        text(display_name)
    } else {
        display_name.to_string()
    }
}

/// Populate the local portrait, feature text and faction cue from the
/// receiving PlayerTemplate chosen by the lobby or accepted save.
pub fn set_multiplayer_load_screen_general(
    context: &mut LoadScreenInitContext,
    template: Option<&PlayerTemplate>,
    generals: &ChallengeGenerals,
    text: impl FnMut(&str) -> String,
) {
    let presentation =
        multiplayer_local_general_presentation(template, &context.local_side_name, generals, text);
    context.local_template_name = presentation.template_name;
    context.local_general_name = presentation.name;
    context.local_general_features = presentation.features;
    context.local_general_portrait = presentation.portrait;
    context.local_load_screen_music = presentation.load_screen_music;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct MultiplayerLocalGeneralPresentation {
    template_name: String,
    name: String,
    features: String,
    portrait: Option<String>,
    load_screen_music: String,
}

fn multiplayer_local_general_presentation(
    template: Option<&PlayerTemplate>,
    fallback_side_name: &str,
    generals: &ChallengeGenerals,
    mut text: impl FnMut(&str) -> String,
) -> MultiplayerLocalGeneralPresentation {
    let Some(template) = template else {
        return MultiplayerLocalGeneralPresentation {
            template_name: fallback_side_name.to_string(),
            name: fallback_side_name.to_string(),
            features: fallback_side_name.to_string(),
            portrait: None,
            load_screen_music: String::new(),
        };
    };

    let mut presentation = MultiplayerLocalGeneralPresentation {
        template_name: template.name.clone(),
        name: multiplayer_template_display_name(template, &mut text),
        features: if template.features.is_empty() {
            text("GUI:PlayerObserver")
        } else {
            text(&template.features)
        },
        portrait: None,
        load_screen_music: template.load_screen_music.clone(),
    };

    if let Some(general) = generals.general_by_template_name(&template.name) {
        presentation.name = text(general.bio_name());
        presentation.portrait = general.bio_portrait_large().map(str::to_string);
    }

    presentation
}

pub(super) fn multiplayer_slot_contexts(context: &LoadScreenInitContext) -> Vec<LoadScreenSlotInitContext> {
    let slots: Vec<_> = context
        .slots
        .iter()
        .filter(|slot| slot.visible)
        .take(MAX_LOAD_SCREEN_SLOTS)
        .cloned()
        .collect();

    if slots.is_empty() {
        vec![LoadScreenSlotInitContext {
            player_id: context.local_team_number,
            player_name: context.local_player_name.clone(),
            side_name: context.local_side_name.clone(),
            team_number: context.local_team_number,
            apparent_color: None,
            apparent_text_color: None,
            is_ai: false,
            has_map: true,
            visible: true,
        }]
    } else {
        slots
    }
}

fn multiplayer_apparent_text_color(apparent_color: i32) -> Option<u32> {
    with_multiplayer_settings(|settings| settings.get_color_value(apparent_color))
}

fn faction_logo(side: &str) -> Option<&'static str> {
    let side = side.trim();
    [
        (["USA", "America", "FactionAmerica"].as_slice(), "SAFactionLogoLg_US"),
        (&["GLA", "FactionGLA"], "SUFactionLogoLg_GLA"),
        (&["China", "FactionChina"], "SNFactionLogoLg_China"),
    ]
    .into_iter()
    .find_map(|(names, logo)| {
        names.iter().any(|name| side.eq_ignore_ascii_case(name)).then_some(logo)
    })
}
