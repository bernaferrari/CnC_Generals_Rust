//! Control tree collection, options layout grouping, and loading briefing capture.
use super::*;

pub(super) struct OptionPlacement {
    area: OptionsArea,
    name: String,
    position: (i32, i32),
}

pub(super) struct ControlProjection {
    pub(super) briefing: Option<Box<crate::gpui_menu::LoadingBriefing>>,
    pub(super) gallery: bool,
    pub(super) score: bool,
    pub(super) controls: Vec<MenuControl>,
    pub(super) options: Option<Vec<OptionPlacement>>,
}

impl ControlProjection {
    fn push(&mut self, window: &GameWindow, area: OptionsArea, control: MenuControl) {
        if let Some(placements) = self.options.as_mut() {
            placements.push(OptionPlacement {
                area,
                name: window.get_name().rsplit(':').next().unwrap_or_default().to_owned(),
                position: window.get_screen_position(),
            });
        }
        self.controls.push(control);
    }

    pub(super) fn finish_options(&mut self, manager: &WindowManager) -> Option<OptionsLayout> {
        let placements = self.options.take()?;
        let title = manager.fetch_game_text("GUI:Options");
        let mut sections = BTreeMap::new();
        let mut captions = BTreeMap::new();
        let mut footer = Vec::new();
        let mut version = None;

        for (index, place) in placements.iter().enumerate() {
            if let MenuControl::Label(text) = &self.controls[index] {
                if place.name == "LabelVersion" {
                    version = (text != "Version").then(|| text.clone());
                    continue;
                }
                if text == &title || text == &manager.fetch_game_text(place.area.heading_key()) {
                    continue;
                }
                if let Some(target) = label_target(&place.name)
                    && let Some(target) = placements.iter().position(|place| place.name == target)
                {
                    captions.insert(target, text.clone());
                    continue;
                }
            }
            if place.area == OptionsArea::Footer {
                footer.push(index);
            } else {
                sections.entry(place.area).or_insert_with(Vec::new).push(index);
            }
        }

        footer.sort_by_key(|&index| match placements[index].name.as_str() {
            "ButtonBack" | "ButtonAdvanceBack" => 0,
            "ButtonDefaults" => 1,
            _ => 2,
        });
        // The offline build has no IP providers or NAT refresh callback.
        // Leave those WND controls intact for builds that implement networking.
        #[cfg(not(feature = "network"))]
        sections.remove(&OptionsArea::Network);
        let sections = sections.into_iter().map(|(area, mut indices)| {
            indices.sort_by_key(|&index| {
                let (x, y) = placements[index].position;
                (y, x)
            });
            let rows = indices.into_iter().map(|index| {
                let mut caption = captions.remove(&index);
                if let Some(text) = caption.as_ref() {
                    match &mut self.controls[index] {
                        MenuControl::Slider(slider) => {
                            slider.text.clone_from(text);
                            caption = None;
                        }
                        MenuControl::Text(field) => {
                            field.label.clone_from(text);
                            caption = None;
                        }
                        _ => {}
                    }
                }
                let compact = matches!(self.controls[index], MenuControl::Action { checkbox: true, .. });
                OptionsRow { index, caption, compact, hint: None }
            }).collect();
            OptionsSection { area, heading: manager.fetch_game_text(area.heading_key()), rows }
        }).collect();

        Some(OptionsLayout { title, sections, footer, version, build_shortcuts: None })
    }
}

fn option_area(name: &str, parent: OptionsArea) -> OptionsArea {
    match name.strip_prefix("OptionsMenu.wnd:") {
        Some("VideoParent" | "RadioLow" | "RadioMedium" | "RadioHigh") => OptionsArea::Display,
        Some("AudioParent" | "SliderSFXVolume" | "SliderMusicVolume") => OptionsArea::Audio,
        Some("ScrollParent") => OptionsArea::Controls,
        Some("NetworkParent") => OptionsArea::Network,
        Some("WinAdvancedDisplayOptions") => OptionsArea::Advanced,
        Some("ButtonAccept" | "ButtonBack" | "ButtonDefaults" | "ButtonAdvanceAccept"
            | "ButtonAdvanceBack") => OptionsArea::Footer,
        _ => parent,
    }
}

