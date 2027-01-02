//! New and restored skirmishes present their admitted GameInfo and definitions.
use super::*;
#[cfg(gpui_menu_native)]
use crate::gpui_menu::{LoadSlot, LoadingBriefing, MenuControl, MenuScreen, StartPosition};
use crate::skirmish_config::saved_admission::SavedSkirmishAdmission;
use crate::skirmish_config::{SkirmishPlayerTemplateSelection, SkirmishSlotConfig};
use game_client::gui::challenge_generals::ChallengeGenerals;
use game_client::gui::load_screen::{
    LoadScreenInitContext, LoadScreenKind, LoadScreenSlotInitContext,
    multiplayer_template_display_name, set_multiplayer_load_screen_general,
};
use game_engine::common::ini::ini_multiplayer::MultiplayerSettings;
use game_engine::common::rts::player_template::{PlayerTemplate, PlayerTemplateStore};
use game_engine::common::system::skirmish_game_info::SKIRMISH_MAX_SLOTS;

use crate::{lock_or_recover, write_or_recover};

// GameInfo.h: original negative selections are distinct from resolved indices.
const RANDOM_SELECTION: i32 = -1;
const OBSERVER_SELECTION: i32 = -2;

fn slot_template<'a>(
    slot: &SkirmishSlotConfig,
    store: Option<&'a PlayerTemplateStore>,
) -> Option<&'a PlayerTemplate> {
    let store = store?;
    match &slot.player_template {
        SkirmishPlayerTemplateSelection::Exact {
            template_index,
            template_name,
        } => store
            .get_nth_player_template_signed(*template_index)
            .filter(|entry| entry.name == *template_name),
        SkirmishPlayerTemplateSelection::Observer => store.find_template("FactionObserver"),
        _ => None,
    }
}

// GameInfo.cpp: isSlotLocalAlly and getApparent* apply to both the
// deployment screen and Diplomacy.wnd, including the GPUI faction artwork.
pub(in crate::cnc_game_engine) struct SlotVisibility {
    pub(in crate::cnc_game_engine) observer: bool,
    pub(in crate::cnc_game_engine) hide_template: bool,
    pub(in crate::cnc_game_engine) hide_color: bool,
    hide_position: bool,
}

pub(in crate::cnc_game_engine) fn slot_visibility(
    admission: &SavedSkirmishAdmission,
    slot: &SkirmishSlotConfig,
    settings: Option<&MultiplayerSettings>,
) -> SlotVisibility {
    let local = admission.local_slot.and_then(|id| {
        admission
            .config
            .slots
            .iter()
            .find(|entry| entry.is_active && entry.slot_index == id as usize)
    });
    let ally = local.is_some_and(|local| {
        local.slot_index == slot.slot_index
            || (slot.team >= 0 && local.team == slot.team)
            || matches!(
                local.player_template,
                SkirmishPlayerTemplateSelection::Observer
            )
    });
    let original = admission
        .source
        .as_ref()
        .and_then(|info| info.slots.get(slot.slot_index));
    let settings = settings.filter(|_| !ally);
    SlotVisibility {
        observer: matches!(
            slot.player_template,
            SkirmishPlayerTemplateSelection::Observer
        ),
        hide_template: settings.is_some_and(|s| s.show_random_player_template)
            && original.is_some_and(|row| row.orig_player_template == RANDOM_SELECTION),
        hide_color: settings.is_some_and(|s| s.show_random_color),
        hide_position: settings.is_some_and(|s| s.show_random_start_pos),
    }
}

