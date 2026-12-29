//! Native skirmish projection. The client owns the only mutable lobby. A map
//! chosen in the gallery remains provisional until the user accepts it.
use super::{
    BattleHonor, CnCGameEngine, MapPreview, MenuAction, MenuChoice, MenuChoices, MenuControl,
    MenuScreen, MenuText, MenuTextEdit, StartPosition,
};
use crate::gpui_menu::skirmish::TOGGLE_FAVORITE;
use game_client::gui::{
    callbacks::{self, skirmish_game_options_menu as options},
    gadgets::text::ValidationMode,
    native_skirmish,
    skirmish_setup::{SkirmishLobby, SlotState},
};
use game_engine::common::{
    ini::{ini_map_cache::MapMetaData, ini_multiplayer::with_multiplayer_settings},
    rts::player_template::get_player_template_store,
    skirmish_battle_honors::*,
};
use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
};

const OPTIONS: &str = "skirmishgameoptionsmenu.wnd";
const GALLERY: &str = "skirmishmapselectmenu.wnd";
const NAME: &str = "SkirmishGameOptionsMenu.wnd:TextEntryPlayerName";
const CASH: &str = "SkirmishGameOptionsMenu.wnd:ComboBoxStartingCash";
const MAPS: &str = "SkirmishMapSelectMenu.wnd:ListboxMaps";
const PIN: &str = "SkirmishGameOptionsMenu.wnd:ButtonMapStartPosition";
const SLOT_COUNT: usize = 8;

struct Map {
    id: MapId,
    path: String,
    label: String,
    meta: MapMetaData,
}

// Names and row numbers can change after localizing or installing maps.
// Use the same case-insensitive path matching as the skirmish preferences.
#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
struct MapId {
    system: bool,
    path: String,
}