fn label_target(label: &str) -> Option<&'static str> {
    match label {
        "ResolutionLabel" => Some("ComboBoxResolution"),
        "DetailLabel" => Some("ComboBoxDetail"),
        "GammaLabel" => Some("SliderGamma"),
        "VoiceVolumeLabel" => Some("SliderVoiceVolume"),
        "MusicVolumeLabel" => Some("SliderMusicVolume"),
        "SFXVolumeLabel" => Some("SliderSFXVolume"),
        "ScrollSpeedLabel" => Some("SliderScrollSpeed"),
        "StaticTextHTTPProxy" => Some("TextEntryHTTPProxy"),
        "StaticTextFirewallPortOverride" => Some("TextEntryFirewallPortOverride"),
        "StaticTextLANIpAddresses" => Some("ComboBoxIP"),
        "StaticTextOnlineIpAddresses" => Some("ComboBoxOnlineIP"),
        "TextureResolutionLabel" | "StaticTextTextureResolution" => Some("LowResSlider"),
        "ParticleCapLabel" | "StaticTextParticleCap" => Some("ParticleCapSlider"),
        "AntiAliasingLabel" | "StaticTextAntiAliasing" => Some("ComboBoxAntiAliasing"),
        _ => None,
    }
}

// LoadScreen.cpp calls positionStartSpots and updateMapStartSpots(TRUE).
// Read the resulting buttons, preserving blank slots and concealed random
// positions. The position index is not necessarily the player number.
pub(super) fn loading_map_preview(
    window: &GameWindow,
    (left, top, width, height): (i32, i32, i32, i32),
) -> MapPreview {
    if width <= 0 || height <= 0 {
        return MapPreview::default();
    }
    let positions = window.children().iter().filter_map(|child| {
        let child = child.borrow();
        let name = child.get_name();
        let suffix = name.strip_prefix("MultiplayerLoadScreen.wnd:ButtonMapStartPosition")?;
        if !matches!(suffix.as_bytes(), [b'0'..=b'7']) || child.is_hidden() {
            return None;
        }
        let (x, y) = child.get_position();
        let (w, h) = child.get_size();
        let text = child.get_text().trim();
        // A missing CSF number still encodes the assigned player, unlike
        // an intentionally empty button for an unknown or unused position.
        let text = text.strip_prefix("MISSING: 'NUMBER:")
            .and_then(|number| number.strip_suffix('\''))
            .filter(|number| matches!(number.as_bytes(), [b'1'..=b'8']))
            .unwrap_or(text);
        Some(StartPosition {
            name: name.to_owned(),
            text: text.to_owned(),
            x_thousandths: position_thousandths(x - left, w, width),
            y_thousandths: position_thousandths(y - top, h, height),
            enabled: false,
            occupied: !text.is_empty(),
        })
    }).collect();
    MapPreview { width: width as u32, height: height as u32, positions, ..Default::default() }
}

pub(super) fn capture_loading_window(briefing: &mut crate::gpui_menu::LoadingBriefing, window: &GameWindow) {
    let image = || window.get_enabled_draw_data(0)?.image.map(|image| image.name)
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("NoImage"));
    let Some((layout, suffix)) = window.get_name().split_once(':') else { return };
    let text = window.get_text();
    match layout {
        "LegalPage.wnd" | "SinglePlayerLoadScreen.wnd" | "ShellGameLoadScreen.wnd" => {
            if (suffix.starts_with("Parent") || suffix.is_empty())
                && let Some(name) = image()
            {
                briefing.background.name.get_or_insert(name);
            }
        }
        "ChallengeLoadScreen.wnd" => {
            let (side, field) = if let Some(field) = suffix.strip_suffix("Left") {
                (0, field)
            } else if let Some(field) = suffix.strip_suffix("Right") {
                (1, field)
            } else {
                return;
            };
            let persona = &mut briefing.commanders[side];
            match field {
                "Portrait" => persona.portrait.name = image(),
                "BioNameEntry" => persona.name = text.to_owned(),
                "BigNameEntry" if persona.name.is_empty() => persona.name = text.to_owned(),
                "BioBirthplaceEntry" => persona.rank = text.to_owned(),
                "BioStrategyEntry" => persona.strategy = text.to_owned(),
                _ => {}
            }
        }
        "MultiplayerLoadScreen.wnd" => match suffix {
            "ParentMultiplayerLoadScreen" => briefing.background.name = image(),
            "WinMapPreview" => {
                let (w, h) = window.get_size();
                let rect = game_client::gui::w3d_gadget_draw::load_screen_map_rect(window)
                    .unwrap_or((0, 0, w, h));
                briefing.map = loading_map_preview(window, rect);
                if window.get_status().contains(WindowStatus::IMAGE) {
                    briefing.map.image_name = image();
                }
            }
            "LocalGeneralPortrait" => briefing.commanders[0].portrait.name = image(),
            "LocalGeneralName" => briefing.commanders[0].name = text.to_owned(),
            "LocalGeneralFeatures" => briefing.commanders[0].strategy = text.to_owned(),
            _ => {
                let Some(slot) = suffix.chars().last().and_then(|ch| ch.to_digit(10))
                    .filter(|&slot| slot < 8).map(|slot| slot as u8) else { return };
                match &suffix[..suffix.len() - 1] {
                    "StaticTextPlayer" => briefing.slots.entry(slot).or_default().name = text.to_owned(),
                    "StaticTextSide" => briefing.slots.entry(slot).or_default().side = text.to_owned(),
                    "StaticTextTeam" => briefing.slots.entry(slot).or_default().team = text.to_owned(),
                    "ProgressLoad" => {
                        if let Some(WindowWidget::ProgressBar(bar)) = window.widget() {
                            briefing.slots.entry(slot).or_default().percent =
                                Some(bar.percentage().clamp(0., 100.).round() as u8);
                        }
                    }
                    _ => {}
                }
            }
        },
        _ => {}
    }
}