fn skirmish_load_screen_context(
    admission: &SavedSkirmishAdmission,
    templates: Option<&PlayerTemplateStore>,
    settings: Option<&MultiplayerSettings>,
    generals: &ChallengeGenerals,
    mut text: impl FnMut(&str) -> String,
) -> LoadScreenInitContext {
    let local = admission.local_slot.and_then(|id| {
        admission
            .config
            .slots
            .iter()
            .find(|slot| slot.is_active && slot.slot_index == id as usize)
    });
    let local_id = local.map_or(-1, |slot| slot.slot_index as i32);
    let mut context = LoadScreenInitContext {
        local_player_name: local
            .map(|slot| slot.player_name.clone())
            .unwrap_or_default(),
        local_team_number: local_id,
        map_name: Some(admission.config.map.clone()),
        start_positions: vec![None; SKIRMISH_MAX_SLOTS],
        ..LoadScreenInitContext::default()
    };
    context.slots = admission
        .config
        .slots
        .iter()
        .filter(|slot| slot.is_active)
        .map(|slot| {
            let index = slot.slot_index;
            let original = admission.source.as_ref().map(|info| &info.slots[index]);
            let view = slot_visibility(admission, slot, settings);
            let observer = view.observer;
            let side_name = if observer {
                text("GUI:Observer")
            } else if view.hide_template {
                text("GUI:Random")
            } else {
                slot_template(slot, templates)
                    .map(|template| multiplayer_template_display_name(template, &mut text))
                    .unwrap_or_else(|| slot.faction.clone())
            };
            let start_pos = if view.hide_position {
                original.map_or(slot.start_position, |row| row.orig_start_pos)
            } else {
                slot.start_position
            };
            if !observer {
                context.start_positions[index] = usize::try_from(start_pos).ok();
            }
            let color = if observer {
                Some(OBSERVER_SELECTION)
            } else {
                original
                    .map(|row| {
                        if view.hide_color {
                            row.orig_color
                        } else {
                            row.color
                        }
                    })
                    .or_else(|| {
                        admission
                            .config
                            .recorded_palette
                            .map(|colors| colors[index])
                    })
            };
            let (r, g, b) = slot.color_rgb;
            let text_color = color
                .and_then(|color| settings.and_then(|settings| settings.get_color_value(color)))
                .unwrap_or(0xff00_0000 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b));
            let player_name = match (slot.is_human, slot.player_name.as_str()) {
                (false, label @ ("GUI:EasyAI" | "GUI:MediumAI" | "GUI:HardAI")) => text(label),
                (_, name) => name.to_owned(),
            };
            LoadScreenSlotInitContext {
                player_id: index as i32,
                player_name,
                side_name,
                team_number: slot.team,
                apparent_color: color.filter(|color| *color >= 0),
                apparent_text_color: Some(text_color),
                is_ai: !slot.is_human,
                has_map: true,
                visible: true,
            }
        })
        .collect();
    context.slots.sort_unstable_by_key(|slot| slot.player_id);
    context.local_side_name = context
        .slots
        .iter()
        .find(|slot| slot.player_id == local_id)
        .map(|slot| slot.side_name.clone())
        .unwrap_or_default();
    set_multiplayer_load_screen_general(
        &mut context,
        local.and_then(|slot| slot_template(slot, templates)),
        generals,
        text,
    );
    context
}

#[cfg(feature = "game_client")]
impl CnCGameEngine {
    /// Start a loading screen: its movie, music and, with a menu host, the
    /// picture GPUI draws until `end_deployment`.
    pub(super) fn begin_deployment(&mut self, kind: LoadScreenKind, context: &LoadScreenInitContext) {
        self.end_deployment();
        self.startup.active_load_screen = Some(kind);
        self.startup.loading_overlay_active = true;
        match kind {
            LoadScreenKind::SinglePlayer | LoadScreenKind::Challenge => {
                let mission = self.with_load_screen(|load| load.begin_mission(kind));
                #[cfg(gpui_menu_native)]
                self.show_mission_deployment(mission);
                #[cfg(not(gpui_menu_native))]
                drop(mission);
            }
            LoadScreenKind::Multiplayer => {
                let view = self.with_load_screen(|load| load.begin_multiplayer(context));
                #[cfg(gpui_menu_native)]
                self.show_multiplayer_deployment(view);
                #[cfg(not(gpui_menu_native))]
                drop(view);
            }
            // The host presents the startup legal notice itself.
            LoadScreenKind::ShellGame => {
                #[cfg(gpui_menu_native)]
                self.show_deployment_screen(kind, Default::default(), Vec::new());
            }
        }
    }