impl MapId {
    fn new(system: bool, path: &str) -> Self {
        Self {
            system,
            path: path.replace('\\', "/").to_ascii_lowercase(),
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct MapLibrary {
    favorites: BTreeSet<MapId>,
    recent: Vec<MapId>,
    #[serde(skip)]
    read_failed: bool,
}

impl MapLibrary {
    fn load(root: Option<&Path>) -> Self {
        let Some(root) = root else {
            return Self::default();
        };
        match std::fs::read(root.join("MapLibrary.json")) {
            Ok(bytes) => {
                if let Ok(library) = serde_json::from_slice(&bytes) {
                    return library;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(_) => {}
        }
        // Keep unreadable profiles intact. The gallery can still be used in memory.
        Self {
            read_failed: true,
            ..Self::default()
        }
    }

    fn save(&self, root: Option<&Path>) -> std::io::Result<()> {
        let Some(root) = root else { return Ok(()) };
        if self.read_failed {
            return Err(std::io::Error::other("Could not read map library"));
        }
        std::fs::create_dir_all(root)?;
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.persist(root.join("MapLibrary.json"))
            .map_err(|e| e.error)?;
        Ok(())
    }

    fn record_start(&mut self, id: MapId) {
        self.recent.retain(|other| *other != id);
        self.recent.insert(0, id);
        self.recent.truncate(12);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Collection {
    Official,
    Custom,
    Favorites,
    Recent,
}

const COLLECTIONS: [(Collection, &str, &str); 4] = [
    (
        Collection::Official,
        "SkirmishMapSelectMenu.wnd:RadioButtonSystemMaps",
        "Official",
    ),
    (
        Collection::Custom,
        "SkirmishMapSelectMenu.wnd:RadioButtonUserMaps",
        "Custom",
    ),
    (
        Collection::Favorites,
        "SkirmishMapSelectMenu.wnd:RadioButtonFavoriteMaps",
        "Favorites",
    ),
    (
        Collection::Recent,
        "SkirmishMapSelectMenu.wnd:RadioButtonRecentMaps",
        "Recent",
    ),
];

#[derive(Clone, Copy)]
struct Gallery {
    collection: Collection,
    selected: Option<Selection>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Selection {
    system: bool,
    index: usize,
}

type Choices = Vec<(i32, MenuChoice)>;
pub(super) struct Setup {
    catalogs: [Vec<Map>; 2],
    active: Selection,
    browsing: Option<Gallery>,
    library: MapLibrary,
    library_warning: Option<String>,
    columns: [Choices; 4],
    cash: Choices,
    honors: Vec<BattleHonor>,
    stats: Vec<(String, String)>,
    error: Option<String>,
}

fn choice(text: String) -> MenuChoice {
    MenuChoice {
        text,
        enabled: true,
        swatch_rgb: None,
        icon_name: None,
        icon: None,
    }
}
fn choices(name: String, items: &Choices, value: i32, enabled: bool) -> MenuControl {
    let selected = items.iter().position(|(id, _)| *id == value);
    MenuControl::Choices(MenuChoices {
        current_text: selected
            .map(|i| items[i].1.text.clone())
            .unwrap_or_default(),
        caption: (name == CASH).then(|| "Starting cash".into()),
        name,
        selected,
        enabled,
        items: items.iter().map(|(_, item)| item.clone()).collect(),
    })
}

fn button(id: &str, text: &str, selected: Option<bool>, enabled: bool) -> MenuControl {
    MenuControl::Action {
        action: MenuAction::Press(id.into()),
        text: text.into(),
        selected,
        enabled,
        alternate: None,
        checkbox: id.contains(":Checkbox"),
    }
}

fn screen(
    layout: &str,
    controls: Vec<MenuControl>,
    capacity_warning: Option<String>,
) -> MenuScreen {
    MenuScreen {
        layout: layout.into(),
        controls,
        capacity_warning,
        shell_backdrop: None,
        shell_logo: None,
        campaign_emblems: Default::default(),
        frame_art: None,
        button_art: None,
        options: None,
        elapsed_seconds: None,
        save_mode: None,
        continue_save: None,
        current_save: None,
        save_error: None,
    }
}

fn roster_choices(
    starting_cash: u32,
    old_factions_only: bool,
    mut text: impl FnMut(&str, &str) -> String,
) -> ([Choices; 4], Choices) {
    let players = [
        ("GUI:Open", "Open"),
        ("GUI:Closed", "Closed"),
        ("GUI:EasyAI", "Easy AI"),
        ("GUI:MediumAI", "Medium AI"),
        ("GUI:HardAI", "Hard AI"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (key, label))| (i as i32, choice(text(key, label))))
    .collect();
    let mut random = choice(text("GUI:Random", "Random"));
    random.icon_name = Some("GameinfoRANDOM".into());
    let mut colors = vec![(-1, random.clone())];
    let mut cash = Vec::new();
    with_multiplayer_settings(|settings| {
        for (i, color) in settings.color_definitions.iter().enumerate() {
            let mut item = choice(text(color.get_tooltip_name().as_str(), color.name.as_str()));
            item.swatch_rgb = Some(color.get_rgb_value());
            colors.push((i as i32, item));
        }
        cash.extend(
            settings
                .starting_money_choices
                .iter()
                .map(|c| c.money.count_money()),
        );
    });
    if cash.is_empty() {
        cash.extend_from_slice(options::SKIRMISH_STARTING_CASH_AMOUNTS);
    }
    if !cash.contains(&starting_cash) {
        cash.push(starting_cash);
    }
    let cash = cash
        .into_iter()
        .map(|v| (v as i32, choice(format!("${v}"))))
        .collect();
    let mut factions = vec![(-1, random)];
    let store = get_player_template_store();
    let mut seen = HashSet::new();
    for i in 0..store.len() {
        let Some(template) = store.get_nth_player_template(i) else {
            continue;
        };
        if template.starting_building.is_empty()
            || (old_factions_only && !template.old_faction)
            || !callbacks::challenge_general_starts_enabled(template.name.as_str())
            || !seen.insert(template.side.to_string())
        {
            continue;
        }
        let mut item = choice(text(
            &format!("SIDE:{}", template.side),
            template.side.as_str(),
        ));
        let icon = template.get_side_icon_image();
        item.icon_name = (!icon.is_empty()).then(|| icon.to_string());
        factions.push((i as i32, item));
    }
    let teams = (0..=4)
        .map(|i| {
            let label = if i == 0 {
                "None".to_owned()
            } else {
                i.to_string()
            };
            (i - 1, choice(text(&format!("Team:{i}"), &label)))
        })
        .collect();
    ([players, colors, factions, teams], cash)
}

fn preview(map: &Map, lobby: Option<&SkirmishLobby>) -> MenuControl {
    let meta = &map.meta;
    let extent = meta.extent;
    let w = (extent.hi.x - extent.lo.x).max(1.);
    let h = (extent.hi.y - extent.lo.y).max(1.);
    let positions = (0..meta.num_players.clamp(0, 8))
        .filter_map(|i| {
            let point = meta.get_waypoint(&format!("Player_{}_Start", i + 1))?;
            let occupant = lobby.and_then(|l| {
                (0..SLOT_COUNT).find(|&p| l.get_slot(p).is_some_and(|s| s.get_start_pos() == i))
            });
            Some(StartPosition {
                name: format!("{PIN}{i}"),
                text: occupant.map(|p| (p + 1).to_string()).unwrap_or_default(),
                x_thousandths: (((point.x - extent.lo.x) / w).clamp(0., 1.) * 1000.).round() as u16,
                y_thousandths: (((extent.hi.y - point.y) / h).clamp(0., 1.) * 1000.).round() as u16,
                enabled: lobby.is_some(),
                occupied: occupant.is_some(),
            })
        })
        .collect();
    MenuControl::MapPreview(MapPreview {
        image_name: Some(map.path.clone()),
        image: None,
        width: w as u32,
        height: h as u32,
        positions,
    })
}

fn assign_position(lobby: &mut SkirmishLobby, position: i32, clear: bool) {
    let occupied = (0..SLOT_COUNT).find(|&i| {
        lobby
            .get_slot(i)
            .is_some_and(|s| s.get_start_pos() == position)
    });
    let local = lobby.get_local_slot_num();
    let mut next = None;
    if !clear && lobby.am_i_host() {
        next = (occupied.map_or(0, |i| i + 1)..SLOT_COUNT).find(|&i| {
            lobby
                .get_slot(i)
                .is_some_and(|s| s.get_start_pos() == -1 && (i as i32 == local || s.is_ai()))
        });
        if next.is_none() && occupied.is_none() {
            next = usize::try_from(local).ok();
        }
    }
    if let Some(index) = occupied {
        if index as i32 != local
            && !(lobby.am_i_host() && lobby.get_slot(index).is_some_and(|s| s.is_ai()))
        {
            return;
        }
        if let Some(slot) = lobby.get_slot_mut(index) {
            slot.set_start_pos(-1);
        }
    }
    if let Some(slot) = next.and_then(|index| lobby.get_slot_mut(index)) {
        slot.set_start_pos(position);
    }
}

impl Setup {
    fn map(&self, sel: Selection) -> Option<&Map> {
        self.catalogs[sel.system as usize].get(sel.index)
    }

    fn entries(&self, collection: Collection) -> Vec<Selection> {
        if collection == Collection::Recent {
            return self
                .library
                .recent
                .iter()
                .filter_map(|id| {
                    let index = self.catalogs[id.system as usize]
                        .iter()
                        .position(|m| m.id == *id)?;
                    Some(Selection {
                        system: id.system,
                        index,
                    })
                })
                .collect();
        }
        let mut rows = Vec::new();
        for system in [true, false] {
            for (index, map) in self.catalogs[system as usize].iter().enumerate() {
                if match collection {
                    Collection::Official => system,
                    Collection::Custom => !system,
                    Collection::Favorites => self.library.favorites.contains(&map.id),
                    Collection::Recent => unreachable!(),
                } {
                    rows.push(Selection { system, index });
                }
            }
        }
        rows
    }

    fn browse(&mut self, collection: Collection, preferred: Option<Selection>) {
        let rows = self.entries(collection);
        self.browsing = Some(Gallery {
            collection,
            selected: preferred
                .filter(|sel| rows.contains(sel))
                .or_else(|| rows.first().copied()),
        });
    }

    fn select_row(&mut self, gallery: Gallery, index: usize, favorite: bool, root: Option<&Path>) {
        let Some(&sel) = self.entries(gallery.collection).get(index) else {
            return;
        };
        if favorite {
            let Some(id) = self.map(sel).map(|map| map.id.clone()) else {
                return;
            };
            if !self.library.favorites.remove(&id) {
                self.library.favorites.insert(id);
            }
            self.library_warning = self
                .library
                .save(root)
                .err()
                .map(|_| "Could not save favorites to this profile.".into());
            self.browse(gallery.collection, gallery.selected);
        } else {
            self.browsing = Some(Gallery {
                selected: Some(sel),
                ..gallery
            });
        }
    }

    fn screen(&self, lobby: &SkirmishLobby) -> MenuScreen {
        if let Some(gallery) = self.browsing {
            let mut controls = vec![MenuControl::ScreenTitle("Select map".into())];
            controls.extend(COLLECTIONS.map(|(collection, name, label)| {
                button(name, label, Some(collection == gallery.collection), true)
            }));
            for (index, sel) in self.entries(gallery.collection).into_iter().enumerate() {
                let Some(map) = self.map(sel) else {
                    continue;
                };
                controls.push(MenuControl::MapTile {
                    action: MenuAction::Select {
                        name: MAPS.into(),
                        index,
                    },
                    text: map.label.clone(),
                    enabled: true,
                    selected: Some(sel) == gallery.selected,
                    favorite: Some(self.library.favorites.contains(&map.id)),
                    map_path: map.path.clone(),
                    image: None,
                });
            }
            let selected = gallery.selected.and_then(|sel| self.map(sel));
            if let Some(map) = selected {
                controls.push(preview(map, None));
            } else {
                controls.push(MenuControl::Label(
                    match gallery.collection {
                        Collection::Favorites => {
                            "Click a star or press F on a selected map to save it here."
                        }
                        Collection::Recent => "Start a skirmish to see recent maps here.",
                        _ => "No maps in this category.",
                    }
                    .into(),
                ));
            }
            controls.push(button(
                "SkirmishMapSelectMenu.wnd:ButtonBack",
                "Back",
                None,
                true,
            ));
            controls.push(button(
                "SkirmishMapSelectMenu.wnd:ButtonOK",
                "Select map",
                None,
                selected.is_some(),
            ));
            return screen(GALLERY, controls, self.library_warning.clone());
        }
        let map = self.map(self.active);
        let mut controls = vec![MenuControl::ScreenTitle("Skirmish".into())];
        if map.is_none_or(|m| m.meta.is_multiplayer) {
            for (column, text) in ["Players", "Color", "Faction", "Team"]
                .into_iter()
                .enumerate()
            {
                controls.push(MenuControl::LobbyHeading {
                    column: column as u8,
                    text: text.into(),
                });
            }
            for i in 0..SLOT_COUNT {
                let Some(slot) = lobby.get_slot(i) else {
                    continue;
                };
                let Some(names) = options::skirmish_slot_combo_control_names(i) else {
                    continue;
                };
                let values = [
                    slot.get_state() as i32,
                    slot.get_color(),
                    slot.get_player_template(),
                    slot.get_team_number(),
                ];
                for (column, name) in names.into_iter().enumerate() {
                    if i == 0 && column == 0 {
                        controls.push(MenuControl::Text(MenuText {
                            name: NAME.into(),
                            label: String::new(),
                            value: slot.get_name().into(),
                            placeholder: "Player".into(),
                            enabled: true,
                            max_bytes: 32,
                            validation: ValidationMode::None,
                        }));
                    } else {
                        controls.push(choices(
                            name,
                            &self.columns[column],
                            values[column],
                            column == 0 || slot.get_state() != SlotState::Closed,
                        ));
                    }
                }
            }
        }
        if let Some(map) = map {
            controls.push(preview(map, Some(lobby)));
            controls.push(MenuControl::MapCaption(map.label.clone()));
        }
        controls.extend([
            button(
                "SkirmishGameOptionsMenu.wnd:ButtonSelectMap",
                "Select map",
                None,
                true,
            ),
            MenuControl::BattleHonors(self.honors.clone()),
            MenuControl::CareerStats(self.stats.clone()),
            button(
                "SkirmishGameOptionsMenu.wnd:ButtonReset",
                "Reset stats",
                None,
                true,
            ),
            choices(
                CASH.into(),
                &self.cash,
                lobby.get_starting_cash() as i32,
                true,
            ),
            button(
                "SkirmishGameOptionsMenu.wnd:CheckboxLimitSuperweapons",
                "Limit superweapons",
                Some(lobby.get_superweapon_restriction() != 0),
                true,
            ),
            button(
                "SkirmishGameOptionsMenu.wnd:CheckboxAirDrops",
                "Contested air drops",
                Some(lobby.extras().air_drops),
                true,
            ),
            button(
                "SkirmishGameOptionsMenu.wnd:CheckboxRevealLastBases",
                "Reveal last bases",
                Some(lobby.extras().reveal_last_bases),
                true,
            ),
            button("SkirmishGameOptionsMenu.wnd:ButtonBack", "Back", None, true),
            button(
                "SkirmishGameOptionsMenu.wnd:ButtonStart",
                "Start",
                None,
                map.is_some(),
            ),
        ]);
        let warning = self.error.clone().or_else(|| {
            map.filter(|m| {
                m.meta.is_multiplayer
                    && lobby.get_num_players() > m.meta.num_players.max(0) as usize
            })
            .map(|m| format!("This map supports up to {} players.", m.meta.num_players))
        });
        screen(OPTIONS, controls, warning)
    }

    fn select(&self, lobby: &mut SkirmishLobby, name: &str, index: usize) {
        if name == CASH {
            if let Some((value, _)) = self.cash.get(index) {
                lobby.set_starting_cash(*value as u32);
            }
            return;
        }
        for row in 0..SLOT_COUNT {
            let Some(names) = options::skirmish_slot_combo_control_names(row) else {
                continue;
            };
            let Some(col) = names.iter().position(|n| n == name) else {
                continue;
            };
            let Some((value, _)) = self.columns[col].get(index) else {
                return;
            };
            if col == 1 && *value >= 0 && lobby.is_color_taken(*value, row as i32) {
                return;
            }
            let Some(slot) = lobby.get_slot_mut(row) else {
                return;
            };
            if col != 0 && slot.get_state() == SlotState::Closed {
                return;
            }
            match col {
                0 if row != 0 => {
                    if let Some(state) = SlotState::from_ordinal(*value) {
                        slot.set_state(state, String::new(), 0)
                    }
                }
                1 => slot.set_color(*value),
                2 => slot.set_player_template(*value),
                3 => slot.set_team_number(*value),
                _ => {}
            }
            return;
        }
    }
}

impl Setup {
    fn refresh_honors(&mut self) {
        let stats = SkirmishBattleHonors::new();
        self.stats = [
            ("Win streak", stats.get_win_streak()),
            ("Best streak", stats.get_best_win_streak()),
            ("Wins", stats.get_wins()),
            ("Losses", stats.get_losses()),
        ]
        .into_iter()
        .map(|(s, v)| (s.into(), v.to_string()))
        .collect();
        let bits = stats.get_honors();
        let mut honors = Vec::new();
        let mut add = |image: &str, label: &str, earned: bool| {
            honors.push(BattleHonor {
                image_name: image.into(),
                image: None,
                label: label.into(),
                earned,
            })
        };
        for (name, flag, completed) in [
            (
                "China",
                BATTLE_HONOR_CAMPAIGN_CHINA,
                SkirmishBattleHonors::get_china_campaign_complete
                    as fn(&SkirmishBattleHonors, i32) -> bool,
            ),
            (
                "GLA",
                BATTLE_HONOR_CAMPAIGN_GLA,
                SkirmishBattleHonors::get_gla_campaign_complete,
            ),
            (
                "USA",
                BATTLE_HONOR_CAMPAIGN_USA,
                SkirmishBattleHonors::get_usa_campaign_complete,
            ),
        ] {
            let level = (0..=2).rev().find(|&d| completed(&stats, d));
            let suffix = match level {
                Some(2) => "G",
                Some(1) => "S",
                _ => "B",
            };
            add(
                &format!("{name}Campaign_{suffix}"),
                &format!("{name} campaign"),
                level.is_some() || bits & flag != 0,
            );
        }
        let challenge = (0..=2)
            .rev()
            .find(|&d| (0..9).any(|i| stats.get_challenge_campaign_complete(i, d)));
        add(
            match challenge {
                Some(2) => "Challenge_Gold",
                Some(1) => "Challenge_Silver",
                _ => "Challenge_Bronz",
            },
            "Generals Challenge",
            challenge.is_some(),
        );
        add(
            "HonorAirWing",
            "Air wing",
            bits & BATTLE_HONOR_AIR_WING != 0,
        );
        add(
            "HonorBattleTank",
            "Battle tank",
            bits & BATTLE_HONOR_BATTLE_TANK != 0,
        );
        let maps = self.catalogs[1]
            .iter()
            .filter(|m| m.meta.is_official && m.meta.is_multiplayer);
        let endurance = maps
            .clone()
            .map(|m| {
                (2..=4)
                    .rev()
                    .find(|&d| stats.get_endurance_medal(&m.path, d) > 0)
                    .unwrap_or(0)
            })
            .min()
            .unwrap_or(0);
        add(
            match endurance {
                4 => "Endurance_G",
                3 => "Endurance_S",
                _ => "Endurance_B",
            },
            "Endurance",
            endurance != 0,
        );
        add(
            "Apocalypse",
            "Apocalypse",
            bits & BATTLE_HONOR_APOCALYPSE != 0,
        );
        if bits & BATTLE_HONOR_BLITZ5 != 0 {
            add("HonorBlitz5", "Five-minute victory", true)
        } else {
            add(
                "HonorBlitz10",
                "Ten-minute victory",
                bits & BATTLE_HONOR_BLITZ10 != 0,
            )
        }
        let streak = stats.get_best_win_streak();
        add(
            match streak {
                1000.. => "HonorStreak_1000",
                500.. => "HonorStreak_500",
                100.. => "HonorStreak_100",
                25.. => "HonorStreak_G",
                10.. => "HonorStreak_S",
                _ => "HonorStreak_B",
            },
            "Win streak",
            streak >= 3,
        );
        let wins = stats.get_wins();
        add(
            match wins {
                10000.. => "Domination_10000",
                1000.. => "Domination_1000",
                500.. => "Domination_500",
                _ => "Domination_100",
            },
            "Domination",
            wins >= 100,
        );
        add(
            "Ultimate",
            "Ultimate",
            endurance == 4
                && maps
                    .into_iter()
                    .all(|m| stats.get_endurance_medal(&m.path, 4) >= m.meta.num_players - 1),
        );
        if game_engine::common::system::get_unsigned_int_from_registry("", "Preorder").unwrap_or(0)
            != 0
        {
            add("OfficersClub", "Officers’ Club", true);
        }
        self.honors = honors;
    }
}

use crate::lock_or_recover;

impl CnCGameEngine {
    pub(super) fn open_native_skirmish(&mut self) -> Result<(), String> {
        let cache = self.ensure_receiving_map_cache();
        native_skirmish::open(self.control.game_client.window_manager_owner_ref(), &cache);
        let catalogs = {
            let cache = lock_or_recover(&cache);
            [false, true].map(|system| {
                native_skirmish::maps(&cache, system)
                    .into_iter()
                    .filter_map(|(path, label)| {
                        let meta = cache.find_map(&path)?;
                        Some(Map {
                            id: MapId::new(system, &path),
                            path,
                            label,
                            meta,
                        })
                    })
                    .collect::<Vec<_>>()
            })
        };
        let handle = self.control.game_client.skirmish_setup();
        let (active, starting_cash, old_factions_only) = {
            let lobby = lock_or_recover(&handle);
            let active = [lobby.use_system_maps(), !lobby.use_system_maps()]
                .into_iter()
                .find_map(|system| {
                    let index = catalogs[system as usize].iter().position(|m| {
                        m.path
                            .eq_ignore_ascii_case(&lobby.selected_map().replace('\\', "/"))
                    })?;
                    Some(Selection { index, system })
                })
                .unwrap_or(Selection {
                    system: !catalogs[1].is_empty(),
                    index: 0,
                });
            (
                active,
                lobby.lobby().get_starting_cash(),
                lobby.lobby().old_factions_only(),
            )
        };
        let (columns, cash) = roster_choices(starting_cash, old_factions_only, |key, fallback| {
            let (value, found) = self.receiving_game_text(key);
            if found { value } else { fallback.to_owned() }
        });
        let mut setup = Setup {
            catalogs,
            active,
            browsing: None,
            library: MapLibrary::load(
                self.application.gpui_menu
                    .as_ref()
                    .and_then(|h| h.user_data_root.as_deref()),
            ),
            library_warning: None,
            columns,
            cash,
            honors: Vec::new(),
            stats: Vec::new(),
            error: None,
        };
        setup.refresh_honors();
        if let Some(map) = setup.map(active) {
            self.commit_native_map(map, active.system);
        }
        self.application.gpui_menu.as_mut().ok_or("GPUI host closed")?.skirmish = Some(setup);
        Ok(())
    }

    fn commit_native_map(&self, map: &Map, system: bool) {
        options::set_skirmish_menu_selected_map_on(
            Some(self.control.game_client.window_manager_owner_ref()),
            map.path.clone(),
        );
        let handle = self.control.game_client.skirmish_setup();
        let mut setup = lock_or_recover(&handle);
        setup.set_use_system_maps(system);
        let lobby = setup.lobby_mut();
        lobby.set_map_crc(map.meta.crc);
        lobby.set_map_size(map.meta.filesize);
        lobby.reset_start_spots();
        if !map.meta.is_multiplayer {
            for i in 1..SLOT_COUNT {
                if let Some(slot) = lobby.get_slot_mut(i) {
                    slot.set_state(SlotState::Open, String::new(), 0);
                }
            }
        }
    }

    pub(super) fn native_skirmish_screen(&self) -> Option<MenuScreen> {
        let setup = self.application.gpui_menu.as_ref()?.skirmish.as_ref()?;
        let handle = self.control.game_client.skirmish_setup();
        let state = lock_or_recover(&handle);
        Some(setup.screen(state.lobby()))
    }

    pub(super) fn handle_native_skirmish(
        &mut self,
        layout: &str,
        action: &MenuAction,
        edits: &[MenuTextEdit],
    ) -> Result<bool, String> {
        let Some(mut setup) = self.application.gpui_menu.as_mut().and_then(|h| h.skirmish.take()) else {
            return Ok(false);
        };
        let result = self.native_skirmish_action(&mut setup, layout, action, edits);
        if !matches!(result, Ok(true))
            && let Some(host) = self.application.gpui_menu.as_mut()
        {
            host.skirmish = Some(setup);
        }
        result.map(|_| true)
    }

    fn native_skirmish_action(
        &mut self,
        setup: &mut Setup,
        layout: &str,
        action: &MenuAction,
        edits: &[MenuTextEdit],
    ) -> Result<bool, String> {
        if let Some(gallery) = setup.browsing {
            if layout != GALLERY {
                return Ok(false);
            }
            match action {
                MenuAction::Press(name) if name == "SkirmishMapSelectMenu.wnd:ButtonBack" => {
                    setup.browsing = None
                }
                MenuAction::Press(name) if name == "SkirmishMapSelectMenu.wnd:ButtonOK" => {
                    if let Some(selected) = gallery.selected
                        && let Some(map) = setup.map(selected)
                    {
                        self.commit_native_map(map, selected.system);
                        setup.active = selected;
                        setup.browsing = None;
                        setup.error = None;
                    }
                }
                MenuAction::Press(name) => {
                    if let Some(&(collection, _, _)) =
                        COLLECTIONS.iter().find(|(_, id, _)| *id == name.as_str())
                        && collection != gallery.collection
                    {
                        setup.browse(collection, gallery.selected.or(Some(setup.active)));
                    }
                }
                MenuAction::Select { name, index } if name == MAPS || name == TOGGLE_FAVORITE => {
                    let root = self
                        .application.gpui_menu
                        .as_ref()
                        .and_then(|h| h.user_data_root.as_deref());
                    setup.select_row(gallery, *index, name == TOGGLE_FAVORITE, root);
                }
                _ => {}
            }
            return Ok(false);
        }
        if layout != OPTIONS {
            return Ok(false);
        }
        let handle = self.control.game_client.skirmish_setup();
        let mut game = lock_or_recover(&handle);
        let lobby = game.lobby_mut();
        for edit in edits {
            if edit.name == NAME
                && edit.value.len() <= 32
                && !edit.value.chars().any(char::is_control)
                && let Some(slot) = lobby.get_slot_mut(0)
            {
                slot.set_name(edit.value.clone());
            }
        }
        setup.error = None;
        match action {
            MenuAction::Select { name, index } => setup.select(lobby, name, *index),
            MenuAction::Press(name) | MenuAction::RightPress(name) if name.starts_with(PIN) => {
                if let Ok(i) = name[PIN.len()..].parse::<i32>()
                    && setup
                        .map(setup.active)
                        .is_some_and(|m| (0..m.meta.num_players.min(8)).contains(&i))
                {
                    assign_position(lobby, i, matches!(action, MenuAction::RightPress(_)));
                }
            }
            MenuAction::Press(name) => match name.as_str() {
                "SkirmishGameOptionsMenu.wnd:ButtonBack" => {
                    native_skirmish::save_preferences(&game);
                    drop(game);
                    game_client::shell_hooks::signal_ui_interaction(
                        game_client::shell_hooks::SHELL_SCRIPT_HOOK_SKIRMISH_CLOSED,
                    );
                    return Ok(true);
                }
                "SkirmishGameOptionsMenu.wnd:ButtonSelectMap" => setup.browse(
                    if setup.active.system {
                        Collection::Official
                    } else {
                        Collection::Custom
                    },
                    Some(setup.active),
                ),
                "SkirmishGameOptionsMenu.wnd:ButtonReset" => {
                    let mut stats = SkirmishBattleHonors::new();
                    stats.clear();
                    if stats.write() {
                        setup.refresh_honors();
                    } else {
                        setup.error = Some("Could not save statistics.".into());
                    }
                }
                "SkirmishGameOptionsMenu.wnd:CheckboxLimitSuperweapons" => lobby
                    .set_superweapon_restriction(u16::from(
                        lobby.get_superweapon_restriction() == 0,
                    )),
                "SkirmishGameOptionsMenu.wnd:CheckboxAirDrops" => {
                    let mut extras = lobby.extras();
                    extras.air_drops = !extras.air_drops;
                    lobby.set_extras(extras);
                }
                "SkirmishGameOptionsMenu.wnd:CheckboxRevealLastBases" => {
                    let mut extras = lobby.extras();
                    extras.reveal_last_bases = !extras.reveal_last_bases;
                    lobby.set_extras(extras);
                }
                "SkirmishGameOptionsMenu.wnd:ButtonStart" => {
                    let Some(map) = setup.map(setup.active) else {
                        return Ok(false);
                    };
                    if lobby.get_num_players() > map.meta.num_players.max(0) as usize {
                        return Ok(false);
                    }
                    if let Some(player) = lobby.get_slot_mut(0) {
                        let name = player.get_name().trim();
                        player.set_name(if name.is_empty() {
                            "Player".into()
                        } else {
                            name.into()
                        });
                    }
                    drop(game);
                    if !game_client::cd_check::is_first_cd_present() {
                        setup.error = Some(
                            "Game data unavailable. Check the installation and try again.".into(),
                        );
                        return Ok(false);
                    }
                    if lock_or_recover(&self.ensure_receiving_map_cache())
                        .find_map(&map.path)
                        .is_none()
                    {
                        setup.error = Some("Map unavailable. Choose another battlefield.".into());
                        return Ok(false);
                    }
                    // No layout was pushed. This entry point reaches the same
                    // start_skirmish_game and queued ClientSkirmishLaunch.
                    if self.with_receiving_menu_effects(|effects| {
                        options::simulate_skirmish_start_button_gadget_selected(effects)
                    })? {
                        setup.library.record_start(map.id.clone());
                        let root = self
                            .application.gpui_menu
                            .as_ref()
                            .and_then(|h| h.user_data_root.as_deref());
                        if let Err(error) = setup.library.save(root) {
                            log::warn!("Could not save recent maps: {error}");
                        }
                        game_client::shell_hooks::signal_ui_interaction(
                            game_client::shell_hooks::SHELL_SCRIPT_HOOK_SKIRMISH_CLOSED,
                        );
                        return Ok(true);
                    }
                    setup.error =
                        Some("Could not start this map. Choose another battlefield.".into());
                }
                _ => {}
            },
            _ => {}
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gallery_setup() -> Setup {
        Setup {
            catalogs: [false, true].map(|system| {
                vec![Map {
                    id: MapId::new(system, "Maps/Lake/Lake.map"),
                    path: "Maps/Lake/Lake.map".into(),
                    label: "Lake (2)".into(),
                    meta: MapMetaData::default(),
                }]
            }),
            active: Selection {
                system: true,
                index: 0,
            },
            browsing: None,
            library: MapLibrary::default(),
            library_warning: None,
            columns: Default::default(),
            cash: Vec::new(),
            honors: Vec::new(),
            stats: Vec::new(),
            error: None,
        }
    }

    #[test]
    fn map_library_round_trips_per_profile_and_preserves_unreadable_files() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let mut library = MapLibrary::default();
        let key = MapId::new(true, r"Maps\Lake\LAKE.map");
        library.favorites.insert(key.clone());
        library.record_start(key);
        library.save(Some(a.path())).unwrap();
        let loaded = MapLibrary::load(Some(a.path()));
        assert!(
            loaded
                .favorites
                .contains(&MapId::new(true, "maps/lake/lake.map"))
        );
        assert_eq!(loaded.recent, library.recent);
        assert!(MapLibrary::load(Some(b.path())).favorites.is_empty());
        let file = b.path().join("MapLibrary.json");
        std::fs::write(&file, b"broken").unwrap();
        assert!(
            MapLibrary::load(Some(b.path()))
                .save(Some(b.path()))
                .is_err()
        );
        assert_eq!(std::fs::read(file).unwrap(), b"broken");
    }

    #[test]
    fn gallery_favorites_use_catalog_identity_and_do_not_commit_previews() {
        let mut setup = gallery_setup();
        let original = setup.active;
        let custom = Selection {
            system: false,
            index: 0,
        };
        setup.browse(Collection::Custom, None);
        setup.select_row(setup.browsing.unwrap(), 999, true, None);
        assert!(setup.library.favorites.is_empty());
        setup.select_row(setup.browsing.unwrap(), 0, true, None);
        setup.browse(Collection::Favorites, Some(original));
        assert_eq!(setup.entries(Collection::Favorites), [custom]);
        assert_eq!(setup.browsing.unwrap().selected, Some(custom));
        setup.select_row(setup.browsing.unwrap(), 0, false, None);
        assert_eq!(setup.active, original);
        assert!(setup.library.recent.is_empty());
        setup.select_row(setup.browsing.unwrap(), 0, true, None);
        assert_eq!(setup.browsing.unwrap().selected, None);
        let screen = setup.screen(&SkirmishLobby::default());
        assert!(
            screen
                .controls
                .iter()
                .any(|c| matches!(c, MenuControl::Action {
            action: MenuAction::Press(id), enabled: false, ..
        } if id.ends_with(":ButtonOK")))
        );
    }

    #[test]
    fn recent_maps_are_bounded_unique_and_resolve_installed_paths() {
        let mut setup = gallery_setup();
        for i in 0..20 {
            setup
                .library
                .record_start(MapId::new(false, &format!("removed/{i}.map")));
        }
        let custom = Selection {
            system: false,
            index: 0,
        };
        for sel in [custom, setup.active, custom] {
            let key = setup.map(sel).unwrap().id.clone();
            setup.library.record_start(key);
        }
        assert_eq!(setup.library.recent.len(), 12);
        assert_eq!(setup.entries(Collection::Recent), [custom, setup.active]);
    }

    #[test]
    fn start_marker_uses_terrain_bounds_and_inverts_vertical_axis() {
        let mut meta = MapMetaData::default();
        meta.extent.hi.x = 400.;
        meta.extent.hi.y = 200.;
        meta.num_players = 2;
        meta.waypoints.insert(
            "Player_1_Start".into(),
            game_engine::common::ini::ini_map_cache::Coord3D {
                x: 100.,
                y: 150.,
                z: 0.,
            },
        );
        let map = Map {
            id: MapId::new(true, "Maps/Test/Test.map"),
            path: "Maps/Test/Test.map".into(),
            label: "Test (2)".into(),
            meta,
        };
        let MenuControl::MapPreview(p) = preview(&map, None) else {
            panic!()
        };
        assert_eq!((p.width, p.height), (400, 200));
        assert_eq!(
            (p.positions[0].x_thousandths, p.positions[0].y_thousandths),
            (250, 250)
        );
        assert!(!p.positions[0].enabled);
    }
}