// ReplayMenu.cpp stores the filename separately. The listbox pads column
// zero with an integer, and columns 1–3 hold time, version and map.
fn replay_row(
    name: &str,
    item: &game_client::gui::gadgets::ListBoxItem,
    row: usize,
    enabled: bool,
    selected: bool,
) -> MenuControl {
    let detail = [3, 1, 2].into_iter().filter_map(|column| match item.column_data.get(column) {
        Some(ListBoxItemData::Text(value)) if !value.trim().is_empty() => Some(value.trim()),
        _ => None,
    }).collect::<Vec<_>>().join(" · ");
    // Use the receiving replay policy's verdict. Comparing the version
    // string alone would miss executable and INI mismatches.
    let gray = game_client::gui::shell::replay_menu::Color::gray();
    let mismatch = item.text_color.is_some_and(|c| (c.r, c.g, c.b) == (gray.r, gray.g, gray.b));
    MenuControl::ReplayRow {
        action: MenuAction::Select { name: name.into(), index: row },
        text: item.text.clone(), detail, mismatch,
        enabled: enabled && item.enabled, selected: Some(selected),
    }
}

pub(super) fn collect_controls(
    window: &GameWindow,
    parent_enabled: bool,
    manager: &WindowManager,
    projection: &mut ControlProjection,
    area: OptionsArea,
) -> Option<()> {
    if window.is_hidden() || (projection.score && ScoreSummary::owns_window(window)) {
        return Some(());
    }
    let enabled = parent_enabled && window.is_enabled();
    let name = window.get_name();
    let text = window.get_text();
    if let Some(briefing) = &mut projection.briefing {
        // The loading screens place all teams, names, sides and bars in
        // separate WND groups. Assemble them by slot, not traversal order.
        capture_loading_window(briefing, window);
        if !name.starts_with("MultiplayerLoadScreen.wnd:")
            && !(name.starts_with("ChallengeLoadScreen.wnd:") && !name.ends_with(":ProgressLoad"))
            && matches!(window.widget(), Some(WindowWidget::StaticText(_) | WindowWidget::ProgressBar(_)))
        {
            // Use the ordinary localized text and progress projection below.
        } else {
            for child in window.children() {
                collect_controls(&child.borrow(), enabled, manager, projection, area)?;
            }
            return Some(());
        }
    }
    // All four live biography fields are displayed together on each card.
    // Do not stream the animated readout as new revisions while selecting.
    if name == "ChallengeMenu.wnd:GeneralsBioParent" {
        return Some(());
    }
    if name.starts_with("SkirmishGameOptionsMenu.wnd:")
        && (matches!(name, "SkirmishGameOptionsMenu.wnd:StaticTextGameSpeed"
            | "SkirmishGameOptionsMenu.wnd:StaticTextBattleHonors1")
            || window.get_text_label() == "GUI:StartingMoney")
    {
        return Some(());
    }
    if name.strip_prefix("SkirmishGameOptionsMenu.wnd:StaticText")
        .is_some_and(|suffix| CAREER_STATS.contains(&suffix.strip_suffix("Value").unwrap_or(suffix)))
    {
        return Some(());
    }
    if !text.is_empty() && matches!(
        name,
        "SkirmishGameOptionsMenu.wnd:StaticTextTitle" | "SkirmishMapSelectMenu.wnd:"
    ) {
        projection.push(window, area, MenuControl::ScreenTitle(text.to_owned()));
        return Some(());
    }
    if name == "SkirmishGameOptionsMenu.wnd:StaticTextMapPreview" {
        return Some(());
    }
    if !text.is_empty() && name == "SkirmishGameOptionsMenu.wnd:TextEntryMapDisplay" {
        projection.push(window, area, MenuControl::MapCaption(text.to_owned()));
        return Some(());
    }
    let area = if projection.options.is_some() {
        option_area(name, area)
    } else {
        area
    };
    if name.eq_ignore_ascii_case("SkirmishGameOptionsMenu.wnd:MapWindow")
        || name.eq_ignore_ascii_case("SkirmishMapSelectMenu.wnd:WinMapPreview")
    {
        let (width, height) = window.get_size();
        if width > 0 && height > 0 {
            let positions: Vec<_> = window
                .children()
                .iter()
                .filter_map(|child| {
                    let child = child.borrow();
                    let child_name = child.get_name();
                    let index = child_name
                        .strip_prefix("SkirmishGameOptionsMenu.wnd:ButtonMapStartPosition")
                        .or_else(|| child_name.strip_prefix("SkirmishMapSelectMenu.wnd:ButtonMapStartPosition"))?
                        .parse::<u8>()
                        .ok()
                        .filter(|index| *index < 8)?;
                    if child.is_hidden() {
                        return None;
                    }
                    let (x, y) = child.get_position();
                    let (button_width, button_height) = child.get_size();
                    let occupied = !child.get_text().is_empty();
                    Some(StartPosition {
                        name: child_name.to_owned(),
                        text: if occupied {
                            child.get_text().to_owned()
                        } else {
                            (index + 1).to_string()
                        },
                        x_thousandths: position_thousandths(x, button_width, width),
                        y_thousandths: position_thousandths(y, button_height, height),
                        enabled: enabled && child.is_enabled(),
                        occupied,
                    })
                })
                .collect();
            let image_name = window.get_enabled_draw_data(0).and_then(|draw| draw.image)
                .map(|image| image.name);
            if image_name.is_some() || !positions.is_empty() {
                projection.push(window, area, MenuControl::MapPreview(MapPreview {
                    image_name, image: None, width: width as u32, height: height as u32, positions,
                }));
            }
        }
        return Some(());
    }
    let slider = match window.widget() {
        Some(WindowWidget::HorizontalSlider(widget)) => Some((widget.range(), widget.value())),
        Some(WindowWidget::VerticalSlider(widget)) => Some((widget.range(), widget.value())),
        _ => None,
    };
    if let Some(((min, max), value)) = slider {
        if name.is_empty() || min > max {
            return None;
        }
        let label = if text.is_empty() {
            window.get_tooltip()
        } else {
            text
        };
        projection.push(window, area, MenuControl::Slider(MenuSlider {
            name: name.to_owned(),
            text: if name == "SkirmishGameOptionsMenu.wnd:SliderGameSpeed" {
                manager.fetch_game_text("GUI:GameSpeed")
            } else {
                label.to_owned()
            },
            enabled,
            min,
            max,
            value,
        }));
        return Some(());
    }
    let action = match window.widget() {
        Some(WindowWidget::PushButton(button)) => {
            let selected = name.starts_with(GENERAL_POSITION).then(|| button.is_checked());
            Some((button.text(), selected))
        }
        Some(WindowWidget::RadioButton(button)) => {
            Some((button.label(), Some(button.is_selected())))
        }
        Some(WindowWidget::CheckBox(button)) => Some((button.label(), Some(button.is_checked()))),
        Some(WindowWidget::StaticText(label)) => {
            let text = if text.is_empty() { label.text() } else { text };
            if !text.is_empty() && matches!(name,
                "MessageBox.wnd:StaticTextTitle" | "QuitMessageBox.wnd:StaticTextTitle")
            {
                // The WND puts the body first in sibling order.
                projection.controls.insert(0, MenuControl::ScreenTitle(text.to_owned()));
                return Some(());
            }
            if name == "SkirmishGameOptionsMenu.wnd:"
                && text == manager.fetch_game_text("GUI:StartingMoney")
            {
                return Some(());
            }

            if !text.is_empty() {
                let heading = match name.strip_prefix("SkirmishGameOptionsMenu.wnd:") {
                    Some("StaticTextPlayers") => Some(0),
                    Some("StaticTextColor") => Some(1),
                    Some("StaticTextFaction") => Some(2),
                    Some("StaticTextTeam") => Some(3),
                    _ => None,
                };
                projection.push(window, area, match heading {
                    Some(column) => MenuControl::LobbyHeading { column, text: text.to_owned() },
                    None => MenuControl::Label(text.to_owned()),
                });
            }
            None
        }
        Some(WindowWidget::ListBox(list))
            if name.eq_ignore_ascii_case("SkirmishGameOptionsMenu.wnd:ListboxInfo") =>
        {
            let mut honors = Vec::new();
            for (row, item) in list.items().iter().enumerate() {
                for (column, data) in item.column_data.iter().enumerate() {
                    if let ListBoxItemData::Image { name, .. } = data
                        && let Some(key) =
                            game_client::gui::callbacks::skirmish_game_options_menu::battle_honor_tooltip_at(
                                list, row as i32, column as i32,
                            )
                    {
                        honors.push(BattleHonor {
                            image_name: name.clone(),
                            image: None,
                            label: manager.fetch_game_text(key),
                            earned: item.column_colors.get(column).and_then(|color| *color)
                                .is_some_and(|color| color.r == 255),
                        });
                    }
                }
            }
            projection.push(window, area, MenuControl::BattleHonors(honors));
            return Some(());
        }
        Some(WindowWidget::ListBox(list)) if list.selection_mode() == SelectionMode::Single => {
            if name.is_empty() {
                return None;
            }
            for (row, item) in list.items().iter().enumerate() {
                if matches!(name, "ReplayMenu.wnd:ListboxReplayFiles" | "PopupReplay.wnd:ListboxGames") {
                    projection.push(window, area, replay_row(
                        name, item, row, enabled, list.selected_indices().contains(&row),
                    ));
                    continue;
                }
                let columns: Vec<_> = item
                    .column_data
                    .iter()
                    .filter_map(|column| match column {
                        ListBoxItemData::Text(text)
                        | ListBoxItemData::Image {
                            text: Some(text), ..
                        } if !text.trim().is_empty() => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                let text = if columns.is_empty() {
                    item.text.trim().to_owned()
                } else {
                    columns.join(" · ")
                };
                if text.is_empty() {
                    if enabled && item.enabled {
                        log::trace!("GPUI cannot project unlabeled selection {name}[{row}]");
                        return None;
                    }
                    continue;
                }
                let action = MenuAction::Select { name: name.to_owned(), index: row };
                let enabled = enabled && item.enabled;
                let selected = list.selected_indices().contains(&row);
                // PopupSaveLoad stores the description separately from columns
                // 1 and 2. Keep the authored row index, including New Save Game.
                let control = if name.ends_with(":ListboxGames")
                    && matches!(name.split(':').next(), Some("PopupSaveLoad.wnd" | "SaveLoad.wnd"))
                {
                    let label = if item.id == -1 {
                        let localized = manager.fetch_game_text("GUI:NewSaveGame");
                        // The retail list decorates its virtual row with stars.
                        // GPUI already identifies the action with a plus icon.
                        let label = localized.trim_matches(|ch: char| ch == '*' || ch.is_whitespace());
                        if label.is_empty() || label.starts_with("MISSING:") || label.eq_ignore_ascii_case("New Game") {
                            "New Save Game".to_owned()
                        } else {
                            label.to_owned()
                        }
                    } else {
                        item.text.trim().to_owned()
                    };
                    MenuControl::SaveRow {
                        action, text: label,
                        detail: columns.join(" · "),
                        new_save: item.id == -1,
                        preview: Default::default(),
                        enabled, selected: Some(selected),
                    }
                } else if projection.gallery
                    && name.eq_ignore_ascii_case("SkirmishMapSelectMenu.wnd:ListboxMap")
                    && let Some(ListBoxItemData::Text(path)) = item.data.as_ref()
                {
                    MenuControl::MapTile {
                        action, text, enabled, selected, favorite: None, map_path: path.clone(), image: None,
                    }
                } else {
                    MenuControl::Action {
                        action, alternate: None, text, enabled, selected: Some(selected), checkbox: false,
                    }
                };
                projection.push(window, area, control);
            }
            // GPUI owns scrolling. WND-only scrollbar buttons belong to this widget.
            return Some(());
        }
        Some(WindowWidget::ProgressBar(progress)) => {
            let percent = progress.percentage().clamp(0.0, 100.0).round() as u8;
            let label = if text.is_empty() {
                progress.text()
            } else {
                text
            };
            projection.push(window, area, MenuControl::Progress {
                label: label.to_owned(),
                percent,
            });
            None
        }
        Some(WindowWidget::TextEntry(entry)) if !entry.is_password() && !entry.is_multiline() => {
            if name.is_empty() {
                return None;
            }
            projection.push(window, area, MenuControl::Text(MenuText {
                name: name.to_owned(),
                label: window.get_tooltip().to_owned(),
                value: if area == OptionsArea::Network && entry.text() == "Entry" {
                    String::new()
                } else {
                    entry.text().to_owned()
                },
                placeholder: if name == "PopupReplay.wnd:TextEntryReplayName" && entry.placeholder().is_empty() {
                    "Replay name".to_owned()
                } else {
                    entry.placeholder().to_owned()
                },
                enabled,
                max_bytes: entry.max_typed_len(),
                validation: entry.validation_mode(),
            }));
            return Some(());
        }
        Some(WindowWidget::ComboBox(combo)) if !combo.is_editable() => {
            if name.is_empty() {
                return None;
            }
            let items = combo
                .items()
                .iter()
                .map(|item| MenuChoice {
                    text: item.text.clone(),
                    enabled: item.enabled,
                    swatch_rgb: item.swatch_rgb,
                    icon_name: item.icon.clone(),
                    icon: None,
                })
                .collect();
            projection.push(window, area, MenuControl::Choices(MenuChoices {
                name: name.to_owned(),
                current_text: combo.text().to_owned(),
                caption: (name == "SkirmishGameOptionsMenu.wnd:ComboBoxStartingCash")
                    .then(|| manager.fetch_game_text("GUI:StartingMoney")),
                selected: combo.selected_index(),
                enabled,
                items,
            }));
            return Some(());
        }
        None | Some(WindowWidget::User) => None,
        // A screen stays on WND until every visible interactive gadget has a GPUI control.
        unsupported => {
            log::trace!("GPUI cannot project control {name}: {unsupported:?}");
            return None;
        }
    };
    if let Some((label, selected)) = action {
        let label = if text.is_empty() { label } else { text };
        if !name.is_empty() && (!label.is_empty() || name.starts_with(GENERAL_POSITION)) {
            projection.push(window, area, MenuControl::Action {
                action: MenuAction::Press(name.to_owned()),
                alternate: window
                    .get_status()
                    .contains(WindowStatus::RIGHT_CLICK)
                    .then(|| MenuAction::RightPress(name.to_owned())),
                text: label.to_owned(),
                enabled,
                selected,
                checkbox: matches!(window.widget(), Some(WindowWidget::CheckBox(_))),
            });
        }
    }
    for child in window.children() {
        collect_controls(&child.borrow(), enabled, manager, projection, area)?;
    }
    Some(())
}

fn position_thousandths(origin: i32, button_size: i32, container_size: i32) -> u16 {
    let center = i64::from(origin) + i64::from(button_size) / 2;
    (center * 1_000 / i64::from(container_size)).clamp(0, 1_000) as u16
}

#[cfg(test)]
mod replay_tests {
    use super::*;
    use game_client::gui::{Color, gadgets::ListBoxItem};

    #[test]
    fn replay_rows_preserve_filename_selection_and_compatibility() {
        let mut item = ListBoxItem::new(0, "Match · two").with_color(Color::new(128, 128, 128, 255));
        item.column_data = vec![
            ListBoxItemData::Integer(0),
            ListBoxItemData::Text("11:05 PM".into()),
            ListBoxItemData::Text("1.04".into()),
            ListBoxItemData::Text("Lone Eagle".into()),
        ];
        for list in ["ReplayMenu.wnd:ListboxReplayFiles", "PopupReplay.wnd:ListboxGames"] {
            let row = replay_row(list, &item, 7, true, true);
            assert!(matches!(row, MenuControl::ReplayRow {
                action: MenuAction::Select { name, index: 7 }, text, detail,
                mismatch: true, selected: Some(true), enabled: true,
            } if name == list && text == "Match · two" && detail == "Lone Eagle · 11:05 PM · 1.04"));
        }
        item.column_data.clear();
        item.text_color = Some(Color::white());
        assert!(matches!(replay_row("PopupReplay.wnd:ListboxGames", &item, 0, false, false),
            MenuControl::ReplayRow { text, detail, mismatch: false, enabled: false, .. }
                if text == "Match · two" && detail.is_empty()));
    }
}