    pub(super) fn end_deployment(&mut self) {
        self.startup.loading_overlay_active = false;
        let Some(kind) = self.startup.active_load_screen.take() else {
            return;
        };
        #[cfg(gpui_menu_native)]
        if let Some(host) = self.application.gpui_menu.as_mut() {
            host.native_loading = None;
        }
        match kind {
            LoadScreenKind::SinglePlayer | LoadScreenKind::Challenge => {
                self.with_load_screen(|load| load.end_mission());
                self.show_loading_movie(None);
            }
            LoadScreenKind::Multiplayer => self.with_load_screen(|load| load.end_multiplayer()),
            LoadScreenKind::ShellGame => {}
        }
    }

    pub(super) fn show_loading_movie(
        &mut self,
        frame: Option<game_client::gui::load_screen::MissionMovieFrame>,
    ) {
        #[cfg(gpui_menu_native)]
        if let Some(host) = self.application.gpui_menu.as_mut() {
            host.loading_video.capture(self.startup.active_load_screen, frame);
        }
        #[cfg(not(gpui_menu_native))]
        drop(frame);
    }
}

#[cfg(gpui_menu_native)]
impl CnCGameEngine {
    fn show_mission_deployment(
        &mut self,
        mission: game_client::gui::load_screen::MissionDeployment,
    ) {
        let Some(kind) = self.startup.active_load_screen else {
            return;
        };
        let mut briefing = LoadingBriefing::default();
        briefing.background.name = mission.background;
        for (target, commander) in briefing.commanders.iter_mut().zip(mission.commanders) {
            target.name = commander.name;
            target.rank = commander.rank;
            target.strategy = commander.strategy;
            target.portrait.name = commander.portrait;
        }
        let mut controls: Vec<_> = mission.lines.into_iter().map(MenuControl::Label).collect();
        controls.push(MenuControl::Progress { label: String::new(), percent: 0 });
        self.show_deployment_screen(kind, briefing, controls);
    }

    fn show_multiplayer_deployment(&mut self, context: LoadScreenInitContext) {
        let mut briefing = LoadingBriefing::default();
        let local = &mut briefing.commanders[0];
        local.name = context.local_general_name;
        local.strategy = context.local_general_features;
        local.portrait.name = context.local_general_portrait;
        let store = self.control.game_client.ensure_game_text_store();
        {
            let mut text = write_or_recover(&store);
            for (index, slot) in context.slots.into_iter().enumerate() {
                briefing.slots.insert(
                    index as u8,
                    LoadSlot {
                        name: slot.player_name,
                        side: slot.side_name,
                        team: text.fetch_csf_owned(&format!("Team:{}", slot.team_number + 1)).0,
                        percent: (!slot.is_ai).then_some(0),
                    },
                );
            }
        }
        if let Some(name) = context.map_name.as_deref() {
            let cache = self.ensure_receiving_map_cache();
            let metadata = {
                let mut cache = lock_or_recover(&cache);
                cache.update_cache();
                cache.find_map(name)
            };
            if let Some(map) = metadata.filter(|map| map.is_multiplayer) {
                let extent = map.extent;
                let width = (extent.hi.x - extent.lo.x).max(1.);
                let height = (extent.hi.y - extent.lo.y).max(1.);
                briefing.map.width = width as u32;
                briefing.map.height = height as u32;
                // Use the public start positions (already masked for random
                // opponents), never the resolved simulation spawn points.
                for index in 0..map.num_players.clamp(0, 8) as usize {
                    let name = format!("Player_{}_Start", index + 1);
                    let Some(point) = map.get_waypoint(&name) else {
                        continue;
                    };
                    let occupant = context
                        .start_positions
                        .iter()
                        .rposition(|start| *start == Some(index));
                    briefing.map.positions.push(StartPosition {
                        name,
                        text: occupant
                            .map(|slot| (slot + 1).to_string())
                            .unwrap_or_default(),
                        x_thousandths: (((point.x - extent.lo.x) / width).clamp(0., 1.) * 1000.)
                            .round() as u16,
                        y_thousandths: (((extent.hi.y - point.y) / height).clamp(0., 1.)
                            * 1000.)
                            .round() as u16,
                        enabled: false,
                        occupied: occupant.is_some(),
                    });
                }
            }
        }
        self.show_deployment_screen(LoadScreenKind::Multiplayer, briefing, Vec::new());
    }

    fn show_deployment_screen(
        &mut self,
        kind: LoadScreenKind,
        briefing: LoadingBriefing,
        mut controls: Vec<MenuControl>,
    ) {
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return;
        };
        controls.insert(0, MenuControl::LoadingBriefing(Box::new(briefing)));
        host.native_loading = Some(MenuScreen {
            layout: loading_layout(kind).to_owned(),
            controls,
            shell_backdrop: None,
            shell_logo: None,
            campaign_emblems: Default::default(),
            frame_art: None,
            options: None,
            elapsed_seconds: None,
            save_mode: None,
            continue_save: None,
            current_save: None,
            save_error: None,
            capacity_warning: None,
        });
    }
}

/// The name GPUI's loading screens are styled by.
#[cfg(gpui_menu_native)]
pub(in crate::cnc_game_engine) fn loading_layout(kind: LoadScreenKind) -> &'static str {
    match kind {
        LoadScreenKind::SinglePlayer => "singleplayerloadscreen.wnd",
        LoadScreenKind::Challenge => "challengeloadscreen.wnd",
        LoadScreenKind::Multiplayer => "multiplayerloadscreen.wnd",
        LoadScreenKind::ShellGame => "shellgameloadscreen.wnd",
    }
}

impl CnCGameEngine {
    fn admitted_skirmish_load_screen_context(&mut self) -> Option<LoadScreenInitContext> {
        let admission = self.game_logic.definitions.player_setup.initial_skirmish_admission.as_ref()?;
        let store = self.control.game_client.ensure_game_text_store();
        let mut text = write_or_recover(&store);
        Some(skirmish_load_screen_context(
            admission,
            self.game_logic.definitions.player_setup.player_template_definitions.as_ref(),
            self.game_logic.definitions.player_setup.multiplayer_definitions.as_deref(),
            self.control.game_client.challenge_generals(),
            |key| text.fetch_owned(key),
        ))
    }

    pub(in crate::cnc_game_engine) fn show_new_skirmish_load_screen(
        &mut self,
        map_name: &str,
    ) -> Result<(), String> {
        let mut context = self
            .admitted_skirmish_load_screen_context()
            .ok_or("Skirmish loading screen has no admitted GameInfo")?;
        context.map_name = Some(map_name.to_owned());
        self.begin_deployment(LoadScreenKind::Multiplayer, &context);
        self.update_shell_loading_progress(0.0, None)
    }

    /// The detached candidate is installed and outgoing audio has been reset.
    /// Queue the screen's destructor fade before saved ScriptEngine/Drawable audio.
    pub(in crate::cnc_game_engine) fn show_accepted_saved_load_screen(
        &mut self,
    ) -> Result<(), String> {
        let kind = self
            .select_cpp_load_screen(self.game_logic.game_mode(), true)
            .unwrap_or(LoadScreenKind::ShellGame);
        let context = if kind == LoadScreenKind::Multiplayer {
            self.admitted_skirmish_load_screen_context()
                .unwrap_or_default()
        } else {
            LoadScreenInitContext::default()
        };
        self.begin_deployment(kind, &context);
        let result = self.update_shell_loading_progress(1.0, Some("Restoring saved game"));
        #[cfg(gpui_menu_native)]
        if result.is_ok()
            && let Some(restore) = self
                .application.gpui_menu
                .as_mut()
                .and_then(|host| host.restore.as_mut())
        {
            restore.accept(&context);
        }
        self.hide_shell_loading_overlay();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::{INILoadType, ini_multiplayer::MultiplayerColorDefinition};
    use game_engine::common::system::skirmish_game_info::{SkirmishGameInfo, SkirmishSlot};

    #[test]
    fn saved_screen_uses_resolved_local_faction_and_apparent_saved_roster() {
        let mut templates = PlayerTemplateStore::new_owned();
        templates
            .apply_source(
            "PlayerTemplate FactionAmerica\n Side = America\n BaseSide = America\n StartingBuilding = AmericaCommandCenter\nEnd\n\
             PlayerTemplate FactionGLA\n Side = GLA\n BaseSide = GLA\n DisplayName = INI:FactionGLA\n StartingBuilding = GLACommandCenter\nEnd\n",
                INILoadType::Overwrite,
            )
            .unwrap();
        let america = templates.find_template_index("FactionAmerica").unwrap();
        let gla = templates.find_template_index("FactionGLA").unwrap();
        templates
            .get_nth_player_template_mut(america)
            .unwrap()
            .load_screen_music = "Load_USA".into();
        templates
            .get_nth_player_template_mut(gla)
            .unwrap()
            .load_screen_music = "Load_GLA".into();
        let mut settings = MultiplayerSettings::new();
        for value in [0x123456, 0x234567] {
            let mut color = MultiplayerColorDefinition::new(format!("Color {value}").into());
            color.set_color(value);
            settings.color_definitions.push(color);
        }
        let mut source = SkirmishGameInfo {
            map_name: "SavedSkirmish.map".into(),
            in_game: true,
            in_progress: true,
            ..Default::default()
        };
        source.slots[2] = SkirmishSlot {
            state: 2,
            name: "GUI:EasyAI".into(),
            player_template: america as i32,
            orig_player_template: RANDOM_SELECTION,
            start_pos: 1,
            orig_start_pos: -1,
            color: 0,
            orig_color: RANDOM_SELECTION,
            team_number: -1,
            ..Default::default()
        };
        source.slots[6] = SkirmishSlot {
            state: 5,
            name: "Saved local".into(),
            player_template: gla as i32,
            orig_player_template: gla as i32,
            start_pos: 3,
            orig_start_pos: 3,
            color: 1,
            orig_color: 1,
            team_number: -1,
            ..Default::default()
        };
        let admission = SavedSkirmishAdmission::from_original_with_settings(
            source,
            &templates,
            Some(&settings),
        )
        .unwrap();
        let generals = ChallengeGenerals::default();
        let context = skirmish_load_screen_context(
            &admission,
            Some(&templates),
            Some(&settings),
            &generals,
            |key| match key {
                "INI:FactionGLA" => "GLA".to_owned(),
                "GUI:EasyAI" => "Easy Army".to_owned(),
                _ => key.to_owned(),
            },
        );
        assert_eq!(context.local_player_name, "Saved local");
        assert_eq!(context.local_team_number, 6);
        assert_eq!(context.local_template_name, "FactionGLA");
        assert_eq!(context.local_general_name, "GLA");
        assert_eq!(context.local_load_screen_music, "Load_GLA");
        assert_eq!(context.map_name.as_deref(), Some("SavedSkirmish.map"));
        assert_eq!(context.slots[0].side_name, "GUI:Random");
        assert_eq!(context.slots[0].player_name, "Easy Army");
        assert_eq!(context.slots[0].apparent_color, None);
        assert_eq!(context.slots[1].apparent_color, Some(1));
        assert_eq!(context.slots[1].side_name, "GLA");
        assert_eq!(context.start_positions[2], None);
        assert_eq!(context.start_positions[6], Some(3));

        let mut allies = admission.clone();
        for slot in &mut allies.config.slots {
            slot.team = 1;
        }
        let remote = allies
            .config
            .slots
            .iter()
            .find(|slot| slot.slot_index == 2)
            .unwrap();
        let view = slot_visibility(&allies, remote, Some(&settings));
        assert!(!view.hide_template && !view.hide_color && !view.hide_position);
        let remote = admission
            .config
            .slots
            .iter()
            .find(|slot| slot.slot_index == 2)
            .unwrap();
        let view = slot_visibility(&admission, remote, Some(&settings));
        assert!(view.hide_template && view.hide_color && view.hide_position);
        assert!(!slot_visibility(&admission, remote, None).hide_template);
        let mut no_local = admission;
        no_local.local_slot = None;
        let context = skirmish_load_screen_context(
            &no_local,
            Some(&templates),
            Some(&settings),
            &generals,
            |key| key.to_string(),
        );
        assert_eq!(context.local_team_number, -1);
        assert!(context.local_load_screen_music.is_empty());
    }
}
